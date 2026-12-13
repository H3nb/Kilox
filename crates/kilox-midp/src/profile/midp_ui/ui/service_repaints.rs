// SPDX-License-Identifier: GPL-3.0-only
//! Cooperative `Canvas.serviceRepaints()` waiter tracking and batching.

use super::state::{UiServiceBatch, UiServiceWaiter};
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::MidpClass;
use crate::profile::vm::{ExecutionError, IntMachine, NativeFault, ObjectId, Value};

pub(super) fn service_repaints_pending(
    machine: &IntMachine,
    arguments: &[Value],
    context: Option<u64>,
) -> Result<Option<ObjectId>, NativeFault> {
    let receiver = machine.ui_object(arguments[0], machine.midp_id(MidpClass::Canvas))?;
    let ui = machine
        .profile
        .ui()
        .ok_or(ExecutionError::UnsupportedClassOperation)?;
    let canvas = ui
        .canvas(receiver)
        .ok_or(ExecutionError::UnsupportedClassOperation)?;
    let painting = ui
        .active
        .filter(|active| active.kind == 2 && active.displayable == receiver);
    if painting.is_some_and(|paint| Some(paint.context) == context) {
        // A paint cannot wait for another paint of the same Canvas. Leave
        // its repaint request queued until the current callback returns.
        return Ok(None);
    }
    Ok((canvas.shown && (canvas.dirty.is_some() || painting.is_some())).then_some(receiver))
}

pub(super) fn queue_service_repaints(
    machine: &mut IntMachine,
    context: u64,
    canvas: ObjectId,
) -> Result<(), ExecutionError> {
    let ui = machine
        .profile
        .ui_mut()
        .ok_or(ExecutionError::UnsupportedClassOperation)?;
    if ui
        .service_waiters
        .iter()
        .any(|waiter| waiter.context == context)
        || ui
            .service_batches
            .iter()
            .any(|batch| batch.waiters.iter().any(|waiter| waiter.context == context))
    {
        return Err(ExecutionError::InvalidHeapState);
    }
    let waiter = UiServiceWaiter { context, canvas };
    if ui
        .canvas(canvas)
        .is_some_and(|canvas| canvas.dirty.is_none())
    {
        let active = ui.active.ok_or(ExecutionError::InvalidHeapState)?;
        // The repaint was already dispatched. Wait for the outer paint to finish
        // without taking responsibility for any future repaint requests.
        let paint_context = ui.service_batches.first().map_or(active.context, |batch| {
            batch
                .parent
                .filter(|parent| parent.kind == 2 && parent.displayable == canvas)
                .map_or(batch.paint_context, |parent| parent.context)
        });
        if let Some(batch) = ui
            .service_batches
            .iter_mut()
            .find(|batch| batch.paint_context == paint_context)
        {
            batch
                .waiters
                .try_reserve(1)
                .map_err(|_| ExecutionError::AllocationFailed)?;
            batch.waiters.push(waiter);
        } else {
            ui.service_batches
                .try_reserve(1)
                .map_err(|_| ExecutionError::AllocationFailed)?;
            let mut waiters = Vec::new();
            waiters
                .try_reserve(1)
                .map_err(|_| ExecutionError::AllocationFailed)?;
            waiters.push(waiter);
            ui.service_batches.insert(
                0,
                UiServiceBatch {
                    paint_context,
                    parent: None,
                    waiters,
                },
            );
        }
        return Ok(());
    }
    ui.service_waiters
        .try_reserve(1)
        .map_err(|_| ExecutionError::AllocationFailed)?;
    ui.service_waiters.push(waiter);
    Ok(())
}
