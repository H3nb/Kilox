// SPDX-License-Identifier: MPL-2.0
//! Binary serialization and validation for VM `ClassId`, `Value`, `ObjectHeap`,
//! `ObjectBody` (CLDC variants + `ProfileHandle`), the profile arena block,
//! `UiState`, and `IntProgram::layout_digest`.

mod body;
mod class_id;

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;

use crate::execution::cldc::strings;
use crate::execution::vm::{
    heap, ExecutionError, IntProgram, MidletHeapLimits, ObjectBody, ObjectId, ObjectRecord,
    ProfileSnapshotSection, SnapshotStageContext, StagedProfileSnapshot, ThrowableTraceFrame,
    VmProfile, MAX_FRAMES,
};
use crate::snapshot::{Decoder, Encoder, SnapshotError};

use self::body::{read_object_body, write_object_body};
pub use self::class_id::{
    read_class_id, read_object_id_vec, read_opt_object_id, read_value, write_class_id,
    write_object_id_vec, write_opt_object_id, write_value,
};

pub const MAX_STORE_NAME_BYTES: usize = 256;
const MAX_RESOURCE_PATH_BYTES: usize = 4_096;
const MAX_THROWABLE_TRACE_FRAMES: usize = MAX_FRAMES + 16;
pub const MAX_UI_COLLECTION: usize = 4_096;

pub fn write_heap(
    enc: &mut Encoder<'_>,
    objects: &heap::ObjectHeap,
    program: &IntProgram,
) -> Result<(), SnapshotError> {
    enc.write_usize(objects.len())?;
    for record in objects.iter() {
        enc.write_var_u64(record.id.0)?;
        write_class_id(enc, record.class)?;
        enc.write_bool(record.construction_complete)?;
        match &record.throwable_trace {
            None => enc.write_usize(0)?,
            Some(trace) => {
                enc.write_usize(trace.len() + 1)?;
                for frame in trace.iter() {
                    enc.write_usize(frame.method_id)?;
                    enc.write_usize(frame.pc)?;
                }
            }
        }
        write_object_body(enc, record.class, &record.body, program)?;
    }
    Ok(())
}

pub struct RestoredHeap {
    pub heap: heap::ObjectHeap,
    pub profile: StagedProfileSnapshot,
    pub string_bytes: usize,
    pub image_bytes: usize,
    pub fixed_array_bytes: usize,
    pub user_instance_field_slots: usize,
}

pub fn read_heap<'a, F>(
    dec: &mut Decoder<'_>,
    program: &IntProgram,
    limits: MidletHeapLimits,
    next_object_id: u64,
    profile: &dyn VmProfile,
    mut read_resource: F,
) -> Result<RestoredHeap, SnapshotError>
where
    F: FnMut(&str, usize) -> Result<Option<Cow<'a, [u8]>>, ExecutionError>,
{
    let count = dec.read_usize(limits.object_records)?;
    let mut records = Vec::new();
    records
        .try_reserve_exact(count)
        .map_err(|_| SnapshotError::AllocationFailed)?;

    let mut prev_id = 0u64;
    let mut string_bytes = 0usize;
    let mut fixed_array_bytes = 0usize;
    let mut resource_cache: BTreeMap<String, Arc<Vec<u8>>> = BTreeMap::new();

    for _ in 0..count {
        let raw_id = dec.read_var_u64()?;
        if raw_id == 0 || raw_id <= prev_id || raw_id >= next_object_id {
            return Err(SnapshotError::InvalidState);
        }
        prev_id = raw_id;
        let id = ObjectId(raw_id);
        let class = read_class_id(dec, &program.class_environment)?;
        let info = program
            .class_environment
            .class(class)
            .ok_or(SnapshotError::InvalidState)?;
        let construction_complete = dec.read_bool()?;

        let trace_tag = dec.read_usize(MAX_THROWABLE_TRACE_FRAMES + 1)?;
        let throwable_trace = if trace_tag == 0 {
            None
        } else {
            let len = trace_tag - 1;
            let mut frames = Vec::new();
            frames
                .try_reserve_exact(len)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            for _ in 0..len {
                let method_id = dec.read_usize(program.methods.len())?;
                if method_id >= program.methods.len() {
                    return Err(SnapshotError::InvalidState);
                }
                let pc = dec.read_usize(program.methods[method_id].code_len)?;
                frames.push(ThrowableTraceFrame { method_id, pc });
            }
            Some(frames.into_boxed_slice())
        };

        let body = read_object_body(
            dec,
            class,
            &info.instance_layout,
            &program.fields,
            limits,
            &mut resource_cache,
            &mut read_resource,
        )?;

        let record = ObjectRecord {
            id,
            class,
            construction_complete,
            throwable_trace,
            body,
        };
        string_bytes = string_bytes
            .checked_add(record.string_bytes())
            .ok_or(SnapshotError::LimitExceeded)?;
        if string_bytes > strings::MAX_STRING_BYTES {
            return Err(SnapshotError::LimitExceeded);
        }
        fixed_array_bytes = fixed_array_bytes
            .checked_add(record.fixed_array_bytes())
            .ok_or(SnapshotError::LimitExceeded)?;
        if fixed_array_bytes > limits.array_bytes {
            return Err(SnapshotError::LimitExceeded);
        }
        records.push(record);
    }

    let profile = profile.stage_snapshot(
        dec,
        &SnapshotStageContext {
            section: ProfileSnapshotSection::Heap,
            records: &records,
            program,
            limits,
        },
    )?;
    let image_bytes = profile.image_bytes;
    if image_bytes > limits.image_bytes {
        return Err(SnapshotError::LimitExceeded);
    }
    let mut user_instance_field_slots = profile.instance_field_slots;
    for record in &records {
        if program.class_environment.is_bundle_class(record.class)
            && !matches!(record.body, ObjectBody::ProfileHandle { .. })
        {
            let slots = record
                .instance_fields()
                .ok_or(SnapshotError::InvalidState)?
                .len();
            user_instance_field_slots = user_instance_field_slots
                .checked_add(slots)
                .ok_or(SnapshotError::LimitExceeded)?;
        }
    }
    if limits
        .instance_field_slots
        .is_some_and(|limit| user_instance_field_slots > limit)
    {
        return Err(SnapshotError::LimitExceeded);
    }
    let heap = heap::ObjectHeap::from_vec(records);
    for record in heap.iter() {
        match &record.body {
            ObjectBody::Instance(fields) => {
                if let Some(info) = program.class_environment.class(record.class) {
                    for &slot in info.ref_slots.iter() {
                        let raw = fields[usize::from(slot)];
                        if raw != 0 && heap.index_of(ObjectId(raw)).is_none() {
                            return Err(SnapshotError::InvalidState);
                        }
                    }
                }
            }
            ObjectBody::ReferenceArray(values) => {
                for &id in values.iter() {
                    if id.0 != 0 && heap.index_of(id).is_none() {
                        return Err(SnapshotError::InvalidState);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(RestoredHeap {
        heap,
        profile,
        string_bytes,
        image_bytes,
        fixed_array_bytes,
        user_instance_field_slots,
    })
}
