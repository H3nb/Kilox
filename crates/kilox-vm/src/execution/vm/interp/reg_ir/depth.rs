// SPDX-License-Identifier: GPL-3.0-only
//! Fast physical-slot stack depth and basic-block boundary analysis for `RegOp` lowering.
//!
//! Because S6c's `ThreadStack` gives every category-2 value (`Long`/`Double`)
//! two physical slots and every category-1 value one physical slot, every JVM
//! instruction has a static, type-independent `(pop_slots, push_slots)` pair.

use super::super::parameter_local_slots;
use super::{IntProgram, MethodProgram, Op, ReturnType, ValueType};

pub(super) struct MethodLayout {
    pub(super) depths: Vec<Option<u8>>,
    pub(super) is_boundary: Vec<bool>,
}

fn return_slots(ret: ReturnType) -> usize {
    match ret {
        ReturnType::Void => 0,
        ReturnType::Long | ReturnType::Double => 2,
        ReturnType::Int | ReturnType::Float | ReturnType::Reference(_) => 1,
    }
}

/// Returns `(pop_slots, push_slots)` in physical `ThreadStack` slots, or `None`
/// for unresolved prepare-only ops or malformed references.
// file-size: flat dispatch table
fn op_slot_effect(program: &IntProgram, op: Op) -> Option<(usize, usize)> {
    let effect = match op {
        Op::Nop
        | Op::Increment(_, _)
        | Op::Goto(_)
        | Op::InitializeClass(_)
        | Op::InitializeConstants(_)
        | Op::SystemGc
        | Op::StringInit(_)
        | Op::ThreadInit(_)
        | Op::ReturnVoid
        | Op::LinkageError(_)
        | Op::DeferredTrap(_) => (0, 0),

        Op::Push(_)
        | Op::PushFloat(_)
        | Op::PushNull
        | Op::StringLiteral(_)
        | Op::AllocateObject(_)
        | Op::LoadInt(_)
        | Op::LoadFloat(_)
        | Op::LoadReference(_) => (0, 1),

        Op::PushLong(_)
        | Op::PushDouble(_)
        | Op::CurrentTimeMillis
        | Op::LoadLong(_)
        | Op::LoadDouble(_) => (0, 2),

        Op::StoreInt(_)
        | Op::StoreFloat(_)
        | Op::StoreReference(_)
        | Op::Pop
        | Op::ZeroBranch(_, _)
        | Op::NullBranch(_, _)
        | Op::Switch(_)
        | Op::MonitorEnter
        | Op::MonitorExit
        | Op::ReturnInt
        | Op::ReturnFloat
        | Op::ReturnReference
        | Op::Throw => (1, 0),

        Op::StoreLong(_)
        | Op::StoreDouble(_)
        | Op::Pop2
        | Op::CompareBranch(_, _)
        | Op::ReferenceCompareBranch(_, _)
        | Op::ReturnLong
        | Op::ReturnDouble => (2, 0),

        Op::Duplicate => (1, 2),
        Op::Duplicate2 => (2, 4),
        Op::Swap => (2, 2),
        Op::DuplicateUnder { words, beneath } => {
            let need = usize::from(words) + usize::from(beneath);
            (need, need + usize::from(words))
        }

        Op::Negate
        | Op::IntToByte
        | Op::IntToChar
        | Op::IntToShort
        | Op::NegateFloat
        | Op::IntToFloat
        | Op::FloatToInt
        | Op::NewArray(_)
        | Op::NewTypedArray(_)
        | Op::ArrayLength
        | Op::CheckCast(_)
        | Op::InstanceOf(_)
        | Op::InstanceOfMissing
        | Op::ThrowableTraceLength => (1, 1),

        Op::Add
        | Op::Subtract
        | Op::Multiply
        | Op::Divide
        | Op::Remainder
        | Op::And
        | Op::Or
        | Op::Xor
        | Op::ShiftLeft
        | Op::ShiftRight
        | Op::UnsignedShiftRight
        | Op::AddFloat
        | Op::SubtractFloat
        | Op::MultiplyFloat
        | Op::DivideFloat
        | Op::RemainderFloat
        | Op::CompareFloat { .. }
        | Op::LongToInt
        | Op::LongToFloat
        | Op::DoubleToInt
        | Op::DoubleToFloat
        | Op::ThrowableTraceFrame => (2, 1),

        Op::IntToLong | Op::FloatToLong | Op::IntToDouble | Op::FloatToDouble => (1, 2),
        Op::NegateLong | Op::NegateDouble | Op::LongToDouble | Op::DoubleToLong => (2, 2),
        Op::ShiftLeftLong | Op::ShiftRightLong | Op::UnsignedShiftRightLong => (3, 2),
        Op::AddLong
        | Op::SubtractLong
        | Op::MultiplyLong
        | Op::DivideLong
        | Op::RemainderLong
        | Op::AndLong
        | Op::OrLong
        | Op::XorLong
        | Op::AddDouble
        | Op::SubtractDouble
        | Op::MultiplyDouble
        | Op::DivideDouble
        | Op::RemainderDouble => (4, 2),
        Op::CompareLong | Op::CompareDouble { .. } => (4, 1),

        Op::NewMultiArray { dimensions, .. } => (usize::from(dimensions), 1),
        Op::ArrayLoad(kind) => (2, kind.stack_type().local_slots()),
        Op::ArrayStore(kind) => (2 + kind.stack_type().local_slots(), 0),
        Op::ArrayCopy => (5, 0),

        Op::GetStatic(fid) => {
            let field = program.fields.get(fid)?;
            (0, field.value_type.local_slots())
        }
        Op::PutStatic(fid) => {
            let field = program.fields.get(fid)?;
            (field.value_type.local_slots(), 0)
        }
        Op::GetField(fid, _) => {
            let field = program.fields.get(fid)?;
            (1, field.value_type.local_slots())
        }
        Op::PutField(fid, _) => {
            let field = program.fields.get(fid)?;
            (1 + field.value_type.local_slots(), 0)
        }

        Op::ObjectMonitor(call) => (parameter_local_slots(call.parameters(), true), 0),
        Op::Call(target) => {
            let callee = program.methods.get(target)?;
            (
                parameter_local_slots(&callee.parameters, callee.constructor),
                return_slots(callee.return_type),
            )
        }
        Op::CallInstance(site_id) => {
            let site = program.call_sites.get(site_id)?;
            (
                parameter_local_slots(&site.parameters, true),
                return_slots(site.return_type),
            )
        }
        Op::SessionCall(service) => (service.argument_count(), 1),
        Op::NativeCall(id) => (
            0,
            id.result_in(&program.class_environment)
                .map_or(0, ValueType::local_slots),
        ),
        Op::ProfileCall(id) => {
            let sig = &program.class_environment.profile_call(id)?.signature;
            (
                parameter_local_slots(&sig.parameters, sig.receiver.is_some()),
                sig.result.map_or(0, ValueType::local_slots),
            )
        }
        Op::SystemCall(call) => (
            call.argument().local_slots(),
            call.result().map_or(0, ValueType::local_slots),
        ),
        Op::StringCall(call) => (
            parameter_local_slots(call.parameters(), !call.is_static()),
            call.result().map_or(0, ValueType::local_slots),
        ),
        Op::ByteIo(call) => (
            parameter_local_slots(call.parameters(), true),
            call.result().map_or(0, ValueType::local_slots),
        ),
        Op::JavaThread(call) => (
            parameter_local_slots(call.parameters(), !call.is_static()),
            call.result().map_or(0, ValueType::local_slots),
        ),
        Op::DoubleText(call) => (
            parameter_local_slots(call.parameters(), false),
            call.result().local_slots(),
        ),
        Op::FloatText(call) => (
            parameter_local_slots(call.parameters(), false),
            call.result().local_slots(),
        ),
        Op::ScalarBits(call) => (call.parameter().local_slots(), call.result().local_slots()),
        Op::BoxedIntegral(call) => (
            parameter_local_slots(call.arguments(), false),
            call.result().local_slots(),
        ),
        Op::Math(call) => (
            call.arity() * call.value_type().local_slots(),
            call.value_type().local_slots(),
        ),
        Op::ClassCall(call) => (
            parameter_local_slots(call.parameters(), false),
            call.result().local_slots(),
        ),

        Op::WideConstant(_)
        | Op::LoadConstant(_)
        | Op::Invoke(_)
        | Op::InvokeSpecial(_)
        | Op::InvokeVirtual(_)
        | Op::InvokeInterface { .. }
        | Op::New(_)
        | Op::NewReferenceArrayConstant(_)
        | Op::NewMultiArrayConstant { .. }
        | Op::CheckCastConstant(_)
        | Op::InstanceOfConstant(_) => return None,
    };
    Some(effect)
}

