// SPDX-License-Identifier: GPL-3.0-only

use std::collections::VecDeque;

use crate::execution::ObjectId;
use crate::profile::midp_ui::{game_canvas, screen_raster, ui};
use crate::profile::vm::MAX_THREADS;
use crate::snapshot::{Decoder, Encoder, SnapshotError};
use kilox_vm::execution::snapshot::objects::{
    read_object_id_vec, read_opt_object_id, write_object_id_vec, write_opt_object_id,
    MAX_UI_COLLECTION,
};

fn write_ui_activation(
    enc: &mut Encoder<'_>,
    activation: &ui::UiActivation,
) -> Result<(), SnapshotError> {
    enc.write_u64(activation.context)?;
    enc.write_var_u64(activation.displayable.0)?;
    enc.write_u8(activation.kind)?;
    write_opt_object_id(enc, activation.graphics)?;
    match activation.delivery {
        None => enc.write_bool(false)?,
        Some(delivery) => {
            enc.write_bool(true)?;
            enc.write_var_u64(delivery.receiver.0)?;
            enc.write_var_u64(delivery.argument.0)?;
        }
    }
    Ok(())
}

fn read_ui_activation(dec: &mut Decoder<'_>) -> Result<ui::UiActivation, SnapshotError> {
    let context = dec.read_u64()?;
    let displayable = dec.read_var_u64()?;
    if displayable == 0 {
        return Err(SnapshotError::InvalidState);
    }
    let kind = dec.read_u8()?;
    let graphics = read_opt_object_id(dec)?;
    let delivery = if dec.read_bool()? {
        let receiver = dec.read_var_u64()?;
        let argument = dec.read_var_u64()?;
        if receiver == 0 || argument == 0 {
            return Err(SnapshotError::InvalidState);
        }
        Some(ui::UiDelivery {
            receiver: ObjectId(receiver),
            argument: ObjectId(argument),
        })
    } else {
        None
    };
    Ok(ui::UiActivation {
        context,
        displayable: ObjectId(displayable),
        kind,
        graphics,
        delivery,
    })
}

pub(crate) fn write_ui_state(enc: &mut Encoder<'_>, ui: &ui::UiState) -> Result<(), SnapshotError> {
    enc.write_surface(&ui.screen)?;
    match &ui.last_completed_screen {
        None => enc.write_bool(false)?,
        Some(surface) => {
            enc.write_bool(true)?;
            enc.write_surface(surface)?;
        }
    }
    write_opt_object_id(enc, ui.display)?;
    write_opt_object_id(enc, ui.current)?;
    match ui.pending {
        None => enc.write_u8(0)?,
        Some(None) => enc.write_u8(1)?,
        Some(Some(id)) => {
            enc.write_u8(2)?;
            enc.write_var_u64(id.0)?;
        }
    }
    enc.write_bool(ui.foreground)?;
    enc.write_bool(ui.desired_foreground)?;
    enc.write_u8(u8::from(ui.started) | (u8::from(ui.startup_polled_shown) << 1))?;

    enc.write_usize(ui.canvases.len())?;
    for canvas in &ui.canvases {
        enc.write_var_u64(canvas.id.0)?;
        enc.write_bool(canvas.reported_height.is_some())?;
        if let Some(h) = canvas.reported_height {
            enc.write_u32(h)?;
        }
        enc.write_bool(canvas.full_screen)?;
        enc.write_bool(canvas.shown)?;
        enc.write_bool(canvas.dirty.is_some())?;
        if let Some(rect) = canvas.dirty {
            enc.write_rect(rect)?;
        }
        write_object_id_vec(enc, &canvas.commands)?;
        write_opt_object_id(enc, canvas.listener)?;
        match &canvas.game {
            None => enc.write_bool(false)?,
            Some(game) => {
                enc.write_bool(true)?;
                enc.write_var_u64(game.buffer.0)?;
                enc.write_bool(game.suppress)?;
                enc.write_u16(game.held)?;
                enc.write_u16(game.latched)?;
            }
        }
    }

    enc.write_usize(ui.screens.len())?;
    for screen in &ui.screens {
        enc.write_var_u64(screen.id.0)?;
        write_object_id_vec(enc, &screen.commands)?;
        write_opt_object_id(enc, screen.listener)?;
        enc.write_u32(screen.scroll)?;
        enc.write_bool(screen.dirty)?;
        match screen.painted_key {
            None => enc.write_bool(false)?,
            Some((title, text, constraints, scroll)) => {
                enc.write_bool(true)?;
                write_opt_object_id(enc, title)?;
                write_opt_object_id(enc, text)?;
                enc.write_i32(constraints)?;
                enc.write_u32(scroll)?;
            }
        }
    }

    match &ui.active {
        None => enc.write_bool(false)?,
        Some(active) => {
            enc.write_bool(true)?;
            write_ui_activation(enc, active)?;
        }
    }

    enc.write_usize(ui.service_waiters.len())?;
    for waiter in &ui.service_waiters {
        enc.write_u64(waiter.context)?;
        enc.write_var_u64(waiter.canvas.0)?;
    }

    enc.write_usize(ui.service_batches.len())?;
    for batch in &ui.service_batches {
        enc.write_u64(batch.paint_context)?;
        match &batch.parent {
            None => enc.write_bool(false)?,
            Some(parent) => {
                enc.write_bool(true)?;
                write_ui_activation(enc, parent)?;
            }
        }
        enc.write_usize(batch.waiters.len())?;
        for waiter in &batch.waiters {
            enc.write_u64(waiter.context)?;
            enc.write_var_u64(waiter.canvas.0)?;
        }
    }

    write_opt_object_id(enc, ui.pending_alert_return)?;
    match ui.alert {
        None => enc.write_bool(false)?,
        Some(alert) => {
            enc.write_bool(true)?;
            write_opt_object_id(enc, alert.return_to)?;
            match alert.timer {
                ui::AlertTimer::Idle => enc.write_u8(0)?,
                ui::AlertTimer::Armed(deadline) => {
                    enc.write_u8(1)?;
                    enc.write_u64(deadline)?;
                }
                ui::AlertTimer::Modal => enc.write_u8(2)?,
                ui::AlertTimer::Fired => enc.write_u8(3)?,
            }
        }
    }

    match ui.nokia_gesture_deadline {
        None => enc.write_bool(false)?,
        Some(deadline) => {
            enc.write_bool(true)?;
            enc.write_u64(deadline)?;
        }
    }
    match ui.frame_animator_next_tick_nanos {
        None => enc.write_bool(false)?,
        Some(deadline) => {
            enc.write_bool(true)?;
            enc.write_u64(deadline)?;
        }
    }

    enc.write_usize(ui.serial_runnables.len())?;
    for &id in &ui.serial_runnables {
        enc.write_var_u64(id.0)?;
    }
    enc.write_bool(ui.display_state_active)?;
    enc.write_u8(ui.orientation)?;
    enc.write_u8(ui.pending_orientation_event.unwrap_or(0))?;
    enc.write_bool(ui.nokia_overlays_active)?;
    Ok(())
}

