// SPDX-License-Identifier: GPL-3.0-only
use super::graphics::{local_int, local_value};
use kilox_vm::execution::profile_native::{self, ClassId, NativeFault};
use kilox_vm::execution::{ExecutionError, IntMachine, IntProgram, SessionServiceHandler, Value};

const DEVICE_CONTROL_CLASS: &[u8] = b"com/nokia/mid/ui/DeviceControl";
const DEVICE_BACKLIGHT_FIELD: &[u8] = b"backlightLevelPlusOne";
const DEVICE_ACTIVITY_FIELD: &[u8] = b"lastActivityNanos";

pub(in crate::profile::natives) fn device_backlight_level(
    program: &IntProgram,
    statics: &[Value],
) -> Option<u8> {
    let slot =
        profile_native::static_field_slot(program, DEVICE_CONTROL_CLASS, DEVICE_BACKLIGHT_FIELD)?;
    match statics.get(slot)? {
        Value::Int(encoded) if (1..=101).contains(encoded) => Some((*encoded - 1) as u8),
        _ => None,
    }
}

pub(in crate::profile::natives) fn record_user_activity(machine: &mut IntMachine, now_nanos: u64) {
    profile_native::set_native_static(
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
    profile_native::set_native_static(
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
    let Some(Value::Long(duration)) = profile_native::local(machine, frame_index, 0) else {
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
    let locals = profile_native::frame_locals(machine, frame_index)
        .ok_or(ExecutionError::InvalidHeapState)?;
    let Some(Value::Int(freq)) = locals.first().copied().flatten() else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    let Some(Value::Long(duration)) = locals.get(1).copied().flatten() else {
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
        profile_native::native_static(machine, DEVICE_CONTROL_CLASS, DEVICE_ACTIVITY_FIELD)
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
    let text = profile_native::string_units(machine, value)?;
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
