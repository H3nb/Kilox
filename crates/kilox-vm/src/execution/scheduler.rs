// SPDX-License-Identifier: GPL-3.0-only

use super::*;

impl SchedulerMachine {
    pub fn uses_current_time_millis(&self) -> bool {
        self.engine
            .program
            .methods
            .iter()
            .flat_map(|method| &method.instructions)
            .any(|instruction| instruction.op == Op::CurrentTimeMillis)
    }

    /// Create every launch context and root frame before any guest instruction
    /// can execute. The input must come from the multi-root reference preparer.
    pub fn new(program: IntProgram) -> Result<Self, PrepareError> {
        Self::new_with_heap_limits(program, MidletHeapLimits::default())
    }

    #[cfg(test)]
    pub fn new_with_object_record_limit(
        program: IntProgram,
        object_record_limit: usize,
    ) -> Result<Self, PrepareError> {
        Self::new_with_heap_limits(program, test_heap_limits(object_record_limit))
    }

    pub fn new_with_heap_limits(
        program: IntProgram,
        heap_limits: MidletHeapLimits,
    ) -> Result<Self, PrepareError> {
        diagnostics::clear_runtime_detail();
        if heap_limits.object_records == 0
            || (heap_limits != MidletHeapLimits::default()
                && program.class_environment.class(ClassId::Midlet).is_none())
        {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("invalid MIDlet heap limits"),
            ));
        }
        let constructor_class = program.launch_constructor().map(|method| method.owner);
        if constructor_class.is_none()
            && (!(2..=MAX_THREADS).contains(&program.entries.len())
                || program.entries.iter().any(|method_id| {
                    let Some(method) = program.methods.get(*method_id) else {
                        return true;
                    };
                    !method.parameters.is_empty()
                        || method.return_type != ReturnType::Int
                        || !matches!(method.owner, ClassId::User(_))
                        || method.access_flags & 0x0009 != 0x0009
                        || method.constructor
                        || method.native_hook.is_some()
                }))
        {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("invalid scheduler launch plan"),
            ));
        }

        let mut engine = IntMachine::without_frames_with_heap_limits(program, heap_limits);
        let receiver = constructor_class
            .map(|class| engine.allocate_object(class))
            .transpose()
            .map_err(|_| error(0, PrepareErrorKind::InvalidClassReference))?
            .map(Value::UninitializedObject);
        // The UI constants have fixed identities immediately after the launch receiver.
        if form::uses_alerts(&engine.program) {
            alert_constants::install(&mut engine)?;
        }
        if list::uses(&engine.program) {
            list::install_constant(&mut engine)?;
        }
        print_stream::install_standard(&mut engine)
            .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
        engine
            .reserve_out_of_memory()
            .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
        let mut contexts = Vec::new();
        contexts
            .try_reserve_exact(MAX_THREADS)
            .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
        let mut ready = VecDeque::new();
        ready
            // At most one queue entry can exist per launch context. Reserve
            // the full bound so waking an entry queue cannot fail halfway.
            .try_reserve_exact(MAX_THREADS)
            .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
        let mut monitors = Vec::new();
        monitors
            .try_reserve_exact(engine.heap_limits.object_records)
            .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
        monitors.resize_with(engine.heap_limits.object_records, || None);
        for (index, root_method) in engine.program.entries.iter().copied().enumerate() {
            let frames = vec![IntFrame::new(
                root_method,
                &engine.program.methods[root_method],
                receiver,
                &[],
                None,
            )];
            let id = u64::try_from(index + 1)
                .map_err(|_| error(0, PrepareErrorKind::UnsupportedMethod("thread ID limit")))?;
            contexts.push(SchedulerContext {
                id,
                root_method,
                guest_thread: None,
                implicit_thread: None,
                frames,
                blocked: None,
                terminal: None,
                pending_sync_entry: false,
            });
            if index > 0 {
                ready.push_back(id);
            }
        }
        let next_thread_id = u64::try_from(engine.program.entries.len())
            .unwrap_or(u64::MAX)
            .saturating_add(1);

        Ok(Self {
            engine,
            contexts,
            monitors,
            active_monitors: Vec::new(),
            has_class_init_waiters: false,
            ready,
            selected: Some(1),
            quantum: SCHEDULER_QUANTUM,
            remaining_quantum: SCHEDULER_QUANTUM,
            priority_skips: BTreeMap::new(),
            next_thread_id,
            next_timer_sequence: 1,
            ui_foreground_override: Some(false),
            failure: None,
        })
    }

    pub fn thread_count(&self) -> usize {
        self.contexts.len()
    }

    pub fn set_quantum(&mut self, quantum: u8) {
        let quantum = quantum.max(1);
        self.quantum = quantum;
        if self.selected.is_some() {
            self.remaining_quantum = quantum;
        }
    }

    pub fn bind_host<P: HostIdentityProvider>(
        &mut self,
        provider: &mut P,
    ) -> Result<(), HostBindingError> {
        if self.failure.is_some() {
            return Err(HostBindingError::MachineNotRunning);
        }
        self.engine.bind_host(provider).map(|_| ())
    }

    pub fn retire_host(&mut self) -> Result<(), HostBindingError> {
        self.engine.retire_host()
    }

    /// Outstanding requests under the current binding, in launch slot order.
    pub fn pending_host_requests(&self) -> impl Iterator<Item = (u64, HostRequest)> + '_ {
        self.contexts.iter().filter_map(|context| {
            let Some(SchedulerBlock::Host(pending)) = context.blocked else {
                return None;
            };
            self.engine
                .host_binding
                .request(pending)
                .map(|request| (context.id, request))
        })
    }

    pub fn complete_host_request(
        &mut self,
        token: HostToken,
        result: i32,
    ) -> Result<(), HostEventError> {
        let (index, pending) = self.host_request_context(token)?;
        let context = &mut self.contexts[index];
        push_host_result(
            context.frames.last_mut(),
            &self.engine.program,
            pending,
            result,
        )?;
        context.blocked = None;
        self.ready.push_back(context.id);
        if self.selected.is_none() {
            self.select_next();
        }
        Ok(())
    }

    pub(super) fn host_request_context(
        &self,
        token: HostToken,
    ) -> Result<(usize, PendingHostCall), HostEventError> {
        if self.failure.is_some() {
            return Err(HostEventError::MachineNotRunning);
        }
        let (index, pending) = self
            .contexts
            .iter()
            .enumerate()
            .find_map(|(index, context)| {
                let Some(SchedulerBlock::Host(pending)) = context.blocked else {
                    return None;
                };
                (pending.sequence == token.sequence).then_some((index, pending))
            })
            .ok_or(HostEventError::NoPendingRequest)?;
        self.engine.validate_host_token(token, pending)?;
        Ok((index, pending))
    }

    pub fn terminate_host_request(
        &mut self,
        token: HostToken,
        outcome: HostTerminalOutcome,
    ) -> Result<(), HostEventError> {
        let (index, _) = self.host_request_context(token)?;
        let context = &self.contexts[index];
        if self.owns_monitor(context.id) {
            return Err(HostEventError::ActiveMonitor);
        }
        if context.frames.iter().any(|frame| {
            self.engine.program.methods[frame.method].constructor
                || frame
                    .locals
                    .iter()
                    .flatten()
                    .chain(&frame.stack)
                    .any(|value| matches!(value, Value::UninitializedObject(_)))
        }) {
            return Err(HostEventError::UnfinishedConstruction);
        }
        let timer = timer::worker_receiver(&self.engine.program, context);
        class_init::fail_frames(
            &self.engine.program,
            &mut self.engine.class_initialization,
            &context.frames,
        );
        let context = &mut self.contexts[index];
        context.frames.clear();
        context.blocked = None;
        context.terminal = Some(SchedulerTerminalOutcome::HostTerminated(outcome));
        if let Some(timer) = timer {
            self.retire_timer_worker(index, timer, true);
        } else {
            self.retire_java_thread(index);
        }
        self.wake_class_initialization_waiters();
        Ok(())
    }

    pub(super) fn rebuild_active_monitors(&mut self) {
        self.active_monitors.clear();
        for (index, slot) in self.monitors.iter().enumerate() {
            if slot.is_some() {
                self.active_monitors.push(index);
            }
        }
    }

    pub(super) fn owns_monitor(&self, thread_id: u64) -> bool {
        self.active_monitors
            .iter()
            .filter_map(|&index| self.monitors[index].as_ref())
            .any(|monitor| monitor.owner_thread == Some(thread_id) && monitor.reentry_count > 0)
    }

    pub(super) fn owns_explicit_monitor(&self, thread_id: u64, frames: &[IntFrame]) -> bool {
        self.active_monitors.iter().any(|&index| {
            let Some(monitor) = self.monitors[index].as_ref() else {
                return false;
            };
            if monitor.owner_thread != Some(thread_id) || monitor.reentry_count == 0 {
                return false;
            }
            let Some(object) = self.engine.objects.get(index) else {
                return true;
            };
            let implicit_count = monitors::claim_count(&self.engine.program, frames, object);
            monitor.reentry_count as usize > implicit_count
        })
    }

    /// Returns the application object after its launch constructor completes.
    pub fn launch_receiver(&self) -> Option<HostObjectHandle> {
        self.launch_receiver_id()
            .map(|id| self.engine.host_handle(id))
    }

    pub fn launch_receiver_id(&self) -> Option<ObjectId> {
        let owner = self.engine.program.launch_constructor()?.owner;
        let launch = self.contexts.first()?;
        // A throwing constructor can leave usable guest references, but the
        // host launch receiver is available only after a successful launch.
        if launch.id == 1 && launch.terminal != Some(SchedulerTerminalOutcome::ReturnedVoid) {
            return None;
        }
        // Constructor launch reserves the first heap object before executing guest code.
        let object = heap_object(&self.engine.objects, ObjectId(1))?;
        (object.class == owner && object.construction_complete).then_some(ObjectId(1))
    }

    /// Returns the current activation ID for the prepared root slot.
    pub fn thread_id_at(&self, launch_index: usize) -> Option<u64> {
        self.contexts[..self.engine.program.entries.len()]
            .get(launch_index)
            .map(|context| context.id)
    }

    /// Activates a completed root again on the same heap and static store.
    /// The new activation receives a fresh ID and replaces the old outcome.
    pub fn reactivate_root(
        &mut self,
        launch_index: usize,
    ) -> Result<u64, SchedulerActivationError> {
        let method = self
            .engine
            .program
            .entries
            .get(launch_index)
            .copied()
            .ok_or(SchedulerActivationError::InvalidRoot)?;
        if self.engine.program.methods[method].constructor {
            return Err(SchedulerActivationError::InvalidRoot);
        }
        self.activate_frame(launch_index, method, None, &[])
    }

    /// Activates a prepared public or protected instance method on a live object.
    /// An absent argument selects `()V`; an integer argument selects `(I)V`.
    pub fn activate_callback(
        &mut self,
        launch_index: usize,
        receiver: HostObjectHandle,
        name: &[u8],
        argument: Option<i32>,
    ) -> Result<u64, SchedulerActivationError> {
        self.activate_typed_callback(
            launch_index,
            receiver,
            name,
            argument.map_or(CallbackArgument::None, CallbackArgument::Int),
        )
    }

    /// Selects the exact overload represented by the supplied argument.
    pub fn activate_typed_callback(
        &mut self,
        launch_index: usize,
        receiver: HostObjectHandle,
        name: &[u8],
        argument: CallbackArgument,
    ) -> Result<u64, SchedulerActivationError> {
        let receiver = self
            .engine
            .resolve_host_handle(receiver)
            .ok_or(SchedulerActivationError::InvalidReceiver)?;
        let argument = argument.into_owned(self.engine.host_object_scope)?;
        self.activate_typed_callback_owned(launch_index, receiver, name, argument)
    }

    pub fn activate_typed_callback_owned(
        &mut self,
        launch_index: usize,
        receiver: ObjectId,
        name: &[u8],
        argument: OwnedCallbackArgument,
    ) -> Result<u64, SchedulerActivationError> {
        let (descriptor, arguments, count) = argument.into_frame_arguments();
        if self.engine.ui.is_some()
            && ui::is_canvas_callback((name, descriptor))
            && heap_object(&self.engine.objects, receiver).is_some_and(|o| {
                self.engine
                    .program
                    .class_environment
                    .is_assignable(o.class, ClassId::Canvas)
            })
        {
            return Err(SchedulerActivationError::InvalidContext);
        }
        let method = self.callback_method(receiver, name, descriptor)?;
        self.activate_frame(
            launch_index,
            method,
            Some(Value::Object(receiver)),
            &arguments[..count],
        )
    }

    pub fn spawn_callback(
        &mut self,
        receiver: HostObjectHandle,
        name: &[u8],
        argument: CallbackArgument,
    ) -> Result<u64, SchedulerActivationError> {
        let receiver = self
            .engine
            .resolve_host_handle(receiver)
            .ok_or(SchedulerActivationError::InvalidReceiver)?;
        let argument = argument.into_owned(self.engine.host_object_scope)?;
        let (descriptor, _, _) = argument.into_frame_arguments();
        if self.engine.ui.is_some()
            && ui::is_canvas_callback((name, descriptor))
            && heap_object(&self.engine.objects, receiver).is_some_and(|o| {
                self.engine
                    .program
                    .class_environment
                    .is_assignable(o.class, ClassId::Canvas)
            })
        {
            return Err(SchedulerActivationError::InvalidContext);
        }
        self.spawn_callback_owned(receiver, name, argument)
    }

    pub fn spawn_callback_owned(
        &mut self,
        receiver: ObjectId,
        name: &[u8],
        argument: OwnedCallbackArgument,
    ) -> Result<u64, SchedulerActivationError> {
        let (descriptor, arguments, count) = argument.into_frame_arguments();
        self.spawn_callback_from_args(receiver, name, descriptor, &arguments[..count])
    }

    pub(super) fn spawn_callback_from_args(
        &mut self,
        receiver: ObjectId,
        name: &[u8],
        descriptor: &[u8],
        arguments: &[Value],
    ) -> Result<u64, SchedulerActivationError> {
        if self.failure.is_some() {
            return Err(SchedulerActivationError::ExecutionFailed);
        }
        if self.contexts.len() == MAX_THREADS {
            return Err(SchedulerActivationError::ContextLimit);
        }
        let object = heap_object(&self.engine.objects, receiver)
            .filter(|object| {
                object.construction_complete || matches!(object.class, ClassId::User(_))
            })
            .ok_or(SchedulerActivationError::InvalidReceiver)?;
        let method = prepared_callback(&self.engine.program, object.class, name, descriptor)
            .ok_or(SchedulerActivationError::UnpreparedCallback)?;
        let context = self.prepare_activation(method, Some(Value::Object(receiver)), arguments)?;
        let id = context.id;
        self.contexts.push(context);
        self.enqueue_activation(id);
        Ok(id)
    }

    pub fn retire_callback(&mut self, id: u64) -> Result<(), SchedulerActivationError> {
        let index = self
            .context_index(id)
            .filter(|&index| index >= self.engine.program.entries.len())
            .ok_or(SchedulerActivationError::InvalidContext)?;
        if self.contexts[index].terminal.is_none() {
            return Err(SchedulerActivationError::ContextStillActive);
        }
        self.terminate_implicit_thread(index);
        self.contexts.remove(index);
        Ok(())
    }

    pub(super) fn callback_method(
        &self,
        receiver: ObjectId,
        name: &[u8],
        descriptor: &[u8],
    ) -> Result<usize, SchedulerActivationError> {
        let object = heap_object(&self.engine.objects, receiver)
            .filter(|object| object.construction_complete)
            .ok_or(SchedulerActivationError::InvalidReceiver)?;
        prepared_callback(&self.engine.program, object.class, name, descriptor)
            .ok_or(SchedulerActivationError::UnpreparedCallback)
    }

    pub(super) fn activate_frame(
        &mut self,
        launch_index: usize,
        root_method: usize,
        receiver: Option<Value>,
        arguments: &[Value],
    ) -> Result<u64, SchedulerActivationError> {
        if self.failure.is_some() {
            return Err(SchedulerActivationError::ExecutionFailed);
        }
        let context = self.contexts[..self.engine.program.entries.len()]
            .get(launch_index)
            .ok_or(SchedulerActivationError::InvalidRoot)?;
        if context.terminal.is_none() {
            return Err(SchedulerActivationError::RootStillActive);
        }
        if self.engine.program.methods[context.root_method].constructor
            && context.terminal != Some(SchedulerTerminalOutcome::ReturnedVoid)
        {
            return Err(SchedulerActivationError::InvalidContext);
        }
        let context = self.prepare_activation(root_method, receiver, arguments)?;
        let id = context.id;
        self.contexts[launch_index] = context;
        self.enqueue_activation(id);
        Ok(id)
    }

    pub(super) fn prepare_activation(
        &self,
        root_method: usize,
        receiver: Option<Value>,
        arguments: &[Value],
    ) -> Result<SchedulerContext, SchedulerActivationError> {
        let method = &self.engine.program.methods[root_method];
        if arguments.len() != method.parameters.len()
            || arguments
                .iter()
                .copied()
                .zip(method.parameters.iter().copied())
                .any(|(value, expected)| {
                    validate_typed_value(
                        value,
                        expected,
                        &self.engine.program,
                        &self.engine.objects,
                    )
                    .is_err()
                })
        {
            return Err(SchedulerActivationError::InvalidArgument);
        }
        if self
            .contexts
            .iter()
            .map(|context| context.frames.len())
            .sum::<usize>()
            + self.engine.frames.len()
            >= MAX_FRAMES
        {
            return Err(SchedulerActivationError::FrameLimit);
        }
        self.next_thread_id
            .checked_add(1)
            .ok_or(SchedulerActivationError::IdExhausted)?;
        let mut frames = Vec::new();
        frames
            .try_reserve_exact(1)
            .map_err(|_| SchedulerActivationError::AllocationFailed)?;
        frames.push(IntFrame::new(
            root_method,
            &self.engine.program.methods[root_method],
            receiver,
            arguments,
            None,
        ));
        Ok(SchedulerContext {
            id: self.next_thread_id,
            root_method,
            guest_thread: None,
            implicit_thread: None,
            frames,
            blocked: None,
            terminal: None,
            pending_sync_entry: uses_implicit_monitor(method),
        })
    }

    pub(super) fn enqueue_activation(&mut self, id: u64) {
        self.next_thread_id += 1;
        self.ready.push_back(id);
        if self.selected.is_none() {
            self.select_next();
        }
    }

    pub fn thread_state(&self, thread_id: u64) -> Option<SchedulerThreadState> {
        let context = self.context(thread_id)?;
        if let Some(outcome) = context.terminal {
            Some(SchedulerThreadState::Terminated(outcome))
        } else if self.selected == Some(thread_id) {
            Some(SchedulerThreadState::Running)
        } else {
            Some(match context.blocked {
                Some(SchedulerBlock::Monitor(object))
                | Some(SchedulerBlock::ObjectWaitReacquire { object, .. }) => {
                    SchedulerThreadState::BlockedOnMonitor(object)
                }
                Some(SchedulerBlock::ObjectWait {
                    object,
                    deadline: Some(deadline),
                    ..
                }) => {
                    let _ = object;
                    SchedulerThreadState::WaitingForTimer { deadline }
                }
                Some(SchedulerBlock::ObjectWait { object, .. }) => {
                    SchedulerThreadState::BlockedOnMonitor(object)
                }
                Some(SchedulerBlock::ThreadJoin {
                    deadline: Some(deadline),
                    ..
                }) => SchedulerThreadState::WaitingForTimer { deadline },
                Some(SchedulerBlock::ThreadJoin { thread, .. }) => {
                    SchedulerThreadState::BlockedOnMonitor(thread)
                }
                Some(SchedulerBlock::ServiceRepaints(canvas)) => {
                    SchedulerThreadState::WaitingForRepaints(canvas)
                }
                Some(SchedulerBlock::ClassInitialization(class)) => {
                    SchedulerThreadState::WaitingForClassInitialization(class)
                }
                Some(SchedulerBlock::Timer { deadline, .. }) => {
                    SchedulerThreadState::WaitingForTimer { deadline }
                }
                Some(SchedulerBlock::Host(_)) => SchedulerThreadState::WaitingForHost,
                None => SchedulerThreadState::Ready,
            })
        }
    }

    pub fn thread_frames(&self, thread_id: u64) -> Option<&[IntFrame]> {
        Some(&self.context(thread_id)?.frames)
    }

    pub fn thread_root_method(&self, thread_id: u64) -> Option<usize> {
        Some(self.context(thread_id)?.root_method)
    }

    pub fn launch_method_signature(&self, launch_index: usize) -> Option<(&[u8], &[u8])> {
        let id = self.thread_id_at(launch_index)?;
        let method = self
            .engine
            .program
            .methods
            .get(self.thread_root_method(id)?)?;
        Some((&method.name, &method.descriptor))
    }

    pub fn is_runtime_exception(&self, id: ObjectId) -> bool {
        self.object_is_assignable(id, ClassId::RuntimeException)
    }

    pub fn uses_midlet_notifications(&self) -> bool {
        uses_midlet_notifications(&self.engine.program)
    }

    pub fn uses_midlet_app_property(&self) -> bool {
        uses_midlet_app_property(&self.engine.program)
    }

    pub fn uses_midlet_platform_request(&self) -> bool {
        uses_midlet_platform_request(&self.engine.program)
    }

    pub fn supports_midlet_notification(&self, requested: MidletNotification) -> bool {
        self.engine.program.methods.iter().flat_map(|method| &method.instructions)
            .any(|instruction| matches!(instruction.op, Op::MidletNotify(notification, _) if notification == requested))
    }

    pub fn is_midlet_state_change_exception(&self, id: ObjectId) -> bool {
        self.object_is_assignable(id, ClassId::MidletStateChangeException)
    }

    pub(super) fn object_is_assignable(&self, id: ObjectId, class: ClassId) -> bool {
        heap_object(&self.engine.objects, id).is_some_and(|object| {
            self.engine
                .program
                .class_environment
                .is_class_assignable(object.class, class)
        })
    }

    pub fn midlet_instance_count(&self) -> usize {
        self.engine
            .objects
            .iter()
            .filter(|object| {
                self.engine
                    .program
                    .class_environment
                    .is_class_assignable(object.class, ClassId::Midlet)
            })
            .count()
    }

    pub fn launch_callback_is_selected(&self, launch_index: usize) -> bool {
        let Some(receiver) = self.launch_receiver_id() else {
            return false;
        };
        let Some(id) = self.thread_id_at(launch_index) else {
            return false;
        };
        let Some(method) = self.thread_root_method(id) else {
            return false;
        };
        let root = &self.engine.program.methods[method];
        self.callback_method(receiver, &root.name, &root.descriptor) == Ok(method)
    }

    pub fn method_owner_name(&self, method_id: usize) -> Option<&[u8]> {
        self.engine.method_owner_name(method_id)
    }

    pub fn method_signature(&self, method_id: usize) -> Option<(&[u8], &[u8])> {
        let method = self.engine.program.methods.get(method_id)?;
        Some((&method.name, &method.descriptor))
    }

    pub fn thread_ids(&self) -> impl Iterator<Item = u64> + '_ {
        self.contexts.iter().map(|context| context.id)
    }

    pub fn thread_frame_owner_name(&self, thread_id: u64, depth: usize) -> Option<&[u8]> {
        let frame = self.context(thread_id)?.frames.get(depth)?;
        self.engine.method_owner_name(frame.method)
    }

    pub(super) fn object_id(&self, handle: HostObjectHandle) -> Option<ObjectId> {
        self.engine.resolve_host_handle(handle)
    }

    pub fn object_class_name(&self, handle: HostObjectHandle) -> Option<&[u8]> {
        self.engine.object_class_name(self.object_id(handle)?)
    }

    pub fn static_field_for_class(
        &self,
        class_name: &[u8],
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<Value> {
        self.engine
            .static_field_for_class(class_name, name, descriptor)
    }

    pub fn instance_field_for_class(
        &self,
        handle: HostObjectHandle,
        class_name: &[u8],
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<Value> {
        self.engine
            .instance_field_for_class(self.object_id(handle)?, class_name, name, descriptor)
    }

    pub fn backlight_level(&self) -> Option<u8> {
        natives::device_backlight_level(&self.engine.program, &self.engine.static_fields)
    }

    pub fn thread_frame_pc(&self, thread_id: u64, depth: usize) -> Option<usize> {
        let frame = self.context(thread_id)?.frames.get(depth)?;
        let method = self.engine.program.methods.get(frame.method)?;
        Some(
            method
                .instructions
                .get(frame.position)
                .map_or(method.code_len, |instruction| instruction.pc),
        )
    }

    pub fn thread_frame_method_signature(
        &self,
        thread_id: u64,
        depth: usize,
    ) -> Option<(&[u8], &[u8])> {
        let frame = self.context(thread_id)?.frames.get(depth)?;
        let method = self.engine.program.methods.get(frame.method)?;
        Some((&method.name, &method.descriptor))
    }

    /// Returns a scoped handle when the selected local currently contains an
    /// initialized guest object reference.
    pub fn thread_frame_local_object(
        &self,
        thread_id: u64,
        depth: usize,
        local_index: usize,
    ) -> Option<HostObjectHandle> {
        let value = self
            .context(thread_id)?
            .frames
            .get(depth)?
            .locals
            .get(local_index)
            .copied()??;
        let Value::Object(id) = value else {
            return None;
        };
        Some(self.engine.host_handle(id))
    }

    pub fn thread_terminal_outcome(&self, thread_id: u64) -> Option<SchedulerTerminalOutcome> {
        self.context(thread_id)?.terminal
    }

    /// Returns a scoped handle for a thread's uncaught exception when it has
    /// terminated with one.
    pub fn thread_uncaught_exception(&self, thread_id: u64) -> Option<HostObjectHandle> {
        let SchedulerTerminalOutcome::Uncaught(id) = self.thread_terminal_outcome(thread_id)?
        else {
            return None;
        };
        Some(self.engine.host_handle(id))
    }

    pub fn selected_thread_id(&self) -> Option<u64> {
        self.selected
    }

    pub fn remaining_quantum(&self) -> u8 {
        self.remaining_quantum
    }

    /// Earliest registered deadline, including due timers awaiting the next step.
    pub fn next_timer_deadline(&self) -> Option<u64> {
        self.contexts
            .iter()
            .filter_map(|context| match context.blocked {
                Some(SchedulerBlock::Timer { deadline, .. }) => Some(deadline),
                Some(SchedulerBlock::ObjectWait {
                    deadline: Some(deadline),
                    ..
                }) => Some(deadline),
                Some(SchedulerBlock::ThreadJoin {
                    deadline: Some(deadline),
                    ..
                }) => Some(deadline),
                _ => None,
            })
            .chain(self.alert_deadline())
            .chain(media::player_deadlines(
                &self.engine.objects,
                &self.engine.player_objects,
            ))
            .min()
    }

    pub fn ready_order(&self) -> impl Iterator<Item = u64> + '_ {
        self.ready.iter().copied()
    }

    pub fn failure(&self) -> Option<SchedulerFailure> {
        self.failure
    }

    pub fn object_count(&self) -> usize {
        self.engine.object_count()
    }

    /// Borrows an int array from the shared scheduler heap.
    pub fn int_array(&self, handle: HostObjectHandle) -> Option<&[i32]> {
        self.engine.int_array(self.object_id(handle)?)
    }

    /// Borrows the image on the shared heap without granting mutable host access.
    pub fn image(&self, handle: HostObjectHandle) -> Option<&RasterImage> {
        self.engine.image(self.object_id(handle)?)
    }

    pub fn graphics_target(&self, handle: HostObjectHandle) -> Option<HostObjectHandle> {
        self.engine
            .graphics_target(self.object_id(handle)?)
            .map(|id| self.engine.host_handle(id))
    }

    pub fn graphics_state(&self, handle: HostObjectHandle) -> Option<&GraphicsState> {
        self.engine.graphics_state(self.object_id(handle)?)
    }

    /// Borrows a signed byte array from the shared scheduler heap.
    pub fn byte_array(&self, handle: HostObjectHandle) -> Option<&[i8]> {
        self.engine.byte_array(self.object_id(handle)?)
    }

    pub fn char_array(&self, handle: HostObjectHandle) -> Option<&[u16]> {
        self.engine
            .char_array(self.engine.resolve_host_handle(handle)?)
    }

    pub fn static_field(&self, name: &[u8], descriptor: &[u8]) -> Option<Value> {
        self.engine.static_field(name, descriptor)
    }

    pub fn static_object_field(&self, name: &[u8], descriptor: &[u8]) -> Option<HostObjectHandle> {
        let Value::Object(id) = self.static_field(name, descriptor)? else {
            return None;
        };
        Some(self.engine.host_handle(id))
    }

    pub fn static_object_field_for_class(
        &self,
        class_name: &[u8],
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<HostObjectHandle> {
        let Value::Object(id) = self.static_field_for_class(class_name, name, descriptor)? else {
            return None;
        };
        Some(self.engine.host_handle(id))
    }

    pub fn instance_field(
        &self,
        handle: HostObjectHandle,
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<Value> {
        self.engine
            .instance_field(self.object_id(handle)?, name, descriptor)
    }

    pub fn instance_object_field(
        &self,
        handle: HostObjectHandle,
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<HostObjectHandle> {
        let Value::Object(id) = self.instance_field(handle, name, descriptor)? else {
            return None;
        };
        Some(self.engine.host_handle(id))
    }

    pub fn throwable_trace(&self, handle: HostObjectHandle) -> Option<&[ThrowableTraceFrame]> {
        self.engine.throwable_trace(self.object_id(handle)?)
    }

    pub fn exception_class_name(&self, handle: HostObjectHandle) -> Option<&'static str> {
        self.engine.exception_class_name(self.object_id(handle)?)
    }

    /// Return the logical owner of a complete object, or `None` when unowned.
    pub fn monitor_owner(&self, handle: HostObjectHandle) -> Option<u64> {
        let object = self.object_id(handle)?;
        let index = object_index(&self.engine.objects, object)?;
        self.engine.objects.get(index)?;
        self.monitors.get(index)?.as_ref()?.owner_thread
    }

    /// Return an object's monitor recursion count; zero means currently unowned.
    pub fn monitor_reentry_count(&self, handle: HostObjectHandle) -> Option<u32> {
        let object = self.object_id(handle)?;
        let index = object_index(&self.engine.objects, object)?;
        self.engine.objects.get(index)?;
        Some(
            self.monitors
                .get(index)?
                .as_ref()
                .map_or(0, |monitor| monitor.reentry_count),
        )
    }

    /// Return blocked entrants in their deterministic FIFO wake order.
    pub fn monitor_entry_order(&self, handle: HostObjectHandle) -> Option<Vec<u64>> {
        let object = self.object_id(handle)?;
        let index = object_index(&self.engine.objects, object)?;
        self.engine.objects.get(index)?;
        Some(
            self.monitors
                .get(index)?
                .as_ref()
                .map_or_else(Vec::new, |monitor| {
                    monitor.entry_queue.iter().copied().collect()
                }),
        )
    }

    /// Execute exactly one guest instruction from the selected context.
    pub fn step(&mut self) -> SchedulerStep {
        self.step_with_session(None)
    }

    pub fn step_with_session(
        &mut self,
        services: Option<&mut dyn SessionServiceHandler>,
    ) -> SchedulerStep {
        self.step_with_session_flags(services, true, true)
    }

    fn step_with_session_flags(
        &mut self,
        mut services: Option<&mut dyn SessionServiceHandler>,
        wake_timers: bool,
        pump_media: bool,
    ) -> SchedulerStep {
        if let Some(failure) = self.failure {
            return SchedulerStep::AlreadyFailed(failure);
        }
        let need = self
            .selected
            .and_then(|id| self.context(id))
            .and_then(|context| context.frames.last())
            .and_then(|frame| gc::allocation_need(&self.engine, frame, services.as_deref()));
        let pressure = need.is_some_and(|need| gc::under_pressure(&self.engine, need))
            || services.is_some()
                && gc::under_pressure(&self.engine, gc::AllocationNeed::Object)
                && self.ui_work_ready();
        if pressure
            || (!self.engine.incomplete_clean
                && gc::incomplete_cleanup(&mut self.engine, &self.contexts))
        {
            match self.engine.plan_collection(&self.contexts, &self.monitors) {
                Ok(plan) if plan.reclaimed > 0 && (pressure || plan.reclaims_incomplete) => {
                    let objects = plan.reclaimed;
                    self.engine.apply_collection(
                        plan,
                        &mut self.monitors,
                        Some(&mut self.active_monitors),
                    );
                    return SchedulerStep::GarbageCollected { objects };
                }
                Ok(plan) => {
                    if !plan.reclaims_incomplete {
                        self.engine.incomplete_clean = true;
                    }
                }
                Err(ExecutionError::AllocationFailed)
                    if pressure && self.engine.out_of_memory.is_some() => {}
                Err(reason) => {
                    let thread_id = self.selected.unwrap_or(1);
                    let frame = self
                        .context(thread_id)
                        .and_then(|context| context.frames.last());
                    let method_id = frame.map_or(self.engine.program.entry, |frame| frame.method);
                    let pc = frame.map_or(0, |frame| {
                        self.engine.program.methods[frame.method].instructions[frame.position].pc
                    });
                    let failure = SchedulerFailure {
                        thread_id,
                        method_id,
                        pc,
                        reason,
                    };
                    self.failure = Some(failure);
                    return SchedulerStep::ExecutionFailed(failure);
                }
            }
        }
        if let Some(handler) = services.as_deref_mut() {
            let now = handler.now_nanos();
            if wake_timers {
                self.wake_due_timers(now);
            }
            let media = if pump_media && self.engine.uses_media {
                self.pump_media(now)
            } else {
                Ok(())
            };
            if let Err(reason) = media.and_then(|()| self.pump_ui(handler)) {
                let failure = SchedulerFailure {
                    thread_id: self.selected.unwrap_or(1),
                    method_id: self.engine.program.entry,
                    pc: 0,
                    reason,
                };
                self.failure = Some(failure);
                return SchedulerStep::ExecutionFailed(failure);
            }
        }
        let Some(thread_id) = self.selected else {
            return if self
                .contexts
                .iter()
                .all(|context| context.terminal.is_some())
                && !media::has_playing(&self.engine.objects, &self.engine.player_objects)
            {
                SchedulerStep::Complete
            } else {
                SchedulerStep::Quiescent
            };
        };
        let Some(context_index) = self.context_index(thread_id) else {
            unreachable!("selected scheduler ID resolves to one context")
        };
        if self.contexts[context_index].pending_sync_entry {
            let root = self.contexts[context_index]
                .frames
                .first()
                .expect("live context has a root frame");
            let method_id = root.method;
            let pc = self.engine.program.methods[method_id].instructions[root.position].pc;
            match self.acquire_pending_root_monitor(context_index, thread_id) {
                Ok(None) => {
                    self.contexts[context_index].pending_sync_entry = false;
                }
                Ok(Some(object)) => {
                    self.contexts[context_index].blocked = Some(SchedulerBlock::Monitor(object));
                    self.finish_selected(thread_id);
                    return SchedulerStep::MonitorBlocked {
                        thread_id,
                        method_id,
                        pc,
                        object,
                    };
                }
                Err(reason) => {
                    let failure = SchedulerFailure {
                        thread_id,
                        method_id,
                        pc,
                        reason,
                    };
                    self.failure = Some(failure);
                    return SchedulerStep::ExecutionFailed(failure);
                }
            }
        }
        let context = &self.contexts[context_index];
        let frame = context
            .frames
            .last()
            .expect("live context has a root frame");
        let method_id = frame.method;
        let method = &self.engine.program.methods[method_id];
        let instruction = &method.instructions[frame.position];
        let op = if self.engine.has_pending_class_init || self.engine.has_erroneous_class_init {
            class_init::entry_class(&self.engine.program, frame)
                .filter(|class| {
                    let status = self.engine.class_initialization[class];
                    status != class_init::Status::Initialized
                        && status != class_init::Status::Initializing(thread_id)
                })
                .map_or(instruction.op, Op::InitializeClass)
        } else {
            instruction.op
        };
        let pc = instruction.pc;
        let reserved_frames = self
            .contexts
            .iter()
            .filter(|context| context.id != thread_id && context.terminal.is_none())
            .map(|context| context.frames.len())
            .sum();
        let owns_monitor = self.owns_explicit_monitor(thread_id, &context.frames);
        let worker = timer::worker_receiver(&self.engine.program, context);
        let current_thread = context.guest_thread.or(context.implicit_thread);

        self.engine.frames = std::mem::take(&mut self.contexts[context_index].frames);
        debug_assert_eq!(self.engine.outcome, MachineOutcome::Running);
        self.engine.exited_method_monitors.clear();
        use java_thread::ThreadCall::{
            ActiveCount, CurrentThread, Interrupt, Join, JoinTimeout, Sleep, Start, Yield,
        };
        let (result, yielded, explicit_block) = if let Op::ObjectMonitor(call) = op {
            let now = services.as_deref().map(SessionServiceHandler::now_nanos);
            self.step_object_monitor(call, pc, owns_monitor, now)
        } else if let Op::JavaThread(
            call @ (CurrentThread | Start | Yield | Sleep | Join | JoinTimeout | ActiveCount
            | Interrupt),
        ) = op
        {
            let now = services.as_deref().map(SessionServiceHandler::now_nanos);
            self.step_java_thread(call, pc, owns_monitor, now)
        } else if matches!(op, Op::TimerCall(_) | Op::TimerPoll | Op::TimerFinish) {
            let now = services.as_deref().map(SessionServiceHandler::now_nanos);
            (self.step_timer(op, pc, owns_monitor, now), false, None)
        } else if op == Op::ReturnVoid
            && self.engine.frames.len() == 1
            && worker.is_some_and(|timer| self.rearm_timer_worker(timer))
        {
            (
                Step::Advanced {
                    next_pc: self.engine.pc(),
                },
                false,
                None,
            )
        } else {
            let mut scheduler_context = SchedulerInstructionContext {
                thread_id,
                current_thread,
                contexts: &self.contexts,
                owns_monitor,
                monitors: &mut self.monitors,
                active_monitors: &mut self.active_monitors,
                next_timer_sequence: &mut self.next_timer_sequence,
                session_services: services,
            };
            (
                self.engine.step_with_scheduler_context_inner(
                    reserved_frames,
                    Some(&mut scheduler_context),
                ),
                false,
                None,
            )
        };
        let result = self.engine.allocation_exception(result, pc, owns_monitor);
        let result = match self
            .engine
            .release_exited_monitors(thread_id, &mut self.monitors)
        {
            Ok(()) => result,
            Err(reason) => Step::Failed(reason),
        };
        self.contexts[context_index].frames = std::mem::take(&mut self.engine.frames);
        if let Some(block) = explicit_block {
            self.contexts[context_index].blocked = Some(block);
        }
        self.wake_class_initialization_waiters();
        self.wake_released_monitors();

        if explicit_block.is_some() {
            self.engine.outcome = MachineOutcome::Running;
            self.finish_selected(thread_id);
            return SchedulerStep::Advanced {
                thread_id,
                method_id,
                pc,
            };
        }

        match result {
            // A void activation completes when its root frame returns.
            Step::Advanced { .. } if self.contexts[context_index].frames.is_empty() => {
                self.contexts[context_index].terminal =
                    Some(SchedulerTerminalOutcome::ReturnedVoid);
                self.finish_selected(thread_id);
                if let Some(timer) = worker {
                    self.retire_timer_worker(context_index, timer, false);
                } else {
                    self.retire_java_thread(context_index);
                }
                SchedulerStep::ReturnedVoid {
                    thread_id,
                    method_id,
                    pc,
                }
            }
            Step::Advanced { .. }
                if self
                    .engine
                    .pending_service_repaints_context(thread_id)
                    .is_some() =>
            {
                let canvas = self
                    .engine
                    .pending_service_repaints_context(thread_id)
                    .expect("checked service repaint wait");
                self.engine.outcome = MachineOutcome::Running;
                self.contexts[context_index].blocked =
                    Some(SchedulerBlock::ServiceRepaints(canvas));
                self.finish_selected(thread_id);
                SchedulerStep::Advanced {
                    thread_id,
                    method_id,
                    pc,
                }
            }
            Step::Advanced { .. } => {
                self.engine.outcome = MachineOutcome::Running;
                if yielded {
                    self.finish_selected(thread_id);
                    if self.selected.is_some() {
                        self.ready.push_back(thread_id);
                    } else {
                        self.selected = Some(thread_id);
                        self.remaining_quantum = self.quantum;
                    }
                } else {
                    self.consume_quantum(thread_id);
                }
                SchedulerStep::Advanced {
                    thread_id,
                    method_id,
                    pc,
                }
            }
            Step::MonitorBlocked(object) => {
                self.engine.outcome = MachineOutcome::Running;
                self.contexts[context_index].blocked = Some(SchedulerBlock::Monitor(object));
                self.finish_selected(thread_id);
                SchedulerStep::MonitorBlocked {
                    thread_id,
                    method_id,
                    pc,
                    object,
                }
            }
            Step::ClassInitializationBlocked(class_index) => {
                self.engine.outcome = MachineOutcome::Running;
                self.contexts[context_index].blocked =
                    Some(SchedulerBlock::ClassInitialization(class_index));
                self.has_class_init_waiters = true;
                self.finish_selected(thread_id);
                SchedulerStep::ClassInitializationBlocked {
                    thread_id,
                    method_id,
                    pc,
                    class_index,
                }
            }
            Step::TimerBlocked { deadline, sequence } => {
                self.contexts[context_index].blocked =
                    Some(SchedulerBlock::Timer { deadline, sequence });
                self.finish_selected(thread_id);
                SchedulerStep::TimerBlocked {
                    thread_id,
                    method_id,
                    pc,
                    deadline,
                }
            }
            Step::Returned(value) => {
                self.engine.outcome = MachineOutcome::Running;
                self.contexts[context_index].terminal =
                    Some(SchedulerTerminalOutcome::Returned(value));
                self.terminate_implicit_thread(context_index);
                self.finish_selected(thread_id);
                SchedulerStep::Returned {
                    thread_id,
                    method_id,
                    pc,
                    value,
                }
            }
            Step::Uncaught(object) => {
                self.engine.outcome = MachineOutcome::Running;
                self.contexts[context_index].terminal =
                    Some(SchedulerTerminalOutcome::Uncaught(object));
                self.finish_selected(thread_id);
                if let Some(timer) = worker {
                    self.retire_timer_worker(context_index, timer, true);
                } else {
                    self.retire_java_thread(context_index);
                }
                SchedulerStep::Uncaught {
                    thread_id,
                    method_id,
                    pc,
                    object: self.engine.host_handle(object),
                }
            }
            Step::Failed(reason) => {
                diagnostics::record_runtime_detail(format!("step_failed op={op:?}"));
                self.engine.outcome = MachineOutcome::Running;
                let failure = SchedulerFailure {
                    thread_id,
                    method_id,
                    pc,
                    reason,
                };
                self.failure = Some(failure);
                SchedulerStep::ExecutionFailed(failure)
            }
            Step::HostRequested(request) => {
                let pending = self
                    .engine
                    .pending_host_call
                    .take()
                    .expect("registered host request");
                self.engine.outcome = MachineOutcome::Running;
                self.contexts[context_index].blocked = Some(SchedulerBlock::Host(pending));
                self.finish_selected(thread_id);
                SchedulerStep::HostRequested { thread_id, request }
            }
            Step::HostPrecondition(reason) => {
                SchedulerStep::HostPrecondition(SchedulerHostPrecondition {
                    thread_id,
                    method_id,
                    pc,
                    reason,
                })
            }
            Step::GarbageCollected { .. }
            | Step::AwaitingHost
            | Step::HostTerminated(_)
            | Step::AlreadyHostTerminated(_)
            | Step::AlreadyReturned(_)
            | Step::AlreadyFailed(_)
            | Step::AlreadyUncaught(_) => {
                unreachable!("scheduler handles pending host calls per context")
            }
        }
    }

    /// Returns true while a `Canvas.paint(Graphics)` callback is actively executing.
    pub fn is_painting(&self) -> bool {
        self.engine
            .ui
            .as_ref()
            .is_some_and(ui::UiState::is_painting)
    }

    /// Run at most the requested number of guest instructions.
    pub fn run(&mut self, budget: usize) -> SchedulerRunStop {
        self.run_with(budget, Self::step)
    }

    pub fn run_with_session(
        &mut self,
        budget: usize,
        services: &mut dyn SessionServiceHandler,
    ) -> SchedulerRunStop {
        let limit = budget.min(MAX_RUN_STEPS);
        let mut steps = 0usize;
        let mut need_timer_wake = true;
        let mut need_media_pump = self.engine.uses_media;
        let mut need_ui_pump = self.engine.ui.is_some();

        while steps < limit {
            if !need_timer_wake
                && !need_media_pump
                && !need_ui_pump
                && self.failure.is_none()
                && self.engine.incomplete_clean
                && self.engine.objects.len() < self.engine.heap_limits.object_records
            {
                if let Some(thread_id) = self.selected {
                    let context_index = self
                        .context_index(thread_id)
                        .expect("selected scheduler ID resolves to one context");
                    if !self.contexts[context_index].pending_sync_entry
                        && self.contexts[context_index]
                            .frames
                            .last()
                            .is_some_and(|frame| self.engine.can_enter_hot_burst(frame))
                    {
                        let reserved_frames: usize = self
                            .contexts
                            .iter()
                            .filter(|c| c.id != thread_id && c.terminal.is_none())
                            .map(|c| c.frames.len())
                            .sum();
                        let single_thread = self.ready.is_empty();
                        let burst_limit = if single_thread {
                            limit - steps
                        } else {
                            (limit - steps).min(usize::from(self.remaining_quantum))
                        };

                        self.engine.frames =
                            std::mem::take(&mut self.contexts[context_index].frames);
                        let ran = self.engine.run_hot_burst(burst_limit, reserved_frames);
                        self.contexts[context_index].frames =
                            std::mem::take(&mut self.engine.frames);

                        if ran > 0 {
                            steps += ran;
                            if single_thread {
                                let q = usize::from(self.quantum);
                                let rem = (usize::from(self.remaining_quantum) + q - (ran % q)) % q;
                                self.remaining_quantum =
                                    if rem == 0 { self.quantum } else { rem as u8 };
                            } else {
                                self.remaining_quantum -= ran as u8;
                                if self.remaining_quantum == 0 {
                                    self.remaining_quantum = 1;
                                    self.consume_quantum(thread_id);
                                }
                            }
                            continue;
                        }
                    }
                }
            }

            let next_op = self
                .selected
                .and_then(|id| self.context(id))
                .and_then(|ctx| ctx.frames.last())
                .map(|frame| {
                    self.engine.program.methods[frame.method].instructions[frame.position].op
                });
            let step = self.step_with_session_flags(
                Some(&mut *services),
                need_timer_wake,
                need_media_pump,
            );
            need_timer_wake = matches!(
                next_op,
                Some(
                    Op::JavaThread(_)
                        | Op::ObjectMonitor(_)
                        | Op::TimerCall(_)
                        | Op::TimerPoll
                        | Op::TimerFinish
                )
            );
            need_media_pump = self.engine.uses_media
                && (matches!(next_op, Some(Op::Media(_)))
                    || matches!(
                        step,
                        SchedulerStep::Returned { .. }
                            | SchedulerStep::ReturnedVoid { .. }
                            | SchedulerStep::Uncaught { .. }
                    ));
            need_ui_pump = self.engine.ui.is_some()
                && (matches!(
                    step,
                    SchedulerStep::Returned { .. }
                        | SchedulerStep::ReturnedVoid { .. }
                        | SchedulerStep::Uncaught { .. }
                        | SchedulerStep::GarbageCollected { .. }
                        | SchedulerStep::TimerBlocked { .. }
                        | SchedulerStep::MonitorBlocked { .. }
                ) || matches!(
                    next_op,
                    Some(
                        Op::Lcdui(LcduiCall::Ui(_))
                            | Op::Form(_)
                            | Op::CommandCall(_)
                            | Op::GameCanvas(_)
                            | Op::MidletNotify(_, _)
                            | Op::NativeCall(_)
                            | Op::CallInstance(_)
                            | Op::Call(_)
                    )
                ));

            match step {
                SchedulerStep::GarbageCollected { .. }
                | SchedulerStep::Advanced { .. }
                | SchedulerStep::Returned { .. }
                | SchedulerStep::ReturnedVoid { .. }
                | SchedulerStep::Uncaught { .. }
                | SchedulerStep::HostRequested { .. }
                | SchedulerStep::TimerBlocked { .. }
                | SchedulerStep::MonitorBlocked { .. }
                | SchedulerStep::ClassInitializationBlocked { .. } => {
                    steps += 1;
                }
                SchedulerStep::ExecutionFailed(failure) | SchedulerStep::AlreadyFailed(failure) => {
                    return SchedulerRunStop::ExecutionFailed(failure);
                }
                SchedulerStep::HostPrecondition(reason) => {
                    return SchedulerRunStop::HostPrecondition(reason);
                }
                SchedulerStep::Paused => return SchedulerRunStop::Paused,
                SchedulerStep::Quiescent => return SchedulerRunStop::Quiescent,
                SchedulerStep::Complete => {
                    return if self.engine.ui.is_some() && services.ui_input().is_some() {
                        SchedulerRunStop::BudgetExhausted
                    } else {
                        SchedulerRunStop::Complete
                    };
                }
            }
        }

        let stop = if let Some(failure) = self.failure {
            SchedulerRunStop::ExecutionFailed(failure)
        } else if self.selected.is_none() && self.ui_work_ready() {
            SchedulerRunStop::BudgetExhausted
        } else if self.selected.is_none() {
            if self
                .contexts
                .iter()
                .all(|context| context.terminal.is_some())
                && !media::has_playing(&self.engine.objects, &self.engine.player_objects)
            {
                SchedulerRunStop::Complete
            } else {
                SchedulerRunStop::Quiescent
            }
        } else {
            SchedulerRunStop::BudgetExhausted
        };
        if stop == SchedulerRunStop::Complete
            && self.engine.ui.is_some()
            && services.ui_input().is_some()
        {
            SchedulerRunStop::BudgetExhausted
        } else {
            stop
        }
    }

    pub(super) fn run_with(
        &mut self,
        budget: usize,
        mut step: impl FnMut(&mut Self) -> SchedulerStep,
    ) -> SchedulerRunStop {
        for _ in 0..budget.min(MAX_RUN_STEPS) {
            match step(self) {
                SchedulerStep::GarbageCollected { .. }
                | SchedulerStep::Advanced { .. }
                | SchedulerStep::Returned { .. }
                | SchedulerStep::ReturnedVoid { .. }
                | SchedulerStep::Uncaught { .. }
                | SchedulerStep::HostRequested { .. }
                | SchedulerStep::TimerBlocked { .. }
                | SchedulerStep::MonitorBlocked { .. }
                | SchedulerStep::ClassInitializationBlocked { .. } => {}
                SchedulerStep::ExecutionFailed(failure) | SchedulerStep::AlreadyFailed(failure) => {
                    return SchedulerRunStop::ExecutionFailed(failure)
                }
                SchedulerStep::HostPrecondition(reason) => {
                    return SchedulerRunStop::HostPrecondition(reason)
                }
                SchedulerStep::Paused => return SchedulerRunStop::Paused,
                SchedulerStep::Quiescent => return SchedulerRunStop::Quiescent,
                SchedulerStep::Complete => return SchedulerRunStop::Complete,
            }
        }
        if let Some(failure) = self.failure {
            SchedulerRunStop::ExecutionFailed(failure)
        } else if self.selected.is_none() && self.ui_work_ready() {
            SchedulerRunStop::BudgetExhausted
        } else if self.selected.is_none() {
            if self
                .contexts
                .iter()
                .all(|context| context.terminal.is_some())
                && !media::has_playing(&self.engine.objects, &self.engine.player_objects)
            {
                SchedulerRunStop::Complete
            } else {
                SchedulerRunStop::Quiescent
            }
        } else {
            SchedulerRunStop::BudgetExhausted
        }
    }

    /// Encode a bounded scheduler image at the current instruction boundary.
    #[cfg(feature = "legacy-checkpoint")]
    pub fn checkpoint(&self) -> Result<Vec<u8>, CheckpointError> {
        if self.failure.is_some()
            || self.contexts.iter().any(|c| c.pending_sync_entry)
            || self
                .engine
                .ui
                .as_ref()
                .is_some_and(|ui| ui.raster.cpu_stale || ui.raster.depth_owner.is_some())
        {
            return Err(CheckpointError::UnsupportedState);
        }
        if self
            .engine
            .m3g_runtime
            .as_ref()
            .is_some_and(natives::m3g::M3gRuntime::has_active_target)
        {
            return Err(CheckpointError::UnsupportedWhileActive);
        }
        let identity = self
            .engine
            .program
            .checkpoint_identity
            .as_ref()
            .ok_or(CheckpointError::UnboundProgram)?;
        validate_scheduler_checkpoint_state(
            &self.engine.program,
            identity,
            self.engine.heap_limits,
            SchedulerCheckpointState {
                ui: self.engine.ui.as_ref(),
                static_fields: &self.engine.static_fields,
                objects: &self.engine.objects,
                monitors: &self.monitors,
                contexts: &self.contexts,
                ready: &self.ready,
                selected: self.selected,
                remaining_quantum: self.remaining_quantum,
                next_thread_id: self.next_thread_id,
                next_timer_sequence: self.next_timer_sequence,
                next_request_sequence: self.engine.next_request_sequence,
            },
        )?;
        encode_scheduler_checkpoint(self, identity)
    }

    /// Returns `CheckpointError::UnsupportedFormatVersion` when compiled without the
    /// `legacy-checkpoint` feature.
    #[cfg(not(feature = "legacy-checkpoint"))]
    pub fn checkpoint(&self) -> Result<Vec<u8>, CheckpointError> {
        Err(CheckpointError::UnsupportedFormatVersion)
    }

    /// Decode and validate the whole candidate before replacing any scheduler
    /// state. An invalid image leaves the target timeline unchanged.
    pub fn restore_checkpoint(&mut self, image: &[u8]) -> Result<(), CheckpointError> {
        self.restore_checkpoint_with_context(image, None, None, None, None)
    }

    #[cfg(not(feature = "legacy-checkpoint"))]
    pub fn restore_checkpoint_with_context(
        &mut self,
        _image: &[u8],
        _now_nanos: Option<u64>,
        _records: Option<&crate::records::SessionRecords>,
        _archive: Option<&PackageArchive<'_>>,
        _provider: Option<&mut dyn HostIdentityProvider>,
    ) -> Result<(), CheckpointError> {
        Err(CheckpointError::UnsupportedFormatVersion)
    }

    #[cfg(feature = "legacy-checkpoint")]
    pub fn restore_checkpoint_with_context(
        &mut self,
        image: &[u8],
        now_nanos: Option<u64>,
        records: Option<&crate::records::SessionRecords>,
        archive: Option<&PackageArchive<'_>>,
        provider: Option<&mut dyn HostIdentityProvider>,
    ) -> Result<(), CheckpointError> {
        if self.engine.host_binding == HostBindingState::Retired {
            return Err(CheckpointError::TargetRetired);
        }
        let identity = self
            .engine
            .program
            .checkpoint_identity
            .as_ref()
            .ok_or(CheckpointError::UnboundProgram)?;
        let mut candidate = decode_scheduler_checkpoint(
            &self.engine.program,
            identity,
            image,
            self.engine.heap_limits,
        )?;
        self.engine
            .validate_out_of_memory_reserve(&candidate.objects)?;
        package_input::restore_backing(&mut candidate.objects, archive)?;
        class_init::validate(
            &self.engine.program,
            &candidate.class_initialization,
            candidate
                .contexts
                .iter()
                .map(|c| (c.id, c.frames.as_slice(), c.blocked)),
        )?;
        rms::validate_records(&candidate.objects, records)?;
        class_init::validate_static_fields(
            &self.engine.program,
            &candidate.class_initialization,
            &candidate.static_fields,
        )?;
        validate_scheduler_checkpoint_state(
            &self.engine.program,
            identity,
            self.engine.heap_limits,
            SchedulerCheckpointState {
                ui: candidate.ui.as_ref(),
                static_fields: &candidate.static_fields,
                objects: &candidate.objects,
                monitors: &candidate.monitors,
                contexts: &candidate.contexts,
                ready: &candidate.ready,
                selected: candidate.selected,
                remaining_quantum: candidate.remaining_quantum,
                next_thread_id: candidate.next_thread_id,
                next_timer_sequence: candidate.next_timer_sequence,
                next_request_sequence: candidate.next_request_sequence,
            },
        )?;

        if let Some(now) = now_nanos {
            ui::validate_alert_clock(candidate.ui.as_ref(), &candidate.objects, now)?;
            if !media::valid_clock(&candidate.objects, now) {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            for context in &candidate.contexts {
                if let Some(SchedulerBlock::Timer { deadline, .. }) = context.blocked {
                    if deadline.saturating_sub(now) > i32::MAX as u64
                        && !thread_scheduler::is_sleep_continuation(
                            &self.engine.program,
                            context.frames.last().expect("validated blocked frame"),
                        )
                        && !timer::is_poll(
                            &self.engine.program,
                            context.frames.last().expect("validated blocked frame"),
                        )
                    {
                        return Err(CheckpointError::InvalidEncoding);
                    }
                }
            }
        }

        let has_pending = candidate
            .contexts
            .iter()
            .any(|context| matches!(context.blocked, Some(SchedulerBlock::Host(_))));
        let binding = self
            .engine
            .host_binding
            .for_restore(has_pending, provider)?;

        self.engine.ui = candidate.ui;
        self.engine.static_fields = candidate.static_fields;
        self.engine.class_initialization = candidate.class_initialization;
        self.engine.refresh_class_init_flags();
        self.engine.literal_string_ids.fill(None);
        self.engine.user_instance_field_slots_total = None;
        self.engine.frame_scratch.clear();
        self.engine.exited_method_monitors.clear();
        self.engine.objects = super::heap::ObjectHeap::from_vec(candidate.objects);
        self.engine.rebuild_heap_accounting();
        self.engine.next_object_id = candidate.next_object_id;
        self.engine.incomplete_scan_from = 1;
        self.engine.incomplete_clean = false;
        self.monitors = candidate.monitors;
        self.rebuild_active_monitors();
        self.contexts = candidate.contexts;
        self.has_class_init_waiters = self.contexts.iter().any(|context| {
            matches!(
                context.blocked,
                Some(SchedulerBlock::ClassInitialization(_))
            )
        });
        self.ready = candidate.ready;
        self.selected = candidate.selected;
        self.remaining_quantum = candidate.remaining_quantum;
        self.priority_skips.clear();
        self.next_thread_id = candidate.next_thread_id;
        self.next_timer_sequence = candidate.next_timer_sequence;
        self.failure = None;
        self.engine.frames.clear();
        self.engine.outcome = MachineOutcome::Running;
        self.engine.pending_host_call = None;
        self.engine.next_request_sequence = candidate.next_request_sequence;
        self.engine.host_binding = binding;
        self.engine.host_object_scope = next_host_object_scope();
        Ok(())
    }

    pub(super) fn context(&self, thread_id: u64) -> Option<&SchedulerContext> {
        self.contexts.iter().find(|context| context.id == thread_id)
    }

    pub(super) fn context_index(&self, thread_id: u64) -> Option<usize> {
        self.contexts
            .iter()
            .position(|context| context.id == thread_id)
    }

    pub(super) fn consume_quantum(&mut self, thread_id: u64) {
        debug_assert_eq!(self.selected, Some(thread_id));
        self.remaining_quantum -= 1;
        if self.remaining_quantum == 0 {
            self.ready.push_back(thread_id);
            self.select_next();
        }
    }

    pub(super) fn finish_selected(&mut self, thread_id: u64) {
        debug_assert_eq!(self.selected, Some(thread_id));
        self.selected = None;
        self.remaining_quantum = 0;
        self.select_next();
    }

    /// Preempts the currently selected thread so a newly spawned urgent UI
    /// lifecycle callback (such as `sizeChanged`, `showNotify`, or `hideNotify`)
    /// completes its visibility transition before background threads observe
    /// intermediate `isShown()` state.
    pub(super) fn promote_ready_context(&mut self, id: u64) {
        if self.selected == Some(id) {
            return;
        }
        let Some(pos) = self.ready.iter().position(|&queued| queued == id) else {
            return;
        };
        self.ready.remove(pos);
        if let Some(previous) = self.selected.replace(id) {
            self.ready.push_front(previous);
        }
        self.priority_skips.remove(&id);
        self.remaining_quantum = self.quantum;
    }

    pub(super) fn select_next(&mut self) {
        // The active LCDUI callback and startup before the first Canvas
        // get the same scheduling opportunity as the highest guest priority,
        // even when the MIDlet never calls Thread.setPriority.
        let display_context = self.engine.ui.as_ref().and_then(|ui| {
            ui.active
                .map(|active| active.context)
                .or_else(|| self.initial_canvas_startup(ui))
        });
        let use_priority = self.ready.len() > 1
            && (java_thread::has_priorities(&self.engine.program)
                || display_context.is_some_and(|id| self.ready.contains(&id)));
        self.selected = if use_priority {
            let index = self
                .ready
                .iter()
                .enumerate()
                .max_by_key(|&(index, thread)| {
                    let base_priority = if Some(*thread) == display_context {
                        java_thread::MAX_PRIORITY
                    } else {
                        self.context(*thread)
                            .and_then(|context| context.guest_thread.or(context.implicit_thread))
                            .and_then(|id| {
                                java_thread::priority(
                                    &self.engine.program,
                                    &self.engine.objects,
                                    id,
                                )
                            })
                            .unwrap_or(java_thread::NORM_PRIORITY)
                    };
                    let skips = self.priority_skips.get(thread).copied().unwrap_or(0);
                    let effective =
                        base_priority.saturating_add(i32::from(skips / PRIORITY_AGING_STRIDE));
                    (effective, std::cmp::Reverse(index))
                })
                .map(|(index, _)| index)
                .expect("nonempty ready queue");
            let chosen = self.ready.remove(index);
            if let Some(chosen_id) = chosen {
                self.priority_skips.remove(&chosen_id);
                for &waiting_id in &self.ready {
                    let entry = self.priority_skips.entry(waiting_id).or_insert(0);
                    *entry = entry.saturating_add(1);
                }
            }
            chosen
        } else {
            self.priority_skips.clear();
            self.ready.pop_front()
        };
        self.remaining_quantum = if self.selected.is_some() {
            self.quantum
        } else {
            0
        };
    }

    fn acquire_pending_root_monitor(
        &mut self,
        context_index: usize,
        thread_id: u64,
    ) -> Result<Option<ObjectId>, ExecutionError> {
        let receiver = self.contexts[context_index]
            .frames
            .first()
            .and_then(|frame| frame.invocation_receiver)
            .ok_or(ExecutionError::InvalidMonitorState)?;
        let Some(obj_idx) = object_index(&self.engine.objects, receiver) else {
            return Err(ExecutionError::InvalidMonitorState);
        };
        let object = &self.engine.objects[obj_idx];
        if !object.construction_complete && !matches!(object.class, ClassId::User(_)) {
            return Err(ExecutionError::InvalidMonitorState);
        }
        let Some(monitor_slot) = self.monitors.get_mut(obj_idx) else {
            return Err(ExecutionError::InvalidMonitorState);
        };
        match monitor_slot {
            None => {
                *monitor_slot = Some(MonitorRecord {
                    owner_thread: Some(thread_id),
                    reentry_count: 1,
                    entry_queue: VecDeque::new(),
                });
                if let Err(pos) = self.active_monitors.binary_search(&obj_idx) {
                    self.active_monitors.insert(pos, obj_idx);
                }
                Ok(None)
            }
            Some(monitor) if monitor.owner_thread == Some(thread_id) => {
                monitor.reentry_count = monitor
                    .reentry_count
                    .checked_add(1)
                    .ok_or(ExecutionError::MonitorReentryLimitExceeded)?;
                Ok(None)
            }
            Some(monitor) if monitor.owner_thread.is_some() => {
                if monitor.entry_queue.contains(&thread_id)
                    || monitor.entry_queue.len() >= self.contexts.len()
                    || monitor.entry_queue.try_reserve(1).is_err()
                {
                    return Err(ExecutionError::MonitorQueueLimitExceeded);
                }
                monitor.entry_queue.push_back(thread_id);
                Ok(Some(receiver))
            }
            Some(monitor) if monitor.entry_queue.is_empty() => {
                monitor.owner_thread = Some(thread_id);
                monitor.reentry_count = 1;
                Ok(None)
            }
            Some(_) => Err(ExecutionError::InvalidMonitorState),
        }
    }

    pub(super) fn wake_released_monitors(&mut self) {
        // `active_monitors` is kept sorted, so wake order matches a full
        // ascending scan of the monitor table.
        let mut position = 0;
        while position < self.active_monitors.len() {
            let index = self.active_monitors[position];
            let released = self.monitors[index]
                .as_ref()
                .is_none_or(|monitor| monitor.owner_thread.is_none());
            if !released {
                position += 1;
                continue;
            }
            self.active_monitors.remove(position);
            let Some(mut monitor) = self.monitors[index].take() else {
                continue;
            };
            debug_assert_eq!(monitor.reentry_count, 0);
            let object = self.engine.objects[index].id;
            for thread_id in monitor.entry_queue.drain(..) {
                let context_index = self
                    .context_index(thread_id)
                    .expect("monitor entry queue identifies a launch context");
                let context = &mut self.contexts[context_index];
                debug_assert_eq!(context.blocked, Some(SchedulerBlock::Monitor(object)));
                context.blocked = None;
                self.ready.push_back(thread_id);
            }
        }
        // Grant unowned monitors to notified / timed-out Object.wait() waiters.
        let mut woke_waiter = false;
        for ctx in &mut self.contexts {
            let Some(SchedulerBlock::ObjectWaitReacquire {
                object,
                saved_reentry,
            }) = ctx.blocked
            else {
                continue;
            };
            let Some(obj_idx) = object_index(&self.engine.objects, object) else {
                continue;
            };
            if let Some(slot) = self.monitors.get_mut(obj_idx) {
                if slot.is_none() {
                    *slot = Some(MonitorRecord {
                        owner_thread: Some(ctx.id),
                        reentry_count: saved_reentry,
                        entry_queue: VecDeque::new(),
                    });
                    if let Err(pos) = self.active_monitors.binary_search(&obj_idx) {
                        self.active_monitors.insert(pos, obj_idx);
                    }
                    ctx.blocked = None;
                    self.ready.push_back(ctx.id);
                    woke_waiter = true;
                }
            }
        }
        if woke_waiter && self.selected.is_none() && !self.ready.is_empty() {
            self.select_next();
        }
    }

    pub(super) fn wake_due_timers(&mut self, now: u64) {
        if self
            .contexts
            .iter()
            .all(|context| context.blocked.is_none())
        {
            if self.selected.is_none() && !self.ready.is_empty() {
                self.select_next();
            }
            return;
        }
        while let Some((_, _, index)) = self
            .contexts
            .iter()
            .enumerate()
            .filter_map(|(index, context)| match context.blocked {
                Some(SchedulerBlock::Timer { deadline, sequence }) if deadline <= now => {
                    Some((deadline, sequence, index))
                }
                _ => None,
            })
            .min()
        {
            let context = &mut self.contexts[index];
            context.blocked = None;
            self.ready.push_back(context.id);
        }
        let mut transitioned_wait = false;
        for ctx in &mut self.contexts {
            match ctx.blocked {
                Some(SchedulerBlock::ThreadJoin {
                    deadline: Some(deadline),
                    ..
                }) if deadline <= now => {
                    ctx.blocked = None;
                    self.ready.push_back(ctx.id);
                }
                Some(SchedulerBlock::ObjectWait {
                    object,
                    saved_reentry,
                    deadline: Some(deadline),
                    ..
                }) if deadline <= now => {
                    ctx.blocked = Some(SchedulerBlock::ObjectWaitReacquire {
                        object,
                        saved_reentry,
                    });
                    transitioned_wait = true;
                }
                _ => {}
            }
        }
        if transitioned_wait {
            self.wake_released_monitors();
        }
        if self.selected.is_none() && !self.ready.is_empty() {
            self.select_next();
        }
    }

    pub(super) fn wake_service_repaints(
        &mut self,
        waiters: &[ui::UiServiceWaiter],
    ) -> Result<(), ExecutionError> {
        self.ready
            .try_reserve(waiters.len())
            .map_err(|_| ExecutionError::AllocationFailed)?;
        for waiter in waiters {
            let context_index = self.context_index(waiter.context).ok_or_else(|| {
                diagnostics::record_runtime_detail(format!(
                    "wake_service_repaints: missing context {}",
                    waiter.context
                ));
                ExecutionError::InvalidHeapState
            })?;
            let context = &mut self.contexts[context_index];
            if context.blocked != Some(SchedulerBlock::ServiceRepaints(waiter.canvas)) {
                diagnostics::record_runtime_detail(format!(
                    "wake_service_repaints: unexpected blocked={:?} expected={:?}",
                    context.blocked, waiter.canvas
                ));
                return Err(ExecutionError::InvalidHeapState);
            }
            context.blocked = None;
            self.ready.push_back(waiter.context);
        }
        if self.selected.is_none() && !self.ready.is_empty() {
            self.select_next();
        }
        Ok(())
    }
}
