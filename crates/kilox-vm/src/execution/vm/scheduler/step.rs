// SPDX-License-Identifier: GPL-3.0-only

use super::super::*;

impl SchedulerMachine {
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

    fn preflight_gc_for_step(
        &mut self,
        services: Option<&dyn SessionServiceHandler>,
    ) -> Option<SchedulerStep> {
        let need = self
            .selected
            .and_then(|id| self.context(id))
            .and_then(|context| context.frames.last())
            .and_then(|frame| gc::allocation_need(&self.engine, frame, services));
        let pressure = need.is_some_and(|need| gc::under_pressure(&self.engine, need))
            || services.is_some()
                && gc::under_pressure(&self.engine, gc::AllocationNeed::Object)
                && self.ui_work_ready();
        if !pressure
            && (self.engine.incomplete_clean
                || !gc::incomplete_cleanup(&mut self.engine, &self.contexts))
        {
            return None;
        }
        match self.engine.plan_collection(&self.contexts, &self.monitors) {
            Ok(plan) if plan.reclaimed > 0 && (pressure || plan.reclaims_incomplete) => {
                let objects = plan.reclaimed;
                self.engine.apply_collection(
                    plan,
                    &mut self.monitors,
                    Some(&mut self.active_monitors),
                );
                Some(SchedulerStep::GarbageCollected { objects })
            }
            Ok(plan) => {
                if !plan.reclaims_incomplete {
                    self.engine.incomplete_clean = true;
                }
                None
            }
            Err(ExecutionError::AllocationFailed)
                if pressure && self.engine.out_of_memory.is_some() =>
            {
                None
            }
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
                Some(SchedulerStep::ExecutionFailed(failure))
            }
        }
    }

    fn pump_session_services(
        &mut self,
        handler: &mut dyn SessionServiceHandler,
        wake_timers: bool,
        pump_media: bool,
    ) -> Option<SchedulerStep> {
        let now = handler.now_nanos();
        if wake_timers {
            self.wake_due_timers(now);
        }
        let media = if pump_media && self.engine.profile.uses_media_flag() {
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
            return Some(SchedulerStep::ExecutionFailed(failure));
        }
        None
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
        if let Some(step) = self.preflight_gc_for_step(services.as_deref()) {
            return step;
        }
        if let Some(handler) = services.as_deref_mut() {
            if let Some(step) = self.pump_session_services(handler, wake_timers, pump_media) {
                return step;
            }
        }
        let Some(thread_id) = self.selected else {
            return if self
                .contexts
                .iter()
                .all(|context| context.terminal.is_some())
                && !media::has_playing(
                    &self.engine.objects,
                    self.engine.profile.arena(),
                    self.engine.profile.player_objects(),
                ) {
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
        let result = self
            .engine
            .step_exception(result, thread_id, pc, owns_monitor);
        let result = self
            .engine
            .release_exited_monitors(thread_id, &mut self.monitors)
            .map_or_else(Step::Failed, |()| result);
        self.contexts[context_index].frames = std::mem::take(&mut self.engine.frames);
        if let Some(block) = explicit_block {
            self.contexts[context_index].blocked = Some(block);
        }
        self.wake_class_initialization_waiters();
        self.wake_released_monitors();

        if explicit_block.is_some() {
            self.engine.outcome = MachineOutcome::Running;
            self.finish_selected(thread_id);
            self.executed_steps = self.executed_steps.saturating_add(1);
            return SchedulerStep::Advanced {
                thread_id,
                method_id,
                pc,
            };
        }

        self.finish_step_outcome(context_index, thread_id, method_id, pc, op, yielded, result)
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_step_outcome(
        &mut self,
        context_index: usize,
        thread_id: u64,
        method_id: usize,
        pc: usize,
        op: Op,
        yielded: bool,
        result: Step,
    ) -> SchedulerStep {
        let step_result = match result {
            // A void activation completes when its root frame returns.
            Step::Advanced { .. } if self.contexts[context_index].frames.is_empty() => {
                self.contexts[context_index].terminal =
                    Some(SchedulerTerminalOutcome::ReturnedVoid);
                self.finish_selected(thread_id);
                self.retire_java_thread(context_index);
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
                self.retire_java_thread(context_index);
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
        };
        if matches!(
            step_result,
            SchedulerStep::Advanced { .. }
                | SchedulerStep::Returned { .. }
                | SchedulerStep::ReturnedVoid { .. }
                | SchedulerStep::Uncaught { .. }
                | SchedulerStep::HostRequested { .. }
        ) {
            self.executed_steps = self.executed_steps.saturating_add(1);
        }
        step_result
    }

    /// Returns true while a `Canvas.paint(Graphics)` callback is actively executing.
    pub fn is_painting(&self) -> bool {
        self.engine
            .profile
            .ui()
            .is_some_and(ui::UiState::is_painting)
    }

    /// Run at most the requested number of guest instructions.
    pub fn run(&mut self, budget: usize) -> SchedulerRunStop {
        self.run_with(budget, Self::step)
    }

    fn try_run_hot_burst(
        &mut self,
        remaining_budget: usize,
        services: &dyn SessionServiceHandler,
    ) -> usize {
        let Some(thread_id) = self.selected else {
            return 0;
        };
        let context_index = self
            .context_index(thread_id)
            .expect("selected scheduler ID resolves to one context");
        if self.contexts[context_index].pending_sync_entry
            || !self.contexts[context_index]
                .frames
                .last()
                .is_some_and(|frame| self.engine.can_enter_hot_burst(frame))
        {
            return 0;
        }
        let reserved_frames: usize = self
            .contexts
            .iter()
            .filter(|c| c.id != thread_id && c.terminal.is_none())
            .map(|c| c.frames.len())
            .sum();
        let has_wait_reacquire = self
            .contexts
            .iter()
            .any(|c| matches!(c.blocked, Some(SchedulerBlock::ObjectWaitReacquire { .. })));
        let single_thread = self.ready.is_empty();
        let burst_limit = if single_thread {
            remaining_budget
        } else {
            remaining_budget.min(usize::from(self.remaining_quantum))
        };
        self.engine.frames = std::mem::take(&mut self.contexts[context_index].frames);
        let mut monitor_ctx = hot_helpers::HotMonitorContext {
            thread_id,
            monitors: &mut self.monitors,
            active_monitors: &mut self.active_monitors,
            has_wait_reacquire,
            current_time_millis: services.current_time_millis(),
        };
        let ran = self
            .engine
            .run_hot_burst(burst_limit, reserved_frames, Some(&mut monitor_ctx));
        self.contexts[context_index].frames = std::mem::take(&mut self.engine.frames);
        if ran > 0 {
            self.executed_steps = self.executed_steps.saturating_add(ran as u64);
            if single_thread {
                let q = usize::from(self.quantum);
                let rem = (usize::from(self.remaining_quantum) + q - (ran % q)) % q;
                self.remaining_quantum = if rem == 0 { self.quantum } else { rem as u8 };
            } else {
                self.remaining_quantum -= ran as u8;
                if self.remaining_quantum == 0 {
                    self.remaining_quantum = 1;
                    self.consume_quantum(thread_id);
                }
            }
        }
        ran
    }

    fn classify_budget_stop(&self) -> SchedulerRunStop {
        if let Some(failure) = self.failure {
            SchedulerRunStop::ExecutionFailed(failure)
        } else if self.selected.is_none() && self.ui_work_ready() {
            SchedulerRunStop::BudgetExhausted
        } else if self.selected.is_none() {
            if self
                .contexts
                .iter()
                .all(|context| context.terminal.is_some())
                && !media::has_playing(
                    &self.engine.objects,
                    self.engine.profile.arena(),
                    self.engine.profile.player_objects(),
                )
            {
                SchedulerRunStop::Complete
            } else {
                SchedulerRunStop::Quiescent
            }
        } else {
            SchedulerRunStop::BudgetExhausted
        }
    }

    pub fn run_with_session(
        &mut self,
        budget: usize,
        services: &mut dyn SessionServiceHandler,
    ) -> SchedulerRunStop {
        let limit = budget.min(MAX_RUN_STEPS);
        let mut steps = 0usize;
        let mut need_timer_wake = true;
        let mut need_media_pump = self.engine.profile.uses_media_flag();
        let mut need_ui_pump = self.engine.profile.ui().is_some();

        while steps < limit {
            if !need_timer_wake
                && !need_media_pump
                && !need_ui_pump
                && self.failure.is_none()
                && self.engine.incomplete_clean
                && self.engine.objects.len() < self.engine.heap_limits.object_records
            {
                let ran = self.try_run_hot_burst(limit - steps, &*services);
                if ran > 0 {
                    steps += ran;
                    continue;
                }
            }

            let next_op = self
                .selected
                .and_then(|id| self.context(id))
                .and_then(|ctx| ctx.frames.last())
                .map(|frame| {
                    self.engine.program.methods[frame.method].instructions[frame.position].op
                });
            let profile_call = next_op
                .and_then(|op| MidpCall::resolve(op, &self.engine.program.class_environment));
            let step = self.step_with_session_flags(
                Some(&mut *services),
                need_timer_wake,
                need_media_pump,
            );
            need_timer_wake = matches!(next_op, Some(Op::JavaThread(_) | Op::ObjectMonitor(_)));
            need_media_pump = self.engine.profile.uses_media_flag()
                && (matches!(profile_call, Some(MidpCall::Media(_)))
                    || matches!(
                        step,
                        SchedulerStep::Returned { .. }
                            | SchedulerStep::ReturnedVoid { .. }
                            | SchedulerStep::Uncaught { .. }
                    ));
            need_ui_pump = self.engine.profile.ui().is_some()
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
                    Some(Op::NativeCall(_) | Op::CallInstance(_) | Op::Call(_))
                ) || matches!(
                    profile_call,
                    Some(
                        MidpCall::Lcdui(LcduiCall::Ui(_))
                            | MidpCall::Form(_)
                            | MidpCall::CommandCall(_)
                            | MidpCall::GameCanvas(_)
                            | MidpCall::MidletNotify(_, _)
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
                    return if self.engine.profile.ui().is_some() && services.ui_input().is_some() {
                        SchedulerRunStop::BudgetExhausted
                    } else {
                        SchedulerRunStop::Complete
                    };
                }
            }
        }

        let stop = self.classify_budget_stop();
        if stop == SchedulerRunStop::Complete
            && self.engine.profile.ui().is_some()
            && services.ui_input().is_some()
        {
            SchedulerRunStop::BudgetExhausted
        } else {
            stop
        }
    }

    pub(in crate::execution) fn run_with(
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
        self.classify_budget_stop()
    }
}
