// SPDX-License-Identifier: GPL-3.0-only
//! Arithmetic, shift, float/double, and compare-branch lowering helpers for `Lowerer`.

use super::lower::{Deferred, Lowerer, SlotKind};
use super::{CmpCond, Comparison, FloatBinOp, FloatUnaryOp, LongBinOp, Op, RegOp, ShiftKind};

impl<'a> Lowerer<'a> {
    pub(super) fn lower_int_bin(&mut self, pc: usize, op: Op) -> usize {
        let commutative = matches!(op, Op::Add | Op::Multiply | Op::And | Op::Or | Op::Xor);
        let len = self.deferred.len();
        if let Some(Deferred::ConstInt {
            val,
            pc: c_pc,
            slot: c_slot,
        }) = self.deferred.last().copied()
        {
            if let Some(imm_op) = make_int_imm_op(op, 0, 0, val) {
                let (src, absorbed, entry_pc, entry_depth) =
                    self.consume_lhs_before_const(SlotKind::Int, len, c_pc, c_slot);
                let (dst, extra) = self.alloc_dst(pc + 1, SlotKind::Int, true);
                let patched = patch_int_imm_op(imm_op, dst, src);
                self.emit(patched, 1 + absorbed + extra as u8, entry_pc, entry_depth);
                return 1 + extra;
            }
        } else if commutative && len >= 2 {
            if let (
                Deferred::ConstInt {
                    val,
                    pc: c_pc,
                    slot: c_slot,
                },
                Some(r_reg),
            ) = (
                self.deferred[len - 2],
                self.deferred[len - 1].local_reg(SlotKind::Int),
            ) {
                if let Some(imm_op) = make_int_imm_op(op, 0, 0, val) {
                    self.flush_prefix(2);
                    self.deferred.truncate(self.deferred.len() - 2);
                    let (dst, extra) = self.alloc_dst(pc + 1, SlotKind::Int, true);
                    let patched = patch_int_imm_op(imm_op, dst, r_reg);
                    self.emit(patched, 3 + extra as u8, c_pc, c_slot);
                    return 1 + extra;
                }
            }
        }
        let (lhs, rhs, absorbed, entry_pc, entry_depth) =
            self.take_reg2(SlotKind::Int, SlotKind::Int, pc);
        let (dst, extra) = self.alloc_dst(pc + 1, SlotKind::Int, true);
        let reg_op = match op {
            Op::Add => RegOp::AddI { dst, lhs, rhs },
            Op::Subtract => RegOp::SubI { dst, lhs, rhs },
            Op::Multiply => RegOp::MulI { dst, lhs, rhs },
            Op::And => RegOp::AndI { dst, lhs, rhs },
            Op::Or => RegOp::OrI { dst, lhs, rhs },
            Op::Xor => RegOp::XorI { dst, lhs, rhs },
            Op::ShiftLeft => RegOp::ShlI { dst, lhs, rhs },
            Op::ShiftRight => RegOp::ShrI { dst, lhs, rhs },
            _ => RegOp::UshrI { dst, lhs, rhs },
        };
        self.emit(reg_op, 1 + absorbed + extra as u8, entry_pc, entry_depth);
        1 + extra
    }

    pub(super) fn lower_long_shift(&mut self, pc: usize, kind: ShiftKind) -> usize {
        let len = self.deferred.len();
        if let Some(Deferred::ConstInt {
            val,
            pc: c_pc,
            slot: c_slot,
        }) = self.deferred.last().copied()
        {
            let shift = (val as u32 & 63) as u8;
            let (src, absorbed, entry_pc, entry_depth) =
                self.consume_lhs_before_const(SlotKind::Long, len, c_pc, c_slot);
            let (dst, extra) = self.alloc_dst(pc + 1, SlotKind::Long, true);
            self.emit(
                RegOp::ShiftLImm {
                    kind,
                    dst,
                    src,
                    shift,
                },
                1 + absorbed + extra as u8,
                entry_pc,
                entry_depth,
            );
            return 1 + extra;
        }
        let (lhs, rhs, absorbed, entry_pc, entry_depth) =
            self.take_reg2(SlotKind::Long, SlotKind::Int, pc);
        let (dst, extra) = self.alloc_dst(pc + 1, SlotKind::Long, true);
        self.emit(
            RegOp::ShiftL {
                kind,
                dst,
                lhs,
                rhs,
            },
            1 + absorbed + extra as u8,
            entry_pc,
            entry_depth,
        );
        1 + extra
    }

