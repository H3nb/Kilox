// SPDX-License-Identifier: GPL-3.0-only
use super::super::*;

const MAX_STRING_PREVIEW_CHARS: usize = 48;

pub(super) fn class_name_string(machine: &IntMachine, class: ClassId) -> String {
    machine
        .program
        .class_environment
        .class(class)
        .map(|info| String::from_utf8_lossy(&info.name).into_owned())
        .unwrap_or_else(|| format!("<class:{class:?}>"))
}

pub(super) fn decode_primitive_field(descriptor: &[u8], raw: Value) -> Option<PrimitiveValue> {
    match (descriptor, raw) {
        (b"Z", Value::Int(v)) => Some(PrimitiveValue::Boolean((v & 1) != 0)),
        (b"B", Value::Int(v)) => Some(PrimitiveValue::Byte(v as i8)),
        (b"S", Value::Int(v)) => Some(PrimitiveValue::Short(v as i16)),
        (b"C", Value::Int(v)) => Some(PrimitiveValue::Char(v as u16)),
        (b"I", Value::Int(v)) => Some(PrimitiveValue::Int(v)),
        (b"J", Value::Long(v)) => Some(PrimitiveValue::Long(v)),
        (b"F", Value::Float(bits)) => Some(PrimitiveValue::FloatBits(bits)),
        (b"D", Value::Double(bits)) => Some(PrimitiveValue::DoubleBits(bits)),
        _ => None,
    }
}

pub(super) fn primitive_to_field_value(
    field: &FieldProgram,
    value: PrimitiveValue,
) -> Result<Value, InspectError> {
    if matches!(field.value_type, ValueType::Reference(_)) {
        return Err(InspectError::ReferenceWriteForbidden);
    }
    let raw = match (field.descriptor.as_slice(), value) {
        (b"Z", PrimitiveValue::Boolean(v)) => Value::Int(i32::from(v)),
        (b"B", PrimitiveValue::Byte(v)) => Value::Int(i32::from(v)),
        (b"S", PrimitiveValue::Short(v)) => Value::Int(i32::from(v)),
        (b"C", PrimitiveValue::Char(v)) => Value::Int(i32::from(v)),
        (b"I", PrimitiveValue::Int(v)) => Value::Int(v),
        (b"J", PrimitiveValue::Long(v)) => Value::Long(v),
        (b"F", PrimitiveValue::FloatBits(bits)) => Value::Float(bits),
        (b"D", PrimitiveValue::DoubleBits(bits)) => Value::Double(bits),
        _ => return Err(InspectError::TypeMismatch),
    };
    Ok(field.normalize_store_value(raw))
}

pub(super) fn array_len(body: &ObjectBody) -> Option<usize> {
    match body {
        ObjectBody::BooleanArray(a) => Some(a.len()),
        ObjectBody::ByteArray(a) => Some(a.len()),
        ObjectBody::ShortArray(a) => Some(a.len()),
        ObjectBody::CharArray(a) => Some(a.len()),
        ObjectBody::IntArray(a) => Some(a.len()),
        ObjectBody::LongArray(a) => Some(a.len()),
        ObjectBody::FloatArray(a) => Some(a.len()),
        ObjectBody::DoubleArray(a) => Some(a.len()),
        ObjectBody::ReferenceArray(a) => Some(a.len()),
        _ => None,
    }
}

pub(super) fn describe_object_body(
    arena: &MidpObjectArena,
    record: &ObjectRecord,
) -> (HeapObjectKind, String) {
    match &record.body {
        ObjectBody::Instance(slots) => (
            HeapObjectKind::Instance {
                field_count: slots.len(),
            },
            format!("{} fields", slots.len()),
        ),
        ObjectBody::BooleanArray(a) => (
            HeapObjectKind::PrimitiveArray { length: a.len() },
            format!("boolean[{}]", a.len()),
        ),
        ObjectBody::ByteArray(a) => (
            HeapObjectKind::PrimitiveArray { length: a.len() },
            format!("byte[{}]", a.len()),
        ),
        ObjectBody::ShortArray(a) => (
            HeapObjectKind::PrimitiveArray { length: a.len() },
            format!("short[{}]", a.len()),
        ),
        ObjectBody::CharArray(a) => (
            HeapObjectKind::PrimitiveArray { length: a.len() },
            format!("char[{}]", a.len()),
        ),
        ObjectBody::IntArray(a) => (
            HeapObjectKind::PrimitiveArray { length: a.len() },
            format!("int[{}]", a.len()),
        ),
        ObjectBody::LongArray(a) => (
            HeapObjectKind::PrimitiveArray { length: a.len() },
            format!("long[{}]", a.len()),
        ),
        ObjectBody::FloatArray(a) => (
            HeapObjectKind::PrimitiveArray { length: a.len() },
            format!("float[{}]", a.len()),
        ),
        ObjectBody::DoubleArray(a) => (
            HeapObjectKind::PrimitiveArray { length: a.len() },
            format!("double[{}]", a.len()),
        ),
        ObjectBody::ReferenceArray(a) => (
            HeapObjectKind::ReferenceArray { length: a.len() },
            format!("Object[{}]", a.len()),
        ),
        ObjectBody::String { value, .. } => {
            let full = String::from_utf16_lossy(value.as_units());
            let mut preview: String = full.chars().take(MAX_STRING_PREVIEW_CHARS).collect();
            if full.chars().count() > MAX_STRING_PREVIEW_CHARS {
                preview.push_str("...");
            }
            (
                HeapObjectKind::String {
                    char_len: value.as_units().len(),
                },
                format!("\"{preview}\""),
            )
        }
        ObjectBody::ProfileHandle {
            tag: TAG_IMAGE,
            slot,
        } => match arena.image(*slot) {
            Some(img) => {
                let (w, h) = img.surface().dimensions();
                (
                    HeapObjectKind::Image {
                        width: w,
                        height: h,
                    },
                    format!("Image {w}x{h}"),
                )
            }
            None => (HeapObjectKind::NativeHandle, "native".to_owned()),
        },
        ObjectBody::ProfileHandle {
            tag: TAG_RECORD_STORE,
            slot,
        } => match arena.record_store(*slot) {
            Some(store) => (
                HeapObjectKind::NativeHandle,
                format!("RecordStore(\"{}\", opens={})", store.name, store.opens),
            ),
            None => (HeapObjectKind::NativeHandle, "native".to_owned()),
        },
        ObjectBody::ProfileHandle {
            tag: TAG_DISPLAY,
            slot,
        } => match arena.display(*slot) {
            Some(display) => (
                HeapObjectKind::NativeHandle,
                format!("Display(midlet=#{})", display.midlet.logical_id()),
            ),
            None => (HeapObjectKind::NativeHandle, "native".to_owned()),
        },
        _ => (HeapObjectKind::NativeHandle, "native".to_owned()),
    }
}
