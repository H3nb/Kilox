// SPDX-License-Identifier: GPL-3.0-only
//! Emergency guest exception and the heap failures that may use it.

use super::*;

pub(super) const CLASS_NAME: &[u8] = b"java/lang/OutOfMemoryError";

/// Shared estimate for CLDC Runtime memory queries. Each quota contributes
/// its own capacity and usage, including the live size of unbounded fields.
pub(super) fn heap_memory(machine: &IntMachine) -> (i64, i64) {
    let limits = machine.heap_limits;
    let field_slots = machine.objects.iter().fold(0usize, |slots, object| {
        slots.saturating_add(object.instance_fields().map_or(0, <[Value]>::len))
    });
    let value_bytes = std::mem::size_of::<Value>();
    let record_bytes = std::mem::size_of::<ObjectRecord>();
    let audio_capacity = if machine.uses_media {
        media::AUDIO_HEAP_BUDGET
    } else {
        0
    };
    let audio_used = if machine.uses_media {
        media::audio_bytes(&machine.objects)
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
        (string_buffer::MAX_BUFFER_BYTES, machine.string_buffer_bytes),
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
    pub(super) fn reserve_out_of_memory(&mut self) -> Result<(), ExecutionError> {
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

    #[cfg(feature = "legacy-checkpoint")]
    pub(super) fn validate_out_of_memory_reserve(
        &self,
        objects: &[ObjectRecord],
    ) -> Result<(), CheckpointError> {
        if let Some(id) = self.out_of_memory {
            let class = self.program.class_environment.id_for_name(CLASS_NAME);
            if !heap_object(objects, id).is_some_and(|object| {
                Some(object.class) == class && object.throwable_trace.is_none()
            }) {
                return Err(CheckpointError::InvalidObjectGraph);
            }
        }
        Ok(())
    }

    pub(super) fn step_with_allocation_exception(
        &mut self,
        reserved_frames: usize,
        scheduler: Option<&mut SchedulerInstructionContext<'_, '_>>,
    ) -> Step {
        if self.out_of_memory.is_none() {
            return self.step_with_scheduler_context_inner(reserved_frames, scheduler);
        }
        let pc = self.pc();
        let owns_monitor = scheduler
            .as_ref()
            .is_some_and(|context| context.owns_monitor);
        let step = self.step_with_scheduler_context_inner(reserved_frames, scheduler);
        self.allocation_exception(step, pc, owns_monitor)
    }

    pub(super) fn allocation_exception(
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
