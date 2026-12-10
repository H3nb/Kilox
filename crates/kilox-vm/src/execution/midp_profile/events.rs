// SPDX-License-Identifier: GPL-3.0-only
use crate::execution::vm::{ExecutionError, SchedulerMachine, SessionServiceHandler};

pub(super) fn pump(
    machine: &mut SchedulerMachine,
    handler: &mut dyn SessionServiceHandler,
    now: u64,
    timed: bool,
) -> Result<(), ExecutionError> {
    if timed && machine.engine.profile.uses_media_flag() {
        machine.pump_media(now)?;
    }
    machine.pump_ui(handler)
}
