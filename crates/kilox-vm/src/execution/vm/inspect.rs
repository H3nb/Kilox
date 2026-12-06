// SPDX-License-Identifier: GPL-3.0-only
//! Safe, deterministic heap inspection, primitive scanning, and typed primitive
//! editing for debuggers, Heap Explorers, and TAS RAM Watch tools.
//!
//! Editing is strictly limited to primitive slots (static fields, instance
//! fields, and primitive arrays) with full type, liveness, and bounds checks;
//! object references and GC invariants can never be corrupted.

use std::fmt;

use super::{
    object_index, ClassId, FieldProgram, IntMachine, ObjectBody, ObjectId, ObjectRecord,
    SchedulerMachine, Value, ValueType,
};

const MAX_STRING_PREVIEW_CHARS: usize = 48;

/// Stable logical address of a watchable or editable VM slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum WatchAddress {
    /// Index into the prepared program's field table (must be a static field).
    StaticField { field_index: usize },
    /// Live heap object logical ID and instance field slot index.
    InstanceField { object_id: u64, slot: usize },
    /// Live array object logical ID and element index.
    ArrayElement { object_id: u64, index: usize },
}

/// Typed primitive value exposed to RAM Watch, value scanners, and editors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PrimitiveValue {
    Boolean(bool),
    Byte(i8),
    Short(i16),
    Char(u16),
    Int(i32),
    Long(i64),
    /// IEEE 754 binary32 bits.
    FloatBits(u32),
    /// IEEE 754 binary64 bits.
    DoubleBits(u64),
}

impl PrimitiveValue {
    /// Returns the numeric value widened to `i64` for integer comparisons, or `None` for floats.
    pub fn as_i64(self) -> Option<i64> {
        match self {
            Self::Boolean(v) => Some(i64::from(v)),
            Self::Byte(v) => Some(i64::from(v)),
            Self::Short(v) => Some(i64::from(v)),
            Self::Char(v) => Some(i64::from(v)),
            Self::Int(v) => Some(i64::from(v)),
            Self::Long(v) => Some(v),
            Self::FloatBits(_) | Self::DoubleBits(_) => None,
        }
    }

    /// Returns the numeric value widened to `f64` for cross-type numeric comparisons.
    pub fn as_f64(self) -> f64 {
        match self {
            Self::Boolean(v) => f64::from(u8::from(v)),
            Self::Byte(v) => f64::from(v),
            Self::Short(v) => f64::from(v),
            Self::Char(v) => f64::from(v),
            Self::Int(v) => f64::from(v),
            Self::Long(v) => v as f64,
            Self::FloatBits(bits) => f64::from(f32::from_bits(bits)),
            Self::DoubleBits(bits) => f64::from_bits(bits),
        }
    }

    pub const fn type_label(self) -> &'static str {
        match self {
            Self::Boolean(_) => "boolean",
            Self::Byte(_) => "byte",
            Self::Short(_) => "short",
            Self::Char(_) => "char",
            Self::Int(_) => "int",
            Self::Long(_) => "long",
            Self::FloatBits(_) => "float",
            Self::DoubleBits(_) => "double",
        }
    }

    /// Formats the value in human-readable decimal form.
    pub fn format_decimal(self) -> String {
        match self {
            Self::Boolean(v) => v.to_string(),
            Self::Byte(v) => v.to_string(),
            Self::Short(v) => v.to_string(),
            Self::Char(v) => format!("{v} ('{}')", char::from_u32(u32::from(v)).unwrap_or('?')),
            Self::Int(v) => v.to_string(),
            Self::Long(v) => v.to_string(),
            Self::FloatBits(bits) => format!("{:.4}", f32::from_bits(bits)),
            Self::DoubleBits(bits) => format!("{:.4}", f64::from_bits(bits)),
        }
    }

    /// Formats the underlying integer or IEEE-754 bit pattern in hexadecimal.
    pub fn format_hex(self) -> String {
        match self {
            Self::Boolean(v) => format!("0x{:02X}", u8::from(v)),
            Self::Byte(v) => format!("0x{:02X}", v as u8),
            Self::Short(v) => format!("0x{:04X}", v as u16),
            Self::Char(v) => format!("0x{v:04X}"),
            Self::Int(v) => format!("0x{:08X}", v as u32),
            Self::Long(v) => format!("0x{:016X}", v as u64),
            Self::FloatBits(bits) => format!("0x{bits:08X}"),
            Self::DoubleBits(bits) => format!("0x{bits:016X}"),
        }
    }
}

