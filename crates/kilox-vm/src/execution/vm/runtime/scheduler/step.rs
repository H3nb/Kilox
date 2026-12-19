// SPDX-License-Identifier: GPL-3.0-only

use super::super::*;
use super::clock_spin::ClockSpinDetector;

impl SchedulerMachine {
    /// Execute exactly one guest instruction from the selected context.
    pub fn step(&mut self) -> SchedulerStep {
        self.step_with_session(None)
    }

    pub fn step_with_session(
        &mut self,
        services: Option<&mut dyn SessionServiceHandler>,
    ) -> SchedulerStep {
        self.step_with_session_flags(services, true, true).0
    }

    fn preflight_gc_for_step(
        &mut self,
        services: Option<&dyn SessionServiceHandler>,
    ) -> Option<SchedulerStep> {
        let need = self
            .selected
            .and_then(|id| self.context(id))
            .and_then(|context| {
                let frame = context.frames.last()?;
                gc::allocation_need(&self.engine, &context.thread_stack, frame, services)
            });
        let pressure = need.is_some_and(|need| gc::under_pressure(&self.engine, need))
            || services.is_some()
                && gc::under_pressure(&self.engine, gc::AllocationNeed::Object)
                && self.engine.profile.has_work(self);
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
                self.engine.recycle_collection_plan(plan);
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
        if let Some(pump) = self.engine.profile.pump_events() {
            if let Err(reason) = pump(self, handler, now, pump_media) {
                let failure = SchedulerFailure {
                    thread_id: self.selected.unwrap_or(1),
                    method_id: self.engine.program.entry,
                    pc: 0,
                    reason,
                };
                self.failure = Some(failure);
                return Some(SchedulerStep::ExecutionFailed(failure));
            }
        }
        None
    }

    fn step_with_session_flags(
        &mut self,
        mut services: Option<&mut dyn SessionServiceHandler>,
        wake_timers: bool,
        pump_media: bool,
    ) -> (SchedulerStep, Option<Op>) {
        if let Some(failure) = self.failure {
            return (SchedulerStep::AlreadyFailed(failure), None);
        }
        if let Some(step) = self.preflight_gc_for_step(services.as_deref()) {
            return (step, None);
        }
        if let Some(handler) = services.as_deref_mut() {
            if let Some(step) = self.pump_session_services(handler, wake_timers, pump_media) {
                return (step, None);
            }
        }
        let Some(thread_id) = self.selected else {
            let step = if self
                .contexts
                .iter()
                .all(|context| context.terminal.is_some())
                && !self.engine.profile.has_active_timers(&self.engine.objects)
            {
                SchedulerStep::Complete
            } else {
                SchedulerStep::Quiescent
            };
            return (step, None);
        };
        let Some(context_index) = self.context_index(thread_id) else {
            return (
                self.fail_scheduler_step(
                    thread_id,
                    self.engine.program.entry,
                    0,
                    ExecutionError::InternalInvariant("selected scheduler context is absent"),
                ),
                None,
            );
        };
        if self.contexts[context_index].pending_sync_entry {
            let Some(root) = self.contexts[context_index].frames.first() else {
                return (
                    self.fail_scheduler_step(
                        thread_id,
                        self.engine.program.entry,
                        0,
                        ExecutionError::InternalInvariant("live context has no root frame"),
                    ),
                    None,
                );
            };
            let method_id = root.method;
            let pc = self.engine.program.methods[method_id].instructions[root.position].pc;
            match self.acquire_pending_root_monitor(context_index, thread_id) {
                Ok(None) => {
                    self.contexts[context_index].pending_sync_entry = false;
                }
                Ok(Some(object)) => {
                    self.contexts[context_index].blocked = Some(SchedulerBlock::Monitor(object));
                    self.finish_selected(thread_id);
                    return (
                        SchedulerStep::MonitorBlocked {
                            thread_id,
                            method_id,
                            pc,
                            object,
                        },
                        None,
                    );
                }
                Err(reason) => {
                    let failure = SchedulerFailure {
                        thread_id,
                        method_id,
                        pc,
                        reason,
                    };
                    self.failure = Some(failure);
                    return (SchedulerStep::ExecutionFailed(failure), None);
                }
            }
        }
        let context = &self.contexts[context_index];
        let Some(frame) = context.frames.last() else {
            return (
                self.fail_scheduler_step(
                    thread_id,
                    self.engine.program.entry,
                    0,
                    ExecutionError::InternalInvariant("live context has no frame"),
                ),
                None,
            );
        };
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

        std::mem::swap(
            &mut self.engine.frames,
            &mut self.contexts[context_index].frames,
        );
        std::mem::swap(
            &mut self.engine.thread_stack,
            &mut self.contexts[context_index].thread_stack,
        );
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
        std::mem::swap(
            &mut self.engine.frames,
            &mut self.contexts[context_index].frames,
        );
        std::mem::swap(
            &mut self.engine.thread_stack,
            &mut self.contexts[context_index].thread_stack,
        );
        if let Some(block) = explicit_block {
            self.contexts[context_index].blocked = Some(block);
        }
        self.wake_class_initialization_waiters();
        self.wake_released_monitors();
        if let Some(failure) = self.failure {
            return (SchedulerStep::ExecutionFailed(failure), Some(op));
        }

        if explicit_block.is_some() {
            self.engine.outcome = MachineOutcome::Running;
            self.finish_selected(thread_id);
            self.executed_steps = self.executed_steps.saturating_add(1);
            return (
                SchedulerStep::Advanced {
                    thread_id,
                    method_id,
                    pc,
                },
                Some(op),
            );
        }

        (
            self.finish_step_outcome(context_index, thread_id, method_id, pc, op, yielded, result),
            Some(op),
        )
    }

