// SPDX-License-Identifier: GPL-3.0-only
//! Lazy per-method table and core symbolic-stack lowerer state for `RegOp`.

use std::sync::{Arc, OnceLock};

use super::depth::analyze_method;
use super::leaf::detect_leaf_pattern;
use super::{
    class_init, hot_helpers, uses_implicit_monitor, ClassId, CompiledMethod, FastReturnKind,
    IntProgram, MethodProgram, Op, RegMethod, RegOp, ValueType, NO_INIT_CLASS, NO_REG_PC,
};

pub fn new_lazy_table(method_count: usize) -> Arc<[OnceLock<CompiledMethod>]> {
    let mut slots = Vec::with_capacity(method_count);
    slots.resize_with(method_count, OnceLock::new);
    Arc::from(slots.into_boxed_slice())
}

#[inline(always)]
pub fn get_or_compile<'a>(
    slots: &'a [OnceLock<CompiledMethod>],
    program: &IntProgram,
    method_id: usize,
) -> &'a CompiledMethod {
    if let Some(compiled) = slots[method_id].get() {
        return compiled;
    }
    compile_slot_cold(slots, program, method_id)
}

#[cold]
#[inline(never)]
fn compile_slot_cold<'a>(
    slots: &'a [OnceLock<CompiledMethod>],
    program: &IntProgram,
    method_id: usize,
) -> &'a CompiledMethod {
    slots[method_id].get_or_init(|| compile_method(program, &program.methods[method_id]))
}