    pub(super) fn lower_cmp_branch(&mut self, pc: usize, cmp: Comparison, target: usize) {
        let Ok(target_u16) = u16::try_from(target) else {
            self.emit_fallback(pc);
            return;
        };
        let cond = CmpCond::from_comparison(cmp);
        let len = self.deferred.len();
        if let Some(Deferred::ConstInt {
            val,
            pc: c_pc,
            slot: c_slot,
        }) = self.deferred.last().copied()
        {
            if let Ok(imm) = i16::try_from(val) {
                let (lhs, absorbed, entry_pc, entry_depth) =
                    self.consume_lhs_before_const(SlotKind::Int, len, c_pc, c_slot);
                self.emit_branch(
                    RegOp::CmpBrImm {
                        cond,
                        lhs,
                        imm,
                        target: target_u16,
                    },
                    1 + absorbed,
                    entry_pc,
                    entry_depth,
                );
                return;
            }
        } else if len >= 2 {
            if let (
                Deferred::ConstInt {
                    val,
                    pc: c_pc,
                    slot: c_slot,
                },
                Some(r_reg),
            ) = (
                self.deferred[len - 2],
                self.deferred[len - 1].local_reg(SlotKind::Int),
            ) {
                if let Ok(imm) = i16::try_from(val) {
                    self.flush_prefix(2);
                    self.deferred.truncate(self.deferred.len() - 2);
                    self.emit_branch(
                        RegOp::CmpBrImm {
                            cond: cond.flip(),
                            lhs: r_reg,
                            imm,
                            target: target_u16,
                        },
                        3,
                        c_pc,
                        c_slot,
                    );
                    return;
                }
            }
        }
        let (lhs, rhs, absorbed, entry_pc, entry_depth) =
            self.take_reg2(SlotKind::Int, SlotKind::Int, pc);
        self.emit_branch(
            RegOp::CmpBr {
                cond,
                lhs,
                rhs,
                target: target_u16,
            },
            1 + absorbed,
            entry_pc,
            entry_depth,
        );
    }

    fn consume_lhs_before_const(
        &mut self,
        lhs_kind: SlotKind,
        len: usize,
        c_pc: u32,
        c_slot: u8,
    ) -> (u8, u8, u32, u8) {
        if len >= 2 {
            if let Some(l_reg) = self.deferred[len - 2].local_reg(lhs_kind) {
                let d_lhs = self.deferred[len - 2];
                self.flush_prefix(2);
                self.deferred.truncate(self.deferred.len() - 2);
                return (l_reg, 2, d_lhs.pc(), d_lhs.slot());
            }
        }
        self.flush_prefix(1);
        self.deferred.pop();
        self.mat_depth -= lhs_kind.width();
        (self.max_locals + self.mat_depth, 1, c_pc, c_slot)
    }

    pub(super) fn lower_long_bin(&mut self, pc: usize, op: Op) -> usize {
        let (lhs, rhs, absorbed, entry_pc, entry_depth) =
            self.take_reg2(SlotKind::Long, SlotKind::Long, pc);
        let (dst, extra) = self.alloc_dst(pc + 1, SlotKind::Long, true);
        let lop = match op {
            Op::AddLong => LongBinOp::Add,
            Op::SubtractLong => LongBinOp::Sub,
            Op::MultiplyLong => LongBinOp::Mul,
            Op::AndLong => LongBinOp::And,
            Op::OrLong => LongBinOp::Or,
            _ => LongBinOp::Xor,
        };
        self.emit(
            RegOp::LongBin {
                op: lop,
                dst,
                lhs,
                rhs,
            },
            1 + absorbed + extra as u8,
            entry_pc,
            entry_depth,
        );
        1 + extra
    }

    pub(super) fn lower_long_div_cmp(&mut self, pc: usize, op: Op) {
        self.flush_all();
        let entry_depth = self.mat_depth;
        let rhs = self.max_locals + self.mat_depth - 2;
        let lhs = rhs - 2;
        let lop = match op {
            Op::DivideLong => {
                self.mat_depth -= 2;
                LongBinOp::Div
            }
            Op::RemainderLong => {
                self.mat_depth -= 2;
                LongBinOp::Rem
            }
            _ => {
                self.mat_depth -= 3;
                LongBinOp::Cmp
            }
        };
        self.emit(
            RegOp::LongBin {
                op: lop,
                dst: lhs,
                lhs,
                rhs,
            },
            1,
            pc as u32,
            entry_depth,
        );
    }

    pub(super) fn lower_float_bin(&mut self, pc: usize, op: Op) {
        self.flush_all();
        let entry_depth = self.mat_depth;
        let rhs = self.max_locals + self.mat_depth - 1;
        let lhs = rhs - 1;
        self.mat_depth -= 1;
        let fop = match op {
            Op::AddFloat => FloatBinOp::Add,
            Op::SubtractFloat => FloatBinOp::Sub,
            Op::MultiplyFloat => FloatBinOp::Mul,
            Op::DivideFloat => FloatBinOp::Div,
            Op::RemainderFloat => FloatBinOp::Rem,
            Op::CompareFloat { nan_result } if nan_result < 0 => FloatBinOp::CmpLt,
            _ => FloatBinOp::CmpGt,
        };
        self.emit(
            RegOp::FloatBin {
                op: fop,
                dst: lhs,
                lhs,
                rhs,
            },
            1,
            pc as u32,
            entry_depth,
        );
    }

