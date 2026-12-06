// SPDX-License-Identifier: GPL-3.0-only
//! Compact 8-byte hot bytecode representation and safe peephole superinstructions.
//!
//! Derived deterministically from `IntProgram` at VM initialization. The compact
//! representation preserves instruction counting, quantum boundaries, branch
//! targets, and exception PCs.

use std::sync::Arc;

use super::{
    boxed_integral, byte_io, class_init, http_connection, protected_field_receiver, ui,
    uses_implicit_monitor, ArrayKind, CallKind, ClassId, Comparison, IntProgram, MethodProgram, Op,
    StringCall, ValueType,
};

pub(super) const NO_INIT_CLASS: u16 = u16::MAX;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum HotOp {
    /// Exit the hot burst loop so the standard interpreter handles this instruction.
    Fallback,
    Nop,

    // Constants & literals
    PushInt(i32),
    PushFloat(u32),
    PushLongIdx(u32),
    PushDoubleIdx(u32),
    PushNull,

    // Locals
    LoadInt(u16),
    LoadLong(u16),
    LoadFloat(u16),
    LoadDouble(u16),
    LoadRef(u16),
    StoreInt(u16),
    StoreLong(u16),
    StoreFloat(u16),
    StoreDouble(u16),
    StoreRef(u16),
    Inc(u16, i16),

    // Stack manipulation
    Pop,
    Pop2,
    Dup,
    Dup2,
    DupX1,
    Swap,

    // 32-bit integer arithmetic & bitwise
    AddI,
    SubI,
    MulI,
    DivI,
    RemI,
    NegI,
    AndI,
    OrI,
    XorI,
    ShlI,
    ShrI,
    UshrI,
    I2B,
    I2C,
    I2S,

    // 64-bit integer arithmetic & conversions
    AddL,
    SubL,
    MulL,
    DivL,
    RemL,
    NegL,
    AndL,
    OrL,
    XorL,
    ShlL,
    ShrL,
    UshrL,
    I2L,
    L2I,
    CmpL,

    // Float & Double arithmetic & conversions
    AddF,
    SubF,
    MulF,
    DivF,
    RemF,
    NegF,
    I2F,
    L2F,
    F2I,
    F2L,
    CmpF(i8),
    AddD,
    SubD,
    MulD,
    DivD,
    RemD,
    NegD,
    I2D,
    L2D,
    F2D,
    D2I,
    D2L,
    D2F,
    CmpD(i8),

    // Control flow
    Goto(u32),
    ZeroBrEq(u32),
    ZeroBrNe(u32),
    ZeroBrLt(u32),
    ZeroBrGe(u32),
    ZeroBrGt(u32),
    ZeroBrLe(u32),
    CmpBrEq(u32),
    CmpBrNe(u32),
    CmpBrLt(u32),
    CmpBrGe(u32),
    CmpBrGt(u32),
    CmpBrLe(u32),
    RefCmpBrEq(u32),
    RefCmpBrNe(u32),
    NullBr(u32),
    NonNullBr(u32),
    Switch(u32),

    // Arrays
    ArrayLen,
    ALoadByte,
    ALoadInt,
    ALoadShort,
    ALoadChar,
    ALoadLong,
    ALoadFloat,
    ALoadDouble,
    ALoadRef,
    AStoreByte,
    AStoreInt,
    AStoreShort,
    AStoreChar,
    AStoreLong,
    AStoreFloat,
    AStoreDouble,
    AStoreRef,
    ArrayCopyFast,

    // Static & instance fields (pre-resolved slots + O(1) owner class check)
    GetStaticFast {
        slot: u16,
        owner_class: u16,
    },
    PutStaticFast {
        slot: u16,
        owner_class: u16,
    },
    GetFieldFast {
        slot: u16,
        owner_class: u16,
    },
    PutFieldPrimFast {
        slot: u16,
        owner_class: u16,
    },
    PutFieldRefFast(u32),

    // Type checks, boxed primitives, monitors, calls, strings & returns
    CheckCast(ClassId),
    InstanceOf(ClassId),
    BoxedIntValue,
    StringLiteralCached(u32),
    CallStaticFast(u32),
    CallVirtualFast(u32),
    MonitorEnter,
    MonitorExit,
    StringLength,
    StringCharAt,
    StringGetChars,
    ReturnInt,
    ReturnLong,
    ReturnFloat,
    ReturnDouble,
    ReturnRef,
    ReturnVoid,

    // Universal 2-instruction peephole superinstructions (never cross jump targets,
    // never trap mid-pair, and only run when `remaining >= 2`).
    LoadIntLoadInt(u16, u16),
    LoadIntPush(u16, i16),
    LoadRefLoadInt(u16, u16),
    LoadLongLoadLong(u16, u16),
    LoadIntStoreInt(u16, u16),
    PushStoreInt(u16, i16),
    LoadIntAdd(u16),
    LoadIntSub(u16),
    LoadIntAnd(u16),
    LoadIntOr(u16),
    LoadIntXor(u16),
    PushAdd(i32),
    PushSub(i32),
    PushAnd(i32),
    PushOr(i32),
    PushXor(i32),
    PushShl(u8),
    PushShr(u8),
    PushUshr(u8),
    PushShlL(u8),
    PushShrL(u8),
    PushUshrL(u8),
    AddStoreInt(u16),
    SubStoreInt(u16),
    LoadIntI2L(u16),
    LoadIntZeroBrEq(u16, u16),
    LoadIntZeroBrNe(u16, u16),
    LoadIntCmpBrLt(u16, u16),
    LoadIntCmpBrGe(u16, u16),
    LoadIntCmpBrEq(u16, u16),
    LoadIntCmpBrNe(u16, u16),
    IncGoto {
        local: u16,
        delta: i8,
        target: u16,
    },
    GetStaticLoadInt {
        slot: u16,
        owner_class: u16,
        local: u16,
    },
    GetStaticPush {
        slot: u16,
        owner_class: u16,
        imm: i16,
    },
    LoadLongAdd(u16),
    LoadLongSub(u16),
    LoadLongAnd(u16),
    LoadLongOr(u16),
    LoadLongXor(u16),
    LoadLongStoreLong(u16, u16),
    ALoadUByte,
}