fn mark_boundaries(method: &MethodProgram) -> Vec<bool> {
    let len = method.instructions.len();
    let mut is_boundary = vec![false; len];
    if len == 0 {
        return is_boundary;
    }
    is_boundary[0] = true;
    for (index, instr) in method.instructions.iter().enumerate() {
        match instr.op {
            Op::Goto(t)
            | Op::CompareBranch(_, t)
            | Op::ZeroBranch(_, t)
            | Op::ReferenceCompareBranch(_, t)
            | Op::NullBranch(_, t) => {
                if let Some(slot) = is_boundary.get_mut(t) {
                    *slot = true;
                }
                if let Some(slot) = is_boundary.get_mut(index + 1) {
                    *slot = true;
                }
            }
            Op::Switch(id) => {
                if let Some(table) = method.switches.get(id) {
                    for t in table.targets() {
                        if let Some(slot) = is_boundary.get_mut(t) {
                            *slot = true;
                        }
                    }
                }
                if let Some(slot) = is_boundary.get_mut(index + 1) {
                    *slot = true;
                }
            }
            Op::Call(_) | Op::CallInstance(_) | Op::InitializeClass(_) => {
                if let Some(slot) = is_boundary.get_mut(index + 1) {
                    *slot = true;
                }
            }
            _ => {}
        }
    }
    for handler in &method.exception_handlers {
        if let Some(slot) = is_boundary.get_mut(handler.handler_index) {
            *slot = true;
        }
        // Never fuse across exception handler start/end coverage boundaries.
        if let Some(start_idx) = method
            .instructions
            .iter()
            .position(|inst| inst.pc >= handler.start_pc)
        {
            is_boundary[start_idx] = true;
        }
        if let Some(end_idx) = method
            .instructions
            .iter()
            .position(|inst| inst.pc >= handler.end_pc)
        {
            is_boundary[end_idx] = true;
        }
    }
    is_boundary
}

