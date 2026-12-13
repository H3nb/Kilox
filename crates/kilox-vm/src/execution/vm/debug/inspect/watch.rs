// SPDX-License-Identifier: GPL-3.0-only
use super::super::*;

use super::format::{
    array_len, class_name_string, decode_primitive_field, describe_object_body,
    primitive_to_field_value,
};
use super::types::*;

impl IntMachine {
    /// Reads the current value at `address`.
    pub fn read_watch_value(&self, address: WatchAddress) -> Result<InspectedValue, InspectError> {
        match address {
            WatchAddress::StaticField { field_index } => {
                let field = self
                    .program
                    .fields
                    .get(field_index)
                    .ok_or(InspectError::InvalidFieldIndex)?;
                if !field.is_static {
                    return Err(InspectError::NotStaticField);
                }
                let &raw = self
                    .static_fields
                    .get(field.slot)
                    .ok_or(InspectError::IndexOutOfBounds)?;
                Ok(self.inspect_field_value(field, raw))
            }
            WatchAddress::InstanceField { object_id, slot } => {
                let idx = object_index(&self.objects, ObjectId(object_id))
                    .ok_or(InspectError::ObjectNotFound)?;
                let record = self.objects.get(idx).ok_or(InspectError::ObjectNotFound)?;
                let ObjectBody::Instance(slots) = &record.body else {
                    return Err(InspectError::NotAnInstance);
                };
                let &raw = slots.get(slot).ok_or(InspectError::IndexOutOfBounds)?;
                if let Some(field) = self.instance_field_program(record.class, slot) {
                    let value = decode_field_value(field.value_type, raw);
                    Ok(self.inspect_field_value(field, value))
                } else {
                    Ok(InspectedValue::Primitive(PrimitiveValue::Long(raw as i64)))
                }
            }
            WatchAddress::ArrayElement { object_id, index } => {
                let idx = object_index(&self.objects, ObjectId(object_id))
                    .ok_or(InspectError::ObjectNotFound)?;
                let record = self.objects.get(idx).ok_or(InspectError::ObjectNotFound)?;
                let len = array_len(&record.body).ok_or(InspectError::NotAnArray)?;
                if index >= len {
                    return Err(InspectError::IndexOutOfBounds);
                }
                self.inspect_array_element(&record.body, index)
                    .ok_or(InspectError::IndexOutOfBounds)
            }
        }
    }

