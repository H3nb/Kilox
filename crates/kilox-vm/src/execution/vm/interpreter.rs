// SPDX-License-Identifier: GPL-3.0-only

mod alloc;
mod dispatch_builtins;
mod dispatch_calls;
mod dispatch_objects;
mod exceptions;
mod host;
mod hot_fallback;
mod step;

use super::*;

pub(in crate::execution) use host::push_host_result;
pub(in crate::execution) use hot_fallback::{compare_floating, double_result, float_result};

impl IntMachine {
    pub fn new(program: IntProgram) -> Self {
        assert_eq!(
            program.entries.len(),
            1,
            "use SchedulerMachine for a multi-root program"
        );
        assert!(
            program.methods[program.entry].parameters.is_empty(),
            "use with_int_arg for (I)I"
        );
        Self::create(program, &[])
    }

    pub fn with_int_arg(program: IntProgram, value: i32) -> Self {
        assert_eq!(
            program.entries.len(),
            1,
            "use SchedulerMachine for a multi-root program"
        );
        assert_eq!(
            program.methods[program.entry].parameters,
            [ValueType::Int],
            "use new for ()I"
        );
        Self::create(program, &[Value::Int(value)])
    }

    /// Exactly one guest opcode, including call or return, is one step. No
    /// native Rust recursion is used for nested Java calls.
    pub fn step(&mut self) -> Step {
        self.step_with_reserved_frames(0)
    }

    pub(in crate::execution) fn step_with_reserved_frames(
        &mut self,
        reserved_frames: usize,
    ) -> Step {
        let pressure = self
            .frames
            .last()
            .and_then(|frame| gc::allocation_need(self, frame, None))
            .is_some_and(|need| gc::under_pressure(self, need));
        if self.outcome == MachineOutcome::Running
            && (pressure || (!self.incomplete_clean && gc::incomplete_cleanup(self, &[])))
        {
            match self.plan_collection(&[], &[]) {
                Ok(plan) if plan.reclaimed > 0 && (pressure || plan.reclaims_incomplete) => {
                    let objects = plan.reclaimed;
                    self.apply_collection(plan, &mut [], None);
                    return Step::GarbageCollected { objects };
                }
                Ok(plan) => {
                    if !plan.reclaims_incomplete {
                        self.incomplete_clean = true;
                    }
                }
                Err(ExecutionError::AllocationFailed)
                    if pressure && self.out_of_memory.is_some() => {}
                Err(reason) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            }
        }
        self.step_with_allocation_exception(reserved_frames)
    }

    /// Guest instruction budget spans every nested call. Failure is terminal
    /// and separately inspectable; budget exhaustion leaves frames resumable.
    pub fn run(&mut self, budget: usize) -> Option<i32> {
        match self.outcome {
            MachineOutcome::Returned(value) => return Some(value),
            MachineOutcome::Running => {}
            MachineOutcome::Failed(_)
            | MachineOutcome::Uncaught(_)
            | MachineOutcome::HostTerminated(_) => return None,
            MachineOutcome::AwaitingHost => return None,
        }
        for _ in 0..budget.min(MAX_RUN_STEPS) {
            match self.step() {
                Step::Returned(value) | Step::AlreadyReturned(value) => return Some(value),
                Step::HostRequested(_)
                | Step::AwaitingHost
                | Step::HostPrecondition(_)
                | Step::HostTerminated(_)
                | Step::AlreadyHostTerminated(_) => return None,
                Step::Failed(_)
                | Step::AlreadyFailed(_)
                | Step::Uncaught(_)
                | Step::MonitorBlocked(_)
                | Step::ClassInitializationBlocked(_)
                | Step::TimerBlocked { .. }
                | Step::AlreadyUncaught(_) => return None,
                Step::Advanced { .. } | Step::GarbageCollected { .. } => {}
            }
        }
        None
    }
}
