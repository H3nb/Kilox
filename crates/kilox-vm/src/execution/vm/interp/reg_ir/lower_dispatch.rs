// SPDX-License-Identifier: MPL-2.0
//! Per-instruction lowering dispatch table from JVM `Op` to `RegOp`.

use super::super::{boxed_integral, StringCall};
use super::lower::{Deferred, Lowerer, SlotKind};
use super::{CmpCond, Comparison, IntUnaryOp, Op, RegOp, ShiftKind};

impl<'a> Lowerer<'a> {
    fn defer_local(&mut self, pc: usize, local: usize, kind: SlotKind) -> usize {
        if let Some(reg) = self.local_ok(local, kind.width()) {
            let slot = self.cur_depth();
            self.deferred.push(Deferred::Local {
                reg,
                kind,
                pc: pc as u32,
                slot,
            });
        } else {
            self.emit_fallback(pc);
        }
        1
    }

    fn lower_store(&mut self, pc: usize, local: usize, kind: SlotKind) -> usize {
        let Some(dst) = self.local_ok(local, kind.width()) else {
            self.emit_fallback(pc);
            return 1;
        };
        if kind == SlotKind::Int {
            if let Some(Deferred::ConstInt {
                val,
                pc: c_pc,
                slot,
            }) = self.deferred.last().copied()
            {
                self.flush_prefix(1);
                self.deferred.pop();
                self.emit(RegOp::LoadConstI32 { dst, val }, 2, c_pc, slot);
                return 1;
            }
        }
        let (src, absorbed, entry_pc, entry_depth) = self.take_reg1(kind, pc);
        let op = match kind {
            SlotKind::Int => RegOp::MoveInt { dst, src },
            SlotKind::Float | SlotKind::Ref => RegOp::MoveWord { dst, src },
            SlotKind::Long | SlotKind::Double => RegOp::MoveWide { dst, src },
        };
        self.emit(op, 1 + absorbed, entry_pc, entry_depth);
        1
    }