    pub(super) fn lower_double_bin(&mut self, pc: usize, op: Op) {
        self.flush_all();
        let entry_depth = self.mat_depth;
        let rhs = self.max_locals + self.mat_depth - 2;
        let lhs = rhs - 2;
        let (fop, shrink) = match op {
            Op::AddDouble => (FloatBinOp::Add, 2),
            Op::SubtractDouble => (FloatBinOp::Sub, 2),
            Op::MultiplyDouble => (FloatBinOp::Mul, 2),
            Op::DivideDouble => (FloatBinOp::Div, 2),
            Op::RemainderDouble => (FloatBinOp::Rem, 2),
            Op::CompareDouble { nan_result } if nan_result < 0 => (FloatBinOp::CmpLt, 3),
            _ => (FloatBinOp::CmpGt, 3),
        };
        self.mat_depth -= shrink;
        self.emit(
            RegOp::DoubleBin {
                op: fop,
                dst: lhs,
                lhs,
                rhs,
            },
            1,
            pc as u32,
            entry_depth,
        );
    }

    pub(super) fn lower_float_unary(&mut self, pc: usize, op: Op) {
        self.flush_all();
        let entry_depth = self.mat_depth;
        let (uop, in_w, out_w) = match op {
            Op::NegateFloat => (FloatUnaryOp::NegF, 1, 1),
            Op::IntToFloat => (FloatUnaryOp::I2F, 1, 1),
            Op::LongToFloat => (FloatUnaryOp::L2F, 2, 1),
            Op::FloatToInt => (FloatUnaryOp::F2I, 1, 1),
            Op::FloatToLong => (FloatUnaryOp::F2L, 1, 2),
            Op::NegateDouble => (FloatUnaryOp::NegD, 2, 2),
            Op::IntToDouble => (FloatUnaryOp::I2D, 1, 2),
            Op::LongToDouble => (FloatUnaryOp::L2D, 2, 2),
            Op::FloatToDouble => (FloatUnaryOp::F2D, 1, 2),
            Op::DoubleToInt => (FloatUnaryOp::D2I, 2, 1),
            Op::DoubleToLong => (FloatUnaryOp::D2L, 2, 2),
            _ => (FloatUnaryOp::D2F, 2, 1),
        };
        self.mat_depth -= in_w;
        let slot = self.max_locals + self.mat_depth;
        self.mat_depth += out_w;
        self.emit(
            RegOp::FloatUnary {
                op: uop,
                dst: slot,
                src: slot,
            },
            1,
            pc as u32,
            entry_depth,
        );
    }
}

fn make_int_imm_op(op: Op, dst: u8, src: u8, val: i32) -> Option<RegOp> {
    match op {
        Op::Add => i16::try_from(val)
            .ok()
            .map(|imm| RegOp::AddIImm { dst, src, imm }),
        Op::Subtract => i16::try_from(val)
            .ok()
            .map(|imm| RegOp::SubIImm { dst, src, imm }),
        Op::Multiply => i16::try_from(val)
            .ok()
            .map(|imm| RegOp::MulIImm { dst, src, imm }),
        Op::And => u16::try_from(val as u32)
            .ok()
            .map(|imm| RegOp::AndIImm { dst, src, imm }),
        Op::Or => u16::try_from(val as u32)
            .ok()
            .map(|imm| RegOp::OrIImm { dst, src, imm }),
        Op::Xor => u16::try_from(val as u32)
            .ok()
            .map(|imm| RegOp::XorIImm { dst, src, imm }),
        Op::ShiftLeft => Some(RegOp::ShlIImm {
            dst,
            src,
            shift: (val as u32 & 31) as u8,
        }),
        Op::ShiftRight => Some(RegOp::ShrIImm {
            dst,
            src,
            shift: (val as u32 & 31) as u8,
        }),
        Op::UnsignedShiftRight => Some(RegOp::UshrIImm {
            dst,
            src,
            shift: (val as u32 & 31) as u8,
        }),
        _ => None,
    }
}

fn patch_int_imm_op(op: RegOp, dst: u8, src: u8) -> RegOp {
    match op {
        RegOp::AddIImm { imm, .. } => RegOp::AddIImm { dst, src, imm },
        RegOp::SubIImm { imm, .. } => RegOp::SubIImm { dst, src, imm },
        RegOp::MulIImm { imm, .. } => RegOp::MulIImm { dst, src, imm },
        RegOp::AndIImm { imm, .. } => RegOp::AndIImm { dst, src, imm },
        RegOp::OrIImm { imm, .. } => RegOp::OrIImm { dst, src, imm },
        RegOp::XorIImm { imm, .. } => RegOp::XorIImm { dst, src, imm },
        RegOp::ShlIImm { shift, .. } => RegOp::ShlIImm { dst, src, shift },
        RegOp::ShrIImm { shift, .. } => RegOp::ShrIImm { dst, src, shift },
        RegOp::UshrIImm { shift, .. } => RegOp::UshrIImm { dst, src, shift },
        other => other,
    }
}
