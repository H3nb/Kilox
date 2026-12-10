// SPDX-License-Identifier: GPL-3.0-only
//! Emergency guest exception and the heap failures that may use it.

use super::*;

pub(in crate::execution) const CLASS_NAME: &[u8] = b"java/lang/OutOfMemoryError";

/// Shared estimate for CLDC Runtime memory queries. Each quota contributes
/// its own capacity and usage, including the live size of unbounded fields.
pub(in crate::execution) fn heap_memory(machine: &IntMachine) -> (i64, i64) {
    let limits = machine.heap_limits;
    let field_slots = machine.objects.iter().fold(0usize, |slots, object| {
        slots.saturating_add(
            machine
                .profile_instance_fields(object.id)
                .map_or(0, <[Value]>::len),
        )
    });
    let value_bytes = std::mem::size_of::<Value>();
    let record_bytes = std::mem::size_of::<ObjectRecord>();
    let audio_capacity = if machine.profile.uses_media_flag() {
        media::AUDIO_HEAP_BUDGET
    } else {
        0
    };
    let audio_used = if machine.profile.uses_media_flag() {
        media::audio_bytes(&machine.objects, machine.profile.arena())
    } else {
        0
    };
    let quotas = [
        (
            limits.object_records.saturating_mul(record_bytes),
            machine.objects.len().saturating_mul(record_bytes),
        ),
        (
            limits
                .instance_field_slots
                .unwrap_or(0)
                .max(field_slots)
                .saturating_mul(value_bytes),
            field_slots.saturating_mul(value_bytes),
        ),
        (
            limits.array_bytes,
            gc::array_bytes(machine).unwrap_or(usize::MAX),
        ),
        (limits.image_bytes, machine.image_bytes),
        (strings::MAX_STRING_BYTES, machine.string_bytes),
        (audio_capacity, audio_used),
    ];
    let (total, free) = quotas
        .iter()
        .fold((0usize, 0usize), |(total, free), &(limit, used)| {
            (
                total.saturating_add(limit),
                free.saturating_add(limit.saturating_sub(used)),
            )
        });
    (
        i64::try_from(total).unwrap_or(i64::MAX),
        i64::try_from(free).unwrap_or(i64::MAX),
    )
}

impl IntMachine {
    pub(in crate::execution) fn reserve_out_of_memory(&mut self) -> Result<(), ExecutionError> {
        let environment = &self.program.class_environment;
        let Some(class) = environment
            .id_for_name(CLASS_NAME)
            .filter(|&class| environment.is_bootstrap_class(class))
        else {
            return Ok(());
        };
        // This VM-owned record is additional to the host's normal allocation budget.
        self.heap_limits.object_records = self
            .heap_limits
            .object_records
            .checked_add(1)
            .ok_or(ExecutionError::AllocationFailed)?;
        if let Some(limit) = &mut self.heap_limits.instance_field_slots {
            let fields = self
                .program
                .class_environment
                .class(class)
                .ok_or(ExecutionError::InvalidHeapState)?
                .instance_layout
                .len();
            *limit = limit
                .checked_add(fields)
                .ok_or(ExecutionError::AllocationFailed)?;
        }
        let id = self.allocate_object(class)?;
        let record =
            heap_object_mut(&mut self.objects, id).ok_or(ExecutionError::InvalidHeapState)?;
        record.construction_complete = true;
        self.out_of_memory = Some(id);
        Ok(())
    }

    pub(in crate::execution) fn step_with_allocation_exception(
        &mut self,
        reserved_frames: usize,
    ) -> Step {
        if self.out_of_memory.is_none() {
            return self.step_with_scheduler_context_inner(reserved_frames, None);
        }
        let pc = self.pc();
        let step = self.step_with_scheduler_context_inner(reserved_frames, None);
        self.allocation_exception(step, pc, false)
    }

    pub(in crate::execution) fn step_exception(
        &mut self,
        mut step: Step,
        thread_id: u64,
        pc: usize,
        owns_monitor: bool,
    ) -> Step {
        // Per CLDC 1.1 & MIDP 2.0 AMS event isolation, stack overflow inside a
        // framework-initiated `Canvas.sizeChanged` callback (e.g. obfuscated
        // `super.sizeChanged` self-recursion) unwinds as a guest `java.lang.Error`
        // so the AMS absorbs the failed callback and the MIDlet continues running.
        if step == Step::Failed(ExecutionError::CallDepthExceeded)
            && !owns_monitor
            && self
                .profile
                .ui()
                .and_then(|ui| ui.active)
                .is_some_and(|active| active.context == thread_id && active.kind == 0)
            && self
                .program
                .class_environment
                .class(ClassId::Error)
                .is_some()
        {
            self.outcome = MachineOutcome::Running;
            step = self.throw_implicit_exception(ClassId::Error, pc, false);
        }
        self.allocation_exception(step, pc, owns_monitor)
    }

    pub(in crate::execution) fn allocation_exception(
        &mut self,
        step: Step,
        pc: usize,
        owns_monitor: bool,
    ) -> Step {
        if let Step::Failed(
            ExecutionError::ObjectLimitExceeded
            | ExecutionError::UserInstanceFieldLimitExceeded
            | ExecutionError::ArrayLimitExceeded
            | ExecutionError::StringLimitExceeded
            | ExecutionError::ImageLimitExceeded
            | ExecutionError::AllocationFailed,
        ) = step
        {
            if let Some(id) = self.out_of_memory {
                self.outcome = MachineOutcome::Running;
                // Neither allocation nor trace construction is permitted on this path.
                return self.dispatch_throw(id, pc, owns_monitor);
            }
        }
        step
    }
}
