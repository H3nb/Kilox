// SPDX-License-Identifier: GPL-3.0-only
//! Compact 8-byte hot bytecode representation and safe peephole superinstructions.
//!
//! Derived deterministically from `IntProgram` at VM initialization. The compact
//! representation preserves instruction counting, quantum boundaries, branch
//! targets, and exception PCs.

use super::{
    boxed_integral, byte_io, class_init, hot_helpers, protected_field_receiver,
    uses_implicit_monitor, ArrayKind, CallKind, ClassId, Comparison, FieldStorageKind, IntProgram,
    MethodProgram, Op, ReturnType, StringCall, Value, ValueType,
};

pub(super) const NO_INIT_CLASS: u16 = u16::MAX;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreNarrow {
    Identity,
    Bool,
    Byte,
    Char,
    Short,
}

impl StoreNarrow {
    #[inline(always)]
    pub(super) fn from_descriptor(descriptor: &[u8]) -> Self {
        match descriptor {
            b"Z" => Self::Bool,
            b"B" => Self::Byte,
            b"C" => Self::Char,
            b"S" => Self::Short,
            _ => Self::Identity,
        }
    }

    #[inline(always)]
    pub(super) fn apply(self, value: Value) -> Value {
        match (self, value) {
            (Self::Identity, v) => v,
            (Self::Bool, Value::Int(raw)) => Value::Int(raw & 1),
            (Self::Byte, Value::Int(raw)) => Value::Int(i32::from(raw as i8)),
            (Self::Char, Value::Int(raw)) => Value::Int(i32::from(raw as u16)),
            (Self::Short, Value::Int(raw)) => Value::Int(i32::from(raw as i16)),
            (_, v) => v,
        }
    }

    #[inline(always)]
    pub(super) fn apply_raw(self, value: Value) -> Option<u64> {
        match (self, value) {
            (Self::Identity, Value::Int(raw)) => Some(raw as u32 as u64),
            (Self::Identity, Value::Float(bits)) => Some(u64::from(bits)),
            (Self::Identity, Value::Long(raw)) => Some(raw as u64),
            (Self::Identity, Value::Double(bits)) => Some(bits),
            (Self::Bool, Value::Int(raw)) => Some((raw & 1) as u32 as u64),
            (Self::Byte, Value::Int(raw)) => Some(i32::from(raw as i8) as u32 as u64),
            (Self::Char, Value::Int(raw)) => Some(i32::from(raw as u16) as u32 as u64),
            (Self::Short, Value::Int(raw)) => Some(i32::from(raw as i16) as u32 as u64),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotOp {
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
        narrow: StoreNarrow,
    },
    GetFieldFast {
        slot: u16,
        owner_class: u16,
        kind: FieldStorageKind,
    },
    ThisGetFieldFast {
        slot: u16,
        owner_class: u16,
        kind: FieldStorageKind,
    },
    PutFieldPrimFast {
        slot: u16,
        owner_class: u16,
        narrow: StoreNarrow,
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
    CurrentTimeMillis,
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
    LoadRefLoadIntALoadByte(u16, u16),
    LoadRefLoadIntALoadUByte(u16, u16),
    LoadRefLoadIntALoadInt(u16, u16),
    GetStaticALoadByte {
        slot: u16,
        owner_class: u16,
        local: u16,
    },
    GetStaticALoadUByte {
        slot: u16,
        owner_class: u16,
        local: u16,
    },
}

const _: () = assert!(std::mem::size_of::<HotOp>() <= 8);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FastReturnKind {
    None,
    Plain,
    SyncInstance,
}

#[derive(Debug)]
pub struct HotMethod {
    pub ops: Box<[HotOp]>,
    pub(super) wide_consts: Box<[u64]>,
    pub return_kind: FastReturnKind,
    pub(super) owner_class: u16,
    pub(super) fast_virtual_callable: bool,
    pub(super) has_ref_params: bool,
    pub(crate) leaf: LeafPattern,
}

#[path = "hot_ops/leaf.rs"]
mod leaf;
#[path = "hot_ops/lower.rs"]
mod lower;
#[path = "hot_ops/peephole.rs"]
mod peephole;

pub(crate) use leaf::LeafPattern;
#[allow(unused_imports)]
pub use lower::{compile_program, get_or_compile, new_lazy_table};
#[cfg(test)]
use peephole::fuse_pair;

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