    /// Safely overwrites a primitive static field, instance field, or primitive array element.
    ///
    /// Rejects reference slots, stale/collected object IDs, out-of-bounds indices, and type mismatches.
    pub fn write_primitive(
        &mut self,
        address: WatchAddress,
        value: PrimitiveValue,
    ) -> Result<(), InspectError> {
        match address {
            WatchAddress::StaticField { field_index } => {
                let field = self
                    .program
                    .fields
                    .get(field_index)
                    .ok_or(InspectError::InvalidFieldIndex)?;
                if !field.is_static {
                    return Err(InspectError::NotStaticField);
                }
                let vm_value = primitive_to_field_value(field, value)?;
                let slot = self
                    .static_fields
                    .get_mut(field.slot)
                    .ok_or(InspectError::IndexOutOfBounds)?;
                *slot = vm_value;
                Ok(())
            }
            WatchAddress::InstanceField { object_id, slot } => {
                let idx = object_index(&self.objects, ObjectId(object_id))
                    .ok_or(InspectError::ObjectNotFound)?;
                let class = self
                    .objects
                    .get(idx)
                    .ok_or(InspectError::ObjectNotFound)?
                    .class;
                let field = self
                    .instance_field_program(class, slot)
                    .ok_or(InspectError::IndexOutOfBounds)?;
                let vm_value = primitive_to_field_value(field, value)?;
                let encoded = encode_field_value(field.value_type, vm_value)
                    .ok_or(InspectError::TypeMismatch)?;
                let record = self
                    .objects
                    .get_mut(idx)
                    .ok_or(InspectError::ObjectNotFound)?;
                let ObjectBody::Instance(slots) = &mut record.body else {
                    return Err(InspectError::NotAnInstance);
                };
                let target = slots.get_mut(slot).ok_or(InspectError::IndexOutOfBounds)?;
                *target = encoded;
                Ok(())
            }
            WatchAddress::ArrayElement { object_id, index } => {
                let idx = object_index(&self.objects, ObjectId(object_id))
                    .ok_or(InspectError::ObjectNotFound)?;
                let record = self
                    .objects
                    .get_mut(idx)
                    .ok_or(InspectError::ObjectNotFound)?;
                match &mut record.body {
                    ObjectBody::BooleanArray(arr) => {
                        let PrimitiveValue::Boolean(v) = value else {
                            return Err(InspectError::TypeMismatch);
                        };
                        let elem = arr.get_mut(index).ok_or(InspectError::IndexOutOfBounds)?;
                        *elem = v;
                        Ok(())
                    }
                    ObjectBody::ByteArray(arr) => {
                        let PrimitiveValue::Byte(v) = value else {
                            return Err(InspectError::TypeMismatch);
                        };
                        let elem = arr.get_mut(index).ok_or(InspectError::IndexOutOfBounds)?;
                        *elem = v;
                        Ok(())
                    }
                    ObjectBody::ShortArray(arr) => {
                        let PrimitiveValue::Short(v) = value else {
                            return Err(InspectError::TypeMismatch);
                        };
                        let elem = arr.get_mut(index).ok_or(InspectError::IndexOutOfBounds)?;
                        *elem = v;
                        Ok(())
                    }
                    ObjectBody::CharArray(arr) => {
                        let PrimitiveValue::Char(v) = value else {
                            return Err(InspectError::TypeMismatch);
                        };
                        let elem = arr.get_mut(index).ok_or(InspectError::IndexOutOfBounds)?;
                        *elem = v;
                        Ok(())
                    }
                    ObjectBody::IntArray(arr) => {
                        let PrimitiveValue::Int(v) = value else {
                            return Err(InspectError::TypeMismatch);
                        };
                        let elem = arr.get_mut(index).ok_or(InspectError::IndexOutOfBounds)?;
                        *elem = v;
                        Ok(())
                    }
                    ObjectBody::LongArray(arr) => {
                        let PrimitiveValue::Long(v) = value else {
                            return Err(InspectError::TypeMismatch);
                        };
                        let elem = arr.get_mut(index).ok_or(InspectError::IndexOutOfBounds)?;
                        *elem = v;
                        Ok(())
                    }
                    ObjectBody::FloatArray(arr) => {
                        let PrimitiveValue::FloatBits(bits) = value else {
                            return Err(InspectError::TypeMismatch);
                        };
                        let elem = arr.get_mut(index).ok_or(InspectError::IndexOutOfBounds)?;
                        *elem = bits;
                        Ok(())
                    }
                    ObjectBody::DoubleArray(arr) => {
                        let PrimitiveValue::DoubleBits(bits) = value else {
                            return Err(InspectError::TypeMismatch);
                        };
                        let elem = arr.get_mut(index).ok_or(InspectError::IndexOutOfBounds)?;
                        *elem = bits;
                        Ok(())
                    }
                    ObjectBody::ReferenceArray(_) => Err(InspectError::ReferenceWriteForbidden),
                    _ => Err(InspectError::NotAnArray),
                }
            }
        }
    }

