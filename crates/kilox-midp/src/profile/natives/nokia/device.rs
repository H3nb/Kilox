// SPDX-License-Identifier: MPL-2.0
use super::graphics::{local_int, local_value};
use crate::profile::extensions::*;
use crate::profile::midp_ui::{form, form_items};
use crate::profile::native_api::{self, ClassId, NativeFault};
use crate::profile::vm::{heap_object_mut, ObjectBody};
use kilox_vm::execution::{ExecutionError, IntMachine, IntProgram, SessionServiceHandler, Value};

const DEVICE_CONTROL_CLASS: &[u8] = b"com/nokia/mid/ui/DeviceControl";
const DEVICE_BACKLIGHT_FIELD: &[u8] = b"backlightLevelPlusOne";
const DEVICE_ACTIVITY_FIELD: &[u8] = b"lastActivityNanos";

pub(crate) fn device_backlight_level(program: &IntProgram, statics: &[Value]) -> Option<u8> {
    let slot =
        native_api::static_field_slot(program, DEVICE_CONTROL_CLASS, DEVICE_BACKLIGHT_FIELD)?;
    match statics.get(slot)? {
        Value::Int(encoded) if (1..=101).contains(encoded) => Some((*encoded - 1) as u8),
        _ => None,
    }
}

pub(crate) fn record_user_activity(machine: &mut IntMachine, now_nanos: u64) {
    native_api::set_native_static(
        machine,
        DEVICE_CONTROL_CLASS,
        DEVICE_ACTIVITY_FIELD,
        Value::Long(now_nanos as i64),
    );
}

pub(in crate::profile::natives) fn device_set_lights(
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let light = local_int(machine, frame_index, 0)?;
    let level = local_int(machine, frame_index, 1)?;
    if light != 0 || !(0..=100).contains(&level) {
        return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
    }
    native_api::set_native_static(
        machine,
        DEVICE_CONTROL_CLASS,
        DEVICE_BACKLIGHT_FIELD,
        Value::Int(level + 1),
    );
    if let Some(feedback) = services.and_then(SessionServiceHandler::device_feedback) {
        feedback.set_lights(light as u8, level as u8);
    }
    Ok(None)
}

pub(in crate::profile::natives) fn device_flash_lights(
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let Some(Value::Long(duration)) = native_api::local(machine, frame_index, 0) else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    if duration < 0 {
        return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
    }
    if let Some(feedback) = services.and_then(SessionServiceHandler::device_feedback) {
        feedback.flash_lights(duration as u64);
    }
    Ok(None)
}

pub(in crate::profile::natives) fn device_start_vibra(
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let Some(Value::Int(freq)) = native_api::local(machine, frame_index, 0) else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    let Some(Value::Long(duration)) = native_api::local(machine, frame_index, 1) else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    if !(0..=100).contains(&freq) || duration < 0 {
        return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
    }
    if let Some(feedback) = services.and_then(SessionServiceHandler::device_feedback) {
        if !feedback.start_vibra(freq as u8, duration as u64) {
            return Err(NativeFault::Guest(ClassId::IllegalStateException));
        }
    }
    Ok(None)
}

pub(in crate::profile::natives) fn device_stop_vibra(
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    if let Some(feedback) = services.and_then(SessionServiceHandler::device_feedback) {
        feedback.stop_vibra();
    }
    Ok(None)
}

pub(in crate::profile::natives) fn device_get_user_inactivity_time(
    machine: &IntMachine,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let now_nanos = services.map_or(0, SessionServiceHandler::now_nanos);
    let last_nanos =
        native_api::native_static(machine, DEVICE_CONTROL_CLASS, DEVICE_ACTIVITY_FIELD)
            .and_then(|value| match value {
                Value::Long(v) if v >= 0 => Some(v as u64),
                _ => None,
            })
            .unwrap_or(0);
    let elapsed_secs = now_nanos.saturating_sub(last_nanos) / 1_000_000_000;
    let clamped = i32::try_from(elapsed_secs).unwrap_or(i32::MAX);
    Ok(Some(Value::Int(clamped)))
}

pub(in crate::profile::natives) fn device_reset_user_inactivity_time(
    machine: &mut IntMachine,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let now_nanos = services.map_or(0, SessionServiceHandler::now_nanos);
    record_user_activity(machine, now_nanos);
    Ok(None)
}

pub(in crate::profile::natives) fn clipboard_copy(
    machine: &IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let value = local_value(machine, frame_index, 0)?;
    if value == Value::Null {
        return Ok(None);
    }
    let text = native_api::string_units(machine, value)?;
    if let Some(clipboard) = services.and_then(SessionServiceHandler::host_clipboard) {
        let utf8 = String::from_utf16_lossy(text);
        clipboard.copy_text(&utf8);
    }
    Ok(None)
}

pub(in crate::profile::natives) fn multitouch_supported(
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let supported = services.is_some_and(SessionServiceHandler::multitouch_supported);
    Ok(Some(Value::Int(i32::from(supported))))
}

