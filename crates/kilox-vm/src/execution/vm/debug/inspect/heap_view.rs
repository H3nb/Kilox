// SPDX-License-Identifier: GPL-3.0-only
use super::super::*;

use super::format::{array_len, class_name_string, describe_object_body};
use super::types::*;

impl IntMachine {
    /// Lists all static fields in deterministic program order.
    pub fn inspect_static_fields(&self, guest_only: bool) -> Vec<StaticFieldEntry> {
        let env = &self.program.class_environment;
        let mut out = Vec::new();
        for (field_index, field) in self.program.fields.iter().enumerate() {
            if !field.is_static {
                continue;
            }
            let is_guest_class = !env.is_bootstrap_class(field.owner);
            if guest_only && !is_guest_class {
                continue;
            }
            let Some(&raw_value) = self.static_fields.get(field.slot) else {
                continue;
            };
            let owner_class = class_name_string(self, field.owner);
            out.push(StaticFieldEntry {
                field_index,
                owner_class,
                name: String::from_utf8_lossy(&field.name).into_owned(),
                descriptor: String::from_utf8_lossy(&field.descriptor).into_owned(),
                is_guest_class,
                value: self.inspect_field_value(field, raw_value),
            });
        }
        out
    }

    /// Finds the program `field_index` of a static field by owner class, name, and descriptor.
    pub fn find_static_field_index(
        &self,
        owner_class: &str,
        name: &str,
        descriptor: &str,
    ) -> Option<usize> {
        let owner_bytes = owner_class.as_bytes();
        let name_bytes = name.as_bytes();
        let desc_bytes = descriptor.as_bytes();
        let env = &self.program.class_environment;
        self.program.fields.iter().enumerate().find_map(|(idx, f)| {
            if !f.is_static
                || f.name.as_slice() != name_bytes
                || f.descriptor.as_slice() != desc_bytes
            {
                return None;
            }
            let class_bytes = env.class(f.owner).map(|c| c.name.as_slice())?;
            (class_bytes == owner_bytes).then_some(idx)
        })
    }

    /// Lists live heap objects in deterministic `ObjectId` order, capped at `max_objects`.
    pub fn inspect_heap_objects(
        &self,
        guest_only: bool,
        max_objects: usize,
    ) -> Vec<HeapObjectSummary> {
        if max_objects == 0 {
            return Vec::new();
        }
        let env = &self.program.class_environment;
        let mut out = Vec::new();
        for record in self.objects.iter() {
            if out.len() >= max_objects {
                break;
            }
            let is_guest_class = !env.is_bootstrap_class(record.class)
                || matches!(
                    record.body,
                    ObjectBody::IntArray(_)
                        | ObjectBody::ByteArray(_)
                        | ObjectBody::BooleanArray(_)
                        | ObjectBody::CharArray(_)
                        | ObjectBody::ShortArray(_)
                        | ObjectBody::LongArray(_)
                        | ObjectBody::FloatArray(_)
                        | ObjectBody::DoubleArray(_)
                        | ObjectBody::ReferenceArray(_)
                );
            if guest_only && !is_guest_class {
                continue;
            }
            let (kind, summary) = describe_object_body(self.profile.as_ref(), record);
            out.push(HeapObjectSummary {
                object_id: record.id.logical_id(),
                class_name: class_name_string(self, record.class),
                is_guest_class: !env.is_bootstrap_class(record.class),
                kind,
                summary,
            });
        }
        out
    }

    /// Inspects one live heap object by its logical ID, returning its fields or a bounded slice of array elements.
    pub fn inspect_object(
        &self,
        object_id: u64,
        array_offset: usize,
        array_limit: usize,
    ) -> Option<HeapObjectDetail> {
        let idx = object_index(&self.objects, ObjectId(object_id))?;
        let record = self.objects.get(idx)?;
        let class_name = class_name_string(self, record.class);
        let (kind, _) = describe_object_body(self.profile.as_ref(), record);

        let mut fields = Vec::new();
        let mut array_elements = Vec::new();
        let mut array_total_len = 0;
        let mut string_value = None;

        match &record.body {
            ObjectBody::Instance(slots) => {
                let layout = self
                    .program
                    .class_environment
                    .class(record.class)
                    .map(|info| info.instance_layout.as_slice())
                    .unwrap_or(&[]);
                for (slot, &raw_bits) in slots.iter().enumerate() {
                    if let Some(&field_idx) = layout.get(slot) {
                        if let Some(field) = self.program.fields.get(field_idx) {
                            let raw_value = decode_field_value(field.value_type, raw_bits);
                            fields.push(InspectedField {
                                slot,
                                owner_class: class_name_string(self, field.owner),
                                name: String::from_utf8_lossy(&field.name).into_owned(),
                                descriptor: String::from_utf8_lossy(&field.descriptor).into_owned(),
                                value: self.inspect_field_value(field, raw_value),
                            });
                            continue;
                        }
                    }
                    fields.push(InspectedField {
                        slot,
                        owner_class: class_name.clone(),
                        name: format!("slot_{slot}"),
                        descriptor: "?".to_owned(),
                        value: InspectedValue::Primitive(PrimitiveValue::Long(raw_bits as i64)),
                    });
                }
            }
            ObjectBody::String { value, .. } => {
                string_value = Some(String::from_utf16_lossy(value.as_units()));
            }
            _ => {
                array_total_len = array_len(&record.body).unwrap_or(0);
                let start = array_offset.min(array_total_len);
                let end = start.saturating_add(array_limit).min(array_total_len);
                for index in start..end {
                    if let Some(val) = self.inspect_array_element(&record.body, index) {
                        array_elements.push((index, val));
                    }
                }
            }
        }

        Some(HeapObjectDetail {
            object_id,
            class_name,
            kind,
            fields,
            array_elements,
            array_total_len,
            string_value,
        })
    }
}