    /// Scans static fields, instance fields, and primitive arrays in deterministic order
    /// for values matching `predicate`.
    pub fn scan_primitives(
        &self,
        query: PrimitiveScanQuery,
        predicate: impl Fn(PrimitiveValue) -> bool,
    ) -> Vec<PrimitiveScanHit> {
        if query.max_results == 0 {
            return Vec::new();
        }
        let env = &self.program.class_environment;
        let mut hits = Vec::new();

        if query.include_static_fields {
            for (field_index, field) in self.program.fields.iter().enumerate() {
                if hits.len() >= query.max_results {
                    return hits;
                }
                if !field.is_static || matches!(field.value_type, ValueType::Reference(_)) {
                    continue;
                }
                if query.guest_classes_only && env.is_bootstrap_class(field.owner) {
                    continue;
                }
                let Some(&raw) = self.static_fields.get(field.slot) else {
                    continue;
                };
                if let Some(prim) = decode_primitive_field(field.descriptor.as_slice(), raw) {
                    if predicate(prim) {
                        hits.push(PrimitiveScanHit {
                            address: WatchAddress::StaticField { field_index },
                            label: format!(
                                "{}.{}",
                                class_name_string(self, field.owner),
                                String::from_utf8_lossy(&field.name)
                            ),
                            value: prim,
                        });
                    }
                }
            }
        }

        if !query.include_instance_fields && !query.include_primitive_arrays {
            return hits;
        }

        for record in self.objects.iter() {
            if hits.len() >= query.max_results {
                return hits;
            }
            let oid = record.id.logical_id();
            match &record.body {
                ObjectBody::Instance(slots) if query.include_instance_fields => {
                    if query.guest_classes_only && env.is_bootstrap_class(record.class) {
                        continue;
                    }
                    let layout = env
                        .class(record.class)
                        .map(|info| info.instance_layout.as_slice())
                        .unwrap_or(&[]);
                    let cls = class_name_string(self, record.class);
                    for (slot, &raw) in slots.iter().enumerate() {
                        if hits.len() >= query.max_results {
                            return hits;
                        }
                        let Some(&field_idx) = layout.get(slot) else {
                            continue;
                        };
                        let Some(field) = self.program.fields.get(field_idx) else {
                            continue;
                        };
                        if matches!(field.value_type, ValueType::Reference(_)) {
                            continue;
                        }
                        let decoded = decode_field_value(field.value_type, raw);
                        if let Some(prim) =
                            decode_primitive_field(field.descriptor.as_slice(), decoded)
                        {
                            if predicate(prim) {
                                hits.push(PrimitiveScanHit {
                                    address: WatchAddress::InstanceField {
                                        object_id: oid,
                                        slot,
                                    },
                                    label: format!(
                                        "{cls}#{oid}.{}",
                                        String::from_utf8_lossy(&field.name)
                                    ),
                                    value: prim,
                                });
                            }
                        }
                    }
                }
                body if query.include_primitive_arrays => {
                    scan_primitive_array(oid, body, &predicate, query.max_results, &mut hits);
                }
                _ => {}
            }
        }
        hits
    }

    pub(super) fn instance_field_program(
        &self,
        class: ClassId,
        slot: usize,
    ) -> Option<&FieldProgram> {
        let field_idx = *self
            .program
            .class_environment
            .class(class)?
            .instance_layout
            .get(slot)?;
        self.program.fields.get(field_idx)
    }

    pub(super) fn inspect_field_value(&self, field: &FieldProgram, raw: Value) -> InspectedValue {
        if let Some(prim) = decode_primitive_field(field.descriptor.as_slice(), raw) {
            return InspectedValue::Primitive(prim);
        }
        self.inspect_untyped_value(raw)
    }

    pub(super) fn inspect_untyped_value(&self, raw: Value) -> InspectedValue {
        match raw {
            Value::Int(v) => InspectedValue::Primitive(PrimitiveValue::Int(v)),
            Value::Long(v) => InspectedValue::Primitive(PrimitiveValue::Long(v)),
            Value::Float(bits) => InspectedValue::Primitive(PrimitiveValue::FloatBits(bits)),
            Value::Double(bits) => InspectedValue::Primitive(PrimitiveValue::DoubleBits(bits)),
            Value::Null => InspectedValue::Null,
            Value::Object(id) | Value::UninitializedObject(id) => self.inspect_object_ref(id),
        }
    }