pub(in crate::profile::natives) fn schedule_gesture_timer(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    if let Some(caller_frame) = frame_index
        .checked_sub(1)
        .and_then(|idx| machine.frames.get(idx))
    {
        let caller_owner = machine.program.methods[caller_frame.method].owner;
        if machine
            .program
            .class_environment
            .is_guest_class(caller_owner)
        {
            return Err(NativeFault::Guest(ClassId::SecurityException));
        }
    }
    let deadline_ms = match machine.frame_local(frame_index, 0) {
        Some(Value::Long(ms)) => ms,
        _ => return Ok(None),
    };
    if let Some(ui) = machine.profile.ui_mut() {
        ui.nokia_gesture_deadline = if deadline_ms < 0 {
            None
        } else {
            Some(
                (deadline_ms as u64)
                    .saturating_mul(1_000_000)
                    .min(crate::profile::MAX_VIRTUAL_NANOS),
            )
        };
    }
    Ok(None)
}

pub(in crate::profile::natives) fn lcdui_is_display_active(
    machine: &IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let Value::Object(display_id) = local_value(machine, frame_index, 0)? else {
        return Ok(Some(Value::Int(0)));
    };
    let active = machine.profile.ui().is_some_and(|ui| {
        let allowed = machine.profile.foreground_override().unwrap_or(ui.started);
        ui.display == Some(display_id)
            && ui.foreground
            && ui.desired_foreground
            && allowed
            && ui.current.is_some()
    });
    Ok(Some(Value::Int(i32::from(active))))
}

pub(in crate::profile::natives) fn lcdui_is_foreground_available(
    machine: &IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let Value::Object(display_id) = local_value(machine, frame_index, 0)? else {
        return Ok(Some(Value::Int(0)));
    };
    let available = machine.profile.ui().is_some_and(|ui| {
        let allowed = machine.profile.foreground_override().unwrap_or(ui.started);
        ui.display == Some(display_id) && allowed
    });
    Ok(Some(Value::Int(i32::from(available))))
}

pub(in crate::profile::natives) fn orientation_get_display(
    machine: &IntMachine,
) -> Result<Option<Value>, NativeFault> {
    let orientation = machine
        .profile
        .ui()
        .map_or(1, |ui| i32::from(ui.orientation));
    Ok(Some(Value::Int(orientation)))
}

pub(in crate::profile::natives) fn orientation_set_app(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let requested = local_int(machine, frame_index, 0)?;
    if !(1..=4).contains(&requested) {
        return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
    }
    let new_orientation = requested as u8;
    // Renderer invalidation also releases offscreen textures, including GameCanvas.
    let want_landscape = matches!(new_orientation, 3 | 4);
    let resized = machine.profile.ui().is_some_and(|ui| {
        let (width, height) = ui.screen.dimensions();
        if want_landscape {
            width < height
        } else {
            width > height
        }
    });
    if resized {
        machine.sync_all_hd_images()?;
    }
    if let Some(ui) = machine.profile.ui_mut() {
        let changed = ui.orientation != new_orientation;
        let (width, height) = ui.screen.dimensions();
        if resized {
            let new_surface = kilox_host::Surface::new(height, width, 0xff00_0000)
                .map_err(|_| NativeFault::Host(ExecutionError::AllocationFailed))?;
            ui.screen = new_surface;
            ui.last_completed_screen = None;
            ui.raster.reset_for_resize();
            let new_dims = (height, width);
            for canvas in &mut ui.canvases {
                canvas.reported_height = None;
                if canvas.shown {
                    let (cw, ch) = canvas.dimensions(new_dims);
                    canvas.dirty = Some(crate::surface::Rect {
                        origin: crate::surface::Point { x: 0, y: 0 },
                        width: cw,
                        height: ch,
                    });
                }
            }
            for screen in &mut ui.screens {
                screen.dirty = true;
                screen.painted_key = None;
            }
            ui.raster.hd_images.clear();
        }
        ui.orientation = new_orientation;
        if changed {
            ui.pending_orientation_event = Some(new_orientation);
        }
    }
    if resized {
        if let Some(renderer) = machine.profile.renderer_3d_mut() {
            renderer.invalidate_caches();
        }
    }
    Ok(None)
}

pub(in crate::profile::natives) fn frame_animator_now_millis(
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let now_ms = (services.map_or(0, SessionServiceHandler::now_nanos) / 1_000_000) as i64;
    Ok(Some(Value::Long(now_ms)))
}

pub(in crate::profile::natives) fn frame_animator_schedule_tick(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let deadline_ms = match machine.frame_local(frame_index, 0) {
        Some(Value::Long(ms)) => ms,
        _ => return Ok(None),
    };
    if let Some(ui) = machine.profile.ui_mut() {
        ui.frame_animator_next_tick_nanos = if deadline_ms < 0 {
            None
        } else {
            Some(
                (deadline_ms as u64)
                    .saturating_mul(1_000_000)
                    .min(crate::profile::MAX_VIRTUAL_NANOS),
            )
        };
    }
    Ok(None)
}

