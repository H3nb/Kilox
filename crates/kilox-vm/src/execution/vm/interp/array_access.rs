// SPDX-License-Identifier: GPL-3.0-only

use super::{
    heap_object, heap_object_mut, ArrayKind, ClassId, ExecutionError, NativeFault, ObjectBody, Op,
    Value,
};

#[inline]
pub(super) fn read(
    objects: &super::heap::ObjectHeap,
    stack: &mut Vec<Value>,
    op: Op,
) -> Result<(), NativeFault> {
    let operands = if matches!(op, Op::ArrayLength) { 1 } else { 2 };
    let start = stack.len() - operands;
    let reference = match stack[start] {
        Value::Object(id) => id,
        Value::Null => return Err(NativeFault::Guest(ClassId::NullPointerException)),
        _ => unreachable!("verified array reference"),
    };
    let object =
        heap_object(objects, reference).ok_or(ExecutionError::InternalInvariant("live array"))?;
    let value = match op {
        Op::ArrayLength => Value::Int(
            object
                .array_len()
                .ok_or(ExecutionError::InternalInvariant("verified array body"))?
                as i32,
        ),
        Op::ArrayLoad(kind) => {
            let Value::Int(index) = stack[start + 1] else {
                unreachable!("verified array index");
            };
            let index = index as usize;
            match (kind, &object.body) {
                (ArrayKind::Int, ObjectBody::IntArray(values)) => {
                    values.get(index).copied().map(Value::Int)
                }
                (ArrayKind::Byte, ObjectBody::ByteArray(values)) => {
                    values.get(index).map(|&value| Value::Int(i32::from(value)))
                }
                (ArrayKind::Byte, ObjectBody::BooleanArray(values)) => {
                    values.get(index).map(|&value| Value::Int(i32::from(value)))
                }
                (ArrayKind::Char, ObjectBody::CharArray(values)) => {
                    values.get(index).map(|&value| Value::Int(i32::from(value)))
                }
                (ArrayKind::Short, ObjectBody::ShortArray(values)) => {
                    values.get(index).map(|&value| Value::Int(i32::from(value)))
                }
                (ArrayKind::Long, ObjectBody::LongArray(values)) => {
                    values.get(index).copied().map(Value::Long)
                }
                (ArrayKind::Float, ObjectBody::FloatArray(values)) => {
                    values.get(index).copied().map(Value::Float)
                }
                (ArrayKind::Double, ObjectBody::DoubleArray(values)) => {
                    values.get(index).copied().map(Value::Double)
                }
                (ArrayKind::Reference, ObjectBody::ReferenceArray(values)) => {
                    values.get(index).map(|&id| {
                        if id.0 == 0 {
                            Value::Null
                        } else {
                            Value::Object(id)
                        }
                    })
                }
                _ => unreachable!("verified typed array"),
            }
            .ok_or(NativeFault::Guest(ClassId::ArrayIndexOutOfBoundsException))?
        }
        _ => unreachable!("array read instruction"),
    };
    stack.truncate(start + 1);
    stack[start] = value;
    Ok(())
}

#[inline]
pub(super) fn store_primitive(
    objects: &mut super::heap::ObjectHeap,
    stack: &mut Vec<Value>,
    kind: ArrayKind,
) -> Result<(), NativeFault> {
    let start = stack.len() - 3;
    let id = match stack[start] {
        Value::Object(id) => id,
        Value::Null => return Err(NativeFault::Guest(ClassId::NullPointerException)),
        _ => unreachable!("verified array reference"),
    };
    let Value::Int(index) = stack[start + 1] else {
        unreachable!("verified array index");
    };
    let index = index as usize;
    let body = &mut heap_object_mut(objects, id)
        .ok_or(ExecutionError::InternalInvariant("live array"))?
        .body;
    let stored = match (kind, body, stack[start + 2]) {
        (ArrayKind::Int, ObjectBody::IntArray(values), Value::Int(value)) => {
            set_element(values, index, value)
        }
        (ArrayKind::Byte, ObjectBody::ByteArray(values), Value::Int(value)) => {
            set_element(values, index, value as i8)
        }
        (ArrayKind::Byte, ObjectBody::BooleanArray(values), Value::Int(value)) => {
            set_element(values, index, value & 1 != 0)
        }
        (ArrayKind::Char, ObjectBody::CharArray(values), Value::Int(value)) => {
            set_element(values, index, value as u16)
        }
        (ArrayKind::Short, ObjectBody::ShortArray(values), Value::Int(value)) => {
            set_element(values, index, value as i16)
        }
        (ArrayKind::Long, ObjectBody::LongArray(values), Value::Long(value)) => {
            set_element(values, index, value)
        }
        (ArrayKind::Float, ObjectBody::FloatArray(values), Value::Float(value)) => {
            set_element(values, index, value)
        }
        (ArrayKind::Double, ObjectBody::DoubleArray(values), Value::Double(value)) => {
            set_element(values, index, value)
        }
        _ => unreachable!("verified primitive array store"),
    };
    stored.ok_or(NativeFault::Guest(ClassId::ArrayIndexOutOfBoundsException))?;
    stack.truncate(start);
    Ok(())
}

#[inline]
fn set_element<T>(values: &mut [T], index: usize, value: T) -> Option<()> {
    *values.get_mut(index)? = value;
    Some(())
}