    pub(super) fn inspect_object_ref(&self, id: ObjectId) -> InspectedValue {
        if id.logical_id() == 0 {
            return InspectedValue::Null;
        }
        let Some(idx) = object_index(&self.objects, id) else {
            return InspectedValue::ObjectRef {
                object_id: id.logical_id(),
                class_name: "<collected>".to_owned(),
                summary: None,
            };
        };
        let Some(record) = self.objects.get(idx) else {
            return InspectedValue::Null;
        };
        let (_, summary) = describe_object_body(self.profile.as_ref(), record);
        InspectedValue::ObjectRef {
            object_id: id.logical_id(),
            class_name: class_name_string(self, record.class),
            summary: (!summary.is_empty()).then_some(summary),
        }
    }

    pub(super) fn inspect_array_element(
        &self,
        body: &ObjectBody,
        index: usize,
    ) -> Option<InspectedValue> {
        match body {
            ObjectBody::BooleanArray(a) => a
                .get(index)
                .map(|&v| InspectedValue::Primitive(PrimitiveValue::Boolean(v))),
            ObjectBody::ByteArray(a) => a
                .get(index)
                .map(|&v| InspectedValue::Primitive(PrimitiveValue::Byte(v))),
            ObjectBody::ShortArray(a) => a
                .get(index)
                .map(|&v| InspectedValue::Primitive(PrimitiveValue::Short(v))),
            ObjectBody::CharArray(a) => a
                .get(index)
                .map(|&v| InspectedValue::Primitive(PrimitiveValue::Char(v))),
            ObjectBody::IntArray(a) => a
                .get(index)
                .map(|&v| InspectedValue::Primitive(PrimitiveValue::Int(v))),
            ObjectBody::LongArray(a) => a
                .get(index)
                .map(|&v| InspectedValue::Primitive(PrimitiveValue::Long(v))),
            ObjectBody::FloatArray(a) => a
                .get(index)
                .map(|&v| InspectedValue::Primitive(PrimitiveValue::FloatBits(v))),
            ObjectBody::DoubleArray(a) => a
                .get(index)
                .map(|&v| InspectedValue::Primitive(PrimitiveValue::DoubleBits(v))),
            ObjectBody::ReferenceArray(a) => a.get(index).map(|&id| self.inspect_object_ref(id)),
            _ => None,
        }
    }
}

pub(super) fn scan_primitive_array(
    oid: u64,
    body: &ObjectBody,
    predicate: &impl Fn(PrimitiveValue) -> bool,
    max_results: usize,
    hits: &mut Vec<PrimitiveScanHit>,
) {
    macro_rules! scan_slice {
        ($slice:expr, $type_name:literal, $ctor:expr) => {
            for (index, &raw) in $slice.iter().enumerate() {
                if hits.len() >= max_results {
                    return;
                }
                let val = $ctor(raw);
                if predicate(val) {
                    hits.push(PrimitiveScanHit {
                        address: WatchAddress::ArrayElement {
                            object_id: oid,
                            index,
                        },
                        label: format!("{}#{oid}[{index}]", $type_name),
                        value: val,
                    });
                }
            }
        };
    }

    match body {
        ObjectBody::BooleanArray(a) => scan_slice!(a, "boolean[]", PrimitiveValue::Boolean),
        ObjectBody::ByteArray(a) => scan_slice!(a, "byte[]", PrimitiveValue::Byte),
        ObjectBody::ShortArray(a) => scan_slice!(a, "short[]", PrimitiveValue::Short),
        ObjectBody::CharArray(a) => scan_slice!(a, "char[]", PrimitiveValue::Char),
        ObjectBody::IntArray(a) => scan_slice!(a, "int[]", PrimitiveValue::Int),
        ObjectBody::LongArray(a) => scan_slice!(a, "long[]", PrimitiveValue::Long),
        ObjectBody::FloatArray(a) => scan_slice!(a, "float[]", PrimitiveValue::FloatBits),
        ObjectBody::DoubleArray(a) => scan_slice!(a, "double[]", PrimitiveValue::DoubleBits),
        _ => {}
    }
}