    // file-size: flat dispatch table
    pub(super) fn lower_instruction(&mut self, pc: usize) -> usize {
        let op = self.method.instructions[pc].op;
        match op {
            Op::Nop => {
                self.flush_all();
                self.emit(RegOp::Nop, 1, pc as u32, self.mat_depth);
                1
            }
            Op::Push(val) => {
                let slot = self.cur_depth();
                self.deferred.push(Deferred::ConstInt {
                    val,
                    pc: pc as u32,
                    slot,
                });
                1
            }
            Op::LoadInt(l) => self.defer_local(pc, l, SlotKind::Int),
            Op::LoadLong(l) => self.defer_local(pc, l, SlotKind::Long),
            Op::LoadFloat(l) => self.defer_local(pc, l, SlotKind::Float),
            Op::LoadDouble(l) => self.defer_local(pc, l, SlotKind::Double),
            Op::LoadReference(l) => self.defer_local(pc, l, SlotKind::Ref),
            Op::PushFloat(bits) => {
                self.flush_all();
                let entry_depth = self.mat_depth;
                let (dst, extra) = self.alloc_dst(pc + 1, SlotKind::Float, true);
                self.emit(
                    RegOp::LoadConstF32 { dst, bits },
                    1 + extra as u8,
                    pc as u32,
                    entry_depth,
                );
                1 + extra
            }
            Op::PushLong(v) => {
                let Ok(idx) = u32::try_from(self.wide_consts.len()) else {
                    self.emit_fallback(pc);
                    return 1;
                };
                self.wide_consts.push(v as u64);
                self.flush_all();
                let entry_depth = self.mat_depth;
                let (dst, extra) = self.alloc_dst(pc + 1, SlotKind::Long, true);
                self.emit(
                    RegOp::LoadConstL { dst, idx },
                    1 + extra as u8,
                    pc as u32,
                    entry_depth,
                );
                1 + extra
            }
            Op::PushDouble(bits) => {
                let Ok(idx) = u32::try_from(self.wide_consts.len()) else {
                    self.emit_fallback(pc);
                    return 1;
                };
                self.wide_consts.push(bits);
                self.flush_all();
                let entry_depth = self.mat_depth;
                let (dst, extra) = self.alloc_dst(pc + 1, SlotKind::Double, true);
                self.emit(
                    RegOp::LoadConstD { dst, idx },
                    1 + extra as u8,
                    pc as u32,
                    entry_depth,
                );
                1 + extra
            }
            Op::PushNull => {
                self.flush_all();
                let entry_depth = self.mat_depth;
                let (dst, extra) = self.alloc_dst(pc + 1, SlotKind::Ref, true);
                self.emit(
                    RegOp::LoadNull { dst },
                    1 + extra as u8,
                    pc as u32,
                    entry_depth,
                );
                1 + extra
            }
            Op::StoreInt(l) => self.lower_store(pc, l, SlotKind::Int),
            Op::StoreFloat(l) => self.lower_store(pc, l, SlotKind::Float),
            Op::StoreReference(l) => self.lower_store(pc, l, SlotKind::Ref),
            Op::StoreLong(l) => self.lower_store(pc, l, SlotKind::Long),
            Op::StoreDouble(l) => self.lower_store(pc, l, SlotKind::Double),
            Op::Increment(l, amount) => {
                let Some(reg) = self.local_ok(l, 1) else {
                    self.emit_fallback(pc);
                    return 1;
                };
                self.flush_all();
                let entry_depth = self.mat_depth;
                if pc + 1 < self.method.instructions.len() && !self.is_boundary[pc + 1] {
                    if let (Op::Goto(t), Ok(delta)) =
                        (self.method.instructions[pc + 1].op, i8::try_from(amount))
                    {
                        if let Ok(target) = u16::try_from(t) {
                            self.emit_branch(
                                RegOp::IncGoto { reg, delta, target },
                                2,
                                pc as u32,
                                entry_depth,
                            );
                            return 2;
                        }
                    }
                }
                if let Ok(delta) = i16::try_from(amount) {
                    self.emit(RegOp::Inc { reg, delta }, 1, pc as u32, entry_depth);
                } else {
                    self.emit_fallback(pc);
                }
                1
            }
            Op::Pop => {
                self.flush_all();
                let entry_depth = self.mat_depth;
                self.mat_depth -= 1;
                self.emit(
                    RegOp::Pop {
                        slot: self.max_locals + self.mat_depth,
                    },
                    1,
                    pc as u32,
                    entry_depth,
                );
                1
            }
            Op::Pop2 => {
                self.flush_all();
                let entry_depth = self.mat_depth;
                self.mat_depth -= 2;
                self.emit(
                    RegOp::Pop2 {
                        slot: self.max_locals + self.mat_depth,
                    },
                    1,
                    pc as u32,
                    entry_depth,
                );
                1
            }
            Op::Duplicate => {
                self.flush_all();
                let entry_depth = self.mat_depth;
                let src = self.max_locals + self.mat_depth - 1;
                let dst = self.max_locals + self.mat_depth;
                self.mat_depth += 1;
                self.emit(RegOp::MoveWord { dst, src }, 1, pc as u32, entry_depth);
                1
            }
            Op::Duplicate2 => {
                self.flush_all();
                let entry_depth = self.mat_depth;
                let base = self.max_locals + self.mat_depth - 2;
                self.mat_depth += 2;
                self.emit(RegOp::Dup2 { base }, 1, pc as u32, entry_depth);
                1
            }
            Op::DuplicateUnder {
                words: 1,
                beneath: 1,
            } => {
                self.flush_all();
                let entry_depth = self.mat_depth;
                let base = self.max_locals + self.mat_depth - 2;
                self.mat_depth += 1;
                self.emit(RegOp::DupX1 { base }, 1, pc as u32, entry_depth);
                1
            }
            Op::Swap => {
                self.flush_all();
                let entry_depth = self.mat_depth;
                let base = self.max_locals + self.mat_depth - 2;
                self.emit(RegOp::Swap { base }, 1, pc as u32, entry_depth);
                1
            }
            Op::Add
            | Op::Subtract
            | Op::Multiply
            | Op::And
            | Op::Or
            | Op::Xor
            | Op::ShiftLeft
            | Op::ShiftRight
            | Op::UnsignedShiftRight => self.lower_int_bin(pc, op),
            // Hard parity rule: Divide/Remainder keep step_weight == 1.
            Op::Divide | Op::Remainder => {
                self.flush_all();
                let entry_depth = self.mat_depth;
                let rhs = self.max_locals + self.mat_depth - 1;
                let lhs = rhs - 1;
                self.mat_depth -= 1;
                let reg_op = if op == Op::Divide {
                    RegOp::DivI { dst: lhs, lhs, rhs }
                } else {
                    RegOp::RemI { dst: lhs, lhs, rhs }
                };
                self.emit(reg_op, 1, pc as u32, entry_depth);
                1
            }
            Op::Negate | Op::IntToByte | Op::IntToChar | Op::IntToShort => {
                let unary = match op {
                    Op::Negate => IntUnaryOp::Neg,
                    Op::IntToByte => IntUnaryOp::I2B,
                    Op::IntToChar => IntUnaryOp::I2C,
                    _ => IntUnaryOp::I2S,
                };
                let (src, absorbed, entry_pc, entry_depth) = self.take_reg1(SlotKind::Int, pc);
                let (dst, extra) = self.alloc_dst(pc + 1, SlotKind::Int, true);
                self.emit(
                    RegOp::IntUnary {
                        op: unary,
                        dst,
                        src,
                    },
                    1 + absorbed + extra as u8,
                    entry_pc,
                    entry_depth,
                );
                1 + extra
            }
            Op::AddLong
            | Op::SubtractLong
            | Op::MultiplyLong
            | Op::AndLong
            | Op::OrLong
            | Op::XorLong => self.lower_long_bin(pc, op),
            Op::DivideLong | Op::RemainderLong | Op::CompareLong => {
                self.lower_long_div_cmp(pc, op);
                1
            }
            Op::NegateLong => {
                let (src, absorbed, entry_pc, entry_depth) = self.take_reg1(SlotKind::Long, pc);
                let (dst, extra) = self.alloc_dst(pc + 1, SlotKind::Long, true);
                self.emit(
                    RegOp::NegL { dst, src },
                    1 + absorbed + extra as u8,
                    entry_pc,
                    entry_depth,
                );
                1 + extra
            }
            Op::ShiftLeftLong => self.lower_long_shift(pc, ShiftKind::Shl),
            Op::ShiftRightLong => self.lower_long_shift(pc, ShiftKind::Shr),
            Op::UnsignedShiftRightLong => self.lower_long_shift(pc, ShiftKind::Ushr),
            Op::IntToLong => {
                let (src, absorbed, entry_pc, entry_depth) = self.take_reg1(SlotKind::Int, pc);
                let (dst, extra) = self.alloc_dst(pc + 1, SlotKind::Long, true);
                self.emit(
                    RegOp::I2L { dst, src },
                    1 + absorbed + extra as u8,
                    entry_pc,
                    entry_depth,
                );
                1 + extra
            }
            Op::LongToInt => {
                let (src, absorbed, entry_pc, entry_depth) = self.take_reg1(SlotKind::Long, pc);
                let (dst, extra) = self.alloc_dst(pc + 1, SlotKind::Int, true);
                self.emit(
                    RegOp::L2I { dst, src },
                    1 + absorbed + extra as u8,
                    entry_pc,
                    entry_depth,
                );
                1 + extra
            }
            Op::AddFloat
            | Op::SubtractFloat
            | Op::MultiplyFloat
            | Op::DivideFloat
            | Op::RemainderFloat
            | Op::CompareFloat { .. } => {
                self.lower_float_bin(pc, op);
                1
            }
            Op::AddDouble
            | Op::SubtractDouble
            | Op::MultiplyDouble
            | Op::DivideDouble
            | Op::RemainderDouble
            | Op::CompareDouble { .. } => {
                self.lower_double_bin(pc, op);
                1
            }
            Op::NegateFloat
            | Op::IntToFloat
            | Op::LongToFloat
            | Op::FloatToInt
            | Op::FloatToLong
            | Op::NegateDouble
            | Op::IntToDouble
            | Op::LongToDouble
            | Op::FloatToDouble
            | Op::DoubleToInt
            | Op::DoubleToLong
            | Op::DoubleToFloat => {
                self.lower_float_unary(pc, op);
                1
            }
            Op::Goto(t) => {
                self.flush_all();
                if let Ok(target) = u16::try_from(t) {
                    self.emit_branch(RegOp::Goto { target }, 1, pc as u32, self.mat_depth);
                } else {
                    self.emit_fallback(pc);
                }
                1
            }
            Op::ZeroBranch(cmp, t) => {
                if let Ok(target) = u16::try_from(t) {
                    let (lhs, absorbed, entry_pc, entry_depth) = self.take_reg1(SlotKind::Int, pc);
                    self.emit_branch(
                        RegOp::CmpBrImm {
                            cond: CmpCond::from_comparison(cmp),
                            lhs,
                            imm: 0,
                            target,
                        },
                        1 + absorbed,
                        entry_pc,
                        entry_depth,
                    );
                } else {
                    self.emit_fallback(pc);
                }
                1
            }
            Op::CompareBranch(cmp, t) => {
                self.lower_cmp_branch(pc, cmp, t);
                1
            }
            Op::ReferenceCompareBranch(cmp, t) => {
                let eq = match cmp {
                    Comparison::Equal => true,
                    Comparison::NotEqual => false,
                    _ => {
                        self.emit_fallback(pc);
                        return 1;
                    }
                };
                if let Ok(target) = u16::try_from(t) {
                    let (lhs, rhs, absorbed, entry_pc, entry_depth) =
                        self.take_reg2(SlotKind::Ref, SlotKind::Ref, pc);
                    self.emit_branch(
                        RegOp::RefCmpBr {
                            eq,
                            lhs,
                            rhs,
                            target,
                        },
                        1 + absorbed,
                        entry_pc,
                        entry_depth,
                    );
                } else {
                    self.emit_fallback(pc);
                }
                1
            }
            Op::NullBranch(if_null, t) => {
                if let Ok(target) = u16::try_from(t) {
                    let (src, absorbed, entry_pc, entry_depth) = self.take_reg1(SlotKind::Ref, pc);
                    self.emit_branch(
                        RegOp::NullBr {
                            if_null,
                            src,
                            target,
                        },
                        1 + absorbed,
                        entry_pc,
                        entry_depth,
                    );
                } else {
                    self.emit_fallback(pc);
                }
                1
            }
            Op::Switch(id) => {
                self.flush_all();
                let targets_ok = self.method.switches.get(id).is_some_and(|table| {
                    table
                        .targets()
                        .all(|t| t < self.method.instructions.len() && self.depths[t].is_some())
                });
                if let (true, Ok(id_u32)) = (targets_ok, u32::try_from(id)) {
                    let entry_depth = self.mat_depth;
                    self.mat_depth -= 1;
                    let src = self.max_locals + self.mat_depth;
                    self.emit(RegOp::Switch { src, id: id_u32 }, 1, pc as u32, entry_depth);
                } else {
                    self.emit_fallback(pc);
                }
                1
            }
            Op::ArrayLength => {
                let (arr, absorbed, entry_pc, entry_depth) = self.take_reg1(SlotKind::Ref, pc);
                let (dst, extra) = self.alloc_dst(pc + 1, SlotKind::Int, true);
                self.emit(
                    RegOp::ArrayLen { dst, arr },
                    1 + absorbed + extra as u8,
                    entry_pc,
                    entry_depth,
                );
                1 + extra
            }
            Op::ArrayLoad(kind) => self.lower_array_load(pc, kind),
            Op::ArrayStore(kind) => {
                self.lower_array_store(pc, kind);
                1
            }
            Op::ArrayCopy => {
                self.flush_all();
                let entry_depth = self.mat_depth;
                self.mat_depth -= 5;
                self.emit(
                    RegOp::ArrayCopyFast {
                        base: self.max_locals + self.mat_depth,
                    },
                    1,
                    pc as u32,
                    entry_depth,
                );
                1
            }
            Op::GetStatic(_) | Op::PutStatic(_) | Op::GetField(_, _) | Op::PutField(_, _) => {
                self.lower_field_op(pc, op)
            }
            Op::CheckCast(target) => {
                self.flush_all();
                let src = self.max_locals + self.mat_depth - 1;
                self.emit(
                    RegOp::CheckCast { src, target },
                    1,
                    pc as u32,
                    self.mat_depth,
                );
                1
            }
            Op::InstanceOf(target) => {
                let (src, absorbed, entry_pc, entry_depth) = self.take_reg1(SlotKind::Ref, pc);
                let (dst, extra) = self.alloc_dst(pc + 1, SlotKind::Int, true);
                self.emit(
                    RegOp::InstanceOf { dst, src, target },
                    1 + absorbed + extra as u8,
                    entry_pc,
                    entry_depth,
                );
                1 + extra
            }
            Op::BoxedIntegral(boxed_integral::Call::Instance(
                boxed_integral::Kind::Int,
                boxed_integral::InstanceCall::IntValue,
            )) => {
                let (src, absorbed, entry_pc, entry_depth) = self.take_reg1(SlotKind::Ref, pc);
                let (dst, extra) = self.alloc_dst(pc + 1, SlotKind::Int, true);
                self.emit(
                    RegOp::BoxedIntValue { dst, src },
                    1 + absorbed + extra as u8,
                    entry_pc,
                    entry_depth,
                );
                1 + extra
            }
            Op::StringLiteral(idx) => {
                if let Ok(idx) = u32::try_from(idx) {
                    self.flush_all();
                    let entry_depth = self.mat_depth;
                    let (dst, extra) = self.alloc_dst(pc + 1, SlotKind::Ref, true);
                    self.emit(
                        RegOp::StringLiteralCached { dst, idx },
                        1 + extra as u8,
                        pc as u32,
                        entry_depth,
                    );
                    1 + extra
                } else {
                    self.emit_fallback(pc);
                    1
                }
            }
            Op::MonitorEnter => {
                self.flush_all();
                let entry_depth = self.mat_depth;
                self.mat_depth -= 1;
                self.emit(
                    RegOp::MonitorEnter {
                        src: self.max_locals + self.mat_depth,
                    },
                    1,
                    pc as u32,
                    entry_depth,
                );
                1
            }
            Op::MonitorExit => {
                self.flush_all();
                let entry_depth = self.mat_depth;
                self.mat_depth -= 1;
                self.emit(
                    RegOp::MonitorExit {
                        src: self.max_locals + self.mat_depth,
                    },
                    1,
                    pc as u32,
                    entry_depth,
                );
                1
            }
            Op::StringCall(StringCall::Length) => {
                let (src, absorbed, entry_pc, entry_depth) = self.take_reg1(SlotKind::Ref, pc);
                let (dst, extra) = self.alloc_dst(pc + 1, SlotKind::Int, true);
                self.emit(
                    RegOp::StringLength { dst, src },
                    1 + absorbed + extra as u8,
                    entry_pc,
                    entry_depth,
                );
                1 + extra
            }
            Op::StringCall(StringCall::CharAt) => {
                let (str_reg, idx, absorbed, entry_pc, entry_depth) =
                    self.take_reg2(SlotKind::Ref, SlotKind::Int, pc);
                let (dst, extra) = self.alloc_dst(pc + 1, SlotKind::Int, true);
                self.emit(
                    RegOp::StringCharAt { dst, str_reg, idx },
                    1 + absorbed + extra as u8,
                    entry_pc,
                    entry_depth,
                );
                1 + extra
            }
            Op::StringCall(StringCall::GetChars) => {
                self.flush_all();
                let entry_depth = self.mat_depth;
                self.mat_depth -= 5;
                self.emit(
                    RegOp::StringGetChars {
                        base: self.max_locals + self.mat_depth,
                    },
                    1,
                    pc as u32,
                    entry_depth,
                );
                1
            }
            Op::CurrentTimeMillis => {
                self.flush_all();
                let entry_depth = self.mat_depth;
                let (dst, extra) = self.alloc_dst(pc + 1, SlotKind::Long, true);
                self.emit(
                    RegOp::CurrentTimeMillis { dst },
                    1 + extra as u8,
                    pc as u32,
                    entry_depth,
                );
                1 + extra
            }
            Op::Call(target) => {
                self.lower_call_static(pc, target);
                1
            }
            Op::CallInstance(site_id) => {
                self.lower_call_virtual(pc, site_id);
                1
            }
            Op::ReturnInt | Op::ReturnFloat | Op::ReturnReference => {
                if op == Op::ReturnReference {
                    let needs_interface_check = matches!(
                        self.method.return_type,
                        crate::execution::vm::ReturnType::Reference(expected)
                            if self
                                .program
                                .class_environment
                                .class(expected)
                                .is_some_and(|c| c.is_interface)
                    );
                    if needs_interface_check {
                        self.emit_fallback(pc);
                        return 1;
                    }
                }
                let kind = match op {
                    Op::ReturnInt => SlotKind::Int,
                    Op::ReturnFloat => SlotKind::Float,
                    _ => SlotKind::Ref,
                };
                let (src, absorbed, entry_pc, entry_depth) = self.take_reg1(kind, pc);
                self.emit(
                    RegOp::ReturnWord { src },
                    1 + absorbed,
                    entry_pc,
                    entry_depth,
                );
                1
            }
            Op::ReturnLong | Op::ReturnDouble => {
                let kind = if op == Op::ReturnLong {
                    SlotKind::Long
                } else {
                    SlotKind::Double
                };
                let (src, absorbed, entry_pc, entry_depth) = self.take_reg1(kind, pc);
                self.emit(
                    RegOp::ReturnWide { src },
                    1 + absorbed,
                    entry_pc,
                    entry_depth,
                );
                1
            }
            Op::ReturnVoid => {
                self.flush_all();
                self.emit(RegOp::ReturnVoid, 1, pc as u32, self.mat_depth);
                1
            }
            _ => {
                self.emit_fallback(pc);
                1
            }
        }
    }
}
