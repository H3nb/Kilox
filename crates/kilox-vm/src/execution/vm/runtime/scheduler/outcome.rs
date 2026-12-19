// SPDX-License-Identifier: GPL-3.0-only

use super::super::*;

impl SchedulerMachine {
    pub(super) fn fail_scheduler_step(
        &mut self,
        thread_id: u64,
        method_id: usize,
        pc: usize,
        reason: ExecutionError,
    ) -> SchedulerStep {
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

    // file-size: flat dispatch table
    #[allow(clippy::too_many_arguments)]
    pub(super) fn finish_step_outcome(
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
                if let Err(error) = self.retire_java_thread(context_index) {
                    return self.fail_scheduler_step(thread_id, method_id, pc, error);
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
                    .profile
                    .pending_repaint_context(thread_id)
                    .is_some() =>
            {
                let Some(canvas) = self.engine.profile.pending_repaint_context(thread_id) else {
                    return self.fail_scheduler_step(
                        thread_id,
                        method_id,
                        pc,
                        ExecutionError::InternalInvariant("repaint wait disappeared"),
                    );
                };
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
                    if self.engine.profile.priority_context(self) == Some(thread_id) {
                        self.engine.profile.on_priority_yield();
                    }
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
                if let Err(error) = self.terminate_implicit_thread(context_index) {
                    return self.fail_scheduler_step(thread_id, method_id, pc, error);
                }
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
                if let Err(error) = self.retire_java_thread(context_index) {
                    return self.fail_scheduler_step(thread_id, method_id, pc, error);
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
                self.fail_scheduler_step(thread_id, method_id, pc, reason)
            }
            Step::HostRequested(request) => {
                let Some(pending) = self.engine.pending_host_call.take() else {
                    return self.fail_scheduler_step(
                        thread_id,
                        method_id,
                        pc,
                        ExecutionError::InternalInvariant("host request was not registered"),
                    );
                };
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
}
