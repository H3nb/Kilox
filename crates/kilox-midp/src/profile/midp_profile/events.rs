// SPDX-License-Identifier: GPL-3.0-only
use crate::profile::vm::{ExecutionError, SchedulerMachine, SessionServiceHandler};

#[allow(unused_imports)]
use crate::profile::extensions::*;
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

use crate::profile::vm::ObjectId;

pub(super) fn pending_repaint_context(
    state: &super::MidpProfileState,
    context: u64,
) -> Option<ObjectId> {
    let ui = state.ui.as_ref()?;
    ui.service_waiters
        .iter()
        .chain(ui.service_batches.iter().flat_map(|batch| &batch.waiters))
        .find(|waiter| waiter.context == context)
        .map(|waiter| waiter.canvas)
}
