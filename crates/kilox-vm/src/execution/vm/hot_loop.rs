// SPDX-License-Identifier: GPL-3.0-only
//! Register-hoisted hot execution loop over compact 8-byte `HotOp` streams.
//!
//! Uses a register-held stack pointer (`sp`) over a pre-sized `Value` slice,
//! O(1) class-init checks, a 2-slot object index cache, and safe peephole
//! superinstructions. Control returns to the scheduler whenever a slow,
//! trapping, allocating, or synchronization instruction is reached.

use super::hot_helpers::{self, is_incomplete, HotMonitorContext};
use super::hot_ops::{FastReturnKind, HotOp, NO_INIT_CLASS};
use super::{
    compare_floating, double_result, float_result, monitors, runtime_value_assignable,
    store_runtime_local, uses_implicit_monitor, CallKind, ClassId, IntFrame, IntMachine,
    ObjectBody, ObjectRecord, Value, MAX_FRAMES,
};

#[inline(always)]
fn store_word_fast(
    locals: &mut [Option<Value>],
    index: usize,
    value: Value,
    check_incomplete: bool,
    objects: &[ObjectRecord],
    incomplete_clean: &mut bool,
) {
    let prev = locals[index];
    match prev {
        Some(Value::Int(_) | Value::Float(_) | Value::Null) => {
            locals[index] = Some(value);
        }
        _ => {
            if check_incomplete && prev.is_some_and(|v| is_incomplete(objects, v)) {
                *incomplete_clean = false;
            }
            store_runtime_local(locals, index, value, 1);
        }
    }
}

#[inline(always)]
fn store_wide_fast(
    locals: &mut [Option<Value>],
    index: usize,
    value: Value,
    check_incomplete: bool,
    objects: &[ObjectRecord],
    incomplete_clean: &mut bool,
) {
    if check_incomplete
        && (locals[index].is_some_and(|v| is_incomplete(objects, v))
            || locals[index + 1].is_some_and(|v| is_incomplete(objects, v)))
    {
        *incomplete_clean = false;
    }
    store_runtime_local(locals, index, value, 2);
}

impl IntMachine {
    /// Returns true if the current top frame's next instruction can enter `run_hot_burst`.
    #[inline(always)]
    pub(in crate::execution) fn can_enter_hot_burst(&self, frame: &IntFrame) -> bool {
        let hot = &self.hot_methods[frame.method];
        if frame.position == 0
            && frame.call_site_pc.is_none()
            && hot.owner_class != NO_INIT_CLASS
            && !self.user_class_initialized[hot.owner_class as usize]
        {
            return false;
        }
        !matches!(hot.ops[frame.position], HotOp::Fallback)
    }

