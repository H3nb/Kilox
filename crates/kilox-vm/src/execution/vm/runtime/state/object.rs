// SPDX-License-Identifier: GPL-3.0-only
use super::super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectRecord {
    pub id: ObjectId,
    pub class: ClassId,
    // No constructor remains active, and initialized guest references are usable.
    pub construction_complete: bool,
    pub throwable_trace: Option<Box<[ThrowableTraceFrame]>>,
    pub body: ObjectBody,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GraphicsTarget {
    Image(ObjectId),
    Screen { canvas: ObjectId, lease: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum FieldStorageKind {
    Int = 0,
    Float = 1,
    Long = 2,
    Double = 3,
    Reference = 4,
}

impl FieldStorageKind {
    #[inline(always)]
    pub const fn from_value_type(ty: ValueType) -> Self {
        match ty {
            ValueType::Int => Self::Int,
            ValueType::Float => Self::Float,
            ValueType::Long => Self::Long,
            ValueType::Double => Self::Double,
            ValueType::Reference(_) => Self::Reference,
        }
    }
}

#[inline(always)]
pub const fn encode_int_field(value: i32) -> u64 {
    value as u32 as u64
}

#[inline(always)]
pub const fn decode_int_field(raw: u64) -> i32 {
    raw as u32 as i32
}

#[inline(always)]
pub const fn encode_float_field(bits: u32) -> u64 {
    bits as u64
}

#[inline(always)]
pub const fn decode_float_field(raw: u64) -> u32 {
    raw as u32
}

#[inline(always)]
pub const fn encode_long_field(value: i64) -> u64 {
    value as u64
}

#[inline(always)]
pub const fn decode_long_field(raw: u64) -> i64 {
    raw as i64
}

#[inline(always)]
pub const fn encode_double_field(bits: u64) -> u64 {
    bits
}

#[inline(always)]
pub const fn decode_double_field(raw: u64) -> u64 {
    raw
}

#[inline(always)]
pub const fn encode_ref_field(id: Option<ObjectId>) -> u64 {
    match id {
        Some(id) => id.0,
        None => 0,
    }
}

#[inline(always)]
pub const fn decode_ref_field(raw: u64) -> Option<ObjectId> {
    if raw == 0 {
        None
    } else {
        Some(ObjectId(raw))
    }
}

#[inline(always)]
pub const fn decode_ref_value(raw: u64) -> Value {
    if raw == 0 {
        Value::Null
    } else {
        Value::Object(ObjectId(raw))
    }
}

#[inline(always)]
pub const fn encode_ref_value(value: Value) -> Option<u64> {
    match value {
        Value::Null => Some(0),
        Value::Object(id) if id.0 != 0 => Some(id.0),
        _ => None,
    }
}

#[inline(always)]
pub const fn decode_field_kind(kind: FieldStorageKind, raw: u64) -> Value {
    match kind {
        FieldStorageKind::Int => Value::Int(decode_int_field(raw)),
        FieldStorageKind::Float => Value::Float(decode_float_field(raw)),
        FieldStorageKind::Long => Value::Long(decode_long_field(raw)),
        FieldStorageKind::Double => Value::Double(decode_double_field(raw)),
        FieldStorageKind::Reference => decode_ref_value(raw),
    }
}

#[inline(always)]
pub const fn decode_field_value(ty: ValueType, raw: u64) -> Value {
    decode_field_kind(FieldStorageKind::from_value_type(ty), raw)
}

#[inline(always)]
pub const fn encode_field_value(ty: ValueType, value: Value) -> Option<u64> {
    match (ty, value) {
        (ValueType::Int, Value::Int(v)) => Some(encode_int_field(v)),
        (ValueType::Float, Value::Float(bits)) => Some(encode_float_field(bits)),
        (ValueType::Long, Value::Long(v)) => Some(encode_long_field(v)),
        (ValueType::Double, Value::Double(bits)) => Some(encode_double_field(bits)),
        (ValueType::Reference(_), Value::Null) => Some(0),
        (ValueType::Reference(_), Value::Object(id)) if id.0 != 0 => Some(id.0),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObjectBody {
    Instance(Box<[u64]>),
    PackageInput(package_input::State),
    IntArray(Box<[i32]>),
    ByteArray(Box<[i8]>),
    BooleanArray(Box<[bool]>),
    CharArray(Box<[u16]>),
    ShortArray(Box<[i16]>),
    LongArray(Box<[i64]>),
    FloatArray(Box<[u32]>),
    DoubleArray(Box<[u64]>),
    // Zero is the reserved null ObjectId; all live guest identities are nonzero.
    ReferenceArray(Box<[ObjectId]>),
    String {
        value: JavaString,
        interned: bool,
    },
    /// The installed profile owns the payload identified by this tag and slot.
    ProfileHandle {
        tag: u16,
        slot: u32,
    },
}

pub fn user_instance_field_slots(
    objects: &[ObjectRecord],
    profile: &dyn VmProfile,
    environment: &ClassEnvironment,
) -> Option<usize> {
    objects.iter().try_fold(0usize, |total, object| {
        if environment.is_bundle_class(object.class) {
            let len = match &object.body {
                ObjectBody::Instance(fields) => fields.len(),
                ObjectBody::ProfileHandle { tag, slot } => {
                    profile.handle_instance_fields(*tag, *slot)?.len()
                }
                _ => return None,
            };
            total.checked_add(len)
        } else {
            Some(total)
        }
    })
}

pub fn distinct_objects_mut(
    objects: &mut [ObjectRecord],
    first: usize,
    second: usize,
) -> (&mut ObjectRecord, &mut ObjectRecord) {
    assert_ne!(first, second, "distinct validated heap object kinds");
    if first < second {
        let (before, after) = objects.split_at_mut(second);
        (&mut before[first], &mut after[0])
    } else {
        let (before, after) = objects.split_at_mut(first);
        (&mut after[0], &mut before[second])
    }
}

pub fn object_index(
    objects: &(impl super::heap::ObjectLookup + ?Sized),
    id: ObjectId,
) -> Option<usize> {
    objects.find_index(id)
}

pub fn heap_object(
    objects: &(impl super::heap::ObjectLookup + ?Sized),
    id: ObjectId,
) -> Option<&ObjectRecord> {
    objects.as_records().get(objects.find_index(id)?)
}

pub fn heap_object_mut(
    objects: &mut (impl super::heap::ObjectLookupMut + ?Sized),
    id: ObjectId,
) -> Option<&mut ObjectRecord> {
    let index = objects.find_index(id)?;
    objects.as_records_mut().get_mut(index)
}

impl ObjectRecord {
    pub fn string_bytes(&self) -> usize {
        match &self.body {
            ObjectBody::String { value, .. } => value.as_units().len() * 2,
            _ => 0,
        }
    }

    pub fn image_bytes(&self) -> usize {
        // Image payloads now live in the profile arena; callers that need
        // accounted image bytes look them up by profile handle there.
        0
    }

    pub fn instance_fields(&self) -> Option<&[u64]> {
        match &self.body {
            ObjectBody::Instance(fields) => Some(fields),
            _ => None,
        }
    }

    pub fn instance_fields_mut(&mut self) -> Option<&mut [u64]> {
        match &mut self.body {
            ObjectBody::Instance(fields) => Some(fields),
            _ => None,
        }
    }

    #[inline(always)]
    pub fn instance_int(&self, slot: usize) -> Option<i32> {
        self.instance_fields()?
            .get(slot)
            .copied()
            .map(decode_int_field)
    }

    #[inline(always)]
    pub fn set_instance_int(&mut self, slot: usize, value: i32) -> bool {
        if let Some(cell) = self
            .instance_fields_mut()
            .and_then(|fields| fields.get_mut(slot))
        {
            *cell = encode_int_field(value);
            true
        } else {
            false
        }
    }

    #[inline(always)]
    pub fn instance_long(&self, slot: usize) -> Option<i64> {
        self.instance_fields()?
            .get(slot)
            .copied()
            .map(decode_long_field)
    }

    #[inline(always)]
    pub fn set_instance_long(&mut self, slot: usize, value: i64) -> bool {
        if let Some(cell) = self
            .instance_fields_mut()
            .and_then(|fields| fields.get_mut(slot))
        {
            *cell = encode_long_field(value);
            true
        } else {
            false
        }
    }

    #[inline(always)]
    pub fn instance_ref(&self, slot: usize) -> Option<Option<ObjectId>> {
        self.instance_fields()?
            .get(slot)
            .copied()
            .map(decode_ref_field)
    }

    #[inline(always)]
    pub fn instance_object(&self, slot: usize) -> Option<ObjectId> {
        self.instance_ref(slot).flatten()
    }

    #[inline(always)]
    pub fn set_instance_ref(&mut self, slot: usize, id: Option<ObjectId>) -> bool {
        if let Some(cell) = self
            .instance_fields_mut()
            .and_then(|fields| fields.get_mut(slot))
        {
            *cell = encode_ref_field(id);
            true
        } else {
            false
        }
    }

    #[inline(always)]
    pub fn instance_value(&self, slot: usize, ty: ValueType) -> Option<Value> {
        self.instance_fields()?
            .get(slot)
            .copied()
            .map(|raw| decode_field_value(ty, raw))
    }

    #[inline(always)]
    pub fn set_instance_value(&mut self, slot: usize, ty: ValueType, value: Value) -> bool {
        let Some(encoded) = encode_field_value(ty, value) else {
            return false;
        };
        if let Some(cell) = self
            .instance_fields_mut()
            .and_then(|fields| fields.get_mut(slot))
        {
            *cell = encoded;
            true
        } else {
            false
        }
    }

    #[cfg(test)]
    pub fn array_bytes(&self) -> Option<usize> {
        Some(self.fixed_array_bytes())
    }

    pub fn fixed_array_bytes(&self) -> usize {
        match &self.body {
            ObjectBody::Instance(_)
            | ObjectBody::PackageInput(_)
            | ObjectBody::String { .. }
            | ObjectBody::ProfileHandle { .. } => 0,
            ObjectBody::IntArray(values) => values.len() * 4,
            ObjectBody::ByteArray(values) => values.len(),
            ObjectBody::BooleanArray(values) => values.len(),
            ObjectBody::CharArray(values) => values.len() * 2,
            ObjectBody::ShortArray(values) => values.len() * 2,
            ObjectBody::LongArray(values) => values.len() * 8,
            ObjectBody::FloatArray(values) => values.len() * 4,
            ObjectBody::DoubleArray(values) => values.len() * 8,
            ObjectBody::ReferenceArray(values) => values.len() * 8,
        }
    }

    pub fn array_len(&self) -> Option<usize> {
        match &self.body {
            ObjectBody::Instance(_)
            | ObjectBody::PackageInput(_)
            | ObjectBody::String { .. }
            | ObjectBody::ProfileHandle { .. } => None,
            ObjectBody::IntArray(values) => Some(values.len()),
            ObjectBody::ByteArray(values) => Some(values.len()),
            ObjectBody::BooleanArray(values) => Some(values.len()),
            ObjectBody::CharArray(values) => Some(values.len()),
            ObjectBody::ShortArray(values) => Some(values.len()),
            ObjectBody::LongArray(values) => Some(values.len()),
            ObjectBody::FloatArray(values) => Some(values.len()),
            ObjectBody::DoubleArray(values) => Some(values.len()),
            ObjectBody::ReferenceArray(values) => Some(values.len()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorRecord {
    pub owner_thread: Option<u64>,
    pub reentry_count: u32,
    pub entry_queue: VecDeque<u64>,
}

pub const ACC_SYNCHRONIZED: u16 = 0x0020;

pub fn uses_implicit_monitor(method: &MethodProgram) -> bool {
    matches!(method.owner, ClassId::User(_)) && method.access_flags & ACC_SYNCHRONIZED != 0
}

pub fn resolve_instance_target(
    program: &IntProgram,
    site: &CallSiteProgram,
    receiver_class: ClassId,
) -> Option<usize> {
    site.target_for_assignable(receiver_class)
        .filter(|target| program.methods.get(*target).is_some())
}

impl IntMachine {
    pub fn profile_instance_fields(&self, id: ObjectId) -> Option<&[u64]> {
        match &heap_object(&self.objects, id)?.body {
            ObjectBody::Instance(fields) => Some(fields),
            ObjectBody::ProfileHandle { tag, slot } => {
                self.profile.handle_instance_fields(*tag, *slot)
            }
            _ => None,
        }
    }

    pub fn profile_instance_fields_mut(&mut self, id: ObjectId) -> Option<&mut [u64]> {
        match &mut heap_object_mut(&mut self.objects, id)?.body {
            ObjectBody::Instance(fields) => Some(fields),
            ObjectBody::ProfileHandle { tag, slot } => {
                self.profile.handle_instance_fields_mut(*tag, *slot)
            }
            _ => None,
        }
    }
}

/// Extracts the `(tag, slot)` of a profile-backed record body, if any.
pub fn profile_handle(body: &ObjectBody) -> Option<(u16, u32)> {
    match body {
        ObjectBody::ProfileHandle { tag, slot } => Some((*tag, *slot)),
        _ => None,
    }
}
