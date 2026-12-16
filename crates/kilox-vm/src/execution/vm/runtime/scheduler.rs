// SPDX-License-Identifier: GPL-3.0-only

#[path = "scheduler/callbacks.rs"]
mod callbacks;
#[path = "scheduler/clock_spin.rs"]
mod clock_spin;
#[path = "scheduler/inspect.rs"]
mod inspect;
#[path = "scheduler/outcome.rs"]
mod outcome;
#[path = "scheduler/step.rs"]
mod step;
#[path = "scheduler/wakeups.rs"]
mod wakeups;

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
                && program.class_environment.application_base.is_none())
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
                        || !program.class_environment.is_bundle_class(method.owner)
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

        let profile = program.class_environment.profile_factory.create(&program);

        let mut engine = IntMachine::without_frames_with_heap_limits(program, heap_limits, profile);
        if let MachineOutcome::Failed(ExecutionError::InternalInvariant(message)) = engine.outcome {
            return Err(prepare_invariant(0, message));
        }
        let receiver = constructor_class
            .map(|class| engine.allocate_object(class))
            .transpose()
            .map_err(|_| error(0, PrepareErrorKind::InvalidClassReference))?
            .map(Value::UninitializedObject);
        standard_streams::install_standard(&mut engine)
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
            let mut frames = Vec::new();
            let mut thread_stack = ThreadStack::new();
            push_explicit_frame_into(
                &mut frames,
                &mut thread_stack,
                root_method,
                &engine.program.methods[root_method],
                receiver,
                &[],
                None,
            )
            .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
            let id = u64::try_from(index + 1)
                .map_err(|_| error(0, PrepareErrorKind::UnsupportedMethod("thread ID limit")))?;
            contexts.push(SchedulerContext {
                id,
                root_method,
                guest_thread: None,
                implicit_thread: None,
                frames,
                thread_stack,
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

        let mut machine = Self {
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
            failure: None,
            executed_steps: 0,
            last_run_spin_yielded: false,
            execution_stats: ExecutionStats::default(),
        };
        machine.set_foreground_override(Some(false));
        Ok(machine)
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
            &mut context.thread_stack,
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

    pub fn host_request_context(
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
        let live_len = live_stack_len(&context.frames);
        let has_uninitialized_ref = context
            .thread_stack
            .tags
            .get(..live_len)
            .is_some_and(|tags| tags.contains(&(SlotTag::UninitializedObject as u8)));
        if has_uninitialized_ref
            || context
                .frames
                .iter()
                .any(|frame| self.engine.program.methods[frame.method].constructor)
        {
            return Err(HostEventError::UnfinishedConstruction);
        }
        class_init::fail_frames(
            &self.engine.program,
            &mut self.engine.class_initialization,
            &context.frames,
        )
        .map_err(HostEventError::Execution)?;
        let context = &mut self.contexts[index];
        context.frames.clear();
        context.blocked = None;
        context.terminal = Some(SchedulerTerminalOutcome::HostTerminated(outcome));
        self.retire_java_thread(index)
            .map_err(HostEventError::Execution)?;
        self.wake_class_initialization_waiters();
        Ok(())
    }

    #[cfg(test)]
    pub fn rebuild_active_monitors(&mut self) {
        self.active_monitors.clear();
        for (index, slot) in self.monitors.iter().enumerate() {
            if slot.is_some() {
                self.active_monitors.push(index);
            }
        }
    }

    pub fn owns_monitor(&self, thread_id: u64) -> bool {
        self.active_monitors
            .iter()
            .filter_map(|&index| self.monitors[index].as_ref())
            .any(|monitor| monitor.owner_thread == Some(thread_id) && monitor.reentry_count > 0)
    }

    pub fn owns_explicit_monitor(&self, thread_id: u64, frames: &[IntFrame]) -> bool {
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
}
