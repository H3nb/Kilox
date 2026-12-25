// SPDX-License-Identifier: MPL-2.0

use kilox_host::RenderError3d;

use super::super::objects::{read_opt_object_id, read_value, write_opt_object_id, write_value};
use crate::execution::vm::{
    class_init, live_stack_len, ExecutionError, HostTerminalOutcome, IntFrame, IntProgram,
    MachineOutcome, ObjectId, SchedulerActivationError, SchedulerBlock, SchedulerFailure,
    SchedulerTerminalOutcome, SlotTag, ThreadStack, MAX_FRAMES, MAX_MIDLET_CODE,
};
use crate::snapshot::{Decoder, Encoder, SnapshotError};

pub(super) fn write_frames(
    enc: &mut Encoder<'_>,
    frames: &[IntFrame],
    stack: &ThreadStack,
) -> Result<(), SnapshotError> {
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
        let logical_stack = stack
            .decode_frame_stack(frame)
            .map_err(|_| SnapshotError::InvalidState)?;
        enc.write_usize(logical_stack.len())?;
        for value in logical_stack {
            write_value(enc, value)?;
        }
        let locals = stack
            .decode_frame_locals(frame)
            .map_err(|_| SnapshotError::InvalidState)?;
        enc.write_usize(locals.len())?;
        for slot in locals {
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

pub(super) fn read_frames(
    dec: &mut Decoder<'_>,
    program: &IntProgram,
) -> Result<(Vec<IntFrame>, ThreadStack), SnapshotError> {
    let count = dec.read_usize(MAX_FRAMES)?;
    let mut frames = Vec::new();
    frames
        .try_reserve_exact(count)
        .map_err(|_| SnapshotError::AllocationFailed)?;
    let mut thread_stack = ThreadStack::new();
    let mut max_required_len = 0usize;
    for _ in 0..count {
        let method = dec.read_usize(program.methods.len())?;
        let Some(method_program) = program.methods.get(method) else {
            return Err(SnapshotError::InvalidState);
        };
        let position = dec.read_usize(method_program.instructions.len())?;
        if position >= method_program.instructions.len() {
            return Err(SnapshotError::InvalidState);
        }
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
        let mut logical_stack = Vec::new();
        logical_stack
            .try_reserve_exact(stack_len)
            .map_err(|_| SnapshotError::AllocationFailed)?;
        let mut stack_words = 0usize;
        for _ in 0..stack_len {
            let value = read_value(dec)?;
            stack_words = stack_words
                .checked_add(1 + usize::from(value.is_wide()))
                .filter(|&w| w <= method_program.max_stack)
                .ok_or(SnapshotError::InvalidState)?;
            logical_stack.push(value);
        }
        let locals_len = dec.read_usize(method_program.max_locals)?;
        if locals_len != method_program.max_locals {
            return Err(SnapshotError::InvalidState);
        }
        let base_slot = live_stack_len(&frames);
        let stack_base = base_slot
            .checked_add(locals_len)
            .ok_or(SnapshotError::AllocationFailed)?;
        let frame_required = stack_base
            .checked_add(method_program.max_stack)
            .ok_or(SnapshotError::AllocationFailed)?;
        max_required_len = max_required_len.max(frame_required);
        thread_stack
            .ensure_len(max_required_len)
            .map_err(|_| SnapshotError::AllocationFailed)?;
        thread_stack.clear_range(base_slot, stack_base);
        for local_idx in 0..locals_len {
            let abs = base_slot + local_idx;
            if dec.read_bool()? {
                if thread_stack.tags[abs] == SlotTag::WideTail as u8 {
                    return Err(SnapshotError::InvalidState);
                }
                let value = read_value(dec)?;
                if value.is_wide() && local_idx + 1 >= locals_len {
                    return Err(SnapshotError::InvalidState);
                }
                thread_stack
                    .write_slot(abs, value)
                    .map_err(|_| SnapshotError::AllocationFailed)?;
            }
        }
        let mut sp = stack_base;
        for value in logical_stack {
            let width = thread_stack
                .write_slot(sp, value)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            sp += width;
        }
        debug_assert_eq!(sp - stack_base, stack_words);
        frames.push(IntFrame {
            method,
            position,
            call_site_pc,
            invocation_receiver,
            constructor_super_initialized,
            base_slot,
            stack_base,
            sp,
        });
    }
    Ok((frames, thread_stack))
}

pub(super) fn write_class_init_status(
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

pub(super) fn read_class_init_status(
    dec: &mut Decoder<'_>,
) -> Result<class_init::Status, SnapshotError> {
    match dec.read_u8()? {
        0 => Ok(class_init::Status::Uninitialized),
        1 => Ok(class_init::Status::Initializing(dec.read_u64()?)),
        2 => Ok(class_init::Status::Initialized),
        3 => Ok(class_init::Status::Erroneous),
        _ => Err(SnapshotError::CorruptData),
    }
}

pub(super) fn write_scheduler_block(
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

pub(super) fn read_scheduler_block(
    dec: &mut Decoder<'_>,
) -> Result<Option<SchedulerBlock>, SnapshotError> {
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

pub(super) fn write_terminal_outcome(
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

pub(super) fn read_terminal_outcome(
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
        // An internal fault is diagnostic state with no stable snapshot representation.
        ExecutionError::InternalInvariant(_) => Err(SnapshotError::InvalidState),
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
        ExecutionError::InvalidEntryPoint => enc.write_u8(22),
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
        22 => Ok(ExecutionError::InvalidEntryPoint),
        _ => Err(SnapshotError::CorruptData),
    }
}

pub(super) fn write_machine_outcome(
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

pub(super) fn read_machine_outcome(dec: &mut Decoder<'_>) -> Result<MachineOutcome, SnapshotError> {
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
    if method_id >= program.methods.len() {
        return Err(SnapshotError::InvalidState);
    }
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