pub(in crate::profile::natives) fn overlay_set_active(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let active = local_int(machine, frame_index, 0)? != 0;
    if let Some(ui) = machine.profile.ui_mut() {
        ui.nokia_overlays_active = active;
    }
    Ok(None)
}

pub(in crate::profile::natives) fn overlay_request_repaint(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let (parent_id, current_canvas_only) = match local_value(machine, frame_index, 0)? {
        Value::Object(id) => (id, false),
        Value::Null => {
            let Some(current) = machine.profile.ui().and_then(|ui| ui.current) else {
                return Ok(None);
            };
            (current, true)
        }
        _ => return Ok(None),
    };
    let mut repainted_canvas = false;
    if let Some(ui) = machine.profile.ui_mut() {
        let display = ui.screen.dimensions();
        if let Some(canvas) = ui.canvas_mut(parent_id) {
            if canvas.shown {
                let (w, h) = canvas.dimensions(display);
                canvas.dirty = Some(crate::surface::Rect {
                    origin: crate::surface::Point { x: 0, y: 0 },
                    width: w,
                    height: h,
                });
            }
            repainted_canvas = true;
        }
    }
    if !repainted_canvas && !current_canvas_only {
        form_items::widgets::set_custom_item_dirty(
            &machine.program,
            &mut machine.objects,
            parent_id,
            true,
        );
        form_items::notify_item_dirty(machine, Some(Value::Object(parent_id)));
    }
    Ok(None)
}

pub(in crate::profile::natives) fn overlay_is_parent_shown(
    machine: &IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let Value::Object(parent_id) = local_value(machine, frame_index, 0)? else {
        return Ok(Some(Value::Int(0)));
    };
    let shown = machine.profile.ui().is_some_and(|ui| {
        if let Some(canvas) = ui.canvas(parent_id) {
            ui.foreground && ui.current == Some(parent_id) && canvas.shown
        } else if let Some(owner) = form::item_owner(&machine.objects, parent_id) {
            ui.foreground && ui.current == Some(owner)
        } else {
            false
        }
    });
    Ok(Some(Value::Int(i32::from(shown))))
}

pub(in crate::profile::natives) fn overlay_get_parent_viewport(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let parent = local_value(machine, frame_index, 0)?;
    let Value::Object(out_id) = local_value(machine, frame_index, 1)? else {
        return Ok(None);
    };
    let (ox, oy, width, height) = if let Some(ui) = machine.profile.ui() {
        let display = ui.screen.dimensions();
        if let Value::Object(parent_id) = parent {
            if let Some(canvas) = ui.canvas(parent_id) {
                let (cw, ch) = canvas.dimensions(display);
                (0, 0, cw as i32, ch as i32)
            } else if let Some(owner) = form::item_owner(&machine.objects, parent_id) {
                if let Some(slot) = form::get(&machine.objects, machine.profile.arena(), owner)
                    .and_then(|f| f.custom_slots.iter().find(|s| s.id == parent_id))
                {
                    (
                        slot.origin_x,
                        slot.origin_y,
                        slot.width as i32,
                        slot.height as i32,
                    )
                } else {
                    (0, 0, display.0 as i32, display.1 as i32)
                }
            } else {
                (0, 0, display.0 as i32, display.1 as i32)
            }
        } else {
            (0, 0, display.0 as i32, display.1 as i32)
        }
    } else {
        (0, 0, 240, 320)
    };
    if let Some(ObjectBody::IntArray(words)) =
        heap_object_mut(&mut machine.objects, out_id).map(|o| &mut o.body)
    {
        if words.len() >= 4 {
            words[0] = ox;
            words[1] = oy;
            words[2] = width;
            words[3] = height;
        }
    }
    Ok(None)
}

pub(in crate::profile::natives) fn overlay_get_screen_size(
    machine: &IntMachine,
) -> Result<Option<Value>, NativeFault> {
    let (w, h) = machine
        .profile
        .ui()
        .map_or((240, 320), |ui| ui.screen.dimensions());
    let packed = ((w.min(0xFFFF) << 16) | h.min(0xFFFF)) as i32;
    Ok(Some(Value::Int(packed)))
}

pub(in crate::profile::natives) fn tactile_is_supported(
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let supported =
        services.is_some_and(|s| s.pointer_supported() && s.device_feedback().is_some());
    Ok(Some(Value::Int(i32::from(supported))))
}

pub(in crate::profile::natives) fn tactile_direct_feedback(
    machine: &IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let style = local_int(machine, frame_index, 0)?;
    let (frequency, duration_ms) = match style {
        1 => (100u8, 25u64), // FEEDBACK_STYLE_BASIC
        2 => (50u8, 12u64),  // FEEDBACK_STYLE_SENSITIVE
        _ => return Err(NativeFault::Guest(ClassId::IllegalArgumentException)),
    };
    if let Some(feedback) = services.and_then(SessionServiceHandler::device_feedback) {
        let _ = feedback.start_vibra(frequency, duration_ms);
    }
    Ok(None)
}
