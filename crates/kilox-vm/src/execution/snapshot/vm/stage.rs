// SPDX-License-Identifier: MPL-2.0

use std::borrow::Cow;
use std::collections::{BTreeMap, VecDeque};

use super::super::objects::{read_class_id, read_heap, read_opt_object_id, read_value};
use super::vm_wire::{
    read_class_init_status, read_frames, read_machine_outcome, read_scheduler_block,
    read_scheduler_failure, read_terminal_outcome,
};
use super::StagedSchedulerSnapshot;
use crate::execution::vm::{
    class_init, heap, heap_object, next_host_object_scope, ClassId, ExecutionError,
    HostBindingState, IntFrame, MonitorRecord, ObjectBody, ObjectId, ProfileSnapshotSection,
    SchedulerBlock, SchedulerContext, SchedulerMachine, SlotTag, SnapshotStageContext, ThreadStack,
    Value, ValueType, MAX_THREADS,
};
use crate::snapshot::{Decoder, SnapshotError};

fn validate_stack_object_refs(
    frames: &[IntFrame],
    stack: &ThreadStack,
    objects: &heap::ObjectHeap,
) -> Result<(), SnapshotError> {
    for frame in frames {
        if let Some(id) = frame.invocation_receiver {
            if heap_object(objects, id).is_none() {
                return Err(SnapshotError::InvalidState);
            }
        }
        for abs in frame.base_slot..frame.sp {
            let tag = stack.tags[abs];
            if (tag == SlotTag::Object as u8 || tag == SlotTag::UninitializedObject as u8)
                && heap_object(objects, ObjectId(stack.vals[abs])).is_none()
            {
                return Err(SnapshotError::InvalidState);
            }
        }
    }
    Ok(())
}

fn value_matches_field_type(value: Value, expected: ValueType, objects: &heap::ObjectHeap) -> bool {
    match (expected, value) {
        (ValueType::Int, Value::Int(_))
        | (ValueType::Long, Value::Long(_))
        | (ValueType::Float, Value::Float(_))
        | (ValueType::Double, Value::Double(_))
        | (ValueType::Reference(_), Value::Null) => true,
        (ValueType::Reference(_), Value::Object(id)) => heap_object(objects, id).is_some(),
        _ => false,
    }
}

impl SchedulerMachine {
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
        let heap = read_heap(
            dec,
            program,
            limits,
            next_object_id,
            self.engine.profile.as_ref(),
            read_resource,
        )?;

        let (frames, thread_stack) = read_frames(dec, program)?;
        validate_stack_object_refs(&frames, &thread_stack, &heap.heap)?;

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
            let value = read_value(dec)?;
            match value {
                Value::UninitializedObject(_) => return Err(SnapshotError::InvalidState),
                Value::Object(id) if heap_object(&heap.heap, id).is_none() => {
                    return Err(SnapshotError::InvalidState);
                }
                _ => {}
            }
            static_fields.push(value);
        }
        for field in &program.fields {
            if field.is_static {
                let Some(&val) = static_fields.get(field.slot) else {
                    return Err(SnapshotError::InvalidState);
                };
                if !value_matches_field_type(val, field.value_type, &heap.heap) {
                    return Err(SnapshotError::InvalidState);
                }
            }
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

        let profile_runtime = self.engine.profile.stage_snapshot(
            dec,
            &SnapshotStageContext {
                section: ProfileSnapshotSection::Runtime,
                records: &heap.heap,
                program,
                limits,
            },
        )?;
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
            if let Some(id) = guest_thread {
                if heap_object(&heap.heap, id).is_none() {
                    return Err(SnapshotError::InvalidState);
                }
            }
            let implicit_thread = read_opt_object_id(dec)?;
            if let Some(id) = implicit_thread {
                if heap_object(&heap.heap, id).is_none() {
                    return Err(SnapshotError::InvalidState);
                }
            }
            let (ctx_frames, ctx_thread_stack) = read_frames(dec, program)?;
            validate_stack_object_refs(&ctx_frames, &ctx_thread_stack, &heap.heap)?;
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
                thread_stack: ctx_thread_stack,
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
            if slot_index >= heap.heap.len()
                || monitors[slot_index].is_some()
                || active_monitors
                    .last()
                    .is_some_and(|&prev| slot_index <= prev)
            {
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
        let host_object_scope =
            next_host_object_scope().map_err(|_| SnapshotError::InvalidState)?;

        Ok(StagedSchedulerSnapshot {
            frames,
            thread_stack,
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
            host_object_scope,
            profile_runtime,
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
}
