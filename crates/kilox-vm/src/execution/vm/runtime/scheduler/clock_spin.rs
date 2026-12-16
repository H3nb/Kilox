// SPDX-License-Identifier: GPL-3.0-only
//! Opt-in detector for pure `System.currentTimeMillis()` + `Thread.yield()` spin loops.

use super::super::*;

const CLOCK_SPIN_YIELD_THRESHOLD: u8 = 4;
const CLOCK_SPIN_MAX_STEPS_BETWEEN_YIELDS: usize = 128;

#[derive(Default)]
pub(super) struct ClockSpinDetector {
    last_yield_site: Option<(u64, usize, usize)>,
    consecutive_yields: u8,
    steps_since_yield: usize,
    saw_clock_read: bool,
    disqualified: bool,
}

impl ClockSpinDetector {
    fn reset(&mut self) {
        self.last_yield_site = None;
        self.consecutive_yields = 0;
        self.steps_since_yield = 0;
        self.saw_clock_read = false;
        self.disqualified = false;
    }

    pub(super) fn record_burst(&mut self, ran: usize, saw_clock_read: bool) {
        self.steps_since_yield = self.steps_since_yield.saturating_add(ran);
        self.saw_clock_read |= saw_clock_read;
    }

    pub(super) fn record_slow_step(
        &mut self,
        step: SchedulerStep,
        op: Option<Op>,
        idle_others: bool,
    ) -> bool {
        if let (
            SchedulerStep::Advanced {
                thread_id,
                method_id,
                pc,
            },
            Some(Op::JavaThread(java_thread::ThreadCall::Yield)),
        ) = (step, op)
        {
            if !idle_others {
                self.reset();
                return false;
            }
            let site = (thread_id, method_id, pc);
            let step_gap = self.steps_since_yield.saturating_add(1);
            if self.last_yield_site == Some(site)
                && self.saw_clock_read
                && step_gap <= CLOCK_SPIN_MAX_STEPS_BETWEEN_YIELDS
                && !self.disqualified
            {
                self.consecutive_yields = self.consecutive_yields.saturating_add(1);
            } else {
                self.last_yield_site = Some(site);
                self.consecutive_yields = 1;
            }
            self.steps_since_yield = 0;
            self.saw_clock_read = false;
            self.disqualified = false;
            return self.consecutive_yields >= CLOCK_SPIN_YIELD_THRESHOLD;
        }

        self.steps_since_yield = self.steps_since_yield.saturating_add(1);
        if op == Some(Op::CurrentTimeMillis) {
            self.saw_clock_read = true;
        }
        let disqualifying_op = matches!(
            op,
            Some(Op::ProfileCall(_) | Op::NativeCall(_) | Op::ObjectMonitor(_))
        ) || matches!(
            op,
            Some(Op::JavaThread(call)) if call != java_thread::ThreadCall::Yield
        );
        let disqualifying_step = matches!(
            step,
            SchedulerStep::GarbageCollected { .. }
                | SchedulerStep::Returned { .. }
                | SchedulerStep::ReturnedVoid { .. }
                | SchedulerStep::Uncaught { .. }
                | SchedulerStep::HostRequested { .. }
                | SchedulerStep::TimerBlocked { .. }
                | SchedulerStep::MonitorBlocked { .. }
                | SchedulerStep::ClassInitializationBlocked { .. }
        );
        if disqualifying_op || disqualifying_step {
            self.disqualified = true;
        }
        false
    }
}
