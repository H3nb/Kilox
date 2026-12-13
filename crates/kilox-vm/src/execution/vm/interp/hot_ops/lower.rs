// SPDX-License-Identifier: GPL-3.0-only
use std::sync::{Arc, OnceLock};

use super::leaf::detect_leaf_pattern;
use super::peephole::fuse_pair;
use super::{
    boxed_integral, class_init, hot_helpers, protected_field_receiver, uses_implicit_monitor,
    ArrayKind, CallKind, ClassId, Comparison, FieldStorageKind, IntProgram, MethodProgram, Op,
    StringCall, ValueType,
};
use super::{FastReturnKind, HotMethod, HotOp, StoreNarrow, NO_INIT_CLASS};

pub fn new_lazy_table(method_count: usize) -> Arc<[OnceLock<HotMethod>]> {
    let mut slots = Vec::with_capacity(method_count);
    slots.resize_with(method_count, OnceLock::new);
    Arc::from(slots.into_boxed_slice())
}

#[inline(always)]
pub fn get_or_compile<'a>(
    slots: &'a [OnceLock<HotMethod>],
    program: &IntProgram,
    method_id: usize,
) -> &'a HotMethod {
    if let Some(hot) = slots[method_id].get() {
        return hot;
    }
    compile_slot_cold(slots, program, method_id)
}

#[cold]
#[inline(never)]
fn compile_slot_cold<'a>(
    slots: &'a [OnceLock<HotMethod>],
    program: &IntProgram,
    method_id: usize,
) -> &'a HotMethod {
    slots[method_id].get_or_init(|| compile_method(program, &program.methods[method_id]))
}

pub fn compile_program(program: &IntProgram) -> Arc<[HotMethod]> {
    let methods: Vec<HotMethod> = program
        .methods
        .iter()
        .map(|method| compile_method(program, method))
        .collect();
    Arc::from(methods.into_boxed_slice())
}

fn owner_user_index(class: ClassId) -> u16 {
    match class {
        ClassId::User(index) if index != NO_INIT_CLASS => index,
        _ => NO_INIT_CLASS,
    }
}

