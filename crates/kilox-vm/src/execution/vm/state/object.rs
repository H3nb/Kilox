// SPDX-License-Identifier: GPL-3.0-only
use super::super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) struct ObjectRecord {
    pub(in crate::execution) id: ObjectId,
    pub(in crate::execution) class: ClassId,
    // No constructor remains active, and initialized guest references are usable.
    pub(in crate::execution) construction_complete: bool,
    pub(in crate::execution) throwable_trace: Option<Box<[ThrowableTraceFrame]>>,
    pub(in crate::execution) body: ObjectBody,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) enum GraphicsTarget {
    Image(ObjectId),
    Screen { canvas: ObjectId, lease: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) enum ObjectBody {
    Instance(Vec<Value>),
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
    Image(RasterImage),
    Display {
        midlet: ObjectId,
    },
    Form(form::FormState),
    Player(media::Player),
    RecordStore {
        name: String,
        opens: u32,
        listeners: Vec<ObjectId>,
    },
    Graphics {
        target: GraphicsTarget,
        state: GraphicsState,
        font: Option<ObjectId>,
    },
    Font(font::FontSpec),
}

pub(in crate::execution) fn user_instance_field_slots(objects: &[ObjectRecord]) -> Option<usize> {
    objects.iter().try_fold(0usize, |total, object| {
        if matches!(object.class, ClassId::User(_)) {
            total.checked_add(object.instance_fields()?.len())
        } else {
            Some(total)
        }
    })
}

pub(in crate::execution) fn distinct_objects_mut(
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

pub(in crate::execution) fn object_index(
    objects: &(impl super::heap::ObjectLookup + ?Sized),
    id: ObjectId,
) -> Option<usize> {
    objects.find_index(id)
}

pub(in crate::execution) fn heap_object(
    objects: &(impl super::heap::ObjectLookup + ?Sized),
    id: ObjectId,
) -> Option<&ObjectRecord> {
    objects.as_records().get(objects.find_index(id)?)
}

pub(in crate::execution) fn heap_object_mut(
    objects: &mut (impl super::heap::ObjectLookupMut + ?Sized),
    id: ObjectId,
) -> Option<&mut ObjectRecord> {
    let index = objects.find_index(id)?;
    objects.as_records_mut().get_mut(index)
}

impl ObjectRecord {
    pub(in crate::execution) fn string_bytes(&self) -> usize {
        match &self.body {
            ObjectBody::String { value, .. } => value.as_units().len() * 2,
            _ => 0,
        }
    }

    pub(in crate::execution) fn image_bytes(&self) -> usize {
        match &self.body {
            ObjectBody::Image(image) => image.surface().pixels().len() * 4,
            _ => 0,
        }
    }

    pub(in crate::execution) fn instance_fields(&self) -> Option<&[Value]> {
        match &self.body {
            ObjectBody::Instance(fields) => Some(fields),
            ObjectBody::Form(form) => Some(&form.fields),
            _ => None,
        }
    }

    pub(in crate::execution) fn instance_fields_mut(&mut self) -> Option<&mut [Value]> {
        match &mut self.body {
            ObjectBody::Instance(fields) => Some(fields),
            ObjectBody::Form(form) => Some(&mut form.fields),
            _ => None,
        }
    }

    #[cfg(test)]
    pub(in crate::execution) fn array_bytes(&self) -> Option<usize> {
        Some(self.fixed_array_bytes())
    }

    pub(in crate::execution) fn fixed_array_bytes(&self) -> usize {
        match &self.body {
            ObjectBody::Instance(_)
            | ObjectBody::PackageInput(_)
            | ObjectBody::String { .. }
            | ObjectBody::Image(_)
            | ObjectBody::Graphics { .. }
            | ObjectBody::Font(_)
            | ObjectBody::Display { .. }
            | ObjectBody::Form(_)
            | ObjectBody::Player(_)
            | ObjectBody::RecordStore { .. } => 0,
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

    pub(in crate::execution) fn array_len(&self) -> Option<usize> {
        match &self.body {
            ObjectBody::Instance(_)
            | ObjectBody::PackageInput(_)
            | ObjectBody::String { .. }
            | ObjectBody::Image(_)
            | ObjectBody::Graphics { .. }
            | ObjectBody::Font(_)
            | ObjectBody::Display { .. }
            | ObjectBody::Form(_)
            | ObjectBody::Player(_)
            | ObjectBody::RecordStore { .. } => None,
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
pub(in crate::execution) struct MonitorRecord {
    pub(in crate::execution) owner_thread: Option<u64>,
    pub(in crate::execution) reentry_count: u32,
    pub(in crate::execution) entry_queue: VecDeque<u64>,
}

pub(in crate::execution) const ACC_SYNCHRONIZED: u16 = 0x0020;

pub(in crate::execution) fn uses_implicit_monitor(method: &MethodProgram) -> bool {
    matches!(method.owner, ClassId::User(_)) && method.access_flags & ACC_SYNCHRONIZED != 0
}

pub(in crate::execution) fn resolve_instance_target(
    program: &IntProgram,
    site: &CallSiteProgram,
    receiver_class: ClassId,
) -> Option<usize> {
    site.target_for(receiver_class)
        .filter(|target| program.methods.get(*target).is_some())
}
