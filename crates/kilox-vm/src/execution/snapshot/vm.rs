// SPDX-License-Identifier: GPL-3.0-only
//! VM-level snapshot serialization, validation, and atomic staged restore for
//! [`SchedulerMachine`] and [`IntMachine`](crate::execution::IntMachine).

mod stage;
mod vm_wire;

use std::borrow::Cow;
use std::collections::{BTreeMap, VecDeque};

use super::objects::{write_class_id, write_heap, write_opt_object_id, write_value, RestoredHeap};
use super::ui::write_ui_state;
use crate::execution::midp_ui::ui;
use crate::execution::natives;
use crate::execution::vm::{
    class_init, next_host_object_scope, ExecutionError, HostBindingState, IntFrame, MachineOutcome,
    MonitorRecord, ObjectId, SchedulerBlock, SchedulerContext, SchedulerFailure, SchedulerMachine,
    Value,
};
use crate::snapshot::{
    Decoder, Encoder, SnapshotError, SNAPSHOT_SCHEMA_VERSION, VM_SNAPSHOT_MAGIC,
};

pub use self::vm_wire::{
    read_activation_error, read_object_id, read_scheduler_failure_unchecked,
    write_activation_error, write_object_id, write_scheduler_failure,
};
use self::vm_wire::{
    write_class_init_status, write_frames, write_machine_outcome, write_scheduler_block,
    write_terminal_outcome,
};

/// Validated VM state ready for atomic installation into [`SchedulerMachine`].
///
/// Produced by [`SchedulerMachine::stage_snapshot_payload`] and applied via
/// [`SchedulerMachine::commit_staged_snapshot`] after outer session checks
/// (such as durable RMS persistence) succeed.
pub struct StagedSchedulerSnapshot {
    frames: Vec<IntFrame>,
    heap: RestoredHeap,
    literal_string_ids: Vec<Option<ObjectId>>,
    out_of_memory: Option<ObjectId>,
    next_object_id: u64,
    static_fields: Vec<Value>,
    class_initialization: class_init::States,
    user_class_initialized: Vec<bool>,
    has_pending_class_init: bool,
    has_erroneous_class_init: bool,
    outcome: MachineOutcome,
    next_request_sequence: u64,
    host_binding: HostBindingState,
    ui: Option<ui::UiState>,
    gc_collections: u64,
    gc_reclaimed_objects: u64,
    contexts: Vec<SchedulerContext>,
    monitors: Vec<Option<MonitorRecord>>,
    active_monitors: Vec<usize>,
    has_class_init_waiters: bool,
    ready: VecDeque<u64>,
    selected: Option<u64>,
    quantum: u8,
    remaining_quantum: u8,
    priority_skips: BTreeMap<u64, u16>,
    next_thread_id: u64,
    next_timer_sequence: u64,
    ui_foreground_override: Option<bool>,
    failure: Option<SchedulerFailure>,
    executed_steps: u64,
}

impl SchedulerMachine {
    /// Deterministic structural SHA-256 digest of the prepared program layout.
    pub fn program_layout_digest(&self) -> [u8; 32] {
        self.engine.program.layout_digest()
    }

    /// Captures a standalone binary VM snapshot with magic, schema version,
    /// program layout digest, and trailing IEEE CRC-32.
    pub fn save_snapshot(&mut self) -> Result<Vec<u8>, SnapshotError> {
        let mut out = Vec::new();
        self.save_snapshot_into(&mut out)?;
        Ok(out)
    }

    /// Captures a standalone binary VM snapshot into a caller-reusable buffer.
    pub fn save_snapshot_into(&mut self, out: &mut Vec<u8>) -> Result<(), SnapshotError> {
        out.clear();
        let digest = self.program_layout_digest();
        let mut enc = Encoder::new(out);
        enc.write_bytes(&VM_SNAPSHOT_MAGIC)?;
        enc.write_u32(SNAPSHOT_SCHEMA_VERSION)?;
        enc.write_bytes(&digest)?;
        self.save_snapshot_payload(&mut enc)?;
        enc.finish_crc32()?;
        Ok(())
    }

    /// Restores a standalone binary VM snapshot atomically (without package resources).
    pub fn restore_snapshot(&mut self, bytes: &[u8]) -> Result<(), SnapshotError> {
        self.restore_snapshot_with_resources(bytes, |_, _| Ok(None))
    }

