// SPDX-License-Identifier: GPL-3.0-only
//! Stable guest identities for the platform-owned MIDP Alert constants.

use super::*;

const TYPES: &[&[u8]] = &[b"ALARM", b"CONFIRMATION", b"ERROR", b"INFO", b"WARNING"];
// Object 1 is reserved for the application launch receiver.
const TYPE_BASE: u64 = 2;
const EMPTY_LABEL: ObjectId = ObjectId(TYPE_BASE + TYPES.len() as u64);
pub(super) const DISMISS_COMMAND: ObjectId = ObjectId(EMPTY_LABEL.0 + 1);

pub(super) fn register(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
) -> Result<(), PrepareError> {
    let count = TYPES.len() + 2;
    if fields.len().saturating_add(count) > environment.bundle_limits().fields {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    fields
        .try_reserve_exact(count)
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    let first_slot = fields.iter().filter(|field| field.is_static).count();
    let declarations = TYPES
        .iter()
        .enumerate()
        .map(|(index, &name)| {
            (
                ClassId::AlertType,
                name,
                b"Ljavax/microedition/lcdui/AlertType;".as_slice(),
                ValueType::Reference(ClassId::AlertType),
                Value::Object(ObjectId(TYPE_BASE + index as u64)),
            )
        })
        .chain([
            (
                ClassId::Alert,
                b"DISMISS_COMMAND".as_slice(),
                b"Ljavax/microedition/lcdui/Command;".as_slice(),
                ValueType::Reference(ClassId::Command),
                Value::Object(DISMISS_COMMAND),
            ),
            (
                ClassId::Alert,
                b"FOREVER",
                b"I",
                ValueType::Int,
                Value::Int(alert::FOREVER),
            ),
        ]);
    for (slot, (owner, name, descriptor, value_type, value)) in (first_slot..).zip(declarations) {
        environment
            .class_mut(owner)
            .expect("Alert platform class")
            .declared_fields
            .push(fields.len());
        fields.push(FieldProgram {
            owner,
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            value_type,
            constant_value: Some(value),
            access_flags: 0x0019,
            is_static: true,
            slot,
        });
    }
    Ok(())
}

fn objects() -> impl Iterator<Item = ObjectRecord> {
    fn record(id: ObjectId, class: ClassId, body: ObjectBody) -> ObjectRecord {
        ObjectRecord {
            id,
            class,
            body,
            construction_complete: true,
            throwable_trace: None,
        }
    }

    (TYPE_BASE..EMPTY_LABEL.0)
        .map(|n| {
            record(
                ObjectId(n),
                ClassId::AlertType,
                ObjectBody::Instance(Vec::new()),
            )
        })
        .chain([
            record(
                EMPTY_LABEL,
                ClassId::String,
                ObjectBody::String {
                    value: JavaString::empty(),
                    interned: true,
                },
            ),
            record(
                DISMISS_COMMAND,
                ClassId::Command,
                ObjectBody::Instance(vec![
                    Value::Object(EMPTY_LABEL),
                    Value::Null,
                    Value::Int(4),
                    Value::Int(0),
                ]),
            ),
        ])
}

pub(super) fn install(engine: &mut IntMachine) -> Result<(), PrepareError> {
    debug_assert_eq!(engine.next_object_id, TYPE_BASE);
    engine
        .objects
        .try_reserve_exact(TYPES.len() + 2)
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    engine.objects.extend(objects());
    engine.next_object_id = DISMISS_COMMAND.0 + 1;
    Ok(())
}

pub(super) fn valid(program: &IntProgram, static_fields: &[Value], heap: &[ObjectRecord]) -> bool {
    objects().all(|expected| heap_object(heap, expected.id) == Some(&expected))
        && program
            .fields
            .iter()
            .filter(|field| {
                field.is_static && matches!(field.owner, ClassId::AlertType | ClassId::Alert)
            })
            .all(|field| static_fields.get(field.slot) == field.constant_value.as_ref())
}
