// SPDX-License-Identifier: GPL-3.0-only
//! Compact 8-byte RegOp instruction definitions and compiled method metadata.

use super::{ClassId, FieldStorageKind, LeafPattern};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum StoreNarrow {
    Identity = 0,
    Bool = 1,
    Byte = 2,
    Char = 3,
    Short = 4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum FastReturnKind {
    None = 0,
    Plain = 1,
    SyncInstance = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum CmpCond {
    Eq = 0,
    Ne = 1,
    Lt = 2,
    Ge = 3,
    Gt = 4,
    Le = 5,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum IntUnaryOp {
    Neg = 0,
    I2B = 1,
    I2C = 2,
    I2S = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ShiftKind {
    Shl = 0,
    Shr = 1,
    Ushr = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum LongBinOp {
    Add = 0,
    Sub = 1,
    Mul = 2,
    Div = 3,
    Rem = 4,
    And = 5,
    Or = 6,
    Xor = 7,
    Cmp = 8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum FloatBinOp {
    Add = 0,
    Sub = 1,
    Mul = 2,
    Div = 3,
    Rem = 4,
    CmpLt = 5,
    CmpGt = 6,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum FloatUnaryOp {
    NegF = 0,
    I2F = 1,
    L2F = 2,
    F2I = 3,
    F2L = 4,
    NegD = 5,
    I2D = 6,
    L2D = 7,
    F2D = 8,
    D2I = 9,
    D2L = 10,
    D2F = 11,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ALoadKind {
    Short = 0,
    Char = 1,
    Long = 2,
    Float = 3,
    Double = 4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum AStoreKind {
    Short = 0,
    Char = 1,
    Long = 2,
    Float = 3,
    Double = 4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegOp {
    Fallback,
    Nop,
    // Constants & Moves
    LoadConstI32 {
        dst: u8,
        val: i32,
    },
    LoadConstF32 {
        dst: u8,
        bits: u32,
    },
    LoadConstL {
        dst: u8,
        idx: u32,
    },
    LoadConstD {
        dst: u8,
        idx: u32,
    },
    LoadNull {
        dst: u8,
    },
    MoveInt {
        dst: u8,
        src: u8,
    },
    MoveWord {
        dst: u8,
        src: u8,
    },
    MoveWide {
        dst: u8,
        src: u8,
    },
    Inc {
        reg: u8,
        delta: i16,
    },
    IncGoto {
        reg: u8,
        delta: i8,
        target: u16,
    },
    // Stack manipulation
    Pop {
        slot: u8,
    },
    Pop2 {
        slot: u8,
    },
    Dup2 {
        base: u8,
    },
    DupX1 {
        base: u8,
    },
    Swap {
        base: u8,
    },
    // 32-bit integer register-register ALU
    AddI {
        dst: u8,
        lhs: u8,
        rhs: u8,
    },
    SubI {
        dst: u8,
        lhs: u8,
        rhs: u8,
    },
    MulI {
        dst: u8,
        lhs: u8,
        rhs: u8,
    },
    DivI {
        dst: u8,
        lhs: u8,
        rhs: u8,
    },
    RemI {
        dst: u8,
        lhs: u8,
        rhs: u8,
    },
    AndI {
        dst: u8,
        lhs: u8,
        rhs: u8,
    },
    OrI {
        dst: u8,
        lhs: u8,
        rhs: u8,
    },
    XorI {
        dst: u8,
        lhs: u8,
        rhs: u8,
    },
    ShlI {
        dst: u8,
        lhs: u8,
        rhs: u8,
    },
    ShrI {
        dst: u8,
        lhs: u8,
        rhs: u8,
    },
    UshrI {
        dst: u8,
        lhs: u8,
        rhs: u8,
    },
    IntUnary {
        op: IntUnaryOp,
        dst: u8,
        src: u8,
    },
    // 32-bit integer immediate ALU
    AddIImm {
        dst: u8,
        src: u8,
        imm: i16,
    },
    SubIImm {
        dst: u8,
        src: u8,
        imm: i16,
    },
    MulIImm {
        dst: u8,
        src: u8,
        imm: i16,
    },
    AndIImm {
        dst: u8,
        src: u8,
        imm: u16,
    },
    OrIImm {
        dst: u8,
        src: u8,
        imm: u16,
    },
    XorIImm {
        dst: u8,
        src: u8,
        imm: u16,
    },
    ShlIImm {
        dst: u8,
        src: u8,
        shift: u8,
    },
    ShrIImm {
        dst: u8,
        src: u8,
        shift: u8,
    },
    UshrIImm {
        dst: u8,
        src: u8,
        shift: u8,
    },
    // 64-bit long ALU & conversions
    LongBin {
        op: LongBinOp,
        dst: u8,
        lhs: u8,
        rhs: u8,
    },
    NegL {
        dst: u8,
        src: u8,
    },
    ShiftL {
        kind: ShiftKind,
        dst: u8,
        lhs: u8,
        rhs: u8,
    },
    ShiftLImm {
        kind: ShiftKind,
        dst: u8,
        src: u8,
        shift: u8,
    },
    I2L {
        dst: u8,
        src: u8,
    },
    L2I {
        dst: u8,
        src: u8,
    },
    // Float & Double arithmetic, comparisons, and conversions
    FloatBin {
        op: FloatBinOp,
        dst: u8,
        lhs: u8,
        rhs: u8,
    },
    DoubleBin {
        op: FloatBinOp,
        dst: u8,
        lhs: u8,
        rhs: u8,
    },
    FloatUnary {
        op: FloatUnaryOp,
        dst: u8,
        src: u8,
    },
    // Control flow
    Goto {
        target: u16,
    },
    CmpBr {
        cond: CmpCond,
        lhs: u8,
        rhs: u8,
        target: u16,
    },
    CmpBrImm {
        cond: CmpCond,
        lhs: u8,
        imm: i16,
        target: u16,
    },
    RefCmpBr {
        eq: bool,
        lhs: u8,
        rhs: u8,
        target: u16,
    },
    NullBr {
        if_null: bool,
        src: u8,
        target: u16,
    },
    Switch {
        src: u8,
        id: u32,
    },
    // Arrays
    ArrayLen {
        dst: u8,
        arr: u8,
    },
    ALoadInt {
        dst: u8,
        arr: u8,
        idx: u8,
    },
    ALoadByte {
        dst: u8,
        arr: u8,
        idx: u8,
    },
    ALoadUByte {
        dst: u8,
        arr: u8,
        idx: u8,
    },
    ALoadOther {
        kind: ALoadKind,
        dst: u8,
        arr: u8,
        idx: u8,
    },
    ALoadRef {
        dst: u8,
        arr: u8,
        idx: u8,
    },
    AStoreInt {
        arr: u8,
        idx: u8,
        val: u8,
    },
    AStoreByte {
        arr: u8,
        idx: u8,
        val: u8,
    },
    AStoreOther {
        kind: AStoreKind,
        arr: u8,
        idx: u8,
        val: u8,
    },
    AStoreRef {
        arr: u8,
        idx: u8,
        val: u8,
    },
    ArrayCopyFast {
        base: u8,
    },
    // Static & instance fields
    GetStatic {
        dst: u8,
        slot: u16,
        owner_class: u16,
    },
    PutStatic {
        src: u8,
        narrow: StoreNarrow,
        slot: u16,
        owner_class: u16,
    },
    GetField {
        dst: u8,
        obj: u8,
        slot: u16,
        owner_class: u16,
        kind: FieldStorageKind,
    },
    PutFieldPrim {
        obj: u8,
        val: u8,
        slot: u16,
        owner_class: u16,
        narrow: StoreNarrow,
    },
    PutFieldRef {
        obj: u8,
        val: u8,
        field_id: u32,
    },
    // Type checks, boxed primitives, strings, monitors, calls & returns
    CheckCast {
        src: u8,
        target: ClassId,
    },
    InstanceOf {
        dst: u8,
        src: u8,
        target: ClassId,
    },
    BoxedIntValue {
        dst: u8,
        src: u8,
    },
    CurrentTimeMillis {
        dst: u8,
    },
    StringLiteralCached {
        dst: u8,
        idx: u32,
    },
    MonitorEnter {
        src: u8,
    },
    MonitorExit {
        src: u8,
    },
    StringLength {
        dst: u8,
        src: u8,
    },
    StringCharAt {
        dst: u8,
        str_reg: u8,
        idx: u8,
    },
    StringGetChars {
        base: u8,
    },
    CallStatic {
        target: u32,
        arg_end: u8,
        arg_slots: u8,
    },
    CallVirtual {
        site_id: u32,
        arg_end: u8,
        arg_slots: u8,
    },
    ReturnWord {
        src: u8,
    },
    ReturnWide {
        src: u8,
    },
    ReturnVoid,
}

const _: () = assert!(std::mem::size_of::<RegOp>() <= 8);

#[derive(Debug)]
pub struct RegMethod {
    pub ops: Box<[RegOp]>,
    pub step_weights: Box<[u8]>,
    pub pc_map: Box<[u32]>,
    pub entry_depths: Box<[u8]>,
    pub pc_to_reg: Box<[u16]>,
    pub(in crate::execution::vm) wide_consts: Box<[u64]>,
}

#[derive(Debug)]
pub struct CompiledMethod {
    pub reg: Option<RegMethod>,
    pub return_kind: FastReturnKind,
    pub(in crate::execution::vm) owner_class: u16,
    pub(in crate::execution::vm) fast_virtual_callable: bool,
    pub(in crate::execution::vm) has_ref_params: bool,
    pub(crate) leaf: LeafPattern,
}