    /// Restores a standalone binary VM snapshot atomically, reopening any
    /// `PackageInputStream` entries via `read_resource`.
    pub fn restore_snapshot_with_resources<'a, F>(
        &mut self,
        bytes: &[u8],
        read_resource: F,
    ) -> Result<(), SnapshotError>
    where
        F: FnMut(&str, usize) -> Result<Option<Cow<'a, [u8]>>, ExecutionError>,
    {
        let mut dec = Decoder::new_checked_crc32(bytes)?;
        let magic = dec.read_array::<8>()?;
        if magic != VM_SNAPSHOT_MAGIC {
            return Err(SnapshotError::InvalidMagic);
        }
        let version = dec.read_u32()?;
        if version != SNAPSHOT_SCHEMA_VERSION {
            return Err(SnapshotError::UnsupportedVersion {
                found: version,
                expected: SNAPSHOT_SCHEMA_VERSION,
            });
        }
        let digest = dec.read_array::<32>()?;
        if digest != self.program_layout_digest() {
            return Err(SnapshotError::ProgramMismatch);
        }
        let staged = self.stage_snapshot_payload(&mut dec, read_resource)?;
        dec.expect_eof()?;
        self.commit_staged_snapshot(staged);
        Ok(())
    }

    /// Encodes the VM payload into an outer envelope (such as `kilox-midp`'s
    /// session snapshot). Synchronizes resident GPU surfaces before reading pixels.
    pub fn save_snapshot_payload(&mut self, enc: &mut Encoder<'_>) -> Result<(), SnapshotError> {
        if self
            .engine
            .profile
            .m3g_runtime_mut()
            .as_ref()
            .is_some_and(natives::m3g::M3gRuntime::has_bound_target)
        {
            return Err(SnapshotError::UnresolvedRenderPass);
        }
        if self.engine.pending_host_call.is_some()
            || self
                .contexts
                .iter()
                .any(|ctx| matches!(ctx.blocked, Some(SchedulerBlock::Host(_))))
        {
            return Err(SnapshotError::UnsupportedPendingHostCall);
        }

        // Materialize any GPU-resident working screen/depth and published frame.
        self.sync_ui_surface()?;
        if self
            .engine
            .profile
            .ui()
            .is_some_and(|ui| ui.raster.published_gpu && ui.is_painting())
        {
            let _ = self.read_presented_ui_surface()?;
        }

        let engine = &self.engine;
        enc.write_u64(engine.next_object_id)?;
        write_heap(enc, &engine.objects, engine.profile.arena())?;

        write_frames(enc, &engine.frames)?;
        enc.write_usize(engine.literal_string_ids.len())?;
        for &id in &engine.literal_string_ids {
            write_opt_object_id(enc, id)?;
        }
        write_opt_object_id(enc, engine.out_of_memory)?;

        enc.write_usize(engine.static_fields.len())?;
        for &value in &engine.static_fields {
            write_value(enc, value)?;
        }

        enc.write_usize(engine.class_initialization.len())?;
        for (&class, &status) in &engine.class_initialization {
            write_class_id(enc, class)?;
            write_class_init_status(enc, status)?;
        }

        write_machine_outcome(enc, engine.outcome)?;
        enc.write_u64(engine.next_request_sequence)?;
        enc.write_bool(matches!(engine.host_binding, HostBindingState::Retired))?;

        match engine.profile.ui() {
            None => enc.write_bool(false)?,
            Some(ui) => {
                enc.write_bool(true)?;
                write_ui_state(enc, ui)?;
            }
        }
        enc.write_u64(engine.gc_collections)?;
        enc.write_u64(engine.gc_reclaimed_objects)?;

        // SchedulerMachine state
        enc.write_usize(self.contexts.len())?;
        for context in &self.contexts {
            enc.write_u64(context.id)?;
            enc.write_usize(context.root_method)?;
            write_opt_object_id(enc, context.guest_thread)?;
            write_opt_object_id(enc, context.implicit_thread)?;
            write_frames(enc, &context.frames)?;
            write_scheduler_block(enc, context.blocked)?;
            write_terminal_outcome(enc, context.terminal)?;
            enc.write_bool(context.pending_sync_entry)?;
        }

        // Sparse monitor table: only live occupied slots.
        let occupied_monitors = self.monitors.iter().filter(|slot| slot.is_some()).count();
        enc.write_usize(occupied_monitors)?;
        for (slot_index, slot) in self.monitors.iter().enumerate() {
            if let Some(record) = slot {
                enc.write_usize(slot_index)?;
                enc.write_bool(record.owner_thread.is_some())?;
                if let Some(owner) = record.owner_thread {
                    enc.write_u64(owner)?;
                }
                enc.write_u32(record.reentry_count)?;
                enc.write_usize(record.entry_queue.len())?;
                for &tid in &record.entry_queue {
                    enc.write_u64(tid)?;
                }
            }
        }

        enc.write_usize(self.ready.len())?;
        for &tid in &self.ready {
            enc.write_u64(tid)?;
        }
        enc.write_bool(self.selected.is_some())?;
        if let Some(selected) = self.selected {
            enc.write_u64(selected)?;
        }
        enc.write_u8(self.quantum)?;
        enc.write_u8(self.remaining_quantum)?;
        enc.write_usize(self.priority_skips.len())?;
        for (&tid, &skips) in &self.priority_skips {
            enc.write_u64(tid)?;
            enc.write_u16(skips)?;
        }
        enc.write_u64(self.next_thread_id)?;
        enc.write_u64(self.next_timer_sequence)?;
        match self.foreground_override() {
            None => enc.write_u8(0)?,
            Some(false) => enc.write_u8(1)?,
            Some(true) => enc.write_u8(2)?,
        }
        match self.failure {
            None => enc.write_bool(false)?,
            Some(failure) => {
                enc.write_bool(true)?;
                write_scheduler_failure(enc, failure)?;
            }
        }
        enc.write_u64(self.executed_steps)?;
        Ok(())
    }

    /// Atomically installs a previously staged snapshot and invalidates all
    /// derived 3D/GPU renderer caches and host handle scopes.
    pub fn commit_staged_snapshot(&mut self, staged: StagedSchedulerSnapshot) {
        let engine = &mut self.engine;
        engine.frames = staged.frames;
        engine.frame_scratch.clear();
        engine.exited_method_monitors.clear();
        let object_count = staged.heap.heap.len();
        engine.objects = staged.heap.heap;
        *engine.profile.arena_mut() = staged.heap.arena;
        engine.string_bytes = staged.heap.string_bytes;
        engine.image_bytes = staged.heap.image_bytes;
        engine.fixed_array_bytes = staged.heap.fixed_array_bytes;
        engine.midp_profile_mut().player_objects = staged.heap.player_objects;
        engine.user_instance_field_slots_total =
            Some((object_count, staged.heap.user_instance_field_slots));
        engine.literal_string_ids = staged.literal_string_ids;
        engine.out_of_memory = staged.out_of_memory;
        engine.next_object_id = staged.next_object_id;
        engine.incomplete_scan_from = 0;
        engine.incomplete_clean = false;
        engine.static_fields = staged.static_fields;
        engine.class_initialization = staged.class_initialization;
        engine.user_class_initialized = staged.user_class_initialized;
        engine.has_pending_class_init = staged.has_pending_class_init;
        engine.has_erroneous_class_init = staged.has_erroneous_class_init;
        engine.outcome = staged.outcome;
        engine.pending_host_call = None;
        engine.next_request_sequence = staged.next_request_sequence;
        engine.host_binding = staged.host_binding;
        engine.midp_profile_mut().ui = staged.ui.map(|ui| ui.with_rebuilt_forms(&engine.objects));
        engine.host_object_scope = next_host_object_scope();
        if let Some(m3g) = engine.profile.m3g_runtime_mut() {
            m3g.clear_bound_target();
        }
        if let Some(renderer) = engine.profile.renderer_3d_mut() {
            renderer.invalidate_caches();
        }
        engine.gc_collections = staged.gc_collections;
        engine.gc_reclaimed_objects = staged.gc_reclaimed_objects;

        self.contexts = staged.contexts;
        self.monitors = staged.monitors;
        self.active_monitors = staged.active_monitors;
        self.has_class_init_waiters = staged.has_class_init_waiters;
        self.ready = staged.ready;
        self.selected = staged.selected;
        self.quantum = staged.quantum;
        self.remaining_quantum = staged.remaining_quantum;
        self.priority_skips = staged.priority_skips;
        self.next_thread_id = staged.next_thread_id;
        self.next_timer_sequence = staged.next_timer_sequence;
        self.set_foreground_override(staged.ui_foreground_override);
        self.failure = staged.failure;
        self.executed_steps = staged.executed_steps;
    }
}