fn compile_method(program: &IntProgram, method: &MethodProgram) -> HotMethod {
    let len = method.instructions.len();
    let mut is_target = vec![false; len];
    for (index, instr) in method.instructions.iter().enumerate() {
        match instr.op {
            Op::Goto(t)
            | Op::CompareBranch(_, t)
            | Op::ZeroBranch(_, t)
            | Op::ReferenceCompareBranch(_, t)
            | Op::NullBranch(_, t) => {
                if let Some(slot) = is_target.get_mut(t) {
                    *slot = true;
                }
            }
            Op::Switch(id) => {
                for t in method.switches[id].targets() {
                    if let Some(slot) = is_target.get_mut(t) {
                        *slot = true;
                    }
                }
            }
            Op::Call(_) | Op::CallInstance(_) | Op::InitializeClass(_) => {
                if let Some(slot) = is_target.get_mut(index + 1) {
                    *slot = true;
                }
            }
            _ => {}
        }
    }
    for handler in &method.exception_handlers {
        if let Some(slot) = is_target.get_mut(handler.handler_index) {
            *slot = true;
        }
    }

    let mut ops = Vec::with_capacity(len);
    let mut wide_consts = Vec::new();
    for instr in &method.instructions {
        let hot = lower_op(program, method.owner, instr.op, &mut wide_consts);
        ops.push(hot);
    }

    // Pass 3: Safe peephole fusion. Never crosses branch/switch/handler/call-return
    // targets and never traps mid-sequence (trapping ops validate before mutating).
    let mut i = 0;
    while i + 1 < ops.len() {
        // 5-instruction unsigned byte array loads (`arr[idx] & 0xff`).
        if i + 4 < ops.len()
            && !is_target[i + 1]
            && !is_target[i + 2]
            && !is_target[i + 3]
            && !is_target[i + 4]
            && ops[i + 2] == HotOp::ALoadByte
            && ops[i + 3] == HotOp::PushInt(0xff)
            && ops[i + 4] == HotOp::AndI
        {
            match (ops[i], ops[i + 1]) {
                (HotOp::LoadRef(arr), HotOp::LoadInt(idx)) => {
                    ops[i] = HotOp::LoadRefLoadIntALoadUByte(arr, idx);
                    i += 5;
                    continue;
                }
                (HotOp::GetStaticFast { slot, owner_class }, HotOp::LoadInt(local)) => {
                    ops[i] = HotOp::GetStaticALoadUByte {
                        slot,
                        owner_class,
                        local,
                    };
                    i += 5;
                    continue;
                }
                _ => {}
            }
        }
        // 3-instruction array loads & unsigned byte load.
        if i + 2 < ops.len() && !is_target[i + 1] && !is_target[i + 2] {
            match (ops[i], ops[i + 1], ops[i + 2]) {
                (HotOp::ALoadByte, HotOp::PushInt(0xff), HotOp::AndI) => {
                    ops[i] = HotOp::ALoadUByte;
                    i += 3;
                    continue;
                }
                (HotOp::LoadRef(arr), HotOp::LoadInt(idx), HotOp::ALoadByte) => {
                    ops[i] = HotOp::LoadRefLoadIntALoadByte(arr, idx);
                    i += 3;
                    continue;
                }
                (HotOp::LoadRef(arr), HotOp::LoadInt(idx), HotOp::ALoadInt) => {
                    ops[i] = HotOp::LoadRefLoadIntALoadInt(arr, idx);
                    i += 3;
                    continue;
                }
                (
                    HotOp::GetStaticFast { slot, owner_class },
                    HotOp::LoadInt(local),
                    HotOp::ALoadByte,
                ) => {
                    ops[i] = HotOp::GetStaticALoadByte {
                        slot,
                        owner_class,
                        local,
                    };
                    i += 3;
                    continue;
                }
                _ => {}
            }
        }
        if !is_target[i + 1] {
            if let Some(fused) = fuse_pair(ops[i], ops[i + 1]) {
                ops[i] = fused;
                i += 2;
                continue;
            }
        }
        i += 1;
    }

    let owner_class = if program
        .class_environment
        .initializers
        .contains_key(&method.owner)
    {
        owner_user_index(method.owner)
    } else {
        NO_INIT_CLASS
    };
    let return_kind = if method.constructor || class_init::driver(method) {
        FastReturnKind::None
    } else if !uses_implicit_monitor(method) {
        FastReturnKind::Plain
    } else if !method.is_static {
        FastReturnKind::SyncInstance
    } else {
        FastReturnKind::None
    };
    let fast_virtual_callable = hot_helpers::method_is_fast_virtual(program, method);
    let has_ref_params = method
        .parameters
        .iter()
        .any(|p| matches!(p, ValueType::Reference(_)));
    let leaf = detect_leaf_pattern(program, method, return_kind);

    HotMethod {
        ops: ops.into_boxed_slice(),
        wide_consts: wide_consts.into_boxed_slice(),
        return_kind,
        owner_class,
        fast_virtual_callable,
        has_ref_params,
        leaf,
    }
}