/// Observed value of any static field, instance field, or array element.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum InspectedValue {
    Primitive(PrimitiveValue),
    Null,
    ObjectRef {
        object_id: u64,
        class_name: String,
        summary: Option<String>,
    },
}

/// Snapshot of one static field declaration and its current value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaticFieldEntry {
    pub field_index: usize,
    pub owner_class: String,
    pub name: String,
    pub descriptor: String,
    pub is_guest_class: bool,
    pub value: InspectedValue,
}

/// Classification of a live heap object for Heap Explorer listings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum HeapObjectKind {
    Instance { field_count: usize },
    PrimitiveArray { length: usize },
    ReferenceArray { length: usize },
    String { char_len: usize },
    Image { width: u32, height: u32 },
    NativeHandle,
}

/// Compact summary row for one live heap object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeapObjectSummary {
    pub object_id: u64,
    pub class_name: String,
    pub is_guest_class: bool,
    pub kind: HeapObjectKind,
    pub summary: String,
}

/// One instance field belonging to an inspected heap object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InspectedField {
    pub slot: usize,
    pub owner_class: String,
    pub name: String,
    pub descriptor: String,
    pub value: InspectedValue,
}

/// Detailed view of a single live heap object, including its fields or a bounded array slice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeapObjectDetail {
    pub object_id: u64,
    pub class_name: String,
    pub kind: HeapObjectKind,
    pub fields: Vec<InspectedField>,
    pub array_elements: Vec<(usize, InspectedValue)>,
    pub array_total_len: usize,
    pub string_value: Option<String>,
}

/// Scope and limits for a deterministic primitive scan across VM state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrimitiveScanQuery {
    pub include_static_fields: bool,
    pub include_instance_fields: bool,
    pub include_primitive_arrays: bool,
    pub guest_classes_only: bool,
    pub max_results: usize,
}

impl Default for PrimitiveScanQuery {
    fn default() -> Self {
        Self {
            include_static_fields: true,
            include_instance_fields: true,
            include_primitive_arrays: true,
            guest_classes_only: true,
            max_results: 20_000,
        }
    }
}

/// One candidate match produced by [`IntMachine::scan_primitives`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrimitiveScanHit {
    pub address: WatchAddress,
    pub label: String,
    pub value: PrimitiveValue,
}

/// Typed errors returned when reading or editing a watched VM slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum InspectError {
    InvalidFieldIndex,
    NotStaticField,
    ObjectNotFound,
    NotAnInstance,
    NotAnArray,
    IndexOutOfBounds,
    ReferenceWriteForbidden,
    TypeMismatch,
}