pub fn compile_program(program: &IntProgram) -> Arc<[CompiledMethod]> {
    let methods: Vec<CompiledMethod> = program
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

fn compile_method(program: &IntProgram, method: &MethodProgram) -> CompiledMethod {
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
    let reg = compile_reg_method(program, method);

    CompiledMethod {
        reg,
        return_kind,
        owner_class,
        fast_virtual_callable,
        has_ref_params,
        leaf,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SlotKind {
    Int,
    Long,
    Float,
    Double,
    Ref,
}

impl SlotKind {
    pub(super) const fn width(self) -> u8 {
        match self {
            Self::Long | Self::Double => 2,
            Self::Int | Self::Float | Self::Ref => 1,
        }
    }

    pub(super) const fn from_value_type(ty: ValueType) -> Self {
        match ty {
            ValueType::Int => Self::Int,
            ValueType::Long => Self::Long,
            ValueType::Float => Self::Float,
            ValueType::Double => Self::Double,
            ValueType::Reference(_) => Self::Ref,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Deferred {
    Local {
        reg: u8,
        kind: SlotKind,
        pc: u32,
        slot: u8,
    },
    ConstInt {
        val: i32,
        pc: u32,
        slot: u8,
    },
}

impl Deferred {
    pub(super) const fn width(self) -> u8 {
        match self {
            Self::Local { kind, .. } => kind.width(),
            Self::ConstInt { .. } => 1,
        }
    }

    pub(super) const fn pc(self) -> u32 {
        match self {
            Self::Local { pc, .. } | Self::ConstInt { pc, .. } => pc,
        }
    }

    pub(super) const fn slot(self) -> u8 {
        match self {
            Self::Local { slot, .. } | Self::ConstInt { slot, .. } => slot,
        }
    }

    pub(super) fn local_reg(self, expected: SlotKind) -> Option<u8> {
        match self {
            Self::Local { reg, kind, .. } if kind == expected => Some(reg),
            _ => None,
        }
    }
}

pub(super) struct UnfusedEntryStub {
    pub(super) op: RegOp,
    pub(super) pc: u32,
    pub(super) entry_depth: u8,
    pub(super) next_pc: u32,
    pub(super) next_depth: u8,
    pub(super) next_reg_pc: u16,
}

pub(super) struct Lowerer<'a> {
    pub(super) program: &'a IntProgram,
    pub(super) method: &'a MethodProgram,
    pub(super) depths: &'a [Option<u8>],
    pub(super) is_boundary: &'a [bool],
    pub(super) max_locals: u8,
    pub(super) ops: Vec<RegOp>,
    pub(super) step_weights: Vec<u8>,
    pub(super) pc_map: Vec<u32>,
    pub(super) entry_depths: Vec<u8>,
    pub(super) pc_to_reg: Vec<u16>,
    pub(super) wide_consts: Vec<u64>,
    pub(super) branch_patches: Vec<usize>,
    pub(super) unfused_stubs: Vec<UnfusedEntryStub>,
    pub(super) deferred: Vec<Deferred>,
    pub(super) mat_depth: u8,
}

impl<'a> Lowerer<'a> {
    pub(super) fn cur_depth(&self) -> u8 {
        let def: u8 = self.deferred.iter().map(|d| d.width()).sum();
        self.mat_depth + def
    }

    pub(super) fn local_ok(&self, local: usize, width: u8) -> Option<u8> {
        let end = local.checked_add(usize::from(width))?;
        (end <= usize::from(self.max_locals)).then_some(local as u8)
    }

    pub(super) fn emit(&mut self, op: RegOp, weight: u8, entry_pc: u32, entry_depth: u8) -> usize {
        let reg_pc = self.ops.len();
        self.pc_to_reg[entry_pc as usize] = reg_pc as u16;
        self.ops.push(op);
        self.step_weights.push(weight);
        self.pc_map.push(entry_pc);
        self.entry_depths.push(entry_depth);
        reg_pc
    }

    pub(super) fn emit_branch(&mut self, op: RegOp, weight: u8, entry_pc: u32, entry_depth: u8) {
        let reg_pc = self.emit(op, weight, entry_pc, entry_depth);
        self.branch_patches.push(reg_pc);
    }

    pub(super) fn flush_prefix(&mut self, keep: usize) {
        let count = self.deferred.len().saturating_sub(keep);
        for i in 0..count {
            let d = self.deferred[i];
            let dst = self.max_locals + d.slot();
            let op = match d {
                Deferred::Local {
                    reg,
                    kind: SlotKind::Int,
                    ..
                } => RegOp::MoveInt { dst, src: reg },
                Deferred::Local {
                    reg,
                    kind: SlotKind::Float | SlotKind::Ref,
                    ..
                } => RegOp::MoveWord { dst, src: reg },
                Deferred::Local {
                    reg,
                    kind: SlotKind::Long | SlotKind::Double,
                    ..
                } => RegOp::MoveWide { dst, src: reg },
                Deferred::ConstInt { val, .. } => RegOp::LoadConstI32 { dst, val },
            };
            self.emit(op, 1, d.pc(), d.slot());
            self.mat_depth += d.width();
        }
        self.deferred.drain(..count);
    }

    pub(super) fn flush_all(&mut self) {
        self.flush_prefix(0);
    }

    pub(super) fn emit_fallback(&mut self, pc: usize) {
        self.flush_all();
        self.emit(RegOp::Fallback, 1, pc as u32, self.mat_depth);
        if let Some(Some(next_d)) = self.depths.get(pc + 1) {
            self.mat_depth = *next_d;
        }
    }

    pub(super) fn take_reg1(&mut self, kind: SlotKind, pc: usize) -> (u8, u8, u32, u8) {
        if let Some(d) = self.deferred.last().copied() {
            if let Some(reg) = d.local_reg(kind) {
                self.flush_prefix(1);
                self.deferred.pop();
                return (reg, 1, d.pc(), d.slot());
            }
        }
        self.flush_all();
        let entry_depth = self.mat_depth;
        self.mat_depth -= kind.width();
        (self.max_locals + self.mat_depth, 0, pc as u32, entry_depth)
    }

    pub(super) fn take_reg2(
        &mut self,
        k_lhs: SlotKind,
        k_rhs: SlotKind,
        pc: usize,
    ) -> (u8, u8, u8, u32, u8) {
        let len = self.deferred.len();
        if len >= 2 {
            let (d_lhs, d_rhs) = (self.deferred[len - 2], self.deferred[len - 1]);
            if let (Some(l), Some(r)) = (d_lhs.local_reg(k_lhs), d_rhs.local_reg(k_rhs)) {
                self.flush_prefix(2);
                self.deferred.truncate(self.deferred.len() - 2);
                return (l, r, 2, d_lhs.pc(), d_lhs.slot());
            }
        }
        if let Some(d_rhs) = self.deferred.last().copied() {
            if let Some(r) = d_rhs.local_reg(k_rhs) {
                self.flush_prefix(1);
                self.deferred.pop();
                let entry_depth = d_rhs.slot();
                self.mat_depth -= k_lhs.width();
                return (
                    self.max_locals + self.mat_depth,
                    r,
                    1,
                    d_rhs.pc(),
                    entry_depth,
                );
            }
        }
        self.flush_all();
        let entry_depth = self.mat_depth;
        let rhs = self.max_locals + self.mat_depth - k_rhs.width();
        self.mat_depth -= k_lhs.width() + k_rhs.width();
        let lhs = self.max_locals + self.mat_depth;
        (lhs, rhs, 0, pc as u32, entry_depth)
    }

    pub(super) fn take_reg3(
        &mut self,
        k0: SlotKind,
        k1: SlotKind,
        k2: SlotKind,
        pc: usize,
    ) -> (u8, u8, u8, u8, u32, u8) {
        let len = self.deferred.len();
        if len >= 3 {
            let (d0, d1, d2) = (
                self.deferred[len - 3],
                self.deferred[len - 2],
                self.deferred[len - 1],
            );
            if let (Some(r0), Some(r1), Some(r2)) =
                (d0.local_reg(k0), d1.local_reg(k1), d2.local_reg(k2))
            {
                self.flush_prefix(3);
                self.deferred.truncate(self.deferred.len() - 3);
                return (r0, r1, r2, 3, d0.pc(), d0.slot());
            }
        }
        if len >= 2 {
            let (d1, d2) = (self.deferred[len - 2], self.deferred[len - 1]);
            if let (Some(r1), Some(r2)) = (d1.local_reg(k1), d2.local_reg(k2)) {
                self.flush_prefix(2);
                self.deferred.truncate(self.deferred.len() - 2);
                let entry_depth = d1.slot();
                self.mat_depth -= k0.width();
                return (
                    self.max_locals + self.mat_depth,
                    r1,
                    r2,
                    2,
                    d1.pc(),
                    entry_depth,
                );
            }
        }
        if let Some(d2) = self.deferred.last().copied() {
            if let Some(r2) = d2.local_reg(k2) {
                self.flush_prefix(1);
                self.deferred.pop();
                let entry_depth = d2.slot();
                let r1 = self.max_locals + self.mat_depth - k1.width();
                self.mat_depth -= k0.width() + k1.width();
                let r0 = self.max_locals + self.mat_depth;
                return (r0, r1, r2, 1, d2.pc(), entry_depth);
            }
        }
        self.flush_all();
        let entry_depth = self.mat_depth;
        let r2 = self.max_locals + self.mat_depth - k2.width();
        let r1 = r2 - k1.width();
        self.mat_depth -= k0.width() + k1.width() + k2.width();
        let r0 = self.max_locals + self.mat_depth;
        (r0, r1, r2, 0, pc as u32, entry_depth)
    }

    pub(super) fn alloc_dst(
        &mut self,
        after_pc: usize,
        kind: SlotKind,
        allow_fold: bool,
    ) -> (u8, usize) {
        if allow_fold && after_pc < self.method.instructions.len() && !self.is_boundary[after_pc] {
            let local = match (kind, self.method.instructions[after_pc].op) {
                (SlotKind::Int, Op::StoreInt(l))
                | (SlotKind::Float, Op::StoreFloat(l))
                | (SlotKind::Ref, Op::StoreReference(l))
                | (SlotKind::Long, Op::StoreLong(l))
                | (SlotKind::Double, Op::StoreDouble(l)) => Some(l),
                _ => None,
            };
            if let Some(reg) = local.and_then(|l| self.local_ok(l, kind.width())) {
                return (reg, 1);
            }
        }
        let dst = self.max_locals + self.mat_depth;
        self.mat_depth += kind.width();
        (dst, 0)
    }
}

fn compile_reg_method(program: &IntProgram, method: &MethodProgram) -> Option<RegMethod> {
    let layout = analyze_method(program, method)?;
    let len = method.instructions.len();
    if len >= (u16::MAX as usize) - 1 {
        return None;
    }
    let mut lowerer = Lowerer {
        program,
        method,
        depths: &layout.depths,
        is_boundary: &layout.is_boundary,
        max_locals: method.max_locals as u8,
        ops: Vec::with_capacity(len),
        step_weights: Vec::with_capacity(len),
        pc_map: Vec::with_capacity(len),
        entry_depths: Vec::with_capacity(len),
        pc_to_reg: vec![NO_REG_PC; len],
        wide_consts: Vec::new(),
        branch_patches: Vec::new(),
        unfused_stubs: Vec::new(),
        deferred: Vec::with_capacity(8),
        mat_depth: 0,
    };

    let mut pc = 0;
    while pc < len {
        let Some(depth) = layout.depths[pc] else {
            lowerer.flush_all();
            pc += 1;
            continue;
        };
        if layout.is_boundary[pc] {
            lowerer.flush_all();
            lowerer.mat_depth = depth;
        }
        pc += lowerer.lower_instruction(pc);
    }
    lowerer.flush_all();

    let needs_sentinel = lowerer.ops.last().is_none_or(|last| {
        !matches!(
            last,
            RegOp::Fallback
                | RegOp::Goto { .. }
                | RegOp::IncGoto { .. }
                | RegOp::Switch { .. }
                | RegOp::ReturnWord { .. }
                | RegOp::ReturnWide { .. }
                | RegOp::ReturnVoid
        )
    });
    if needs_sentinel {
        lowerer.ops.push(RegOp::Fallback);
        lowerer.step_weights.push(1);
        lowerer.pc_map.push(len as u32);
        lowerer.entry_depths.push(0);
    }

    for reg_pc in lowerer.branch_patches {
        let target_ref = match &mut lowerer.ops[reg_pc] {
            RegOp::Goto { target }
            | RegOp::IncGoto { target, .. }
            | RegOp::CmpBr { target, .. }
            | RegOp::CmpBrImm { target, .. }
            | RegOp::RefCmpBr { target, .. }
            | RegOp::NullBr { target, .. } => target,
            _ => continue,
        };
        let resolved = *lowerer.pc_to_reg.get(*target_ref as usize)?;
        if resolved == NO_REG_PC {
            return None;
        }
        *target_ref = resolved;
    }

    // Append out-of-line 1-step entry stubs for fused trapping ArrayLoad ops so
    // resuming at the interior ArrayLoad PC (e.g., budget == 1) still runs hot
    // with zero overhead on the main fused path.
    for stub in lowerer.unfused_stubs {
        if lowerer.ops.len() + 2 >= u16::MAX as usize
            || lowerer.pc_to_reg[stub.pc as usize] != NO_REG_PC
        {
            continue;
        }
        let stub_pc = lowerer.ops.len() as u16;
        lowerer.pc_to_reg[stub.pc as usize] = stub_pc;
        lowerer.ops.push(stub.op);
        lowerer.step_weights.push(1);
        lowerer.pc_map.push(stub.pc);
        lowerer.entry_depths.push(stub.entry_depth);
        lowerer.ops.push(RegOp::Goto {
            target: stub.next_reg_pc,
        });
        lowerer.step_weights.push(0);
        lowerer.pc_map.push(stub.next_pc);
        lowerer.entry_depths.push(stub.next_depth);
    }

    Some(RegMethod {
        ops: lowerer.ops.into_boxed_slice(),
        step_weights: lowerer.step_weights.into_boxed_slice(),
        pc_map: lowerer.pc_map.into_boxed_slice(),
        entry_depths: lowerer.entry_depths.into_boxed_slice(),
        pc_to_reg: lowerer.pc_to_reg.into_boxed_slice(),
        wide_consts: lowerer.wide_consts.into_boxed_slice(),
    })
}