pub(crate) fn read_ui_state(
    dec: &mut Decoder<'_>,
    expected_dims: (u32, u32),
) -> Result<ui::UiState, SnapshotError> {
    let screen = dec.read_surface()?;
    let screen_dims = screen.dimensions();
    if screen_dims != expected_dims && screen_dims != (expected_dims.1, expected_dims.0) {
        return Err(SnapshotError::ProgramMismatch);
    }
    let last_completed_screen = if dec.read_bool()? {
        let surface = dec.read_surface()?;
        if surface.dimensions() != screen_dims {
            return Err(SnapshotError::ProgramMismatch);
        }
        Some(surface)
    } else {
        None
    };
    let display = read_opt_object_id(dec)?;
    let current = read_opt_object_id(dec)?;
    let pending = match dec.read_u8()? {
        0 => None,
        1 => Some(None),
        2 => {
            let id = dec.read_var_u64()?;
            if id == 0 {
                return Err(SnapshotError::InvalidState);
            }
            Some(Some(ObjectId(id)))
        }
        _ => return Err(SnapshotError::CorruptData),
    };
    let foreground = dec.read_bool()?;
    let desired_foreground = dec.read_bool()?;
    let started_flags = dec.read_u8()?;
    if started_flags > 3 {
        return Err(SnapshotError::CorruptData);
    }
    let (started, startup_polled_shown) = (started_flags & 1 != 0, started_flags & 2 != 0);

    let canvas_count = dec.read_usize(MAX_UI_COLLECTION)?;
    let mut canvases = Vec::new();
    canvases
        .try_reserve_exact(canvas_count)
        .map_err(|_| SnapshotError::AllocationFailed)?;
    for _ in 0..canvas_count {
        let id = dec.read_var_u64()?;
        if id == 0 {
            return Err(SnapshotError::InvalidState);
        }
        let reported_height = dec.read_bool()?.then(|| dec.read_u32()).transpose()?;
        let full_screen = dec.read_bool()?;
        let shown = dec.read_bool()?;
        let dirty = dec.read_bool()?.then(|| dec.read_rect()).transpose()?;
        let commands = read_object_id_vec(dec, MAX_UI_COLLECTION)?;
        let listener = read_opt_object_id(dec)?;
        let game = if dec.read_bool()? {
            let buffer = dec.read_var_u64()?;
            if buffer == 0 {
                return Err(SnapshotError::InvalidState);
            }
            Some(game_canvas::GameCanvasState {
                buffer: ObjectId(buffer),
                suppress: dec.read_bool()?,
                held: dec.read_u16()?,
                latched: dec.read_u16()?,
            })
        } else {
            None
        };
        canvases.push(ui::CanvasState {
            id: ObjectId(id),
            reported_height,
            full_screen,
            shown,
            dirty,
            commands,
            listener,
            game,
        });
    }

    let screen_count = dec.read_usize(MAX_UI_COLLECTION)?;
    let mut screens = Vec::new();
    screens
        .try_reserve_exact(screen_count)
        .map_err(|_| SnapshotError::AllocationFailed)?;
    for _ in 0..screen_count {
        let id = dec.read_var_u64()?;
        if id == 0 {
            return Err(SnapshotError::InvalidState);
        }
        let commands = read_object_id_vec(dec, MAX_UI_COLLECTION)?;
        let listener = read_opt_object_id(dec)?;
        let scroll = dec.read_u32()?;
        let dirty = dec.read_bool()?;
        let painted_key = if dec.read_bool()? {
            Some((
                read_opt_object_id(dec)?,
                read_opt_object_id(dec)?,
                dec.read_i32()?,
                dec.read_u32()?,
            ))
        } else {
            None
        };
        screens.push(ui::ScreenState {
            id: ObjectId(id),
            commands,
            listener,
            scroll,
            dirty,
            painted_key,
        });
    }

    let active = if dec.read_bool()? {
        Some(read_ui_activation(dec)?)
    } else {
        None
    };

    let waiter_count = dec.read_usize(MAX_THREADS)?;
    let mut service_waiters = Vec::new();
    service_waiters
        .try_reserve_exact(waiter_count)
        .map_err(|_| SnapshotError::AllocationFailed)?;
    for _ in 0..waiter_count {
        let context = dec.read_u64()?;
        let canvas = dec.read_var_u64()?;
        if canvas == 0 {
            return Err(SnapshotError::InvalidState);
        }
        service_waiters.push(ui::UiServiceWaiter {
            context,
            canvas: ObjectId(canvas),
        });
    }

    let batch_count = dec.read_usize(MAX_THREADS)?;
    let mut service_batches = Vec::new();
    service_batches
        .try_reserve_exact(batch_count)
        .map_err(|_| SnapshotError::AllocationFailed)?;
    for _ in 0..batch_count {
        let paint_context = dec.read_u64()?;
        let parent = if dec.read_bool()? {
            Some(read_ui_activation(dec)?)
        } else {
            None
        };
        let bw_count = dec.read_usize(MAX_THREADS)?;
        let mut waiters = Vec::new();
        waiters
            .try_reserve_exact(bw_count)
            .map_err(|_| SnapshotError::AllocationFailed)?;
        for _ in 0..bw_count {
            let context = dec.read_u64()?;
            let canvas = dec.read_var_u64()?;
            if canvas == 0 {
                return Err(SnapshotError::InvalidState);
            }
            waiters.push(ui::UiServiceWaiter {
                context,
                canvas: ObjectId(canvas),
            });
        }
        service_batches.push(ui::UiServiceBatch {
            paint_context,
            parent,
            waiters,
        });
    }

    let pending_alert_return = read_opt_object_id(dec)?;
    let alert = if dec.read_bool()? {
        let return_to = read_opt_object_id(dec)?;
        let timer = match dec.read_u8()? {
            0 => ui::AlertTimer::Idle,
            1 => ui::AlertTimer::Armed(dec.read_u64()?),
            2 => ui::AlertTimer::Modal,
            3 => ui::AlertTimer::Fired,
            _ => return Err(SnapshotError::CorruptData),
        };
        Some(ui::AlertPresentation { return_to, timer })
    } else {
        None
    };

    let nokia_gesture_deadline = if dec.read_bool()? {
        Some(dec.read_u64()?)
    } else {
        None
    };
    let frame_animator_next_tick_nanos = if dec.read_bool()? {
        Some(dec.read_u64()?)
    } else {
        None
    };

    let serial_count = dec.read_usize(MAX_UI_COLLECTION)?;
    let mut serial_runnables = VecDeque::new();
    serial_runnables
        .try_reserve_exact(serial_count)
        .map_err(|_| SnapshotError::AllocationFailed)?;
    for _ in 0..serial_count {
        let id = dec.read_var_u64()?;
        if id == 0 {
            return Err(SnapshotError::InvalidState);
        }
        serial_runnables.push_back(ObjectId(id));
    }
    let display_state_active = dec.read_bool()?;
    let orientation = dec.read_u8()?;
    if !(1..=4).contains(&orientation) {
        return Err(SnapshotError::CorruptData);
    }
    let pending_orientation_event = match dec.read_u8()? {
        0 => None,
        value @ 1..=4 => Some(value),
        _ => return Err(SnapshotError::CorruptData),
    };
    let nokia_overlays_active = dec.read_bool()?;
    Ok(ui::UiState {
        screen,
        raster: screen_raster::ScreenRaster::default(),
        last_completed_screen,
        display,
        current,
        pending,
        foreground,
        desired_foreground,
        started,
        startup_polled_shown,
        canvases,
        screens,
        form_objects: Vec::new(),
        active,
        service_waiters,
        service_batches,
        pending_alert_return,
        alert,
        nokia_gesture_deadline,
        frame_animator_next_tick_nanos,
        serial_runnables,
        display_state_active,
        orientation,
        pending_orientation_event,
        nokia_overlays_active,
    })
}
