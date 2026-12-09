// SPDX-License-Identifier: GPL-3.0-only
use super::graphics::{local_int, local_value};
use crate::execution::cldc::strings;
use crate::execution::vm::NativeFault;
use crate::execution::vm::{
    ClassId, ExecutionError, IntMachine, IntProgram, SessionServiceHandler, Value,
};

const DEVICE_CONTROL_CLASS: &[u8] = b"com/nokia/mid/ui/DeviceControl";
const DEVICE_BACKLIGHT_FIELD: &[u8] = b"backlightLevelPlusOne";
const DEVICE_ACTIVITY_FIELD: &[u8] = b"lastActivityNanos";

fn static_field_slot(program: &IntProgram, owner: &[u8], name: &[u8]) -> Option<usize> {
    let owner_id = program.class_environment.id_for_name(owner)?;
    program
        .fields
        .iter()
        .find(|field| field.is_static && field.owner == owner_id && field.name == name)
        .map(|field| field.slot)
}

pub(in crate::execution) fn device_backlight_level(
    program: &IntProgram,
    statics: &[Value],
) -> Option<u8> {
    let slot = static_field_slot(program, DEVICE_CONTROL_CLASS, DEVICE_BACKLIGHT_FIELD)?;
    match statics.get(slot)? {
        Value::Int(encoded) if (1..=101).contains(encoded) => Some((*encoded - 1) as u8),
        _ => None,
    }
}

pub(in crate::execution) fn record_user_activity(machine: &mut IntMachine, now_nanos: u64) {
    if let Some(slot) = static_field_slot(
        &machine.program,
        DEVICE_CONTROL_CLASS,
        DEVICE_ACTIVITY_FIELD,
    ) {
        if let Some(target) = machine.static_fields.get_mut(slot) {
            *target = Value::Long(now_nanos as i64);
        }
    }
}

pub(in crate::execution::natives) fn device_set_lights(
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let light = local_int(machine, frame_index, 0)?;
    let level = local_int(machine, frame_index, 1)?;
    if light != 0 || !(0..=100).contains(&level) {
        return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
    }
    if let Some(slot) = static_field_slot(
        &machine.program,
        DEVICE_CONTROL_CLASS,
        DEVICE_BACKLIGHT_FIELD,
    ) {
        if let Some(target) = machine.static_fields.get_mut(slot) {
            *target = Value::Int(level + 1);
        }
    }
    if let Some(feedback) = services.and_then(SessionServiceHandler::device_feedback) {
        feedback.set_lights(light as u8, level as u8);
    }
    Ok(None)
}

pub(in crate::execution::natives) fn device_flash_lights(
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let Some(Value::Long(duration)) = machine.frames[frame_index]
        .locals
        .first()
        .copied()
        .flatten()
    else {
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

pub(in crate::execution::natives) fn device_start_vibra(
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let locals = &machine.frames[frame_index].locals;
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

pub(in crate::execution::natives) fn device_stop_vibra(
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    if let Some(feedback) = services.and_then(SessionServiceHandler::device_feedback) {
        feedback.stop_vibra();
    }
    Ok(None)
}

pub(in crate::execution::natives) fn device_get_user_inactivity_time(
    machine: &IntMachine,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let now_nanos = services.map_or(0, SessionServiceHandler::now_nanos);
    let last_nanos = static_field_slot(
        &machine.program,
        DEVICE_CONTROL_CLASS,
        DEVICE_ACTIVITY_FIELD,
    )
    .and_then(|slot| machine.static_fields.get(slot))
    .and_then(|value| match *value {
        Value::Long(v) if v >= 0 => Some(v as u64),
        _ => None,
    })
    .unwrap_or(0);
    let elapsed_secs = now_nanos.saturating_sub(last_nanos) / 1_000_000_000;
    let clamped = i32::try_from(elapsed_secs).unwrap_or(i32::MAX);
    Ok(Some(Value::Int(clamped)))
}

pub(in crate::execution::natives) fn device_reset_user_inactivity_time(
    machine: &mut IntMachine,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let now_nanos = services.map_or(0, SessionServiceHandler::now_nanos);
    record_user_activity(machine, now_nanos);
    Ok(None)
}

pub(in crate::execution::natives) fn clipboard_copy(
    machine: &IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let value = local_value(machine, frame_index, 0)?;
    if value == Value::Null {
        return Ok(None);
    }
    let text = machine.string_value(value).map_err(|error| match error {
        strings::StringFault::Guest(class) => NativeFault::Guest(class),
        strings::StringFault::Host(reason) => NativeFault::Host(reason),
    })?;
    if let Some(clipboard) = services.and_then(SessionServiceHandler::host_clipboard) {
        let utf8 = String::from_utf16_lossy(text.as_units());
        clipboard.copy_text(&utf8);
    }
    Ok(None)
}

pub(in crate::execution::natives) fn multitouch_supported(
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let supported = services.is_some_and(SessionServiceHandler::multitouch_supported);
    Ok(Some(Value::Int(i32::from(supported))))
}