fn push_edge(
    target: usize,
    depth: u8,
    depths: &mut [Option<u8>],
    worklist: &mut Vec<usize>,
) -> Option<()> {
    let slot = depths.get_mut(target)?;
    match *slot {
        None => {
            *slot = Some(depth);
            worklist.push(target);
            Some(())
        }
        Some(existing) if existing == depth => Some(()),
        Some(_) => None,
    }
}

/// Computes canonical entry slot depths and basic-block boundaries for `method`.
/// Returns `None` if the method exceeds register-IR bounds or has inconsistent depths.
pub(super) fn analyze_method(program: &IntProgram, method: &MethodProgram) -> Option<MethodLayout> {
    let len = method.instructions.len();
    if len == 0 || len >= u16::MAX as usize {
        return None;
    }
    let total_slots = method.max_locals.checked_add(method.max_stack)?;
    if total_slots > u8::MAX as usize {
        return None;
    }
    let is_boundary = mark_boundaries(method);
    let mut depths = vec![None; len];
    depths[0] = Some(0);
    let mut worklist = Vec::with_capacity(16);
    worklist.push(0);

    while let Some(idx) = worklist.pop() {
        let entry = usize::from(depths[idx]?);
        let instr = &method.instructions[idx];
        let (pops, pushes) = op_slot_effect(program, instr.op)?;
        let after_pop = entry.checked_sub(pops)?;
        let next_depth = after_pop.checked_add(pushes)?;
        if next_depth > method.max_stack {
            return None;
        }
        let next_u8 = u8::try_from(next_depth).ok()?;
        // Propagate exception handler entries (depth = 1 for the caught Throwable).
        for handler in &method.exception_handlers {
            if instr.pc >= handler.start_pc && instr.pc < handler.end_pc {
                if method.max_stack < 1 {
                    return None;
                }
                push_edge(handler.handler_index, 1, &mut depths, &mut worklist)?;
            }
        }
        match instr.op {
            Op::ReturnInt
            | Op::ReturnLong
            | Op::ReturnFloat
            | Op::ReturnDouble
            | Op::ReturnReference
            | Op::ReturnVoid
            | Op::Throw
            | Op::LinkageError(_)
            | Op::DeferredTrap(_) => {}
            Op::Goto(t) => push_edge(t, next_u8, &mut depths, &mut worklist)?,
            Op::CompareBranch(_, t)
            | Op::ZeroBranch(_, t)
            | Op::ReferenceCompareBranch(_, t)
            | Op::NullBranch(_, t) => {
                push_edge(t, next_u8, &mut depths, &mut worklist)?;
                if idx + 1 < len {
                    push_edge(idx + 1, next_u8, &mut depths, &mut worklist)?;
                }
            }
            Op::Switch(id) => {
                let table = method.switches.get(id)?;
                for t in table.targets() {
                    push_edge(t, next_u8, &mut depths, &mut worklist)?;
                }
            }
            _ => {
                if idx + 1 < len {
                    push_edge(idx + 1, next_u8, &mut depths, &mut worklist)?;
                }
            }
        }
    }

    Some(MethodLayout {
        depths,
        is_boundary,
    })
}
