// SPDX-License-Identifier: GPL-3.0-only
//! Compact 8-byte orthogonal register IR (`RegOp`) compiled lazily per method.
//!
//! Registers `0..max_locals` alias frame locals (`base_slot + r`) and
//! `max_locals..max_locals + max_stack` alias canonical operand stack slots
//! (`stack_base + depth`) inside S6c's unified SoA `ThreadStack`.

use super::{
    byte_io, class_init, hot_helpers, protected_field_receiver, uses_implicit_monitor, ArrayKind,
    CallKind, ClassId, Comparison, FieldStorageKind, IntProgram, MethodProgram, Op, ReturnType,
    ValueType,
};

pub(super) const NO_INIT_CLASS: u16 = u16::MAX;
pub(super) const NO_REG_PC: u16 = u16::MAX;

#[path = "reg_ir/depth.rs"]
mod depth;
#[path = "reg_ir/helpers.rs"]
pub(super) mod helpers;
#[path = "reg_ir/leaf.rs"]
mod leaf;
#[path = "reg_ir/lower.rs"]
mod lower;
#[path = "reg_ir/lower_alu.rs"]
mod lower_alu;
#[path = "reg_ir/lower_dispatch.rs"]
mod lower_dispatch;
#[path = "reg_ir/lower_mem.rs"]
mod lower_mem;
#[path = "reg_ir/op.rs"]
mod op;
#[path = "reg_ir/ops_extra.rs"]
pub(super) mod ops_extra;
#[path = "reg_ir/ops_misc.rs"]
pub(super) mod ops_misc;

pub(crate) use leaf::LeafPattern;
#[allow(unused_imports)]
pub use lower::{compile_program, get_or_compile, new_lazy_table};
#[allow(unused_imports)]
pub use op::{
    ALoadKind, AStoreKind, CmpCond, CompiledMethod, FastReturnKind, FloatBinOp, FloatUnaryOp,
    IntUnaryOp, LongBinOp, RegMethod, RegOp, ShiftKind, StoreNarrow,
};
