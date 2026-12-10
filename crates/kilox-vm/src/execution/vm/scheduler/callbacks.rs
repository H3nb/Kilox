// SPDX-License-Identifier: GPL-3.0-only

use super::super::*;

impl SchedulerMachine {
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
        if self.engine.profile.ui().is_some()
            && ui::is_canvas_callback((name, descriptor))
            && heap_object(&self.engine.objects, receiver).is_some_and(|o| {
                self.engine
                    .program
                    .class_environment
                    .is_assignable(o.class, self.engine.midp_id(MidpClass::Canvas))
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
        if self.engine.profile.ui().is_some()
            && ui::is_canvas_callback((name, descriptor))
            && heap_object(&self.engine.objects, receiver).is_some_and(|o| {
                self.engine
                    .program
                    .class_environment
                    .is_assignable(o.class, self.engine.midp_id(MidpClass::Canvas))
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

    pub(in crate::execution) fn spawn_callback_from_args(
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

    pub(in crate::execution) fn callback_method(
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

    pub(in crate::execution) fn activate_frame(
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

    pub(in crate::execution) fn prepare_activation(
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
                    !callback_resolution::argument_matches(
                        value,
                        expected,
                        &self.engine.program,
                        &self.engine.objects,
                    )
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

    pub(in crate::execution) fn enqueue_activation(&mut self, id: u64) {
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

    pub fn supports_midlet_notification(&self, requested: MidletNotification) -> bool {
        self.engine.program.methods.iter().flat_map(|method| &method.instructions)
            .any(|instruction| matches!(MidpCall::resolve(instruction.op, &self.engine.program.class_environment), Some(MidpCall::MidletNotify(notification, _)) if notification == requested))
    }

    pub fn is_midlet_state_change_exception(&self, id: ObjectId) -> bool {
        self.object_is_assignable(
            id,
            self.engine.midp_id(MidpClass::MidletStateChangeException),
        )
    }

    pub(in crate::execution) fn object_is_assignable(&self, id: ObjectId, class: ClassId) -> bool {
        heap_object(&self.engine.objects, id).is_some_and(|object| {
            self.engine
                .program
                .class_environment
                .is_class_assignable(object.class, class)
        })
    }
}
