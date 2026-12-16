// SPDX-License-Identifier: GPL-3.0-only

use super::{MidpObjectArena, MidpProfileState, UiState};
use crate::profile::codec::{
    read_profile_arena, read_ui_state, write_profile_arena, write_ui_state,
};
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::{
    heap::ObjectHeap, profile_handle, ObjectBody, ObjectId, ProfileSnapshotSection,
    SchedulerMachine, SnapshotEncodeContext, SnapshotStageContext, StagedProfileSnapshot,
    TAG_DISPLAY, TAG_FONT, TAG_FORM, TAG_GRAPHICS, TAG_IMAGE, TAG_PLAYER, TAG_RECORD_STORE,
};
use crate::snapshot::{Decoder, Encoder, SnapshotError};
use kilox_host::audio::MAX_DECODED_AUDIO_BYTES;

struct ArenaSnapshot {
    arena: MidpObjectArena,
    player_objects: Vec<ObjectId>,
}

pub(super) fn prepare(machine: &mut SchedulerMachine) -> Result<(), SnapshotError> {
    if machine
        .engine
        .profile
        .midp()
        .and_then(|state| state.m3g_runtime.as_ref())
        .is_some_and(|runtime| runtime.has_bound_target())
    {
        return Err(SnapshotError::UnresolvedRenderPass);
    }
    machine.sync_ui_surface()?;
    if machine
        .engine
        .profile
        .ui()
        .is_some_and(|ui| ui.raster.published_gpu && ui.is_painting())
    {
        let _ = machine.read_presented_ui_surface()?;
    }
    Ok(())
}

pub(super) fn encode(
    state: &MidpProfileState,
    enc: &mut Encoder<'_>,
    ctx: &SnapshotEncodeContext<'_>,
) -> Result<(), SnapshotError> {
    match ctx.section {
        ProfileSnapshotSection::Heap => {
            let mut form_classes = std::collections::BTreeMap::new();
            for record in ctx.records {
                if let ObjectBody::ProfileHandle {
                    tag: TAG_FORM,
                    slot,
                } = record.body
                {
                    form_classes.entry(slot).or_insert(record.class);
                }
            }
            write_profile_arena(enc, &state.arena, &form_classes, ctx.program)
        }
        ProfileSnapshotSection::Runtime => {
            enc.write_bool(state.ui.is_some())?;
            if let Some(ui) = state.ui.as_ref() {
                write_ui_state(enc, ui)?;
            }
            Ok(())
        }
    }
}

pub(super) fn stage(
    state: &MidpProfileState,
    dec: &mut Decoder<'_>,
    ctx: &SnapshotStageContext<'_>,
) -> Result<StagedProfileSnapshot, SnapshotError> {
    match ctx.section {
        ProfileSnapshotSection::Heap => stage_heap(dec, ctx),
        ProfileSnapshotSection::Runtime => {
            let ui = match (dec.read_bool()?, state.ui.as_ref()) {
                (false, None) => None,
                (true, Some(existing)) => Some(read_ui_state(dec, existing.screen.dimensions())?),
                _ => return Err(SnapshotError::ProgramMismatch),
            };
            Ok(StagedProfileSnapshot {
                state: ui.map(|ui| -> Box<dyn std::any::Any + Send> { Box::new(ui) }),
                ..StagedProfileSnapshot::default()
            })
        }
    }
}

pub(super) fn commit(
    state: &mut MidpProfileState,
    heap: StagedProfileSnapshot,
    runtime: StagedProfileSnapshot,
    objects: &ObjectHeap,
) {
    if let Some(heap) = heap
        .state
        .and_then(|heap| heap.downcast::<ArenaSnapshot>().ok())
    {
        state.arena = heap.arena;
        state.player_objects = heap.player_objects;
        state.ui = runtime
            .state
            .and_then(|ui| ui.downcast::<UiState>().ok())
            .map(|ui| ui.with_rebuilt_forms(objects));
        if let Some(m3g) = state.m3g_runtime.as_mut() {
            m3g.clear_bound_target();
        }
        if let Some(renderer) = state.renderer_3d.as_mut() {
            renderer.invalidate_caches();
        }
        state.perf_stats = super::MidpPerfStats::default();
    }
}

fn stage_heap(
    dec: &mut Decoder<'_>,
    ctx: &SnapshotStageContext<'_>,
) -> Result<StagedProfileSnapshot, SnapshotError> {
    let records = ctx.records;
    let limits = ctx.limits;
    let program = ctx.program;
    let mut form_classes = std::collections::BTreeMap::new();
    for record in records {
        if let ObjectBody::ProfileHandle {
            tag: TAG_FORM,
            slot,
        } = record.body
        {
            if program.class_environment.class(record.class).is_none() {
                return Err(SnapshotError::InvalidState);
            }
            form_classes.entry(slot).or_insert(record.class);
        }
    }
    let arena = read_profile_arena(dec, limits.object_records, &form_classes, program)?;
    // Every profile handle must reference exactly one occupied arena slot,
    // and every occupied slot must be referenced exactly once.
    let mut referenced: std::collections::BTreeSet<(u16, u32)> = std::collections::BTreeSet::new();
    for record in records {
        if let Some((tag, slot)) = profile_handle(&record.body) {
            let occupied = match tag {
                TAG_IMAGE => arena.image(slot).is_some(),
                TAG_DISPLAY => arena.display(slot).is_some(),
                TAG_FORM => arena.form(slot).is_some(),
                TAG_PLAYER => arena.player(slot).is_some(),
                TAG_RECORD_STORE => arena.record_store(slot).is_some(),
                TAG_GRAPHICS => arena.graphics(slot).is_some(),
                TAG_FONT => arena.font(slot).is_some(),
                _ => return Err(SnapshotError::CorruptData),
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

    let mut image_bytes = 0usize;
    let mut audio_bytes = 0usize;
    let mut user_instance_field_slots = 0usize;
    let mut player_objects = Vec::new();
    // Derived heap accounting is computed from the restored arena payloads
    // in heap order, matching the live machine's incremental accounting.
    for record in records {
        if program.class_environment.is_bundle_class(record.class) {
            let slots = match &record.body {
                ObjectBody::ProfileHandle {
                    tag: TAG_FORM,
                    slot,
                } => arena
                    .form(*slot)
                    .ok_or(SnapshotError::InvalidState)?
                    .fields
                    .len(),
                ObjectBody::ProfileHandle { .. } => return Err(SnapshotError::InvalidState),
                _ => 0,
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

    Ok(StagedProfileSnapshot {
        state: Some(Box::new(ArenaSnapshot {
            arena,
            player_objects,
        })),
        image_bytes,
        instance_field_slots: user_instance_field_slots,
    })
}