    /// Execute up to `max_steps` hot bytecode instructions in place on `self.frames`,
    /// returning the exact count of guest instructions executed.
    ///
    /// Preconditions (guaranteed by caller):
    /// - `!self.frames.is_empty()`
    /// - `self.incomplete_clean` is true
    /// - `self.objects.len() < self.heap_limits.object_records`
    pub(in crate::execution) fn run_hot_burst(
        &mut self,
        max_steps: usize,
        reserved_frames: usize,
        mut monitor_ctx: Option<&mut HotMonitorContext<'_>>,
    ) -> usize {
        if max_steps == 0 {
            return 0;
        }
        let mut remaining = max_steps;
        let check_incomplete = self.incomplete_scan_from < self.next_object_id;
        let has_monitor_ctx = monitor_ctx.is_some();
        // 2-slot object-ID -> objects-index cache, valid throughout this burst
        // because hot ops never allocate or compact `self.objects`.

        'method_loop: while remaining > 0 && self.incomplete_clean {
            let current = self.frames.len() - 1;
            let method_id = self.frames[current].method;
            let mut pos = self.frames[current].position;
            let max_stack = self.program.methods[method_id].max_stack;

            // Pre-size the operand stack to `max_stack` once so pushes/pops use a
            // register `sp` over `&mut [Value]` with zero Vec capacity checks.
            let mut sp = self.frames[current].stack.len();
            if sp > max_stack {
                break 'method_loop;
            }
            if self.frames[current].stack.len() < max_stack {
                let extra = max_stack - self.frames[current].stack.len();
                if self.frames[current].stack.try_reserve(extra).is_err() {
                    break 'method_loop;
                }
                self.frames[current].stack.resize(max_stack, Value::Int(0));
            }

            let program = &self.program;
            let class_env = &program.class_environment;
            let fields = program.fields.as_slice();
            let literal_string_ids = self.literal_string_ids.as_slice();
            let hot_methods = &self.hot_methods;
            let hot_method = &hot_methods[method_id];
            let ops = hot_method.ops.as_ref();
            let wide_consts = hot_method.wide_consts.as_ref();
            let return_kind = hot_method.return_kind;
            let switches = program.methods[method_id].switches.as_slice();
            let static_fields = self.static_fields.as_mut_slice();
            let user_class_initialized = self.user_class_initialized.as_slice();
            let has_synchronized_methods = self.has_synchronized_methods;
            let (outer_frames, current_slice) = self.frames.split_at_mut(current);
            let frame = &mut current_slice[0];
            let current_frame_monitor = if uses_implicit_monitor(&program.methods[method_id]) {
                monitors::frame_monitor(program, &self.objects, frame)
            } else {
                None
            };
            let objects = &mut self.objects;
            let incomplete_clean = &mut self.incomplete_clean;
            let stack = frame.stack.as_mut_slice();
            let locals = frame.locals.as_mut_slice();

            let mut frame_action = FrameAction::Done;

            while remaining > 0 {
                let op = ops[pos];
                match op {
                    HotOp::Fallback => break,
                    HotOp::Nop => {
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::PushInt(v) => {
                        stack[sp] = Value::Int(v);
                        sp += 1;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::PushFloat(bits) => {
                        stack[sp] = Value::Float(bits);
                        sp += 1;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::PushLongIdx(idx) => {
                        stack[sp] = Value::Long(wide_consts[idx as usize] as i64);
                        sp += 1;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::PushDoubleIdx(idx) => {
                        stack[sp] = Value::Double(wide_consts[idx as usize]);
                        sp += 1;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::PushNull => {
                        stack[sp] = Value::Null;
                        sp += 1;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::LoadInt(l)
                    | HotOp::LoadFloat(l)
                    | HotOp::LoadRef(l)
                    | HotOp::LoadLong(l)
                    | HotOp::LoadDouble(l) => {
                        stack[sp] = locals[l as usize].expect("validated local read");
                        sp += 1;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::StoreInt(l) | HotOp::StoreFloat(l) | HotOp::StoreRef(l) => {
                        sp -= 1;
                        let v = stack[sp];
                        store_word_fast(
                            locals,
                            l as usize,
                            v,
                            check_incomplete,
                            objects,
                            incomplete_clean,
                        );
                        pos += 1;
                        remaining -= 1;
                        if !*incomplete_clean {
                            break;
                        }
                    }
                    HotOp::StoreLong(l) | HotOp::StoreDouble(l) => {
                        sp -= 1;
                        let v = stack[sp];
                        store_wide_fast(
                            locals,
                            l as usize,
                            v,
                            check_incomplete,
                            objects,
                            incomplete_clean,
                        );
                        pos += 1;
                        remaining -= 1;
                        if !*incomplete_clean {
                            break;
                        }
                    }
                    HotOp::Inc(l, delta) => {
                        let Some(Value::Int(v)) = &mut locals[l as usize] else {
                            unreachable!("validated integer local");
                        };
                        *v = v.wrapping_add(i32::from(delta));
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::Pop => {
                        sp -= 1;
                        if check_incomplete && is_incomplete(objects, stack[sp]) {
                            *incomplete_clean = false;
                        }
                        pos += 1;
                        remaining -= 1;
                        if !*incomplete_clean {
                            break;
                        }
                    }
                    HotOp::Pop2 => {
                        sp -= 1;
                        let top = stack[sp];
                        if check_incomplete && is_incomplete(objects, top) {
                            *incomplete_clean = false;
                        }
                        if !top.is_wide() {
                            sp -= 1;
                            if check_incomplete && is_incomplete(objects, stack[sp]) {
                                *incomplete_clean = false;
                            }
                        }
                        pos += 1;
                        remaining -= 1;
                        if !*incomplete_clean {
                            break;
                        }
                    }
                    HotOp::Dup => {
                        stack[sp] = stack[sp - 1];
                        sp += 1;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::Dup2 => {
                        let top = stack[sp - 1];
                        if top.is_wide() {
                            stack[sp] = top;
                            sp += 1;
                        } else {
                            stack[sp] = stack[sp - 2];
                            stack[sp + 1] = top;
                            sp += 2;
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::DupX1 => {
                        let a = stack[sp - 1];
                        let b = stack[sp - 2];
                        if a.is_wide() || b.is_wide() {
                            break;
                        }
                        stack[sp - 2] = a;
                        stack[sp - 1] = b;
                        stack[sp] = a;
                        sp += 1;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::Swap => {
                        stack.swap(sp - 2, sp - 1);
                        pos += 1;
                        remaining -= 1;
                    }

                    // 32-bit integer arithmetic
                    HotOp::AddI => {
                        sp -= 1;
                        if let (Value::Int(a), Value::Int(b)) = (stack[sp - 1], stack[sp]) {
                            stack[sp - 1] = Value::Int(a.wrapping_add(b));
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::SubI => {
                        sp -= 1;
                        if let (Value::Int(a), Value::Int(b)) = (stack[sp - 1], stack[sp]) {
                            stack[sp - 1] = Value::Int(a.wrapping_sub(b));
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::MulI => {
                        sp -= 1;
                        if let (Value::Int(a), Value::Int(b)) = (stack[sp - 1], stack[sp]) {
                            stack[sp - 1] = Value::Int(a.wrapping_mul(b));
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::DivI => {
                        if let (Value::Int(a), Value::Int(b)) = (stack[sp - 2], stack[sp - 1]) {
                            if b == 0 {
                                break;
                            }
                            sp -= 1;
                            stack[sp - 1] = Value::Int(a.wrapping_div(b));
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::RemI => {
                        if let (Value::Int(a), Value::Int(b)) = (stack[sp - 2], stack[sp - 1]) {
                            if b == 0 {
                                break;
                            }
                            sp -= 1;
                            stack[sp - 1] = Value::Int(a.wrapping_rem(b));
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::NegI => {
                        if let Value::Int(v) = &mut stack[sp - 1] {
                            *v = v.wrapping_neg();
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::AndI => {
                        sp -= 1;
                        if let (Value::Int(a), Value::Int(b)) = (stack[sp - 1], stack[sp]) {
                            stack[sp - 1] = Value::Int(a & b);
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::OrI => {
                        sp -= 1;
                        if let (Value::Int(a), Value::Int(b)) = (stack[sp - 1], stack[sp]) {
                            stack[sp - 1] = Value::Int(a | b);
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::XorI => {
                        sp -= 1;
                        if let (Value::Int(a), Value::Int(b)) = (stack[sp - 1], stack[sp]) {
                            stack[sp - 1] = Value::Int(a ^ b);
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::ShlI => {
                        sp -= 1;
                        if let (Value::Int(a), Value::Int(b)) = (stack[sp - 1], stack[sp]) {
                            stack[sp - 1] = Value::Int(a << (b as u32 & 31));
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::ShrI => {
                        sp -= 1;
                        if let (Value::Int(a), Value::Int(b)) = (stack[sp - 1], stack[sp]) {
                            stack[sp - 1] = Value::Int(a >> (b as u32 & 31));
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::UshrI => {
                        sp -= 1;
                        if let (Value::Int(a), Value::Int(b)) = (stack[sp - 1], stack[sp]) {
                            stack[sp - 1] = Value::Int(((a as u32) >> (b as u32 & 31)) as i32);
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::I2B => {
                        if let Value::Int(v) = &mut stack[sp - 1] {
                            *v = i32::from(*v as i8);
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::I2C => {
                        if let Value::Int(v) = &mut stack[sp - 1] {
                            *v = i32::from(*v as u16);
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::I2S => {
                        if let Value::Int(v) = &mut stack[sp - 1] {
                            *v = i32::from(*v as i16);
                        }
                        pos += 1;
                        remaining -= 1;
                    }

                    // 64-bit integer arithmetic & conversions
                    HotOp::AddL => {
                        sp -= 1;
                        if let (Value::Long(a), Value::Long(b)) = (stack[sp - 1], stack[sp]) {
                            stack[sp - 1] = Value::Long(a.wrapping_add(b));
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::SubL => {
                        sp -= 1;
                        if let (Value::Long(a), Value::Long(b)) = (stack[sp - 1], stack[sp]) {
                            stack[sp - 1] = Value::Long(a.wrapping_sub(b));
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::MulL => {
                        sp -= 1;
                        if let (Value::Long(a), Value::Long(b)) = (stack[sp - 1], stack[sp]) {
                            stack[sp - 1] = Value::Long(a.wrapping_mul(b));
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::DivL => {
                        if let (Value::Long(a), Value::Long(b)) = (stack[sp - 2], stack[sp - 1]) {
                            if b == 0 {
                                break;
                            }
                            sp -= 1;
                            stack[sp - 1] = Value::Long(a.wrapping_div(b));
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::RemL => {
                        if let (Value::Long(a), Value::Long(b)) = (stack[sp - 2], stack[sp - 1]) {
                            if b == 0 {
                                break;
                            }
                            sp -= 1;
                            stack[sp - 1] = Value::Long(a.wrapping_rem(b));
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::NegL => {
                        if let Value::Long(v) = &mut stack[sp - 1] {
                            *v = v.wrapping_neg();
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::AndL => {
                        sp -= 1;
                        if let (Value::Long(a), Value::Long(b)) = (stack[sp - 1], stack[sp]) {
                            stack[sp - 1] = Value::Long(a & b);
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::OrL => {
                        sp -= 1;
                        if let (Value::Long(a), Value::Long(b)) = (stack[sp - 1], stack[sp]) {
                            stack[sp - 1] = Value::Long(a | b);
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::XorL => {
                        sp -= 1;
                        if let (Value::Long(a), Value::Long(b)) = (stack[sp - 1], stack[sp]) {
                            stack[sp - 1] = Value::Long(a ^ b);
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::ShlL => {
                        sp -= 1;
                        if let (Value::Long(a), Value::Int(b)) = (stack[sp - 1], stack[sp]) {
                            stack[sp - 1] = Value::Long(a << (b as u32 & 63));
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::ShrL => {
                        sp -= 1;
                        if let (Value::Long(a), Value::Int(b)) = (stack[sp - 1], stack[sp]) {
                            stack[sp - 1] = Value::Long(a >> (b as u32 & 63));
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::UshrL => {
                        sp -= 1;
                        if let (Value::Long(a), Value::Int(b)) = (stack[sp - 1], stack[sp]) {
                            stack[sp - 1] = Value::Long(((a as u64) >> (b as u32 & 63)) as i64);
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::I2L => {
                        if let Value::Int(v) = stack[sp - 1] {
                            stack[sp - 1] = Value::Long(i64::from(v));
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::L2I => {
                        if let Value::Long(v) = stack[sp - 1] {
                            stack[sp - 1] = Value::Int(v as i32);
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::CmpL => {
                        sp -= 1;
                        if let (Value::Long(a), Value::Long(b)) = (stack[sp - 1], stack[sp]) {
                            stack[sp - 1] = Value::Int(match a.cmp(&b) {
                                std::cmp::Ordering::Less => -1,
                                std::cmp::Ordering::Equal => 0,
                                std::cmp::Ordering::Greater => 1,
                            });
                        }
                        pos += 1;
                        remaining -= 1;
                    }

                    // Float & Double arithmetic
                    HotOp::AddF => {
                        sp -= 1;
                        if let (Value::Float(a), Value::Float(b)) = (stack[sp - 1], stack[sp]) {
                            stack[sp - 1] = float_result(f32::from_bits(a) + f32::from_bits(b));
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::SubF => {
                        sp -= 1;
                        if let (Value::Float(a), Value::Float(b)) = (stack[sp - 1], stack[sp]) {
                            stack[sp - 1] = float_result(f32::from_bits(a) - f32::from_bits(b));
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::MulF => {
                        sp -= 1;
                        if let (Value::Float(a), Value::Float(b)) = (stack[sp - 1], stack[sp]) {
                            stack[sp - 1] = float_result(f32::from_bits(a) * f32::from_bits(b));
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::DivF => {
                        sp -= 1;
                        if let (Value::Float(a), Value::Float(b)) = (stack[sp - 1], stack[sp]) {
                            stack[sp - 1] = float_result(f32::from_bits(a) / f32::from_bits(b));
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::RemF => {
                        sp -= 1;
                        if let (Value::Float(a), Value::Float(b)) = (stack[sp - 1], stack[sp]) {
                            stack[sp - 1] = float_result(f32::from_bits(a) % f32::from_bits(b));
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::NegF => {
                        if let Value::Float(bits) = &mut stack[sp - 1] {
                            *bits ^= 0x8000_0000;
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::I2F => {
                        if let Value::Int(v) = stack[sp - 1] {
                            stack[sp - 1] = Value::Float((v as f32).to_bits());
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::L2F => {
                        if let Value::Long(v) = stack[sp - 1] {
                            stack[sp - 1] = Value::Float((v as f32).to_bits());
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::F2I => {
                        if let Value::Float(bits) = stack[sp - 1] {
                            stack[sp - 1] = Value::Int(f32::from_bits(bits) as i32);
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::F2L => {
                        if let Value::Float(bits) = stack[sp - 1] {
                            stack[sp - 1] = Value::Long(f32::from_bits(bits) as i64);
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::CmpF(nan_res) => {
                        sp -= 1;
                        if let (Value::Float(a), Value::Float(b)) = (stack[sp - 1], stack[sp]) {
                            stack[sp - 1] = compare_floating(
                                f32::from_bits(a),
                                f32::from_bits(b),
                                i32::from(nan_res),
                            );
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::AddD => {
                        sp -= 1;
                        if let (Value::Double(a), Value::Double(b)) = (stack[sp - 1], stack[sp]) {
                            stack[sp - 1] = double_result(f64::from_bits(a) + f64::from_bits(b));
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::SubD => {
                        sp -= 1;
                        if let (Value::Double(a), Value::Double(b)) = (stack[sp - 1], stack[sp]) {
                            stack[sp - 1] = double_result(f64::from_bits(a) - f64::from_bits(b));
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::MulD => {
                        sp -= 1;
                        if let (Value::Double(a), Value::Double(b)) = (stack[sp - 1], stack[sp]) {
                            stack[sp - 1] = double_result(f64::from_bits(a) * f64::from_bits(b));
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::DivD => {
                        sp -= 1;
                        if let (Value::Double(a), Value::Double(b)) = (stack[sp - 1], stack[sp]) {
                            stack[sp - 1] = double_result(f64::from_bits(a) / f64::from_bits(b));
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::RemD => {
                        sp -= 1;
                        if let (Value::Double(a), Value::Double(b)) = (stack[sp - 1], stack[sp]) {
                            stack[sp - 1] = double_result(f64::from_bits(a) % f64::from_bits(b));
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::NegD => {
                        if let Value::Double(bits) = &mut stack[sp - 1] {
                            *bits ^= 1 << 63;
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::I2D => {
                        if let Value::Int(v) = stack[sp - 1] {
                            stack[sp - 1] = Value::Double(f64::from(v).to_bits());
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::L2D => {
                        if let Value::Long(v) = stack[sp - 1] {
                            stack[sp - 1] = Value::Double((v as f64).to_bits());
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::F2D => {
                        if let Value::Float(bits) = stack[sp - 1] {
                            stack[sp - 1] = double_result(f64::from(f32::from_bits(bits)));
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::D2I => {
                        if let Value::Double(bits) = stack[sp - 1] {
                            stack[sp - 1] = Value::Int(f64::from_bits(bits) as i32);
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::D2L => {
                        if let Value::Double(bits) = stack[sp - 1] {
                            stack[sp - 1] = Value::Long(f64::from_bits(bits) as i64);
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::D2F => {
                        if let Value::Double(bits) = stack[sp - 1] {
                            stack[sp - 1] = float_result(f64::from_bits(bits) as f32);
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::CmpD(nan_res) => {
                        sp -= 1;
                        if let (Value::Double(a), Value::Double(b)) = (stack[sp - 1], stack[sp]) {
                            stack[sp - 1] = compare_floating(
                                f64::from_bits(a),
                                f64::from_bits(b),
                                i32::from(nan_res),
                            );
                        }
                        pos += 1;
                        remaining -= 1;
                    }

                    // Control flow
                    HotOp::Goto(target) => {
                        pos = target as usize;
                        remaining -= 1;
                    }
                    HotOp::ZeroBrEq(target) => {
                        sp -= 1;
                        let Value::Int(v) = stack[sp] else {
                            unreachable!("verified branch operand")
                        };
                        pos = if v == 0 { target as usize } else { pos + 1 };
                        remaining -= 1;
                    }
                    HotOp::ZeroBrNe(target) => {
                        sp -= 1;
                        let Value::Int(v) = stack[sp] else {
                            unreachable!("verified branch operand")
                        };
                        pos = if v != 0 { target as usize } else { pos + 1 };
                        remaining -= 1;
                    }
                    HotOp::ZeroBrLt(target) => {
                        sp -= 1;
                        let Value::Int(v) = stack[sp] else {
                            unreachable!("verified branch operand")
                        };
                        pos = if v < 0 { target as usize } else { pos + 1 };
                        remaining -= 1;
                    }
                    HotOp::ZeroBrGe(target) => {
                        sp -= 1;
                        let Value::Int(v) = stack[sp] else {
                            unreachable!("verified branch operand")
                        };
                        pos = if v >= 0 { target as usize } else { pos + 1 };
                        remaining -= 1;
                    }
                    HotOp::ZeroBrGt(target) => {
                        sp -= 1;
                        let Value::Int(v) = stack[sp] else {
                            unreachable!("verified branch operand")
                        };
                        pos = if v > 0 { target as usize } else { pos + 1 };
                        remaining -= 1;
                    }
                    HotOp::ZeroBrLe(target) => {
                        sp -= 1;
                        let Value::Int(v) = stack[sp] else {
                            unreachable!("verified branch operand")
                        };
                        pos = if v <= 0 { target as usize } else { pos + 1 };
                        remaining -= 1;
                    }
                    HotOp::CmpBrEq(target) => {
                        sp -= 2;
                        let (Value::Int(a), Value::Int(b)) = (stack[sp], stack[sp + 1]) else {
                            unreachable!("verified compare branch")
                        };
                        pos = if a == b { target as usize } else { pos + 1 };
                        remaining -= 1;
                    }
                    HotOp::CmpBrNe(target) => {
                        sp -= 2;
                        let (Value::Int(a), Value::Int(b)) = (stack[sp], stack[sp + 1]) else {
                            unreachable!("verified compare branch")
                        };
                        pos = if a != b { target as usize } else { pos + 1 };
                        remaining -= 1;
                    }
                    HotOp::CmpBrLt(target) => {
                        sp -= 2;
                        let (Value::Int(a), Value::Int(b)) = (stack[sp], stack[sp + 1]) else {
                            unreachable!("verified compare branch")
                        };
                        pos = if a < b { target as usize } else { pos + 1 };
                        remaining -= 1;
                    }
                    HotOp::CmpBrGe(target) => {
                        sp -= 2;
                        let (Value::Int(a), Value::Int(b)) = (stack[sp], stack[sp + 1]) else {
                            unreachable!("verified compare branch")
                        };
                        pos = if a >= b { target as usize } else { pos + 1 };
                        remaining -= 1;
                    }
                    HotOp::CmpBrGt(target) => {
                        sp -= 2;
                        let (Value::Int(a), Value::Int(b)) = (stack[sp], stack[sp + 1]) else {
                            unreachable!("verified compare branch")
                        };
                        pos = if a > b { target as usize } else { pos + 1 };
                        remaining -= 1;
                    }
                    HotOp::CmpBrLe(target) => {
                        sp -= 2;
                        let (Value::Int(a), Value::Int(b)) = (stack[sp], stack[sp + 1]) else {
                            unreachable!("verified compare branch")
                        };
                        pos = if a <= b { target as usize } else { pos + 1 };
                        remaining -= 1;
                    }
                    HotOp::RefCmpBrEq(target) => {
                        sp -= 2;
                        pos = if stack[sp] == stack[sp + 1] {
                            target as usize
                        } else {
                            pos + 1
                        };
                        remaining -= 1;
                    }
                    HotOp::RefCmpBrNe(target) => {
                        sp -= 2;
                        pos = if stack[sp] != stack[sp + 1] {
                            target as usize
                        } else {
                            pos + 1
                        };
                        remaining -= 1;
                    }
                    HotOp::NullBr(target) => {
                        sp -= 1;
                        pos = if stack[sp] == Value::Null {
                            target as usize
                        } else {
                            pos + 1
                        };
                        remaining -= 1;
                    }
                    HotOp::NonNullBr(target) => {
                        sp -= 1;
                        pos = if stack[sp] != Value::Null {
                            target as usize
                        } else {
                            pos + 1
                        };
                        remaining -= 1;
                    }
                    HotOp::Switch(id) => {
                        sp -= 1;
                        let Value::Int(key) = stack[sp] else {
                            unreachable!("verified switch key")
                        };
                        pos = switches[id as usize].destination(key);
                        remaining -= 1;
                    }

                    // Arrays (O(1) heap lookup + specialized kind arms)
                    HotOp::ArrayLen => {
                        let Value::Object(id) = stack[sp - 1] else {
                            break;
                        };
                        let Some(idx) = objects.index_of(id) else {
                            break;
                        };
                        let len = objects[idx].array_len().expect("verified array") as i32;
                        stack[sp - 1] = Value::Int(len);
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::ALoadByte => {
                        let (Value::Object(id), Value::Int(index)) = (stack[sp - 2], stack[sp - 1])
                        else {
                            break;
                        };
                        let Some(obj_idx) = objects.index_of(id) else {
                            break;
                        };
                        let val = match &objects[obj_idx].body {
                            ObjectBody::ByteArray(a) => {
                                a.get(index as usize).map(|&b| i32::from(b))
                            }
                            ObjectBody::BooleanArray(a) => {
                                a.get(index as usize).map(|&b| i32::from(b))
                            }
                            _ => unreachable!("verified byte array"),
                        };
                        let Some(v) = val else { break };
                        sp -= 1;
                        stack[sp - 1] = Value::Int(v);
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::ALoadUByte => {
                        if remaining < 3 {
                            break;
                        }
                        let (Value::Object(id), Value::Int(index)) = (stack[sp - 2], stack[sp - 1])
                        else {
                            break;
                        };
                        let Some(obj_idx) = objects.index_of(id) else {
                            break;
                        };
                        let val = match &objects[obj_idx].body {
                            ObjectBody::ByteArray(a) => {
                                a.get(index as usize).map(|&b| i32::from(b as u8))
                            }
                            ObjectBody::BooleanArray(a) => {
                                a.get(index as usize).map(|&b| i32::from(b))
                            }
                            _ => unreachable!("verified byte array"),
                        };
                        let Some(v) = val else { break };
                        sp -= 1;
                        stack[sp - 1] = Value::Int(v);
                        pos += 3;
                        remaining -= 3;
                    }
                    HotOp::ALoadInt => {
                        let (Value::Object(id), Value::Int(index)) = (stack[sp - 2], stack[sp - 1])
                        else {
                            break;
                        };
                        let Some(obj_idx) = objects.index_of(id) else {
                            break;
                        };
                        let ObjectBody::IntArray(a) = &objects[obj_idx].body else {
                            unreachable!("verified int array")
                        };
                        let Some(&v) = a.get(index as usize) else {
                            break;
                        };
                        sp -= 1;
                        stack[sp - 1] = Value::Int(v);
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::ALoadShort => {
                        let (Value::Object(id), Value::Int(index)) = (stack[sp - 2], stack[sp - 1])
                        else {
                            break;
                        };
                        let Some(obj_idx) = objects.index_of(id) else {
                            break;
                        };
                        let ObjectBody::ShortArray(a) = &objects[obj_idx].body else {
                            unreachable!("verified short array")
                        };
                        let Some(&v) = a.get(index as usize) else {
                            break;
                        };
                        sp -= 1;
                        stack[sp - 1] = Value::Int(i32::from(v));
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::ALoadChar => {
                        let (Value::Object(id), Value::Int(index)) = (stack[sp - 2], stack[sp - 1])
                        else {
                            break;
                        };
                        let Some(obj_idx) = objects.index_of(id) else {
                            break;
                        };
                        let ObjectBody::CharArray(a) = &objects[obj_idx].body else {
                            unreachable!("verified char array")
                        };
                        let Some(&v) = a.get(index as usize) else {
                            break;
                        };
                        sp -= 1;
                        stack[sp - 1] = Value::Int(i32::from(v));
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::ALoadLong => {
                        let (Value::Object(id), Value::Int(index)) = (stack[sp - 2], stack[sp - 1])
                        else {
                            break;
                        };
                        let Some(obj_idx) = objects.index_of(id) else {
                            break;
                        };
                        let ObjectBody::LongArray(a) = &objects[obj_idx].body else {
                            unreachable!("verified long array")
                        };
                        let Some(&v) = a.get(index as usize) else {
                            break;
                        };
                        sp -= 1;
                        stack[sp - 1] = Value::Long(v);
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::ALoadFloat => {
                        let (Value::Object(id), Value::Int(index)) = (stack[sp - 2], stack[sp - 1])
                        else {
                            break;
                        };
                        let Some(obj_idx) = objects.index_of(id) else {
                            break;
                        };
                        let ObjectBody::FloatArray(a) = &objects[obj_idx].body else {
                            unreachable!("verified float array")
                        };
                        let Some(&v) = a.get(index as usize) else {
                            break;
                        };
                        sp -= 1;
                        stack[sp - 1] = Value::Float(v);
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::ALoadDouble => {
                        let (Value::Object(id), Value::Int(index)) = (stack[sp - 2], stack[sp - 1])
                        else {
                            break;
                        };
                        let Some(obj_idx) = objects.index_of(id) else {
                            break;
                        };
                        let ObjectBody::DoubleArray(a) = &objects[obj_idx].body else {
                            unreachable!("verified double array")
                        };
                        let Some(&v) = a.get(index as usize) else {
                            break;
                        };
                        sp -= 1;
                        stack[sp - 1] = Value::Double(v);
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::ALoadRef => {
                        let (Value::Object(id), Value::Int(index)) = (stack[sp - 2], stack[sp - 1])
                        else {
                            break;
                        };
                        let Some(obj_idx) = objects.index_of(id) else {
                            break;
                        };
                        let ObjectBody::ReferenceArray(a) = &objects[obj_idx].body else {
                            unreachable!("verified ref array")
                        };
                        let Some(&elem) = a.get(index as usize) else {
                            break;
                        };
                        sp -= 1;
                        stack[sp - 1] = if elem.0 == 0 {
                            Value::Null
                        } else {
                            Value::Object(elem)
                        };
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::AStoreByte => {
                        let (Value::Object(id), Value::Int(index), Value::Int(v)) =
                            (stack[sp - 3], stack[sp - 2], stack[sp - 1])
                        else {
                            break;
                        };
                        let Some(obj_idx) = objects.index_of(id) else {
                            break;
                        };
                        let ok = match &mut objects[obj_idx].body {
                            ObjectBody::ByteArray(a) => {
                                if let Some(slot) = a.get_mut(index as usize) {
                                    *slot = v as i8;
                                    true
                                } else {
                                    false
                                }
                            }
                            ObjectBody::BooleanArray(a) => {
                                if let Some(slot) = a.get_mut(index as usize) {
                                    *slot = (v & 1) != 0;
                                    true
                                } else {
                                    false
                                }
                            }
                            _ => unreachable!("verified byte array"),
                        };
                        if !ok {
                            break;
                        }
                        sp -= 3;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::AStoreInt => {
                        let (Value::Object(id), Value::Int(index), Value::Int(v)) =
                            (stack[sp - 3], stack[sp - 2], stack[sp - 1])
                        else {
                            break;
                        };
                        let Some(obj_idx) = objects.index_of(id) else {
                            break;
                        };
                        let ObjectBody::IntArray(a) = &mut objects[obj_idx].body else {
                            unreachable!("verified int array")
                        };
                        let Some(slot) = a.get_mut(index as usize) else {
                            break;
                        };
                        *slot = v;
                        sp -= 3;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::AStoreShort => {
                        let (Value::Object(id), Value::Int(index), Value::Int(v)) =
                            (stack[sp - 3], stack[sp - 2], stack[sp - 1])
                        else {
                            break;
                        };
                        let Some(obj_idx) = objects.index_of(id) else {
                            break;
                        };
                        let ObjectBody::ShortArray(a) = &mut objects[obj_idx].body else {
                            unreachable!("verified short array")
                        };
                        let Some(slot) = a.get_mut(index as usize) else {
                            break;
                        };
                        *slot = v as i16;
                        sp -= 3;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::AStoreChar => {
                        let (Value::Object(id), Value::Int(index), Value::Int(v)) =
                            (stack[sp - 3], stack[sp - 2], stack[sp - 1])
                        else {
                            break;
                        };
                        let Some(obj_idx) = objects.index_of(id) else {
                            break;
                        };
                        let ObjectBody::CharArray(a) = &mut objects[obj_idx].body else {
                            unreachable!("verified char array")
                        };
                        let Some(slot) = a.get_mut(index as usize) else {
                            break;
                        };
                        *slot = v as u16;
                        sp -= 3;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::AStoreLong => {
                        let (Value::Object(id), Value::Int(index), Value::Long(v)) =
                            (stack[sp - 3], stack[sp - 2], stack[sp - 1])
                        else {
                            break;
                        };
                        let Some(obj_idx) = objects.index_of(id) else {
                            break;
                        };
                        let ObjectBody::LongArray(a) = &mut objects[obj_idx].body else {
                            unreachable!("verified long array")
                        };
                        let Some(slot) = a.get_mut(index as usize) else {
                            break;
                        };
                        *slot = v;
                        sp -= 3;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::AStoreFloat => {
                        let (Value::Object(id), Value::Int(index), Value::Float(v)) =
                            (stack[sp - 3], stack[sp - 2], stack[sp - 1])
                        else {
                            break;
                        };
                        let Some(obj_idx) = objects.index_of(id) else {
                            break;
                        };
                        let ObjectBody::FloatArray(a) = &mut objects[obj_idx].body else {
                            unreachable!("verified float array")
                        };
                        let Some(slot) = a.get_mut(index as usize) else {
                            break;
                        };
                        *slot = v;
                        sp -= 3;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::AStoreDouble => {
                        let (Value::Object(id), Value::Int(index), Value::Double(v)) =
                            (stack[sp - 3], stack[sp - 2], stack[sp - 1])
                        else {
                            break;
                        };
                        let Some(obj_idx) = objects.index_of(id) else {
                            break;
                        };
                        let ObjectBody::DoubleArray(a) = &mut objects[obj_idx].body else {
                            unreachable!("verified double array")
                        };
                        let Some(slot) = a.get_mut(index as usize) else {
                            break;
                        };
                        *slot = v;
                        sp -= 3;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::AStoreRef => {
                        let Value::Int(index) = stack[sp - 2] else {
                            break;
                        };
                        if !hot_helpers::try_astore_ref_fast(
                            objects,
                            class_env,
                            stack[sp - 3],
                            index,
                            stack[sp - 1],
                            check_incomplete,
                            incomplete_clean,
                        ) {
                            break;
                        }
                        sp -= 3;
                        pos += 1;
                        remaining -= 1;
                        if !*incomplete_clean {
                            break;
                        }
                    }
                    HotOp::ArrayCopyFast => {
                        let (Value::Int(src_off), Value::Int(dst_off), Value::Int(len)) =
                            (stack[sp - 4], stack[sp - 2], stack[sp - 1])
                        else {
                            break;
                        };
                        if !hot_helpers::try_array_copy_fast(
                            objects,
                            stack[sp - 5],
                            src_off,
                            stack[sp - 3],
                            dst_off,
                            len,
                        ) {
                            break;
                        }
                        sp -= 5;
                        pos += 1;
                        remaining -= 1;
                    }

                    // Statics & instance fields
                    HotOp::GetStaticFast { slot, owner_class } => {
                        if owner_class != NO_INIT_CLASS
                            && !user_class_initialized[owner_class as usize]
                        {
                            break;
                        }
                        stack[sp] = static_fields[slot as usize];
                        sp += 1;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::PutStaticFast { slot, owner_class } => {
                        if owner_class != NO_INIT_CLASS
                            && !user_class_initialized[owner_class as usize]
                        {
                            break;
                        }
                        sp -= 1;
                        let prev = static_fields[slot as usize];
                        static_fields[slot as usize] = stack[sp];
                        if check_incomplete && is_incomplete(objects, prev) {
                            *incomplete_clean = false;
                        }
                        pos += 1;
                        remaining -= 1;
                        if !*incomplete_clean {
                            break;
                        }
                    }
                    HotOp::GetFieldFast { slot, owner_class } => {
                        let Value::Object(id) = stack[sp - 1] else {
                            break;
                        };
                        let Some(obj_idx) = objects.index_of(id) else {
                            break;
                        };
                        if objects[obj_idx].class != ClassId::User(owner_class) {
                            break;
                        }
                        stack[sp - 1] = objects[obj_idx]
                            .instance_fields()
                            .expect("validated instance field")[slot as usize];
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::PutFieldPrimFast { slot, owner_class } => {
                        let Value::Object(id) = stack[sp - 2] else {
                            break;
                        };
                        let Some(obj_idx) = objects.index_of(id) else {
                            break;
                        };
                        if objects[obj_idx].class != ClassId::User(owner_class) {
                            break;
                        }
                        objects[obj_idx]
                            .instance_fields_mut()
                            .expect("validated instance field")[slot as usize] = stack[sp - 1];
                        sp -= 2;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::PutFieldRefFast(field_id) => {
                        if !hot_helpers::try_put_field_ref_fast(
                            objects,
                            class_env,
                            &fields[field_id as usize],
                            stack[sp - 2],
                            stack[sp - 1],
                            check_incomplete,
                            incomplete_clean,
                        ) {
                            break;
                        }
                        sp -= 2;
                        pos += 1;
                        remaining -= 1;
                        if !*incomplete_clean {
                            break;
                        }
                    }

                    // Type checks, boxed primitives, monitors, calls, strings & returns
                    HotOp::CheckCast(target) => {
                        match stack[sp - 1] {
                            Value::Null => {}
                            Value::Object(id) => {
                                let Some(obj_idx) = objects.index_of(id) else {
                                    break;
                                };
                                let obj_class = objects[obj_idx].class;
                                if obj_class != target
                                    && !class_env.is_assignable(obj_class, target)
                                {
                                    break;
                                }
                            }
                            _ => break,
                        }
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::InstanceOf(target) => {
                        let is_instance = match stack[sp - 1] {
                            Value::Null => false,
                            Value::Object(id) => {
                                let Some(obj_idx) = objects.index_of(id) else {
                                    break;
                                };
                                let obj_class = objects[obj_idx].class;
                                obj_class == target || class_env.is_assignable(obj_class, target)
                            }
                            _ => break,
                        };
                        stack[sp - 1] = Value::Int(i32::from(is_instance));
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::BoxedIntValue => {
                        let Value::Object(id) = stack[sp - 1] else {
                            break;
                        };
                        let Some(obj_idx) = objects.index_of(id) else {
                            break;
                        };
                        let obj = &objects[obj_idx];
                        if obj.class != ClassId::BoxedInteger || !obj.construction_complete {
                            break;
                        }
                        let Some([Value::Int(v)]) = obj.instance_fields() else {
                            break;
                        };
                        stack[sp - 1] = Value::Int(*v);
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::StringLiteralCached(idx) => {
                        let Some(Some(id)) = literal_string_ids.get(idx as usize) else {
                            break;
                        };
                        let Some(obj_idx) = objects.index_of(*id) else {
                            break;
                        };
                        if !matches!(
                            objects[obj_idx].body,
                            ObjectBody::String { interned: true, .. }
                        ) {
                            break;
                        }
                        stack[sp] = Value::Object(*id);
                        sp += 1;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::MonitorEnter => {
                        let Some(ctx) = monitor_ctx.as_deref_mut() else {
                            break;
                        };
                        let Value::Object(id) = stack[sp - 1] else {
                            break;
                        };
                        let Some(obj_idx) = objects.index_of(id) else {
                            break;
                        };
                        if !hot_helpers::try_acquire_uncontended(objects, obj_idx, ctx) {
                            break;
                        }
                        sp -= 1;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::MonitorExit => {
                        let Some(ctx) = monitor_ctx.as_deref_mut() else {
                            break;
                        };
                        let Value::Object(id) = stack[sp - 1] else {
                            break;
                        };
                        let Some(obj_idx) = objects.index_of(id) else {
                            break;
                        };
                        let implicit_claims = if has_synchronized_methods {
                            monitors::claim_count(program, outer_frames, &objects[obj_idx])
                                + usize::from(current_frame_monitor == Some(id))
                        } else {
                            0
                        };
                        if !hot_helpers::try_release_uncontended(
                            objects,
                            obj_idx,
                            implicit_claims + 1,
                            ctx,
                        ) {
                            break;
                        }
                        sp -= 1;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::StringLength => {
                        let Value::Object(id) = stack[sp - 1] else {
                            break;
                        };
                        let Some(obj_idx) = objects.index_of(id) else {
                            break;
                        };
                        let ObjectRecord {
                            class: ClassId::String,
                            construction_complete: true,
                            body: ObjectBody::String { value, .. },
                            ..
                        } = &objects[obj_idx]
                        else {
                            break;
                        };
                        stack[sp - 1] = Value::Int(value.as_units().len() as i32);
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::StringCharAt => {
                        let (Value::Object(id), Value::Int(index)) = (stack[sp - 2], stack[sp - 1])
                        else {
                            break;
                        };
                        let Some(obj_idx) = objects.index_of(id) else {
                            break;
                        };
                        let ObjectRecord {
                            class: ClassId::String,
                            construction_complete: true,
                            body: ObjectBody::String { value, .. },
                            ..
                        } = &objects[obj_idx]
                        else {
                            break;
                        };
                        let Some(&ch) = value.as_units().get(index as usize) else {
                            break;
                        };
                        sp -= 1;
                        stack[sp - 1] = Value::Int(i32::from(ch));
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::StringGetChars => {
                        let (Value::Int(src_begin), Value::Int(src_end), Value::Int(dst_begin)) =
                            (stack[sp - 4], stack[sp - 3], stack[sp - 1])
                        else {
                            break;
                        };
                        if !hot_helpers::try_string_get_chars_fast(
                            objects,
                            stack[sp - 5],
                            src_begin,
                            src_end,
                            stack[sp - 2],
                            dst_begin,
                        ) {
                            break;
                        }
                        sp -= 5;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::CallStaticFast(target) => {
                        let callee_hot = &hot_methods[target as usize];
                        if callee_hot.owner_class != NO_INIT_CLASS
                            && !user_class_initialized[callee_hot.owner_class as usize]
                        {
                            break;
                        }
                        if current + 1 + reserved_frames >= MAX_FRAMES {
                            break;
                        }
                        frame_action = FrameAction::CallStatic(target as usize);
                        break;
                    }
                    HotOp::CallVirtualFast(site_id) => {
                        if current + 1 + reserved_frames >= MAX_FRAMES {
                            break;
                        }
                        frame_action = FrameAction::CallVirtual(site_id as usize);
                        break;
                    }
                    HotOp::ReturnInt
                    | HotOp::ReturnLong
                    | HotOp::ReturnFloat
                    | HotOp::ReturnDouble
                    | HotOp::ReturnRef => {
                        if current == 0 {
                            break;
                        }
                        match return_kind {
                            FastReturnKind::None => break,
                            FastReturnKind::Plain => {
                                sp -= 1;
                                frame_action = FrameAction::Return(Some(stack[sp]));
                                break;
                            }
                            FastReturnKind::SyncInstance => {
                                if !has_monitor_ctx {
                                    break;
                                }
                                frame_action = FrameAction::ReturnSync { has_value: true };
                                break;
                            }
                        }
                    }
                    HotOp::ReturnVoid => {
                        if current == 0 {
                            break;
                        }
                        match return_kind {
                            FastReturnKind::None => break,
                            FastReturnKind::Plain => {
                                frame_action = FrameAction::Return(None);
                                break;
                            }
                            FastReturnKind::SyncInstance => {
                                if !has_monitor_ctx {
                                    break;
                                }
                                frame_action = FrameAction::ReturnSync { has_value: false };
                                break;
                            }
                        }
                    }

                    // Universal 2-instruction peephole superinstructions
                    HotOp::LoadIntLoadInt(a, b) => {
                        if remaining < 2 {
                            break;
                        }
                        stack[sp] = locals[a as usize].expect("validated local");
                        stack[sp + 1] = locals[b as usize].expect("validated local");
                        sp += 2;
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::LoadIntPush(a, k) => {
                        if remaining < 2 {
                            break;
                        }
                        stack[sp] = locals[a as usize].expect("validated local");
                        stack[sp + 1] = Value::Int(i32::from(k));
                        sp += 2;
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::LoadRefLoadInt(a, b) => {
                        if remaining < 2 {
                            break;
                        }
                        stack[sp] = locals[a as usize].expect("validated local");
                        stack[sp + 1] = locals[b as usize].expect("validated local");
                        sp += 2;
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::LoadLongLoadLong(a, b) => {
                        if remaining < 2 {
                            break;
                        }
                        stack[sp] = locals[a as usize].expect("validated local");
                        stack[sp + 1] = locals[b as usize].expect("validated local");
                        sp += 2;
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::LoadLongStoreLong(a, b) => {
                        if remaining < 2 {
                            break;
                        }
                        let v = locals[a as usize].expect("validated local");
                        store_wide_fast(
                            locals,
                            b as usize,
                            v,
                            check_incomplete,
                            objects,
                            incomplete_clean,
                        );
                        pos += 2;
                        remaining -= 2;
                        if !*incomplete_clean {
                            break;
                        }
                    }
                    HotOp::LoadLongAdd(a) => {
                        if remaining < 2 {
                            break;
                        }
                        let Some(Value::Long(rhs)) = locals[a as usize] else {
                            unreachable!("validated local long")
                        };
                        if let Value::Long(lhs) = &mut stack[sp - 1] {
                            *lhs = lhs.wrapping_add(rhs);
                        }
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::LoadLongSub(a) => {
                        if remaining < 2 {
                            break;
                        }
                        let Some(Value::Long(rhs)) = locals[a as usize] else {
                            unreachable!("validated local long")
                        };
                        if let Value::Long(lhs) = &mut stack[sp - 1] {
                            *lhs = lhs.wrapping_sub(rhs);
                        }
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::LoadLongAnd(a) => {
                        if remaining < 2 {
                            break;
                        }
                        let Some(Value::Long(rhs)) = locals[a as usize] else {
                            unreachable!("validated local long")
                        };
                        if let Value::Long(lhs) = &mut stack[sp - 1] {
                            *lhs &= rhs;
                        }
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::LoadLongOr(a) => {
                        if remaining < 2 {
                            break;
                        }
                        let Some(Value::Long(rhs)) = locals[a as usize] else {
                            unreachable!("validated local long")
                        };
                        if let Value::Long(lhs) = &mut stack[sp - 1] {
                            *lhs |= rhs;
                        }
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::LoadLongXor(a) => {
                        if remaining < 2 {
                            break;
                        }
                        let Some(Value::Long(rhs)) = locals[a as usize] else {
                            unreachable!("validated local long")
                        };
                        if let Value::Long(lhs) = &mut stack[sp - 1] {
                            *lhs ^= rhs;
                        }
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::GetStaticLoadInt {
                        slot,
                        owner_class,
                        local,
                    } => {
                        if remaining < 2
                            || (owner_class != NO_INIT_CLASS
                                && !user_class_initialized[owner_class as usize])
                        {
                            break;
                        }
                        stack[sp] = static_fields[slot as usize];
                        stack[sp + 1] = locals[local as usize].expect("validated local");
                        sp += 2;
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::GetStaticPush {
                        slot,
                        owner_class,
                        imm,
                    } => {
                        if remaining < 2
                            || (owner_class != NO_INIT_CLASS
                                && !user_class_initialized[owner_class as usize])
                        {
                            break;
                        }
                        stack[sp] = static_fields[slot as usize];
                        stack[sp + 1] = Value::Int(i32::from(imm));
                        sp += 2;
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::LoadIntStoreInt(a, b) => {
                        if remaining < 2 {
                            break;
                        }
                        let v = locals[a as usize].expect("validated local");
                        store_word_fast(
                            locals,
                            b as usize,
                            v,
                            check_incomplete,
                            objects,
                            incomplete_clean,
                        );
                        pos += 2;
                        remaining -= 2;
                        if !*incomplete_clean {
                            break;
                        }
                    }
                    HotOp::PushStoreInt(a, k) => {
                        if remaining < 2 {
                            break;
                        }
                        store_word_fast(
                            locals,
                            a as usize,
                            Value::Int(i32::from(k)),
                            check_incomplete,
                            objects,
                            incomplete_clean,
                        );
                        pos += 2;
                        remaining -= 2;
                        if !*incomplete_clean {
                            break;
                        }
                    }
                    HotOp::LoadIntAdd(a) => {
                        if remaining < 2 {
                            break;
                        }
                        let Some(Value::Int(rhs)) = locals[a as usize] else {
                            unreachable!("validated local int")
                        };
                        if let Value::Int(lhs) = &mut stack[sp - 1] {
                            *lhs = lhs.wrapping_add(rhs);
                        }
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::LoadIntSub(a) => {
                        if remaining < 2 {
                            break;
                        }
                        let Some(Value::Int(rhs)) = locals[a as usize] else {
                            unreachable!("validated local int")
                        };
                        if let Value::Int(lhs) = &mut stack[sp - 1] {
                            *lhs = lhs.wrapping_sub(rhs);
                        }
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::LoadIntAnd(a) => {
                        if remaining < 2 {
                            break;
                        }
                        let Some(Value::Int(rhs)) = locals[a as usize] else {
                            unreachable!("validated local int")
                        };
                        if let Value::Int(lhs) = &mut stack[sp - 1] {
                            *lhs &= rhs;
                        }
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::LoadIntOr(a) => {
                        if remaining < 2 {
                            break;
                        }
                        let Some(Value::Int(rhs)) = locals[a as usize] else {
                            unreachable!("validated local int")
                        };
                        if let Value::Int(lhs) = &mut stack[sp - 1] {
                            *lhs |= rhs;
                        }
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::LoadIntXor(a) => {
                        if remaining < 2 {
                            break;
                        }
                        let Some(Value::Int(rhs)) = locals[a as usize] else {
                            unreachable!("validated local int")
                        };
                        if let Value::Int(lhs) = &mut stack[sp - 1] {
                            *lhs ^= rhs;
                        }
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::PushAdd(k) => {
                        if remaining < 2 {
                            break;
                        }
                        if let Value::Int(lhs) = &mut stack[sp - 1] {
                            *lhs = lhs.wrapping_add(k);
                        }
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::PushSub(k) => {
                        if remaining < 2 {
                            break;
                        }
                        if let Value::Int(lhs) = &mut stack[sp - 1] {
                            *lhs = lhs.wrapping_sub(k);
                        }
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::PushAnd(k) => {
                        if remaining < 2 {
                            break;
                        }
                        if let Value::Int(lhs) = &mut stack[sp - 1] {
                            *lhs &= k;
                        }
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::PushOr(k) => {
                        if remaining < 2 {
                            break;
                        }
                        if let Value::Int(lhs) = &mut stack[sp - 1] {
                            *lhs |= k;
                        }
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::PushXor(k) => {
                        if remaining < 2 {
                            break;
                        }
                        if let Value::Int(lhs) = &mut stack[sp - 1] {
                            *lhs ^= k;
                        }
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::PushShl(shift) => {
                        if remaining < 2 {
                            break;
                        }
                        if let Value::Int(lhs) = &mut stack[sp - 1] {
                            *lhs <<= u32::from(shift);
                        }
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::PushShr(shift) => {
                        if remaining < 2 {
                            break;
                        }
                        if let Value::Int(lhs) = &mut stack[sp - 1] {
                            *lhs >>= u32::from(shift);
                        }
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::PushUshr(shift) => {
                        if remaining < 2 {
                            break;
                        }
                        if let Value::Int(lhs) = &mut stack[sp - 1] {
                            *lhs = ((*lhs as u32) >> u32::from(shift)) as i32;
                        }
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::PushShlL(shift) => {
                        if remaining < 2 {
                            break;
                        }
                        if let Value::Long(lhs) = &mut stack[sp - 1] {
                            *lhs <<= u32::from(shift);
                        }
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::PushShrL(shift) => {
                        if remaining < 2 {
                            break;
                        }
                        if let Value::Long(lhs) = &mut stack[sp - 1] {
                            *lhs >>= u32::from(shift);
                        }
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::PushUshrL(shift) => {
                        if remaining < 2 {
                            break;
                        }
                        if let Value::Long(lhs) = &mut stack[sp - 1] {
                            *lhs = ((*lhs as u64) >> u32::from(shift)) as i64;
                        }
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::AddStoreInt(a) => {
                        if remaining < 2 {
                            break;
                        }
                        sp -= 2;
                        let (Value::Int(lhs), Value::Int(rhs)) = (stack[sp], stack[sp + 1]) else {
                            unreachable!("validated int add")
                        };
                        store_word_fast(
                            locals,
                            a as usize,
                            Value::Int(lhs.wrapping_add(rhs)),
                            check_incomplete,
                            objects,
                            incomplete_clean,
                        );
                        pos += 2;
                        remaining -= 2;
                        if !*incomplete_clean {
                            break;
                        }
                    }
                    HotOp::SubStoreInt(a) => {
                        if remaining < 2 {
                            break;
                        }
                        sp -= 2;
                        let (Value::Int(lhs), Value::Int(rhs)) = (stack[sp], stack[sp + 1]) else {
                            unreachable!("validated int sub")
                        };
                        store_word_fast(
                            locals,
                            a as usize,
                            Value::Int(lhs.wrapping_sub(rhs)),
                            check_incomplete,
                            objects,
                            incomplete_clean,
                        );
                        pos += 2;
                        remaining -= 2;
                        if !*incomplete_clean {
                            break;
                        }
                    }
                    HotOp::LoadIntI2L(a) => {
                        if remaining < 2 {
                            break;
                        }
                        let Some(Value::Int(v)) = locals[a as usize] else {
                            unreachable!("validated local int")
                        };
                        stack[sp] = Value::Long(i64::from(v));
                        sp += 1;
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::LoadIntZeroBrEq(a, target) => {
                        if remaining < 2 {
                            break;
                        }
                        let Some(Value::Int(v)) = locals[a as usize] else {
                            unreachable!("validated local int")
                        };
                        pos = if v == 0 { target as usize } else { pos + 2 };
                        remaining -= 2;
                    }
                    HotOp::LoadIntZeroBrNe(a, target) => {
                        if remaining < 2 {
                            break;
                        }
                        let Some(Value::Int(v)) = locals[a as usize] else {
                            unreachable!("validated local int")
                        };
                        pos = if v != 0 { target as usize } else { pos + 2 };
                        remaining -= 2;
                    }
                    HotOp::LoadIntCmpBrLt(a, target) => {
                        if remaining < 2 {
                            break;
                        }
                        sp -= 1;
                        let Value::Int(lhs) = stack[sp] else {
                            unreachable!("validated int cmp")
                        };
                        let Some(Value::Int(rhs)) = locals[a as usize] else {
                            unreachable!("validated local int")
                        };
                        pos = if lhs < rhs { target as usize } else { pos + 2 };
                        remaining -= 2;
                    }
                    HotOp::LoadIntCmpBrGe(a, target) => {
                        if remaining < 2 {
                            break;
                        }
                        sp -= 1;
                        let Value::Int(lhs) = stack[sp] else {
                            unreachable!("validated int cmp")
                        };
                        let Some(Value::Int(rhs)) = locals[a as usize] else {
                            unreachable!("validated local int")
                        };
                        pos = if lhs >= rhs { target as usize } else { pos + 2 };
                        remaining -= 2;
                    }
                    HotOp::LoadIntCmpBrEq(a, target) => {
                        if remaining < 2 {
                            break;
                        }
                        sp -= 1;
                        let Value::Int(lhs) = stack[sp] else {
                            unreachable!("validated int cmp")
                        };
                        let Some(Value::Int(rhs)) = locals[a as usize] else {
                            unreachable!("validated local int")
                        };
                        pos = if lhs == rhs { target as usize } else { pos + 2 };
                        remaining -= 2;
                    }
                    HotOp::LoadIntCmpBrNe(a, target) => {
                        if remaining < 2 {
                            break;
                        }
                        sp -= 1;
                        let Value::Int(lhs) = stack[sp] else {
                            unreachable!("validated int cmp")
                        };
                        let Some(Value::Int(rhs)) = locals[a as usize] else {
                            unreachable!("validated local int")
                        };
                        pos = if lhs != rhs { target as usize } else { pos + 2 };
                        remaining -= 2;
                    }
                    HotOp::IncGoto {
                        local,
                        delta,
                        target,
                    } => {
                        if remaining < 2 {
                            break;
                        }
                        let Some(Value::Int(v)) = &mut locals[local as usize] else {
                            unreachable!("validated local int")
                        };
                        *v = v.wrapping_add(i32::from(delta));
                        pos = target as usize;
                        remaining -= 2;
                    }
                }
            }

            frame.stack.truncate(sp);
            frame.position = pos;

            match frame_action {
                FrameAction::Done => break 'method_loop,
                FrameAction::CallStatic(target) => {
                    if self.frames.try_reserve(1).is_err() {
                        break 'method_loop;
                    }
                    let call_pc = self.program.methods[method_id].instructions[pos].pc;
                    let callee = &self.program.methods[target];
                    let arg_count = callee.parameters.len();
                    let arg_start = self.frames[current].stack.len() - arg_count;
                    let scratch = self.frame_scratch.pop();
                    let new_frame = IntFrame::new_with_scratch(
                        target,
                        callee,
                        None,
                        &self.frames[current].stack[arg_start..],
                        Some(call_pc),
                        scratch,
                    );
                    self.frames[current].stack.truncate(arg_start);
                    self.frames[current].position = pos + 1;
                    self.frames.push(new_frame);
                    remaining -= 1;
                }
                FrameAction::CallVirtual(site_id) => {
                    if self.frames.try_reserve(1).is_err() {
                        break 'method_loop;
                    }
                    let site = &self.program.call_sites[site_id];
                    let arg_count = site.parameters.len();
                    let start = self.frames[current].stack.len() - (arg_count + 1);
                    let receiver = self.frames[current].stack[start];
                    let Value::Object(receiver_id) = receiver else {
                        break 'method_loop;
                    };
                    let Some(obj_idx) = self.objects.index_of(receiver_id) else {
                        break 'method_loop;
                    };
                    let receiver_class = self.objects[obj_idx].class;
                    if site.kind == CallKind::Special
                        && receiver_class != site.owner
                        && !self
                            .program
                            .class_environment
                            .is_assignable(receiver_class, site.owner)
                    {
                        break 'method_loop;
                    }
                    let Some(target) = site.target_for(receiver_class) else {
                        break 'method_loop;
                    };
                    let callee = &self.program.methods[target];
                    let args = &self.frames[current].stack[start + 1..];
                    if args.iter().zip(&callee.parameters).any(|(&v, &expected)| {
                        !runtime_value_assignable(
                            v,
                            expected,
                            &self.program.class_environment,
                            &self.objects,
                        )
                    }) {
                        break 'method_loop;
                    }
                    if uses_implicit_monitor(callee) {
                        let Some(ctx) = monitor_ctx.as_deref_mut() else {
                            break 'method_loop;
                        };
                        if !hot_helpers::try_acquire_uncontended(&self.objects, obj_idx, ctx) {
                            break 'method_loop;
                        }
                    }
                    let call_pc = self.program.methods[method_id].instructions[pos].pc;
                    let scratch = self.frame_scratch.pop();
                    let new_frame = IntFrame::new_with_scratch(
                        target,
                        callee,
                        Some(receiver),
                        args,
                        Some(call_pc),
                        scratch,
                    );
                    self.frames[current].stack.truncate(start);
                    self.frames[current].position = pos + 1;
                    self.frames.push(new_frame);
                    remaining -= 1;
                }
                FrameAction::Return(ret_val) => {
                    let returning = self.frames.pop().expect("non-empty frame stack");
                    self.finish_exited_frame_inner(returning, false);
                    if let Some(val) = ret_val {
                        self.frames
                            .last_mut()
                            .expect("caller frame exists")
                            .stack
                            .push(val);
                    }
                    remaining -= 1;
                }
                FrameAction::ReturnSync { has_value } => {
                    let Some(ctx) = monitor_ctx.as_deref_mut() else {
                        break 'method_loop;
                    };
                    let Some(receiver_id) = self.frames[current].invocation_receiver else {
                        break 'method_loop;
                    };
                    let Some(obj_idx) = self.objects.index_of(receiver_id) else {
                        break 'method_loop;
                    };
                    let remaining_claims = monitors::claim_count(
                        &self.program,
                        &self.frames[..current],
                        &self.objects[obj_idx],
                    );
                    if !hot_helpers::try_release_uncontended(
                        &self.objects,
                        obj_idx,
                        remaining_claims + 1,
                        ctx,
                    ) {
                        break 'method_loop;
                    }
                    let ret_val = if has_value {
                        self.frames[current].stack.pop()
                    } else {
                        None
                    };
                    let returning = self.frames.pop().expect("non-empty frame stack");
                    self.finish_exited_frame_inner(returning, false);
                    if let Some(val) = ret_val {
                        self.frames
                            .last_mut()
                            .expect("caller frame exists")
                            .stack
                            .push(val);
                    }
                    remaining -= 1;
                }
            }
        }

        max_steps - remaining
    }
}

enum FrameAction {
    Done,
    CallStatic(usize),
    CallVirtual(usize),
    Return(Option<Value>),
    ReturnSync { has_value: bool },
}
