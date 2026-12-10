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
    /// The installed profile owns the payload identified by this tag and slot.
    ProfileHandle {
        tag: u16,
        slot: u32,
    },
}

pub(in crate::execution) fn user_instance_field_slots(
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
        // Image payloads now live in the profile arena; callers that need
        // accounted image bytes look them up by profile handle there.
        0
    }

    pub(in crate::execution) fn instance_fields(&self) -> Option<&[Value]> {
        match &self.body {
            ObjectBody::Instance(fields) => Some(fields),
            _ => None,
        }
    }

    pub(in crate::execution) fn instance_fields_mut(&mut self) -> Option<&mut [Value]> {
        match &mut self.body {
            ObjectBody::Instance(fields) => Some(fields),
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

    pub(in crate::execution) fn array_len(&self) -> Option<usize> {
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

impl IntMachine {
    pub(in crate::execution) fn profile_instance_fields(&self, id: ObjectId) -> Option<&[Value]> {
        match &heap_object(&self.objects, id)?.body {
            ObjectBody::Instance(fields) => Some(fields),
            ObjectBody::ProfileHandle { tag, slot } => {
                self.profile.handle_instance_fields(*tag, *slot)
            }
            _ => None,
        }
    }

    pub(in crate::execution) fn profile_instance_fields_mut(
        &mut self,
        id: ObjectId,
    ) -> Option<&mut [Value]> {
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
pub(in crate::execution) fn profile_handle(body: &ObjectBody) -> Option<(u16, u32)> {
    match body {
        ObjectBody::ProfileHandle { tag, slot } => Some((*tag, *slot)),
        _ => None,
    }
}
