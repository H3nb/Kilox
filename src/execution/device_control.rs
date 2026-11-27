// SPDX-License-Identifier: GPL-3.0-only
//! Nokia UI 1.1 backlight binding for the emulated MIDlet suite.

use super::*;

const NAME: &[u8] = b"com/nokia/mid/ui/DeviceControl";
const FIELD: &[u8] = b"$kiloxBacklightLevel";
const UNSET: i32 = -1;

pub(super) fn resolves(owner: &[u8], name: &[u8], descriptor: &[u8]) -> bool {
    (owner, name, descriptor) == (NAME, b"setLights", b"(II)V")
}

fn is_level_field(field: &FieldProgram) -> bool {
    field.is_static && field.owner == ClassId::Midlet && field.name == FIELD
}

pub(super) fn level_slot(
    environment: &ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
    pc: usize,
) -> Result<usize, PrepareError> {
    if let Some(field) = fields.iter().find(|field| is_level_field(field)) {
        return Ok(field.slot);
    }
    if fields.len() >= environment.bundle_limits().fields {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    fields
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let slot = fields.iter().filter(|field| field.is_static).count();
    // This suite setting uses the typed static storage but is absent from the
    // guest field lookup table. Its type and range are checked during restore.
    fields.push(FieldProgram {
        owner: ClassId::Midlet,
        name: FIELD.to_vec(),
        descriptor: b"I".to_vec(),
        value_type: ValueType::Int,
        constant_value: Some(FieldConstantValue::Primitive(Value::Int(UNSET))),
        access_flags: 0x000a,
        is_static: true,
        slot,
    });
    Ok(slot)
}

fn valid_level(level: i32) -> bool {
    (0..=100).contains(&level)
}

pub(super) fn valid_request(light: i32, level: i32) -> bool {
    light == 0 && valid_level(level)
}

pub(super) fn uses(program: &IntProgram) -> bool {
    program.fields.iter().any(is_level_field)
}

pub(super) fn valid_static(field: &FieldProgram, value: Value) -> bool {
    !is_level_field(field)
        || matches!(value, Value::Int(level) if level == UNSET || valid_level(level))
}

pub(super) fn level(program: &IntProgram, statics: &[Value]) -> Option<u8> {
    let field = program.fields.iter().find(|field| is_level_field(field))?;
    match statics.get(field.slot)? {
        Value::Int(level) if valid_level(*level) => Some(*level as u8),
        _ => None,
    }
}