const _: () = assert!(std::mem::size_of::<HotOp>() <= 8);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum FastReturnKind {
    None,
    Plain,
    SyncInstance,
}

#[derive(Debug)]
pub(in crate::execution) struct HotMethod {
    pub(in crate::execution) ops: Box<[HotOp]>,
    pub(super) wide_consts: Box<[u64]>,
    pub(in crate::execution) return_kind: FastReturnKind,
    pub(super) owner_class: u16,
}

pub(in crate::execution) fn compile_program(program: &IntProgram) -> Arc<[HotMethod]> {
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

fn is_identity_store_type(descriptor: &[u8]) -> bool {
    !matches!(descriptor, b"Z" | b"B" | b"C" | b"S")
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
        if i + 2 < ops.len()
            && !is_target[i + 1]
            && !is_target[i + 2]
            && ops[i] == HotOp::ALoadByte
            && ops[i + 1] == HotOp::PushInt(0xff)
            && ops[i + 2] == HotOp::AndI
        {
            ops[i] = HotOp::ALoadUByte;
            i += 3;
            continue;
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

    HotMethod {
        ops: ops.into_boxed_slice(),
        wide_consts: wide_consts.into_boxed_slice(),
        return_kind,
        owner_class,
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
            if http_connection::static_string(field).is_some() {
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
            if !is_identity_store_type(&field.descriptor) {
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
            HotOp::PutStaticFast { slot, owner_class }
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
            let (Ok(slot), ClassId::User(owner_class)) =
                (u16::try_from(field.slot), symbolic_owner)
            else {
                return HotOp::Fallback;
            };
            HotOp::GetFieldFast { slot, owner_class }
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
            if matches!(
                field.value_type,
                ValueType::Int | ValueType::Long | ValueType::Float | ValueType::Double
            ) {
                if !is_identity_store_type(&field.descriptor) {
                    return HotOp::Fallback;
                }
                let (Ok(slot), ClassId::User(owner_class)) =
                    (u16::try_from(field.slot), symbolic_owner)
                else {
                    return HotOp::Fallback;
                };
                return HotOp::PutFieldPrimFast { slot, owner_class };
            }
            if matches!(field.value_type, ValueType::Reference(_))
                && symbolic_owner == field.owner
                && matches!(field.owner, ClassId::User(_))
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
            let all_pure = site.targets.iter().all(|&(cls, target)| {
                let Some(callee) = program.methods.get(target) else {
                    return false;
                };
                let class_ok = site.kind == CallKind::Special
                    || program.class_environment.is_assignable(cls, site.owner);
                class_ok
                    && !callee.is_static
                    && !callee.constructor
                    && callee.native_hook.is_none()
                    && callee.name == site.name
                    && callee.descriptor == site.descriptor
                    && callee.parameters.len() == site.parameters.len()
                    && ui::builtin_call(callee).is_none()
                    && byte_io::native_call(callee).is_none()
                    && http_connection::native_call(callee).is_none()
            });
            if all_pure {
                u32::try_from(site_id).map_or(HotOp::Fallback, HotOp::CallVirtualFast)
            } else {
                HotOp::Fallback
            }
        }
        Op::Call(target) => {
            let callee = &program.methods[target];
            if callee.is_static
                && callee.native_hook.is_none()
                && !uses_implicit_monitor(callee)
                && ui::builtin_call(callee).is_none()
            {
                u32::try_from(target).map_or(HotOp::Fallback, HotOp::CallStaticFast)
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

fn fuse_pair(first: HotOp, second: HotOp) -> Option<HotOp> {
    match (first, second) {
        (HotOp::LoadInt(a), HotOp::LoadInt(b)) => Some(HotOp::LoadIntLoadInt(a, b)),
        (HotOp::LoadInt(a), HotOp::PushInt(k)) => {
            i16::try_from(k).ok().map(|k| HotOp::LoadIntPush(a, k))
        }
        (HotOp::LoadRef(a), HotOp::LoadInt(b)) => Some(HotOp::LoadRefLoadInt(a, b)),
        (HotOp::LoadLong(a), HotOp::LoadLong(b)) => Some(HotOp::LoadLongLoadLong(a, b)),
        (HotOp::LoadLong(a), HotOp::StoreLong(b)) => Some(HotOp::LoadLongStoreLong(a, b)),
        (HotOp::LoadLong(a), HotOp::AddL) => Some(HotOp::LoadLongAdd(a)),
        (HotOp::LoadLong(a), HotOp::SubL) => Some(HotOp::LoadLongSub(a)),
        (HotOp::LoadLong(a), HotOp::AndL) => Some(HotOp::LoadLongAnd(a)),
        (HotOp::LoadLong(a), HotOp::OrL) => Some(HotOp::LoadLongOr(a)),
        (HotOp::LoadLong(a), HotOp::XorL) => Some(HotOp::LoadLongXor(a)),
        (HotOp::GetStaticFast { slot, owner_class }, HotOp::LoadInt(local)) => {
            Some(HotOp::GetStaticLoadInt {
                slot,
                owner_class,
                local,
            })
        }
        (HotOp::GetStaticFast { slot, owner_class }, HotOp::PushInt(k)) => {
            i16::try_from(k).ok().map(|imm| HotOp::GetStaticPush {
                slot,
                owner_class,
                imm,
            })
        }
        (HotOp::LoadInt(a), HotOp::StoreInt(b)) => Some(HotOp::LoadIntStoreInt(a, b)),
        (HotOp::PushInt(k), HotOp::StoreInt(a)) => {
            i16::try_from(k).ok().map(|k| HotOp::PushStoreInt(a, k))
        }
        (HotOp::LoadInt(a), HotOp::AddI) => Some(HotOp::LoadIntAdd(a)),
        (HotOp::LoadInt(a), HotOp::SubI) => Some(HotOp::LoadIntSub(a)),
        (HotOp::LoadInt(a), HotOp::AndI) => Some(HotOp::LoadIntAnd(a)),
        (HotOp::LoadInt(a), HotOp::OrI) => Some(HotOp::LoadIntOr(a)),
        (HotOp::LoadInt(a), HotOp::XorI) => Some(HotOp::LoadIntXor(a)),
        (HotOp::PushInt(k), HotOp::AddI) => Some(HotOp::PushAdd(k)),
        (HotOp::PushInt(k), HotOp::SubI) => Some(HotOp::PushSub(k)),
        (HotOp::PushInt(k), HotOp::AndI) => Some(HotOp::PushAnd(k)),
        (HotOp::PushInt(k), HotOp::OrI) => Some(HotOp::PushOr(k)),
        (HotOp::PushInt(k), HotOp::XorI) => Some(HotOp::PushXor(k)),
        (HotOp::PushInt(k), HotOp::ShlI) => Some(HotOp::PushShl((k as u32 & 31) as u8)),
        (HotOp::PushInt(k), HotOp::ShrI) => Some(HotOp::PushShr((k as u32 & 31) as u8)),
        (HotOp::PushInt(k), HotOp::UshrI) => Some(HotOp::PushUshr((k as u32 & 31) as u8)),
        (HotOp::PushInt(k), HotOp::ShlL) => Some(HotOp::PushShlL((k as u32 & 63) as u8)),
        (HotOp::PushInt(k), HotOp::ShrL) => Some(HotOp::PushShrL((k as u32 & 63) as u8)),
        (HotOp::PushInt(k), HotOp::UshrL) => Some(HotOp::PushUshrL((k as u32 & 63) as u8)),
        (HotOp::AddI, HotOp::StoreInt(a)) => Some(HotOp::AddStoreInt(a)),
        (HotOp::SubI, HotOp::StoreInt(a)) => Some(HotOp::SubStoreInt(a)),
        (HotOp::LoadInt(a), HotOp::I2L) => Some(HotOp::LoadIntI2L(a)),
        (HotOp::LoadInt(a), HotOp::ZeroBrEq(t)) => {
            u16::try_from(t).ok().map(|t| HotOp::LoadIntZeroBrEq(a, t))
        }
        (HotOp::LoadInt(a), HotOp::ZeroBrNe(t)) => {
            u16::try_from(t).ok().map(|t| HotOp::LoadIntZeroBrNe(a, t))
        }
        (HotOp::LoadInt(a), HotOp::CmpBrLt(t)) => {
            u16::try_from(t).ok().map(|t| HotOp::LoadIntCmpBrLt(a, t))
        }
        (HotOp::LoadInt(a), HotOp::CmpBrGe(t)) => {
            u16::try_from(t).ok().map(|t| HotOp::LoadIntCmpBrGe(a, t))
        }
        (HotOp::LoadInt(a), HotOp::CmpBrEq(t)) => {
            u16::try_from(t).ok().map(|t| HotOp::LoadIntCmpBrEq(a, t))
        }
        (HotOp::LoadInt(a), HotOp::CmpBrNe(t)) => {
            u16::try_from(t).ok().map(|t| HotOp::LoadIntCmpBrNe(a, t))
        }
        (HotOp::Inc(local, delta), HotOp::Goto(t)) => {
            match (i8::try_from(delta), u16::try_from(t)) {
                (Ok(delta), Ok(target)) => Some(HotOp::IncGoto {
                    local,
                    delta,
                    target,
                }),
                _ => None,
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hot_op_fits_in_eight_bytes() {
        assert!(std::mem::size_of::<HotOp>() <= 8);
    }

    #[test]
    fn peephole_fuses_common_pairs_and_respects_bounds() {
        assert_eq!(
            fuse_pair(HotOp::LoadInt(1), HotOp::LoadInt(2)),
            Some(HotOp::LoadIntLoadInt(1, 2))
        );
        assert_eq!(
            fuse_pair(HotOp::PushInt(0xff), HotOp::AndI),
            Some(HotOp::PushAnd(0xff))
        );
        assert_eq!(
            fuse_pair(HotOp::PushInt(8), HotOp::ShrL),
            Some(HotOp::PushShrL(8))
        );
        assert_eq!(
            fuse_pair(
                HotOp::GetStaticFast {
                    slot: 3,
                    owner_class: NO_INIT_CLASS
                },
                HotOp::LoadInt(4)
            ),
            Some(HotOp::GetStaticLoadInt {
                slot: 3,
                owner_class: NO_INIT_CLASS,
                local: 4
            })
        );
        assert_eq!(
            fuse_pair(HotOp::Inc(1, 1), HotOp::Goto(10)),
            Some(HotOp::IncGoto {
                local: 1,
                delta: 1,
                target: 10
            })
        );
        // Out-of-range i8 delta must not fuse.
        assert_eq!(fuse_pair(HotOp::Inc(1, 200), HotOp::Goto(10)), None);
    }
}