    /// Returns true while a `Canvas.paint(Graphics)` callback is actively executing.
    pub fn is_painting(&self) -> bool {
        self.engine.profile.is_presenting()
    }

    /// Run at most the requested number of guest instructions.
    pub fn run(&mut self, budget: usize) -> SchedulerRunStop {
        self.run_with(budget, Self::step)
    }

    fn try_run_hot_burst(
        &mut self,
        remaining_budget: usize,
        services: &dyn SessionServiceHandler,
    ) -> (usize, bool) {
        let Some(thread_id) = self.selected else {
            return (0, false);
        };
        let Some(context_index) = self.context_index(thread_id) else {
            self.fail_scheduler_step(
                thread_id,
                self.engine.program.entry,
                0,
                ExecutionError::InternalInvariant("selected scheduler context is absent"),
            );
            return (0, false);
        };
        if self.contexts[context_index].pending_sync_entry
            || !self.contexts[context_index]
                .frames
                .last()
                .is_some_and(|frame| self.engine.can_enter_hot_burst(frame))
        {
            return (0, false);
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
        std::mem::swap(
            &mut self.engine.frames,
            &mut self.contexts[context_index].frames,
        );
        std::mem::swap(
            &mut self.engine.thread_stack,
            &mut self.contexts[context_index].thread_stack,
        );
        let mut monitor_ctx = hot_helpers::HotMonitorContext {
            thread_id,
            monitors: &mut self.monitors,
            active_monitors: &mut self.active_monitors,
            has_wait_reacquire,
            current_time_millis: services.current_time_millis(),
            saw_clock_read: false,
        };
        let ran = self
            .engine
            .run_hot_burst(burst_limit, reserved_frames, Some(&mut monitor_ctx));
        let saw_clock_read = monitor_ctx.saw_clock_read;
        std::mem::swap(
            &mut self.engine.frames,
            &mut self.contexts[context_index].frames,
        );
        std::mem::swap(
            &mut self.engine.thread_stack,
            &mut self.contexts[context_index].thread_stack,
        );
        if let MachineOutcome::Failed(reason) = self.engine.outcome {
            self.fail_scheduler_step(thread_id, self.engine.program.entry, 0, reason);
        }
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
        (ran, saw_clock_read)
    }

    fn classify_budget_stop(&self) -> SchedulerRunStop {
        if let Some(failure) = self.failure {
            SchedulerRunStop::ExecutionFailed(failure)
        } else if self.selected.is_none() && self.engine.profile.has_work(self) {
            SchedulerRunStop::BudgetExhausted
        } else if self.selected.is_none() {
            if self
                .contexts
                .iter()
                .all(|context| context.terminal.is_some())
                && !self.engine.profile.has_active_timers(&self.engine.objects)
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
        self.last_run_spin_yielded = false;
        let detect_spin = services.stop_on_clock_spin();
        let mut spin = ClockSpinDetector::default();
        let limit = budget.min(MAX_RUN_STEPS);
        let mut steps = 0usize;
        let mut need_timer_wake = true;
        let mut need_media_pump = self.engine.profile.uses_media_flag();
        let mut need_ui_pump = self.engine.profile.has_presentation();

        while steps < limit {
            if !need_timer_wake
                && !need_media_pump
                && !need_ui_pump
                && self.failure.is_none()
                && self.engine.incomplete_clean
                && self.engine.objects.len() < self.engine.heap_limits.object_records
            {
                let (ran, burst_saw_clock) = self.try_run_hot_burst(limit - steps, &*services);
                if ran > 0 {
                    let ran_u64 = ran as u64;
                    self.execution_stats.hot_burst_entries =
                        self.execution_stats.hot_burst_entries.saturating_add(1);
                    self.execution_stats.hot_burst_steps =
                        self.execution_stats.hot_burst_steps.saturating_add(ran_u64);
                    if self.is_painting() {
                        self.execution_stats.paint_steps =
                            self.execution_stats.paint_steps.saturating_add(ran_u64);
                    }
                    steps += ran;
                    if detect_spin {
                        spin.record_burst(ran, burst_saw_clock);
                    }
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
            let (affects_timed_events, affects_presentation) = match next_op {
                Some(Op::ProfileCall(id)) => self
                    .engine
                    .program
                    .class_environment
                    .profile_call(id)
                    .map_or((false, false), |call| {
                        (
                            call.signature.affects_timed_events,
                            call.signature.affects_presentation,
                        )
                    }),
                _ => (false, false),
            };
            let (step, executed_op) = self.step_with_session_flags(
                Some(&mut *services),
                need_timer_wake,
                need_media_pump,
            );
            need_timer_wake = (matches!(step, SchedulerStep::GarbageCollected { .. })
                && need_timer_wake)
                || match executed_op {
                    Some(Op::ObjectMonitor(_)) => true,
                    Some(Op::JavaThread(
                        java_thread::ThreadCall::Yield
                        | java_thread::ThreadCall::CurrentThread
                        | java_thread::ThreadCall::ActiveCount,
                    )) => false,
                    Some(Op::JavaThread(_)) => true,
                    _ => false,
                };
            need_media_pump = self.engine.profile.uses_media_flag()
                && (affects_timed_events
                    || matches!(
                        step,
                        SchedulerStep::Returned { .. }
                            | SchedulerStep::ReturnedVoid { .. }
                            | SchedulerStep::Uncaught { .. }
                    ));
            need_ui_pump = self.engine.profile.has_presentation()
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
                ) || affects_presentation);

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
                    self.execution_stats.slow_steps =
                        self.execution_stats.slow_steps.saturating_add(1);
                    if matches!(
                        executed_op,
                        Some(Op::JavaThread(java_thread::ThreadCall::Yield))
                    ) {
                        need_ui_pump |= self.engine.profile.has_presentation();
                        self.execution_stats.yield_count =
                            self.execution_stats.yield_count.saturating_add(1);
                    }
                    if self.is_painting() {
                        self.execution_stats.paint_steps =
                            self.execution_stats.paint_steps.saturating_add(1);
                    }
                    if detect_spin {
                        let idle_others =
                            self.ready.is_empty() && !self.engine.profile.has_work(self);
                        if spin.record_slow_step(step, executed_op, idle_others) {
                            self.last_run_spin_yielded = true;
                            self.execution_stats.spin_yield_early_stops = self
                                .execution_stats
                                .spin_yield_early_stops
                                .saturating_add(1);
                            return SchedulerRunStop::BudgetExhausted;
                        }
                    }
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
                    return if self.engine.profile.has_presentation()
                        && services.ui_input().is_some()
                    {
                        SchedulerRunStop::BudgetExhausted
                    } else {
                        SchedulerRunStop::Complete
                    };
                }
            }
        }

        let stop = self.classify_budget_stop();
        if stop == SchedulerRunStop::Complete
            && self.engine.profile.has_presentation()
            && services.ui_input().is_some()
        {
            SchedulerRunStop::BudgetExhausted
        } else {
            stop
        }
    }

    pub fn run_with(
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