fn lower_op(
    program: &IntProgram,
    caller_owner: ClassId,
    op: Op,
    wide_consts: &mut Vec<u64>,
) -> HotOp {
    match op {
        Op::Nop => HotOp::Nop,
        Op::Push(v) => HotOp::PushInt(v),
        Op::PushFloat(bits) => HotOp::PushFloat(bits),
        Op::PushLong(v) => {
            let idx = wide_consts.len();
            if let Ok(idx) = u32::try_from(idx) {
                wide_consts.push(v as u64);
                HotOp::PushLongIdx(idx)
            } else {
                HotOp::Fallback
            }
        }
        Op::PushDouble(bits) => {
            let idx = wide_consts.len();
            if let Ok(idx) = u32::try_from(idx) {
                wide_consts.push(bits);
                HotOp::PushDoubleIdx(idx)
            } else {
                HotOp::Fallback
            }
        }
        Op::PushNull => HotOp::PushNull,
        Op::LoadInt(l) => u16::try_from(l).map_or(HotOp::Fallback, HotOp::LoadInt),
        Op::LoadLong(l) => u16::try_from(l).map_or(HotOp::Fallback, HotOp::LoadLong),
        Op::LoadFloat(l) => u16::try_from(l).map_or(HotOp::Fallback, HotOp::LoadFloat),
        Op::LoadDouble(l) => u16::try_from(l).map_or(HotOp::Fallback, HotOp::LoadDouble),
        Op::LoadReference(l) => u16::try_from(l).map_or(HotOp::Fallback, HotOp::LoadRef),
        Op::StoreInt(l) => u16::try_from(l).map_or(HotOp::Fallback, HotOp::StoreInt),
        Op::StoreLong(l) => u16::try_from(l).map_or(HotOp::Fallback, HotOp::StoreLong),
        Op::StoreFloat(l) => u16::try_from(l).map_or(HotOp::Fallback, HotOp::StoreFloat),
        Op::StoreDouble(l) => u16::try_from(l).map_or(HotOp::Fallback, HotOp::StoreDouble),
        Op::StoreReference(l) => u16::try_from(l).map_or(HotOp::Fallback, HotOp::StoreRef),
        Op::Increment(l, amount) => match (u16::try_from(l), i16::try_from(amount)) {
            (Ok(l), Ok(amount)) => HotOp::Inc(l, amount),
            _ => HotOp::Fallback,
        },
        Op::Pop => HotOp::Pop,
        Op::Pop2 => HotOp::Pop2,
        Op::Duplicate => HotOp::Dup,
        Op::Duplicate2 => HotOp::Dup2,
        Op::DuplicateUnder {
            words: 1,
            beneath: 1,
        } => HotOp::DupX1,
        Op::Swap => HotOp::Swap,
        Op::Add => HotOp::AddI,
        Op::Subtract => HotOp::SubI,
        Op::Multiply => HotOp::MulI,
        Op::Divide => HotOp::DivI,
        Op::Remainder => HotOp::RemI,
        Op::Negate => HotOp::NegI,
        Op::And => HotOp::AndI,
        Op::Or => HotOp::OrI,
        Op::Xor => HotOp::XorI,
        Op::ShiftLeft => HotOp::ShlI,
        Op::ShiftRight => HotOp::ShrI,
        Op::UnsignedShiftRight => HotOp::UshrI,
        Op::IntToByte => HotOp::I2B,
        Op::IntToChar => HotOp::I2C,
        Op::IntToShort => HotOp::I2S,
        Op::AddLong => HotOp::AddL,
        Op::SubtractLong => HotOp::SubL,
        Op::MultiplyLong => HotOp::MulL,
        Op::DivideLong => HotOp::DivL,
        Op::RemainderLong => HotOp::RemL,
        Op::NegateLong => HotOp::NegL,
        Op::AndLong => HotOp::AndL,
        Op::OrLong => HotOp::OrL,
        Op::XorLong => HotOp::XorL,
        Op::ShiftLeftLong => HotOp::ShlL,
        Op::ShiftRightLong => HotOp::ShrL,
        Op::UnsignedShiftRightLong => HotOp::UshrL,
        Op::IntToLong => HotOp::I2L,
        Op::LongToInt => HotOp::L2I,
        Op::CompareLong => HotOp::CmpL,
        Op::AddFloat => HotOp::AddF,
        Op::SubtractFloat => HotOp::SubF,
        Op::MultiplyFloat => HotOp::MulF,
        Op::DivideFloat => HotOp::DivF,
        Op::RemainderFloat => HotOp::RemF,
        Op::NegateFloat => HotOp::NegF,
        Op::IntToFloat => HotOp::I2F,
        Op::LongToFloat => HotOp::L2F,
        Op::FloatToInt => HotOp::F2I,
        Op::FloatToLong => HotOp::F2L,
        Op::CompareFloat { nan_result } => HotOp::CmpF(nan_result as i8),
        Op::AddDouble => HotOp::AddD,
        Op::SubtractDouble => HotOp::SubD,
        Op::MultiplyDouble => HotOp::MulD,
        Op::DivideDouble => HotOp::DivD,
        Op::RemainderDouble => HotOp::RemD,
        Op::NegateDouble => HotOp::NegD,
        Op::IntToDouble => HotOp::I2D,
        Op::LongToDouble => HotOp::L2D,
        Op::FloatToDouble => HotOp::F2D,
        Op::DoubleToInt => HotOp::D2I,
        Op::DoubleToLong => HotOp::D2L,
        Op::DoubleToFloat => HotOp::D2F,
        Op::CompareDouble { nan_result } => HotOp::CmpD(nan_result as i8),
        Op::Goto(t) => u32::try_from(t).map_or(HotOp::Fallback, HotOp::Goto),
        Op::ZeroBranch(cmp, t) => match u32::try_from(t) {
            Ok(t) => match cmp {
                Comparison::Equal => HotOp::ZeroBrEq(t),
                Comparison::NotEqual => HotOp::ZeroBrNe(t),
                Comparison::Less => HotOp::ZeroBrLt(t),
                Comparison::GreaterOrEqual => HotOp::ZeroBrGe(t),
                Comparison::Greater => HotOp::ZeroBrGt(t),
                Comparison::LessOrEqual => HotOp::ZeroBrLe(t),
            },
            Err(_) => HotOp::Fallback,
        },
        Op::CompareBranch(cmp, t) => match u32::try_from(t) {
            Ok(t) => match cmp {
                Comparison::Equal => HotOp::CmpBrEq(t),
                Comparison::NotEqual => HotOp::CmpBrNe(t),
                Comparison::Less => HotOp::CmpBrLt(t),
                Comparison::GreaterOrEqual => HotOp::CmpBrGe(t),
                Comparison::Greater => HotOp::CmpBrGt(t),
                Comparison::LessOrEqual => HotOp::CmpBrLe(t),
            },
            Err(_) => HotOp::Fallback,
        },
        Op::ReferenceCompareBranch(cmp, t) => match u32::try_from(t) {
            Ok(t) => match cmp {
                Comparison::Equal => HotOp::RefCmpBrEq(t),
                Comparison::NotEqual => HotOp::RefCmpBrNe(t),
                _ => HotOp::Fallback,
            },
            Err(_) => HotOp::Fallback,
        },
        Op::NullBranch(if_null, t) => match u32::try_from(t) {
            Ok(t) => {
                if if_null {
                    HotOp::NullBr(t)
                } else {
                    HotOp::NonNullBr(t)
                }
            }
            Err(_) => HotOp::Fallback,
        },
        Op::Switch(id) => u32::try_from(id).map_or(HotOp::Fallback, HotOp::Switch),
        Op::ArrayLength => HotOp::ArrayLen,
        Op::ArrayLoad(kind) => match kind {
            ArrayKind::Byte | ArrayKind::Boolean => HotOp::ALoadByte,
            ArrayKind::Int => HotOp::ALoadInt,
            ArrayKind::Short => HotOp::ALoadShort,
            ArrayKind::Char => HotOp::ALoadChar,
            ArrayKind::Long => HotOp::ALoadLong,
            ArrayKind::Float => HotOp::ALoadFloat,
            ArrayKind::Double => HotOp::ALoadDouble,
            ArrayKind::Reference => HotOp::ALoadRef,
        },
        Op::ArrayStore(kind) => match kind {
            ArrayKind::Byte | ArrayKind::Boolean => HotOp::AStoreByte,
            ArrayKind::Int => HotOp::AStoreInt,
            ArrayKind::Short => HotOp::AStoreShort,
            ArrayKind::Char => HotOp::AStoreChar,
            ArrayKind::Long => HotOp::AStoreLong,
            ArrayKind::Float => HotOp::AStoreFloat,
            ArrayKind::Double => HotOp::AStoreDouble,
            ArrayKind::Reference => HotOp::AStoreRef,
        },
        Op::ArrayCopy => HotOp::ArrayCopyFast,
        Op::GetStatic(field_id) => {
            let field = &program.fields[field_id];
            if program.profile_static_text(field).is_some() {
                return HotOp::Fallback;
            }
            let Ok(slot) = u16::try_from(field.slot) else {
                return HotOp::Fallback;
            };
            let owner_class = if program
                .class_environment
                .initializers
                .contains_key(&field.owner)
            {
                match field.owner {
                    ClassId::User(idx) if idx != NO_INIT_CLASS => idx,
                    _ => return HotOp::Fallback,
                }
            } else {
                NO_INIT_CLASS
            };
            HotOp::GetStaticFast { slot, owner_class }
        }
        Op::PutStatic(field_id) => {
            let field = &program.fields[field_id];
            let narrow = StoreNarrow::from_descriptor(&field.descriptor);
            let Ok(slot) = u16::try_from(field.slot) else {
                return HotOp::Fallback;
            };
            let owner_class = if program
                .class_environment
                .initializers
                .contains_key(&field.owner)
            {
                match field.owner {
                    ClassId::User(idx) if idx != NO_INIT_CLASS => idx,
                    _ => return HotOp::Fallback,
                }
            } else {
                NO_INIT_CLASS
            };
            HotOp::PutStaticFast {
                slot,
                owner_class,
                narrow,
            }
        }
        Op::GetField(field_id, symbolic_owner) => {
            let field = &program.fields[field_id];
            if !protected_field_receiver(
                &program.class_environment,
                field,
                caller_owner,
                symbolic_owner,
            ) {
                return HotOp::Fallback;
            }
            // The hot loop only handles fields stored in the VM object record.
            if program
                .class_environment
                .class(symbolic_owner)
                .is_some_and(|class| class.profile_backed_fields)
            {
                return HotOp::Fallback;
            }
            if !program.class_environment.is_bundle_class(symbolic_owner) {
                return HotOp::Fallback;
            }
            let (Ok(slot), ClassId::User(owner_class)) =
                (u16::try_from(field.slot), symbolic_owner)
            else {
                return HotOp::Fallback;
            };
            HotOp::GetFieldFast {
                slot,
                owner_class,
                kind: FieldStorageKind::from_value_type(field.value_type),
            }
        }
        Op::PutField(field_id, symbolic_owner) => {
            let field = &program.fields[field_id];
            if !protected_field_receiver(
                &program.class_environment,
                field,
                caller_owner,
                symbolic_owner,
            ) {
                return HotOp::Fallback;
            }
            // See `GetField`: profile-backed fields use the slow path.
            if program
                .class_environment
                .class(symbolic_owner)
                .is_some_and(|class| class.profile_backed_fields)
            {
                return HotOp::Fallback;
            }
            if matches!(
                field.value_type,
                ValueType::Int | ValueType::Long | ValueType::Float | ValueType::Double
            ) {
                let narrow = StoreNarrow::from_descriptor(&field.descriptor);
                if !program.class_environment.is_bundle_class(symbolic_owner) {
                    return HotOp::Fallback;
                }
                let (Ok(slot), ClassId::User(owner_class)) =
                    (u16::try_from(field.slot), symbolic_owner)
                else {
                    return HotOp::Fallback;
                };
                return HotOp::PutFieldPrimFast {
                    slot,
                    owner_class,
                    narrow,
                };
            }
            if matches!(field.value_type, ValueType::Reference(_))
                && symbolic_owner == field.owner
                && program.class_environment.is_bundle_class(field.owner)
                && !program
                    .class_environment
                    .class(field.owner)
                    .is_some_and(|class| class.profile_backed_fields)
            {
                return u32::try_from(field_id).map_or(HotOp::Fallback, HotOp::PutFieldRefFast);
            }
            HotOp::Fallback
        }
        Op::CheckCast(target) => HotOp::CheckCast(target),
        Op::InstanceOf(target) => HotOp::InstanceOf(target),
        Op::BoxedIntegral(boxed_integral::Call::Instance(
            boxed_integral::Kind::Int,
            boxed_integral::InstanceCall::IntValue,
        )) => HotOp::BoxedIntValue,
        Op::StringLiteral(idx) => {
            u32::try_from(idx).map_or(HotOp::Fallback, HotOp::StringLiteralCached)
        }
        Op::MonitorEnter => HotOp::MonitorEnter,
        Op::MonitorExit => HotOp::MonitorExit,
        Op::StringCall(StringCall::Length) => HotOp::StringLength,
        Op::StringCall(StringCall::CharAt) => HotOp::StringCharAt,
        Op::StringCall(StringCall::GetChars) => HotOp::StringGetChars,
        Op::CurrentTimeMillis => HotOp::CurrentTimeMillis,
        Op::CallInstance(site_id) => {
            let Some(site) = program.call_sites.get(site_id) else {
                return HotOp::Fallback;
            };
            let kind_ok = match site.kind {
                CallKind::Virtual | CallKind::Interface => !site.targets.is_empty(),
                CallKind::Special => site.targets.len() == 1,
            };
            if !kind_ok {
                return HotOp::Fallback;
            }
            let signatures_ok = site.targets.iter().all(|&(cls, target)| {
                hot_helpers::call_virtual_target_signature_ok(program, site, cls, target)
            });
            let any_fast = site.targets.iter().any(|&(_, target)| {
                program
                    .methods
                    .get(target)
                    .is_some_and(|callee| hot_helpers::method_is_fast_virtual(program, callee))
            });
            if signatures_ok && any_fast {
                let arg_slots = super::super::parameter_local_slots(&site.parameters, true);
                match (u32::try_from(site_id), u16::try_from(arg_slots)) {
                    (Ok(id), Ok(slots)) => HotOp::CallVirtualFast(id, slots),
                    _ => HotOp::Fallback,
                }
            } else {
                HotOp::Fallback
            }
        }
        Op::Call(target) => {
            let callee = &program.methods[target];
            if callee.is_static
                && callee.native_hook.is_none()
                && !uses_implicit_monitor(callee)
                && program.direct_profile_call(callee).is_none()
            {
                let arg_slots = super::super::parameter_local_slots(&callee.parameters, false);
                match (u32::try_from(target), u16::try_from(arg_slots)) {
                    (Ok(id), Ok(slots)) => HotOp::CallStaticFast(id, slots),
                    _ => HotOp::Fallback,
                }
            } else {
                HotOp::Fallback
            }
        }
        Op::ReturnInt => HotOp::ReturnInt,
        Op::ReturnLong => HotOp::ReturnLong,
        Op::ReturnFloat => HotOp::ReturnFloat,
        Op::ReturnDouble => HotOp::ReturnDouble,
        Op::ReturnReference => HotOp::ReturnRef,
        Op::ReturnVoid => HotOp::ReturnVoid,
        _ => HotOp::Fallback,
    }
}