impl fmt::Display for InspectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Self::InvalidFieldIndex => "invalid field index",
            Self::NotStaticField => "field index does not refer to a static field",
            Self::ObjectNotFound => "object no longer exists (collected or invalid ID)",
            Self::NotAnInstance => "object is not a class instance",
            Self::NotAnArray => "object is not an array",
            Self::IndexOutOfBounds => "slot or array index is out of bounds",
            Self::ReferenceWriteForbidden => "overwriting object references is forbidden",
            Self::TypeMismatch => "primitive value type does not match target slot",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for InspectError {}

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
            let (kind, summary) = describe_object_body(record);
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
        let (kind, _) = describe_object_body(record);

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
                for (slot, &raw_value) in slots.iter().enumerate() {
                    if let Some(&field_idx) = layout.get(slot) {
                        if let Some(field) = self.program.fields.get(field_idx) {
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
                        value: self.inspect_untyped_value(raw_value),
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
                    Ok(self.inspect_field_value(field, raw))
                } else {
                    Ok(self.inspect_untyped_value(raw))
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
                let record = self
                    .objects
                    .get_mut(idx)
                    .ok_or(InspectError::ObjectNotFound)?;
                let ObjectBody::Instance(slots) = &mut record.body else {
                    return Err(InspectError::NotAnInstance);
                };
                let target = slots.get_mut(slot).ok_or(InspectError::IndexOutOfBounds)?;
                *target = vm_value;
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
                        if let Some(prim) = decode_primitive_field(field.descriptor.as_slice(), raw)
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

    fn instance_field_program(&self, class: ClassId, slot: usize) -> Option<&FieldProgram> {
        let field_idx = *self
            .program
            .class_environment
            .class(class)?
            .instance_layout
            .get(slot)?;
        self.program.fields.get(field_idx)
    }

    fn inspect_field_value(&self, field: &FieldProgram, raw: Value) -> InspectedValue {
        if let Some(prim) = decode_primitive_field(field.descriptor.as_slice(), raw) {
            return InspectedValue::Primitive(prim);
        }
        self.inspect_untyped_value(raw)
    }

    fn inspect_untyped_value(&self, raw: Value) -> InspectedValue {
        match raw {
            Value::Int(v) => InspectedValue::Primitive(PrimitiveValue::Int(v)),
            Value::Long(v) => InspectedValue::Primitive(PrimitiveValue::Long(v)),
            Value::Float(bits) => InspectedValue::Primitive(PrimitiveValue::FloatBits(bits)),
            Value::Double(bits) => InspectedValue::Primitive(PrimitiveValue::DoubleBits(bits)),
            Value::Null => InspectedValue::Null,
            Value::Object(id) | Value::UninitializedObject(id) => self.inspect_object_ref(id),
        }
    }

    fn inspect_object_ref(&self, id: ObjectId) -> InspectedValue {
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
        let (_, summary) = describe_object_body(record);
        InspectedValue::ObjectRef {
            object_id: id.logical_id(),
            class_name: class_name_string(self, record.class),
            summary: (!summary.is_empty()).then_some(summary),
        }
    }

    fn inspect_array_element(&self, body: &ObjectBody, index: usize) -> Option<InspectedValue> {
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

impl SchedulerMachine {
    pub fn inspect_static_fields(&self, guest_only: bool) -> Vec<StaticFieldEntry> {
        self.engine.inspect_static_fields(guest_only)
    }

    pub fn find_static_field_index(
        &self,
        owner_class: &str,
        name: &str,
        descriptor: &str,
    ) -> Option<usize> {
        self.engine
            .find_static_field_index(owner_class, name, descriptor)
    }

    pub fn inspect_heap_objects(
        &self,
        guest_only: bool,
        max_objects: usize,
    ) -> Vec<HeapObjectSummary> {
        self.engine.inspect_heap_objects(guest_only, max_objects)
    }

    pub fn inspect_object(
        &self,
        object_id: u64,
        array_offset: usize,
        array_limit: usize,
    ) -> Option<HeapObjectDetail> {
        self.engine
            .inspect_object(object_id, array_offset, array_limit)
    }

    pub fn read_watch_value(&self, address: WatchAddress) -> Result<InspectedValue, InspectError> {
        self.engine.read_watch_value(address)
    }

    pub fn write_primitive(
        &mut self,
        address: WatchAddress,
        value: PrimitiveValue,
    ) -> Result<(), InspectError> {
        self.engine.write_primitive(address, value)
    }

    pub fn scan_primitives(
        &self,
        query: PrimitiveScanQuery,
        predicate: impl Fn(PrimitiveValue) -> bool,
    ) -> Vec<PrimitiveScanHit> {
        self.engine.scan_primitives(query, predicate)
    }
}

fn class_name_string(machine: &IntMachine, class: ClassId) -> String {
    machine
        .program
        .class_environment
        .class(class)
        .map(|info| String::from_utf8_lossy(&info.name).into_owned())
        .unwrap_or_else(|| format!("<class:{class:?}>"))
}

fn decode_primitive_field(descriptor: &[u8], raw: Value) -> Option<PrimitiveValue> {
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

fn primitive_to_field_value(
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

fn array_len(body: &ObjectBody) -> Option<usize> {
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

fn describe_object_body(record: &ObjectRecord) -> (HeapObjectKind, String) {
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
        ObjectBody::Image(img) => {
            let (w, h) = img.surface().dimensions();
            (
                HeapObjectKind::Image {
                    width: w,
                    height: h,
                },
                format!("Image {w}x{h}"),
            )
        }
        ObjectBody::RecordStore { name, opens, .. } => (
            HeapObjectKind::NativeHandle,
            format!("RecordStore(\"{name}\", opens={opens})"),
        ),
        ObjectBody::Display { midlet } => (
            HeapObjectKind::NativeHandle,
            format!("Display(midlet=#{})", midlet.logical_id()),
        ),
        _ => (HeapObjectKind::NativeHandle, "native".to_owned()),
    }
}

fn scan_primitive_array(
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
