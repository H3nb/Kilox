// SPDX-License-Identifier: GPL-3.0-only
//! VM-level snapshot serialization, validation, and atomic staged restore for
//! [`SchedulerMachine`] and [`IntMachine`](crate::execution::IntMachine).

use std::borrow::Cow;
use std::collections::{BTreeMap, VecDeque};

use kilox_host::RenderError3d;

use super::media_ui::{read_ui_state, write_ui_state};
use super::objects::{
    read_class_id, read_heap, read_opt_object_id, read_value, write_class_id, write_heap,
    write_opt_object_id, write_value, RestoredHeap,
};
use crate::execution::midp_ui::ui;
use crate::execution::natives;
use crate::execution::vm::{
    class_init, heap_object, next_host_object_scope, ClassId, ExecutionError, HostBindingState,
    HostTerminalOutcome, IntFrame, IntProgram, MachineOutcome, MonitorRecord, ObjectBody, ObjectId,
    SchedulerActivationError, SchedulerBlock, SchedulerContext, SchedulerFailure, SchedulerMachine,
    SchedulerTerminalOutcome, Value, MAX_FRAMES, MAX_MIDLET_CODE, MAX_THREADS,
};
use crate::snapshot::{
    Decoder, Encoder, SnapshotError, SNAPSHOT_SCHEMA_VERSION, VM_SNAPSHOT_MAGIC,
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
            .m3g_runtime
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
            .ui
            .as_ref()
            .is_some_and(|ui| ui.raster.published_gpu && ui.is_painting())
        {
            let _ = self.read_presented_ui_surface()?;
        }

        let engine = &self.engine;
        enc.write_u64(engine.next_object_id)?;
        write_heap(enc, &engine.objects)?;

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

        match &engine.ui {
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
        match self.ui_foreground_override {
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

    /// Decodes and validates the VM payload into a staging object without
    /// modifying `self`. Call [`Self::commit_staged_snapshot`] to apply it.
    pub fn stage_snapshot_payload<'a, F>(
        &self,
        dec: &mut Decoder<'_>,
        read_resource: F,
    ) -> Result<StagedSchedulerSnapshot, SnapshotError>
    where
        F: FnMut(&str, usize) -> Result<Option<Cow<'a, [u8]>>, ExecutionError>,
    {
        let program = &self.engine.program;
        let limits = self.engine.heap_limits;

        let next_object_id = dec.read_u64()?;
        if next_object_id == 0 {
            return Err(SnapshotError::InvalidState);
        }
        let heap = read_heap(dec, program, limits, next_object_id, read_resource)?;

        let frames = read_frames(dec, program)?;

        let expected_literals = self.engine.literal_string_ids.len();
        let literal_count = dec.read_usize(expected_literals)?;
        if literal_count != expected_literals {
            return Err(SnapshotError::ProgramMismatch);
        }
        let mut literal_string_ids = Vec::new();
        literal_string_ids
            .try_reserve_exact(literal_count)
            .map_err(|_| SnapshotError::AllocationFailed)?;
        for _ in 0..literal_count {
            let id = read_opt_object_id(dec)?;
            if let Some(id) = id {
                let Some(record) = heap_object(&heap.heap, id) else {
                    return Err(SnapshotError::InvalidState);
                };
                if !matches!(record.body, ObjectBody::String { .. }) {
                    return Err(SnapshotError::InvalidState);
                }
            }
            literal_string_ids.push(id);
        }

        let out_of_memory = read_opt_object_id(dec)?;
        if let Some(id) = out_of_memory {
            if heap_object(&heap.heap, id).is_none() {
                return Err(SnapshotError::InvalidState);
            }
        }

        let expected_statics = self.engine.static_fields.len();
        let static_count = dec.read_usize(expected_statics)?;
        if static_count != expected_statics {
            return Err(SnapshotError::ProgramMismatch);
        }
        let mut static_fields = Vec::new();
        static_fields
            .try_reserve_exact(static_count)
            .map_err(|_| SnapshotError::AllocationFailed)?;
        for _ in 0..static_count {
            static_fields.push(read_value(dec)?);
        }

        let init_count = dec.read_usize(program.class_environment.initializers.len())?;
        if init_count != program.class_environment.initializers.len() {
            return Err(SnapshotError::ProgramMismatch);
        }
        let mut class_initialization = BTreeMap::new();
        for _ in 0..init_count {
            let class = read_class_id(dec, &program.class_environment)?;
            if !program.class_environment.initializers.contains_key(&class) {
                return Err(SnapshotError::InvalidState);
            }
            let status = read_class_init_status(dec)?;
            if class_initialization.insert(class, status).is_some() {
                return Err(SnapshotError::InvalidState);
            }
        }
        let mut user_class_initialized = vec![true; program.class_environment.users.len()];
        let mut has_pending_class_init = false;
        let mut has_erroneous_class_init = false;
        for (&class, &status) in &class_initialization {
            match status {
                class_init::Status::Initialized => {}
                class_init::Status::Uninitialized | class_init::Status::Initializing(_) => {
                    has_pending_class_init = true;
                    if let ClassId::User(idx) = class {
                        if let Some(slot) = user_class_initialized.get_mut(usize::from(idx)) {
                            *slot = false;
                        }
                    }
                }
                class_init::Status::Erroneous => {
                    has_pending_class_init = true;
                    has_erroneous_class_init = true;
                    if let ClassId::User(idx) = class {
                        if let Some(slot) = user_class_initialized.get_mut(usize::from(idx)) {
                            *slot = false;
                        }
                    }
                }
            }
        }

        let outcome = read_machine_outcome(dec)?;
        let next_request_sequence = dec.read_u64()?;
        let host_binding = if dec.read_bool()? {
            HostBindingState::Retired
        } else {
            HostBindingState::Unbound
        };

        let has_ui = dec.read_bool()?;
        let ui = match (has_ui, &self.engine.ui) {
            (false, None) => None,
            (true, Some(existing)) => Some(read_ui_state(dec, existing.screen.dimensions())?),
            _ => return Err(SnapshotError::ProgramMismatch),
        };
        let gc_collections = dec.read_u64()?;
        let gc_reclaimed_objects = dec.read_u64()?;

        // SchedulerMachine state
        let context_count = dec.read_usize(MAX_THREADS)?;
        let mut contexts = Vec::new();
        contexts
            .try_reserve_exact(MAX_THREADS)
            .map_err(|_| SnapshotError::AllocationFailed)?;
        let mut max_context_id = 0u64;
        let mut has_class_init_waiters = false;
        for _ in 0..context_count {
            let id = dec.read_u64()?;
            if id == 0 {
                return Err(SnapshotError::InvalidState);
            }
            if contexts
                .iter()
                .any(|existing: &SchedulerContext| existing.id == id)
            {
                return Err(SnapshotError::InvalidState);
            }
            max_context_id = max_context_id.max(id);
            let root_method = dec.read_usize(program.methods.len())?;
            if root_method >= program.methods.len() {
                return Err(SnapshotError::InvalidState);
            }
            let guest_thread = read_opt_object_id(dec)?;
            let implicit_thread = read_opt_object_id(dec)?;
            let ctx_frames = read_frames(dec, program)?;
            let blocked = read_scheduler_block(dec)?;
            if matches!(blocked, Some(SchedulerBlock::ClassInitialization(_))) {
                has_class_init_waiters = true;
            }
            let terminal = read_terminal_outcome(dec)?;
            let pending_sync_entry = dec.read_bool()?;
            contexts.push(SchedulerContext {
                id,
                root_method,
                guest_thread,
                implicit_thread,
                frames: ctx_frames,
                blocked,
                terminal,
                pending_sync_entry,
            });
        }

        let occupied_monitors = dec.read_usize(heap.heap.len())?;
        let mut monitors = Vec::new();
        monitors
            .try_reserve_exact(limits.object_records)
            .map_err(|_| SnapshotError::AllocationFailed)?;
        monitors.resize_with(limits.object_records, || None);
        let mut active_monitors = Vec::new();
        active_monitors
            .try_reserve_exact(occupied_monitors)
            .map_err(|_| SnapshotError::AllocationFailed)?;
        for _ in 0..occupied_monitors {
            let slot_index = dec.read_usize(heap.heap.len())?;
            if slot_index >= heap.heap.len() || monitors[slot_index].is_some() {
                return Err(SnapshotError::InvalidState);
            }
            let owner_thread = if dec.read_bool()? {
                Some(dec.read_u64()?)
            } else {
                None
            };
            let reentry_count = dec.read_u32()?;
            let queue_len = dec.read_usize(MAX_THREADS)?;
            let mut entry_queue = VecDeque::new();
            entry_queue
                .try_reserve_exact(queue_len)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            for _ in 0..queue_len {
                entry_queue.push_back(dec.read_u64()?);
            }
            monitors[slot_index] = Some(MonitorRecord {
                owner_thread,
                reentry_count,
                entry_queue,
            });
            active_monitors.push(slot_index);
        }

        let ready_len = dec.read_usize(MAX_THREADS)?;
        let mut ready = VecDeque::new();
        ready
            .try_reserve_exact(MAX_THREADS)
            .map_err(|_| SnapshotError::AllocationFailed)?;
        for _ in 0..ready_len {
            let tid = dec.read_u64()?;
            if !contexts.iter().any(|c| c.id == tid) {
                return Err(SnapshotError::InvalidState);
            }
            ready.push_back(tid);
        }

        let selected = if dec.read_bool()? {
            let tid = dec.read_u64()?;
            if !contexts.iter().any(|c| c.id == tid) {
                return Err(SnapshotError::InvalidState);
            }
            Some(tid)
        } else {
            None
        };

        let quantum = dec.read_u8()?;
        let remaining_quantum = dec.read_u8()?;
        if quantum == 0 || remaining_quantum > quantum {
            return Err(SnapshotError::InvalidState);
        }

        let skip_count = dec.read_usize(MAX_THREADS)?;
        let mut priority_skips = BTreeMap::new();
        for _ in 0..skip_count {
            let tid = dec.read_u64()?;
            let skips = dec.read_u16()?;
            priority_skips.insert(tid, skips);
        }

        let next_thread_id = dec.read_u64()?;
        if next_thread_id <= max_context_id {
            return Err(SnapshotError::InvalidState);
        }
        let next_timer_sequence = dec.read_u64()?;
        let ui_foreground_override = match dec.read_u8()? {
            0 => None,
            1 => Some(false),
            2 => Some(true),
            _ => return Err(SnapshotError::CorruptData),
        };
        let failure = if dec.read_bool()? {
            Some(read_scheduler_failure(dec, program)?)
        } else {
            None
        };
        let executed_steps = dec.read_u64()?;

        Ok(StagedSchedulerSnapshot {
            frames,
            heap,
            literal_string_ids,
            out_of_memory,
            next_object_id,
            static_fields,
            class_initialization,
            user_class_initialized,
            has_pending_class_init,
            has_erroneous_class_init,
            outcome,
            next_request_sequence,
            host_binding,
            ui,
            gc_collections,
            gc_reclaimed_objects,
            contexts,
            monitors,
            active_monitors,
            has_class_init_waiters,
            ready,
            selected,
            quantum,
            remaining_quantum,
            priority_skips,
            next_thread_id,
            next_timer_sequence,
            ui_foreground_override,
            failure,
            executed_steps,
        })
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
        engine.string_bytes = staged.heap.string_bytes;
        engine.image_bytes = staged.heap.image_bytes;
        engine.fixed_array_bytes = staged.heap.fixed_array_bytes;
        engine.player_objects = staged.heap.player_objects;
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
        engine.ui = staged.ui.map(|ui| ui.with_rebuilt_forms(&engine.objects));
        engine.host_object_scope = next_host_object_scope();
        if let Some(m3g) = &mut engine.m3g_runtime {
            m3g.clear_bound_target();
        }
        if let Some(renderer) = &mut engine.renderer_3d {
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
        self.ui_foreground_override = staged.ui_foreground_override;
        self.failure = staged.failure;
        self.executed_steps = staged.executed_steps;
    }
}

fn write_frames(enc: &mut Encoder<'_>, frames: &[IntFrame]) -> Result<(), SnapshotError> {
    enc.write_usize(frames.len())?;
    for frame in frames {
        enc.write_usize(frame.method)?;
        enc.write_usize(frame.position)?;
        match frame.call_site_pc {
            None => enc.write_bool(false)?,
            Some(pc) => {
                enc.write_bool(true)?;
                enc.write_usize(pc)?;
            }
        }
        write_opt_object_id(enc, frame.invocation_receiver)?;
        enc.write_bool(frame.constructor_super_initialized)?;
        enc.write_usize(frame.stack.len())?;
        for &value in &frame.stack {
            write_value(enc, value)?;
        }
        enc.write_usize(frame.locals.len())?;
        for &slot in &frame.locals {
            match slot {
                None => enc.write_bool(false)?,
                Some(value) => {
                    enc.write_bool(true)?;
                    write_value(enc, value)?;
                }
            }
        }
    }
    Ok(())
}

fn read_frames(
    dec: &mut Decoder<'_>,
    program: &IntProgram,
) -> Result<Vec<IntFrame>, SnapshotError> {
    let count = dec.read_usize(MAX_FRAMES)?;
    let mut frames = Vec::new();
    frames
        .try_reserve_exact(count)
        .map_err(|_| SnapshotError::AllocationFailed)?;
    for _ in 0..count {
        let method = dec.read_usize(program.methods.len())?;
        let Some(method_program) = program.methods.get(method) else {
            return Err(SnapshotError::InvalidState);
        };
        let position = dec.read_usize(method_program.instructions.len())?;
        let caller_code_limit = frames
            .last()
            .and_then(|caller: &IntFrame| program.methods.get(caller.method))
            .map_or(MAX_MIDLET_CODE, |caller| caller.code_len);
        let call_site_pc = if dec.read_bool()? {
            Some(dec.read_usize(caller_code_limit)?)
        } else {
            None
        };
        let invocation_receiver = read_opt_object_id(dec)?;
        let constructor_super_initialized = dec.read_bool()?;
        let stack_len = dec.read_usize(method_program.max_stack)?;
        let mut stack = Vec::new();
        stack
            .try_reserve_exact(stack_len)
            .map_err(|_| SnapshotError::AllocationFailed)?;
        for _ in 0..stack_len {
            stack.push(read_value(dec)?);
        }
        let locals_len = dec.read_usize(method_program.max_locals)?;
        if locals_len != method_program.max_locals {
            return Err(SnapshotError::InvalidState);
        }
        let mut locals = Vec::new();
        locals
            .try_reserve_exact(locals_len)
            .map_err(|_| SnapshotError::AllocationFailed)?;
        for _ in 0..locals_len {
            let slot = if dec.read_bool()? {
                Some(read_value(dec)?)
            } else {
                None
            };
            locals.push(slot);
        }
        frames.push(IntFrame {
            method,
            position,
            call_site_pc,
            invocation_receiver,
            constructor_super_initialized,
            stack,
            locals,
        });
    }
    Ok(frames)
}

fn write_class_init_status(
    enc: &mut Encoder<'_>,
    status: class_init::Status,
) -> Result<(), SnapshotError> {
    match status {
        class_init::Status::Uninitialized => enc.write_u8(0),
        class_init::Status::Initializing(tid) => {
            enc.write_u8(1)?;
            enc.write_u64(tid)
        }
        class_init::Status::Initialized => enc.write_u8(2),
        class_init::Status::Erroneous => enc.write_u8(3),
    }
}

fn read_class_init_status(dec: &mut Decoder<'_>) -> Result<class_init::Status, SnapshotError> {
    match dec.read_u8()? {
        0 => Ok(class_init::Status::Uninitialized),
        1 => Ok(class_init::Status::Initializing(dec.read_u64()?)),
        2 => Ok(class_init::Status::Initialized),
        3 => Ok(class_init::Status::Erroneous),
        _ => Err(SnapshotError::CorruptData),
    }
}

fn write_scheduler_block(
    enc: &mut Encoder<'_>,
    block: Option<SchedulerBlock>,
) -> Result<(), SnapshotError> {
    match block {
        None => enc.write_u8(0),
        Some(SchedulerBlock::Monitor(obj)) => {
            enc.write_u8(1)?;
            enc.write_var_u64(obj.0)
        }
        Some(SchedulerBlock::ObjectWait {
            object,
            saved_reentry,
            deadline,
            sequence,
        }) => {
            enc.write_u8(2)?;
            enc.write_var_u64(object.0)?;
            enc.write_u32(saved_reentry)?;
            enc.write_bool(deadline.is_some())?;
            if let Some(d) = deadline {
                enc.write_u64(d)?;
            }
            enc.write_u64(sequence)
        }
        Some(SchedulerBlock::ObjectWaitReacquire {
            object,
            saved_reentry,
        }) => {
            enc.write_u8(3)?;
            enc.write_var_u64(object.0)?;
            enc.write_u32(saved_reentry)
        }
        Some(SchedulerBlock::ThreadJoin {
            thread,
            deadline,
            sequence,
        }) => {
            enc.write_u8(4)?;
            enc.write_var_u64(thread.0)?;
            enc.write_bool(deadline.is_some())?;
            if let Some(d) = deadline {
                enc.write_u64(d)?;
            }
            enc.write_u64(sequence)
        }
        Some(SchedulerBlock::ServiceRepaints(canvas)) => {
            enc.write_u8(5)?;
            enc.write_var_u64(canvas.0)
        }
        Some(SchedulerBlock::ClassInitialization(class_index)) => {
            enc.write_u8(6)?;
            enc.write_u16(class_index)
        }
        Some(SchedulerBlock::Timer { deadline, sequence }) => {
            enc.write_u8(7)?;
            enc.write_u64(deadline)?;
            enc.write_u64(sequence)
        }
        Some(SchedulerBlock::Host(_)) => Err(SnapshotError::UnsupportedPendingHostCall),
    }
}

fn read_scheduler_block(dec: &mut Decoder<'_>) -> Result<Option<SchedulerBlock>, SnapshotError> {
    match dec.read_u8()? {
        0 => Ok(None),
        1 => {
            let id = dec.read_var_u64()?;
            if id == 0 {
                return Err(SnapshotError::InvalidState);
            }
            Ok(Some(SchedulerBlock::Monitor(ObjectId(id))))
        }
        2 => {
            let id = dec.read_var_u64()?;
            if id == 0 {
                return Err(SnapshotError::InvalidState);
            }
            let saved_reentry = dec.read_u32()?;
            let deadline = if dec.read_bool()? {
                Some(dec.read_u64()?)
            } else {
                None
            };
            let sequence = dec.read_u64()?;
            Ok(Some(SchedulerBlock::ObjectWait {
                object: ObjectId(id),
                saved_reentry,
                deadline,
                sequence,
            }))
        }
        3 => {
            let id = dec.read_var_u64()?;
            if id == 0 {
                return Err(SnapshotError::InvalidState);
            }
            let saved_reentry = dec.read_u32()?;
            Ok(Some(SchedulerBlock::ObjectWaitReacquire {
                object: ObjectId(id),
                saved_reentry,
            }))
        }
        4 => {
            let id = dec.read_var_u64()?;
            if id == 0 {
                return Err(SnapshotError::InvalidState);
            }
            let deadline = if dec.read_bool()? {
                Some(dec.read_u64()?)
            } else {
                None
            };
            let sequence = dec.read_u64()?;
            Ok(Some(SchedulerBlock::ThreadJoin {
                thread: ObjectId(id),
                deadline,
                sequence,
            }))
        }
        5 => {
            let id = dec.read_var_u64()?;
            if id == 0 {
                return Err(SnapshotError::InvalidState);
            }
            Ok(Some(SchedulerBlock::ServiceRepaints(ObjectId(id))))
        }
        6 => Ok(Some(SchedulerBlock::ClassInitialization(dec.read_u16()?))),
        7 => Ok(Some(SchedulerBlock::Timer {
            deadline: dec.read_u64()?,
            sequence: dec.read_u64()?,
        })),
        _ => Err(SnapshotError::CorruptData),
    }
}

fn write_terminal_outcome(
    enc: &mut Encoder<'_>,
    outcome: Option<SchedulerTerminalOutcome>,
) -> Result<(), SnapshotError> {
    match outcome {
        None => enc.write_u8(0),
        Some(SchedulerTerminalOutcome::Returned(v)) => {
            enc.write_u8(1)?;
            enc.write_i32(v)
        }
        Some(SchedulerTerminalOutcome::ReturnedVoid) => enc.write_u8(2),
        Some(SchedulerTerminalOutcome::Uncaught(id)) => {
            enc.write_u8(3)?;
            enc.write_var_u64(id.0)
        }
        Some(SchedulerTerminalOutcome::HostTerminated(HostTerminalOutcome::Cancelled)) => {
            enc.write_u8(4)
        }
        Some(SchedulerTerminalOutcome::HostTerminated(HostTerminalOutcome::Failed(code))) => {
            enc.write_u8(5)?;
            enc.write_u16(code)
        }
    }
}

fn read_terminal_outcome(
    dec: &mut Decoder<'_>,
) -> Result<Option<SchedulerTerminalOutcome>, SnapshotError> {
    match dec.read_u8()? {
        0 => Ok(None),
        1 => Ok(Some(SchedulerTerminalOutcome::Returned(dec.read_i32()?))),
        2 => Ok(Some(SchedulerTerminalOutcome::ReturnedVoid)),
        3 => {
            let id = dec.read_var_u64()?;
            if id == 0 {
                return Err(SnapshotError::InvalidState);
            }
            Ok(Some(SchedulerTerminalOutcome::Uncaught(ObjectId(id))))
        }
        4 => Ok(Some(SchedulerTerminalOutcome::HostTerminated(
            HostTerminalOutcome::Cancelled,
        ))),
        5 => Ok(Some(SchedulerTerminalOutcome::HostTerminated(
            HostTerminalOutcome::Failed(dec.read_u16()?),
        ))),
        _ => Err(SnapshotError::CorruptData),
    }
}

fn write_execution_error(enc: &mut Encoder<'_>, err: ExecutionError) -> Result<(), SnapshotError> {
    match err {
        ExecutionError::CallDepthExceeded => enc.write_u8(0),
        ExecutionError::ObjectLimitExceeded => enc.write_u8(1),
        ExecutionError::UserInstanceFieldLimitExceeded => enc.write_u8(2),
        ExecutionError::ObjectIdExhausted => enc.write_u8(3),
        ExecutionError::InvalidHeapState => enc.write_u8(4),
        ExecutionError::ArrayLimitExceeded => enc.write_u8(5),
        ExecutionError::StringLimitExceeded => enc.write_u8(6),
        ExecutionError::AllocationFailed => enc.write_u8(7),
        ExecutionError::Renderer3d(render) => {
            enc.write_u8(8)?;
            enc.write_u8(match render {
                RenderError3d::InvalidDimensions => 0,
                RenderError3d::TargetMismatch => 1,
                RenderError3d::TargetAlreadyActive => 2,
                RenderError3d::NoActiveTarget => 3,
                RenderError3d::DepthAttachmentMismatch => 4,
                RenderError3d::InvalidTexture => 5,
                RenderError3d::AllocationFailed => 6,
                RenderError3d::BackendFailure => 7,
                _ => 7,
            })
        }
        ExecutionError::ImageLimitExceeded => enc.write_u8(9),
        ExecutionError::GraphicsStateLimitExceeded => enc.write_u8(10),
        ExecutionError::InvalidConstructorState => enc.write_u8(11),
        ExecutionError::MonitorReentryLimitExceeded => enc.write_u8(12),
        ExecutionError::MonitorQueueLimitExceeded => enc.write_u8(13),
        ExecutionError::InvalidMonitorState => enc.write_u8(14),
        ExecutionError::UnsupportedMonitorTermination => enc.write_u8(15),
        ExecutionError::SchedulerContextRequired => enc.write_u8(16),
        ExecutionError::SchedulerContextLimit => enc.write_u8(17),
        ExecutionError::SchedulerContextIdExhausted => enc.write_u8(18),
        ExecutionError::UnsupportedClassOperation => enc.write_u8(19),
        ExecutionError::SessionServiceUnavailable => enc.write_u8(20),
        ExecutionError::SessionServiceRejected => enc.write_u8(21),
    }
}

fn read_execution_error(dec: &mut Decoder<'_>) -> Result<ExecutionError, SnapshotError> {
    match dec.read_u8()? {
        0 => Ok(ExecutionError::CallDepthExceeded),
        1 => Ok(ExecutionError::ObjectLimitExceeded),
        2 => Ok(ExecutionError::UserInstanceFieldLimitExceeded),
        3 => Ok(ExecutionError::ObjectIdExhausted),
        4 => Ok(ExecutionError::InvalidHeapState),
        5 => Ok(ExecutionError::ArrayLimitExceeded),
        6 => Ok(ExecutionError::StringLimitExceeded),
        7 => Ok(ExecutionError::AllocationFailed),
        8 => {
            let render = match dec.read_u8()? {
                0 => RenderError3d::InvalidDimensions,
                1 => RenderError3d::TargetMismatch,
                2 => RenderError3d::TargetAlreadyActive,
                3 => RenderError3d::NoActiveTarget,
                4 => RenderError3d::DepthAttachmentMismatch,
                5 => RenderError3d::InvalidTexture,
                6 => RenderError3d::AllocationFailed,
                7 => RenderError3d::BackendFailure,
                _ => return Err(SnapshotError::CorruptData),
            };
            Ok(ExecutionError::Renderer3d(render))
        }
        9 => Ok(ExecutionError::ImageLimitExceeded),
        10 => Ok(ExecutionError::GraphicsStateLimitExceeded),
        11 => Ok(ExecutionError::InvalidConstructorState),
        12 => Ok(ExecutionError::MonitorReentryLimitExceeded),
        13 => Ok(ExecutionError::MonitorQueueLimitExceeded),
        14 => Ok(ExecutionError::InvalidMonitorState),
        15 => Ok(ExecutionError::UnsupportedMonitorTermination),
        16 => Ok(ExecutionError::SchedulerContextRequired),
        17 => Ok(ExecutionError::SchedulerContextLimit),
        18 => Ok(ExecutionError::SchedulerContextIdExhausted),
        19 => Ok(ExecutionError::UnsupportedClassOperation),
        20 => Ok(ExecutionError::SessionServiceUnavailable),
        21 => Ok(ExecutionError::SessionServiceRejected),
        _ => Err(SnapshotError::CorruptData),
    }
}

fn write_machine_outcome(
    enc: &mut Encoder<'_>,
    outcome: MachineOutcome,
) -> Result<(), SnapshotError> {
    match outcome {
        MachineOutcome::Running => enc.write_u8(0),
        MachineOutcome::AwaitingHost => enc.write_u8(1),
        MachineOutcome::Returned(v) => {
            enc.write_u8(2)?;
            enc.write_i32(v)
        }
        MachineOutcome::Failed(err) => {
            enc.write_u8(3)?;
            write_execution_error(enc, err)
        }
        MachineOutcome::Uncaught(id) => {
            enc.write_u8(4)?;
            enc.write_var_u64(id.0)
        }
        MachineOutcome::HostTerminated(HostTerminalOutcome::Cancelled) => enc.write_u8(5),
        MachineOutcome::HostTerminated(HostTerminalOutcome::Failed(code)) => {
            enc.write_u8(6)?;
            enc.write_u16(code)
        }
    }
}

fn read_machine_outcome(dec: &mut Decoder<'_>) -> Result<MachineOutcome, SnapshotError> {
    match dec.read_u8()? {
        0 => Ok(MachineOutcome::Running),
        1 => Ok(MachineOutcome::AwaitingHost),
        2 => Ok(MachineOutcome::Returned(dec.read_i32()?)),
        3 => Ok(MachineOutcome::Failed(read_execution_error(dec)?)),
        4 => {
            let id = dec.read_var_u64()?;
            if id == 0 {
                return Err(SnapshotError::InvalidState);
            }
            Ok(MachineOutcome::Uncaught(ObjectId(id)))
        }
        5 => Ok(MachineOutcome::HostTerminated(
            HostTerminalOutcome::Cancelled,
        )),
        6 => Ok(MachineOutcome::HostTerminated(HostTerminalOutcome::Failed(
            dec.read_u16()?,
        ))),
        _ => Err(SnapshotError::CorruptData),
    }
}

pub fn write_object_id(enc: &mut Encoder<'_>, id: ObjectId) -> Result<(), SnapshotError> {
    enc.write_var_u64(id.0)
}

pub fn read_object_id(dec: &mut Decoder<'_>) -> Result<ObjectId, SnapshotError> {
    let id = dec.read_var_u64()?;
    if id == 0 {
        return Err(SnapshotError::InvalidState);
    }
    Ok(ObjectId(id))
}

pub fn write_scheduler_failure(
    enc: &mut Encoder<'_>,
    failure: SchedulerFailure,
) -> Result<(), SnapshotError> {
    enc.write_u64(failure.thread_id)?;
    enc.write_usize(failure.method_id)?;
    enc.write_usize(failure.pc)?;
    write_execution_error(enc, failure.reason)
}

pub(crate) fn read_scheduler_failure(
    dec: &mut Decoder<'_>,
    program: &IntProgram,
) -> Result<SchedulerFailure, SnapshotError> {
    let thread_id = dec.read_u64()?;
    let method_id = dec.read_usize(program.methods.len())?;
    let pc = dec.read_usize(usize::MAX)?;
    let reason = read_execution_error(dec)?;
    Ok(SchedulerFailure {
        thread_id,
        method_id,
        pc,
        reason,
    })
}

pub fn read_scheduler_failure_unchecked(
    dec: &mut Decoder<'_>,
) -> Result<SchedulerFailure, SnapshotError> {
    let thread_id = dec.read_u64()?;
    let method_id = dec.read_usize(usize::MAX)?;
    let pc = dec.read_usize(usize::MAX)?;
    let reason = read_execution_error(dec)?;
    Ok(SchedulerFailure {
        thread_id,
        method_id,
        pc,
        reason,
    })
}

pub fn write_activation_error(
    enc: &mut Encoder<'_>,
    err: SchedulerActivationError,
) -> Result<(), SnapshotError> {
    enc.write_u8(match err {
        SchedulerActivationError::InvalidRoot => 0,
        SchedulerActivationError::InvalidReceiver => 1,
        SchedulerActivationError::UnpreparedCallback => 2,
        SchedulerActivationError::InvalidArgument => 3,
        SchedulerActivationError::RootStillActive => 4,
        SchedulerActivationError::ExecutionFailed => 5,
        SchedulerActivationError::FrameLimit => 6,
        SchedulerActivationError::IdExhausted => 7,
        SchedulerActivationError::AllocationFailed => 8,
        SchedulerActivationError::Paused => 9,
        SchedulerActivationError::ContextLimit => 10,
        SchedulerActivationError::InvalidContext => 11,
        SchedulerActivationError::ContextStillActive => 12,
    })
}

pub fn read_activation_error(
    dec: &mut Decoder<'_>,
) -> Result<SchedulerActivationError, SnapshotError> {
    match dec.read_u8()? {
        0 => Ok(SchedulerActivationError::InvalidRoot),
        1 => Ok(SchedulerActivationError::InvalidReceiver),
        2 => Ok(SchedulerActivationError::UnpreparedCallback),
        3 => Ok(SchedulerActivationError::InvalidArgument),
        4 => Ok(SchedulerActivationError::RootStillActive),
        5 => Ok(SchedulerActivationError::ExecutionFailed),
        6 => Ok(SchedulerActivationError::FrameLimit),
        7 => Ok(SchedulerActivationError::IdExhausted),
        8 => Ok(SchedulerActivationError::AllocationFailed),
        9 => Ok(SchedulerActivationError::Paused),
        10 => Ok(SchedulerActivationError::ContextLimit),
        11 => Ok(SchedulerActivationError::InvalidContext),
        12 => Ok(SchedulerActivationError::ContextStillActive),
        _ => Err(SnapshotError::CorruptData),
    }
}
