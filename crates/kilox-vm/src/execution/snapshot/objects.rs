// SPDX-License-Identifier: GPL-3.0-only
//! Binary serialization and validation for VM `ClassId`, `Value`, `ObjectHeap`,
//! `ObjectBody` (CLDC variants + `ProfileHandle`), the profile arena block,
//! `UiState`, and `IntProgram::layout_digest`.

mod arena;
mod body;
mod class_id;

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;

use kilox_host::audio::MAX_DECODED_AUDIO_BYTES;

use crate::execution::cldc::strings;
use crate::execution::vm::{
    heap, profile_handle, ExecutionError, IntProgram, MidletHeapLimits, MidpObjectArena,
    ObjectBody, ObjectId, ObjectRecord, ThrowableTraceFrame, MAX_FRAMES, TAG_DISPLAY, TAG_FONT,
    TAG_FORM, TAG_GRAPHICS, TAG_IMAGE, TAG_PLAYER, TAG_RECORD_STORE,
};
use crate::snapshot::{Decoder, Encoder, SnapshotError};

use self::arena::{read_profile_arena, write_profile_arena};
use self::body::{read_object_body, write_object_body};
pub(super) use self::class_id::{
    read_class_id, read_object_id_vec, read_opt_object_id, read_value, write_class_id,
    write_object_id_vec, write_opt_object_id, write_value,
};

const MAX_STORE_NAME_BYTES: usize = 256;
const MAX_RESOURCE_PATH_BYTES: usize = 4_096;
const MAX_THROWABLE_TRACE_FRAMES: usize = MAX_FRAMES + 16;
pub(super) const MAX_UI_COLLECTION: usize = 4_096;

pub(super) fn write_heap(
    enc: &mut Encoder<'_>,
    objects: &heap::ObjectHeap,
    arena: &MidpObjectArena,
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
        write_object_body(enc, &record.body)?;
    }
    write_profile_arena(enc, arena)?;
    Ok(())
}

pub(super) struct RestoredHeap {
    pub(super) heap: heap::ObjectHeap,
    pub(super) arena: MidpObjectArena,
    pub(super) string_bytes: usize,
    pub(super) image_bytes: usize,
    pub(super) fixed_array_bytes: usize,
    pub(super) player_objects: Vec<ObjectId>,
    pub(super) user_instance_field_slots: usize,
}

pub(super) fn read_heap<'a, F>(
    dec: &mut Decoder<'_>,
    program: &IntProgram,
    limits: MidletHeapLimits,
    next_object_id: u64,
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
    let mut image_bytes = 0usize;
    let mut fixed_array_bytes = 0usize;
    let mut audio_bytes = 0usize;
    let mut user_instance_field_slots = 0usize;
    let mut player_objects = Vec::new();
    let mut form_fields: BTreeMap<u32, usize> = BTreeMap::new();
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
            info.instance_layout.len(),
            limits,
            &mut resource_cache,
            &mut read_resource,
        )?;

        if let ObjectBody::ProfileHandle {
            tag: TAG_FORM,
            slot,
        } = body
        {
            form_fields
                .entry(slot)
                .or_insert(info.instance_layout.len());
        }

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

    let arena = read_profile_arena(dec, limits.object_records, &form_fields)?;
    // Every profile handle must reference exactly one occupied arena slot,
    // and every occupied slot must be referenced exactly once.
    let mut referenced: std::collections::BTreeSet<(u16, u32)> = std::collections::BTreeSet::new();
    for record in &records {
        if let Some((tag, slot)) = profile_handle(&record.body) {
            let occupied = match tag {
                TAG_IMAGE => arena.image(slot).is_some(),
                TAG_DISPLAY => arena.display(slot).is_some(),
                TAG_FORM => arena.form(slot).is_some(),
                TAG_PLAYER => arena.player(slot).is_some(),
                TAG_RECORD_STORE => arena.record_store(slot).is_some(),
                TAG_GRAPHICS => arena.graphics(slot).is_some(),
                TAG_FONT => arena.font(slot).is_some(),
                _ => false,
            };
            if !occupied || !referenced.insert((tag, slot)) {
                return Err(SnapshotError::InvalidState);
            }
        }
    }
    macro_rules! check_orphans {
        ($slab:expr, $tag:expr) => {
            for (slot, entry) in $slab.iter().enumerate() {
                if entry.is_some() && !referenced.contains(&($tag, slot as u32)) {
                    return Err(SnapshotError::InvalidState);
                }
            }
        };
    }
    check_orphans!(arena.images(), TAG_IMAGE);
    check_orphans!(arena.displays(), TAG_DISPLAY);
    check_orphans!(arena.forms(), TAG_FORM);
    check_orphans!(arena.players(), TAG_PLAYER);
    check_orphans!(arena.record_stores(), TAG_RECORD_STORE);
    check_orphans!(arena.graphics_slab(), TAG_GRAPHICS);
    check_orphans!(arena.fonts(), TAG_FONT);

    // Derived heap accounting is computed from the restored arena payloads
    // in heap order, matching the live machine's incremental accounting.
    for record in &records {
        if program.class_environment.is_bundle_class(record.class) {
            let slots = match &record.body {
                ObjectBody::Instance(fields) => fields.len(),
                ObjectBody::ProfileHandle {
                    tag: TAG_FORM,
                    slot,
                } => arena
                    .form(*slot)
                    .map(|form| form.fields.len())
                    .ok_or(SnapshotError::InvalidState)?,
                _ => return Err(SnapshotError::InvalidState),
            };
            user_instance_field_slots = user_instance_field_slots
                .checked_add(slots)
                .ok_or(SnapshotError::LimitExceeded)?;
            if let Some(limit) = limits.instance_field_slots {
                if user_instance_field_slots > limit {
                    return Err(SnapshotError::LimitExceeded);
                }
            }
        }
        if let ObjectBody::ProfileHandle {
            tag: TAG_PLAYER,
            slot,
        } = record.body
        {
            let player = arena.player(slot).ok_or(SnapshotError::InvalidState)?;
            if let Some(clip) = &player.clip {
                audio_bytes = audio_bytes
                    .checked_add(clip.audio_bytes())
                    .ok_or(SnapshotError::LimitExceeded)?;
                if audio_bytes > MAX_DECODED_AUDIO_BYTES {
                    return Err(SnapshotError::LimitExceeded);
                }
            }
            player_objects
                .try_reserve(1)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            player_objects.push(record.id);
        }
        let record_image_bytes = match profile_handle(&record.body) {
            Some((tag, slot)) => arena.memory_bytes(tag, slot),
            None => record.image_bytes(),
        };
        image_bytes = image_bytes
            .checked_add(record_image_bytes)
            .ok_or(SnapshotError::LimitExceeded)?;
        if image_bytes > limits.image_bytes {
            return Err(SnapshotError::LimitExceeded);
        }
    }

    Ok(RestoredHeap {
        heap: heap::ObjectHeap::from_vec(records),
        arena,
        string_bytes,
        image_bytes,
        fixed_array_bytes,
        player_objects,
        user_instance_field_slots,
    })
}
