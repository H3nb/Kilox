// SPDX-License-Identifier: GPL-3.0-only
//! Register-hoisted hot execution loop over compact 8-byte `HotOp` streams.
//!
//! Uses a register-held stack pointer (`sp`) over unified SoA `ThreadStack`
//! `(vals, tags)` slices, O(1) class-init checks, a 2-slot object index cache,
//! and safe peephole superinstructions. Control returns to the scheduler
//! whenever a slow, trapping, allocating, or synchronization instruction is
//! reached.

use super::hot_calls::{self, ObjIdxCache};
use super::hot_helpers::{
    self, hot_operand, is_incomplete, is_incomplete_slot, read_byte_array_elem,
    read_int_array_elem, store_wide_fast, store_word_fast, HotMonitorContext,
};
use super::hot_ops::{self, FastReturnKind, HotOp, NO_INIT_CLASS};
use super::{
    class_reflection, compare_floating, decode_double_field, decode_float_field, decode_int_field,
    decode_long_field, decode_slot_value, double_result, encode_float_field, encode_int_field,
    encode_long_field, encode_slot_value, float_result, monitors, uses_implicit_monitor,
    write_field_slot, ClassId, IntFrame, IntMachine, ObjectBody, ObjectId, ObjectRecord, SlotTag,
    Value, MAX_FRAMES,
};

const TAG_INT: u8 = SlotTag::Int as u8;
const TAG_LONG: u8 = SlotTag::Long as u8;
const TAG_WIDE_TAIL: u8 = SlotTag::WideTail as u8;
const TAG_FLOAT: u8 = SlotTag::Float as u8;
const TAG_DOUBLE: u8 = SlotTag::Double as u8;
const TAG_NULL: u8 = SlotTag::Null as u8;
const TAG_OBJ: u8 = SlotTag::Object as u8;

#[inline(always)]
fn push_wide_raw(vals: &mut [u64], tags: &mut [u8], sp: &mut usize, raw: u64, tag: u8) {
    let dst = *sp;
    vals[dst] = raw;
    tags[dst] = tag;
    vals[dst + 1] = 0;
    tags[dst + 1] = TAG_WIDE_TAIL;
    *sp = dst + 2;
}

#[inline(always)]
fn push_value_raw(vals: &mut [u64], tags: &mut [u8], sp: &mut usize, val: Value) {
    let dst = *sp;
    let (raw, tag) = encode_slot_value(val);
    vals[dst] = raw;
    tags[dst] = tag as u8;
    if val.is_wide() {
        vals[dst + 1] = 0;
        tags[dst + 1] = TAG_WIDE_TAIL;
        *sp = dst + 2;
    } else {
        *sp = dst + 1;
    }
}

macro_rules! int_binop {
    ($vals:ident, $sp:ident, $pos:ident, $rem:ident, |$a:ident, $b:ident| $body:expr) => {{
        $sp -= 1;
        let ($a, $b) = (
            decode_int_field($vals[$sp - 1]),
            decode_int_field($vals[$sp]),
        );
        $vals[$sp - 1] = encode_int_field($body);
        $pos += 1;
        $rem -= 1;
    }};
}

macro_rules! long_binop {
    ($vals:ident, $sp:ident, $pos:ident, $rem:ident, |$a:ident, $b:ident| $body:expr) => {{
        $sp -= 2;
        let ($a, $b) = (
            decode_long_field($vals[$sp - 2]),
            decode_long_field($vals[$sp]),
        );
        $vals[$sp - 2] = encode_long_field($body);
        $pos += 1;
        $rem -= 1;
    }};
}

macro_rules! float_binop {
    ($vals:ident, $sp:ident, $pos:ident, $rem:ident, |$a:ident, $b:ident| $body:expr) => {{
        $sp -= 1;
        let $a = f32::from_bits(decode_float_field($vals[$sp - 1]));
        let $b = f32::from_bits(decode_float_field($vals[$sp]));
        $vals[$sp - 1] = encode_slot_value(float_result($body)).0;
        $pos += 1;
        $rem -= 1;
    }};
}

macro_rules! double_binop {
    ($vals:ident, $sp:ident, $pos:ident, $rem:ident, |$a:ident, $b:ident| $body:expr) => {{
        $sp -= 2;
        let $a = f64::from_bits(decode_double_field($vals[$sp - 2]));
        let $b = f64::from_bits(decode_double_field($vals[$sp]));
        $vals[$sp - 2] = encode_slot_value(double_result($body)).0;
        $pos += 1;
        $rem -= 1;
    }};
}

macro_rules! zero_br {
    ($vals:ident, $sp:ident, $pos:ident, $rem:ident, $target:expr, $op:tt) => {{
        $sp -= 1;
        $pos = if decode_int_field($vals[$sp]) $op 0 {
            $target as usize
        } else {
            $pos + 1
        };
        $rem -= 1;
    }};
}

macro_rules! cmp_br {
    ($vals:ident, $sp:ident, $pos:ident, $rem:ident, $target:expr, $op:tt) => {{
        $sp -= 2;
        let (a, b) = (decode_int_field($vals[$sp]), decode_int_field($vals[$sp + 1]));
        $pos = if a $op b { $target as usize } else { $pos + 1 };
        $rem -= 1;
    }};
}

macro_rules! load_int_cmp_br {
    ($vals:ident, $sp:ident, $pos:ident, $rem:ident, $a:expr, $target:expr, $op:tt) => {{
        if $rem < 2 {
            break;
        }
        $sp -= 1;
        let (lhs, rhs) = (
            decode_int_field($vals[$sp]),
            decode_int_field($vals[$a as usize]),
        );
        $pos = if lhs $op rhs { $target as usize } else { $pos + 2 };
        $rem -= 2;
    }};
}

macro_rules! load_int_alu {
    ($vals:ident, $sp:ident, $pos:ident, $rem:ident, $a:expr, |$lhs:ident, $rhs:ident| $body:expr) => {{
        if $rem < 2 {
            break;
        }
        let ($lhs, $rhs) = (
            decode_int_field($vals[$sp - 1]),
            decode_int_field($vals[$a as usize]),
        );
        $vals[$sp - 1] = encode_int_field($body);
        $pos += 2;
        $rem -= 2;
    }};
}

macro_rules! load_long_alu {
    ($vals:ident, $sp:ident, $pos:ident, $rem:ident, $a:expr, |$lhs:ident, $rhs:ident| $body:expr) => {{
        if $rem < 2 {
            break;
        }
        let ($lhs, $rhs) = (
            decode_long_field($vals[$sp - 2]),
            decode_long_field($vals[$a as usize]),
        );
        $vals[$sp - 2] = encode_long_field($body);
        $pos += 2;
        $rem -= 2;
    }};
}

macro_rules! push_int_alu {
    ($vals:ident, $sp:ident, $pos:ident, $rem:ident, |$lhs:ident| $body:expr) => {{
        if $rem < 2 {
            break;
        }
        let $lhs = decode_int_field($vals[$sp - 1]);
        $vals[$sp - 1] = encode_int_field($body);
        $pos += 2;
        $rem -= 2;
    }};
}

impl IntMachine {
    /// Returns true if the current top frame's next instruction can enter `run_hot_burst`.
    #[inline(always)]
    pub(in crate::execution) fn can_enter_hot_burst(&self, frame: &IntFrame) -> bool {
        let hot = hot_ops::get_or_compile(&self.hot_methods, &self.program, frame.method);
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
        let mut sync_frame_count = if self.has_synchronized_methods {
            self.frames
                .iter()
                .filter(|f| uses_implicit_monitor(&self.program.methods[f.method]))
                .count()
        } else {
            0
        };
        // 2-slot object-ID -> objects-index cache, valid throughout this burst
        // because hot ops never allocate or compact `self.objects`.
        let mut obj_cache = ObjIdxCache::new();

        'method_loop: while remaining > 0 && self.incomplete_clean {
            let current = self.frames.len() - 1;
            let method_id = self.frames[current].method;
            let mut pos = self.frames[current].position;
            let base = self.frames[current].base_slot;
            let stack_base = self.frames[current].stack_base;
            let max_stack = self.program.methods[method_id].max_stack;
            let Some(stack_end) = stack_base.checked_add(max_stack) else {
                break 'method_loop;
            };
            let abs_sp = self.frames[current].sp;
            if abs_sp < stack_base
                || abs_sp > stack_end
                || self.thread_stack.ensure_len(stack_end).is_err()
            {
                break 'method_loop;
            }
            let local_end = stack_base - base;
            let mut sp = abs_sp - base;

            let program = &self.program;
            let class_env = &program.class_environment;
            let fields = program.fields.as_slice();
            let literal_string_ids = self.literal_string_ids.as_slice();
            let hot_methods = &self.hot_methods;
            let hot_method = hot_ops::get_or_compile(hot_methods, program, method_id);
            let call_site_ic = self.call_site_ic.as_mut_slice();
            let oc = &mut obj_cache;
            let ops = hot_method.ops.as_ref();
            let wide_consts = hot_method.wide_consts.as_ref();
            let return_kind = hot_method.return_kind;
            let switches = program.methods[method_id].switches.as_slice();
            let static_fields = self.static_fields.as_mut_slice();
            let user_class_initialized = self.user_class_initialized.as_slice();
            let has_synchronized_methods = self.has_synchronized_methods;
            let (outer_frames, current_slice) = self.frames.split_at_mut(current);
            let frame = &mut current_slice[0];
            let invocation_receiver = frame.invocation_receiver;
            let objects = &mut self.objects;
            let incomplete_clean = &mut self.incomplete_clean;
            let (all_vals, all_tags) = self.thread_stack.slices_mut();
            let vals = &mut all_vals[base..stack_end];
            let tags = &mut all_tags[base..stack_end];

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
                        vals[sp] = encode_int_field(v);
                        tags[sp] = TAG_INT;
                        sp += 1;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::PushFloat(bits) => {
                        vals[sp] = encode_float_field(bits);
                        tags[sp] = TAG_FLOAT;
                        sp += 1;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::PushLongIdx(idx) => {
                        push_wide_raw(vals, tags, &mut sp, wide_consts[idx as usize], TAG_LONG);
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::PushDoubleIdx(idx) => {
                        push_wide_raw(vals, tags, &mut sp, wide_consts[idx as usize], TAG_DOUBLE);
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::PushNull => {
                        vals[sp] = 0;
                        tags[sp] = TAG_NULL;
                        sp += 1;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::LoadInt(l) => {
                        let idx = l as usize;
                        if tags[idx] != TAG_INT {
                            break;
                        }
                        vals[sp] = vals[idx];
                        tags[sp] = TAG_INT;
                        sp += 1;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::LoadFloat(l) => {
                        let idx = l as usize;
                        if tags[idx] != TAG_FLOAT {
                            break;
                        }
                        vals[sp] = vals[idx];
                        tags[sp] = TAG_FLOAT;
                        sp += 1;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::LoadRef(l) => {
                        let idx = l as usize;
                        let t = tags[idx];
                        if t < TAG_NULL {
                            break;
                        }
                        vals[sp] = vals[idx];
                        tags[sp] = t;
                        sp += 1;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::LoadLong(l) | HotOp::LoadDouble(l) => {
                        let idx = l as usize;
                        let t = tags[idx];
                        if !SlotTag::is_wide_head(t) || tags[idx + 1] != TAG_WIDE_TAIL {
                            break;
                        }
                        push_wide_raw(vals, tags, &mut sp, vals[idx], t);
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::StoreInt(l) | HotOp::StoreFloat(l) | HotOp::StoreRef(l) => {
                        sp -= 1;
                        store_word_fast(
                            vals,
                            tags,
                            local_end,
                            l as usize,
                            vals[sp],
                            tags[sp],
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
                        if tags[sp - 1] != TAG_WIDE_TAIL || !SlotTag::is_wide_head(tags[sp - 2]) {
                            break;
                        }
                        sp -= 2;
                        store_wide_fast(
                            vals,
                            tags,
                            local_end,
                            l as usize,
                            vals[sp],
                            tags[sp],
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
                        let idx = l as usize;
                        if tags[idx] != TAG_INT {
                            break;
                        }
                        vals[idx] = encode_int_field(
                            decode_int_field(vals[idx]).wrapping_add(i32::from(delta)),
                        );
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::Pop => {
                        sp -= 1;
                        if check_incomplete && is_incomplete_slot(objects, vals[sp], tags[sp]) {
                            *incomplete_clean = false;
                        }
                        pos += 1;
                        remaining -= 1;
                        if !*incomplete_clean {
                            break;
                        }
                    }
                    HotOp::Pop2 => {
                        if tags[sp - 2] == TAG_WIDE_TAIL {
                            break;
                        }
                        sp -= 2;
                        if check_incomplete
                            && (is_incomplete_slot(objects, vals[sp], tags[sp])
                                || is_incomplete_slot(objects, vals[sp + 1], tags[sp + 1]))
                        {
                            *incomplete_clean = false;
                        }
                        pos += 1;
                        remaining -= 1;
                        if !*incomplete_clean {
                            break;
                        }
                    }
                    HotOp::Dup => {
                        vals[sp] = vals[sp - 1];
                        tags[sp] = tags[sp - 1];
                        sp += 1;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::Dup2 => {
                        if tags[sp - 2] == TAG_WIDE_TAIL {
                            break;
                        }
                        vals[sp] = vals[sp - 2];
                        tags[sp] = tags[sp - 2];
                        vals[sp + 1] = vals[sp - 1];
                        tags[sp + 1] = tags[sp - 1];
                        sp += 2;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::DupX1 => {
                        let (ta, tb) = (tags[sp - 1], tags[sp - 2]);
                        if ta == TAG_WIDE_TAIL
                            || tb == TAG_WIDE_TAIL
                            || SlotTag::is_wide_head(ta)
                            || SlotTag::is_wide_head(tb)
                        {
                            break;
                        }
                        let (va, vb) = (vals[sp - 1], vals[sp - 2]);
                        vals[sp - 2] = va;
                        tags[sp - 2] = ta;
                        vals[sp - 1] = vb;
                        tags[sp - 1] = tb;
                        vals[sp] = va;
                        tags[sp] = ta;
                        sp += 1;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::Swap => {
                        vals.swap(sp - 2, sp - 1);
                        tags.swap(sp - 2, sp - 1);
                        pos += 1;
                        remaining -= 1;
                    }

                    // 32-bit integer arithmetic
                    HotOp::AddI => int_binop!(vals, sp, pos, remaining, |a, b| a.wrapping_add(b)),
                    HotOp::SubI => int_binop!(vals, sp, pos, remaining, |a, b| a.wrapping_sub(b)),
                    HotOp::MulI => int_binop!(vals, sp, pos, remaining, |a, b| a.wrapping_mul(b)),
                    HotOp::DivI => {
                        let b = decode_int_field(vals[sp - 1]);
                        if b == 0 {
                            break;
                        }
                        sp -= 1;
                        vals[sp - 1] =
                            encode_int_field(decode_int_field(vals[sp - 1]).wrapping_div(b));
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::RemI => {
                        let b = decode_int_field(vals[sp - 1]);
                        if b == 0 {
                            break;
                        }
                        sp -= 1;
                        vals[sp - 1] =
                            encode_int_field(decode_int_field(vals[sp - 1]).wrapping_rem(b));
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::NegI => {
                        vals[sp - 1] =
                            encode_int_field(decode_int_field(vals[sp - 1]).wrapping_neg());
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::AndI => int_binop!(vals, sp, pos, remaining, |a, b| a & b),
                    HotOp::OrI => int_binop!(vals, sp, pos, remaining, |a, b| a | b),
                    HotOp::XorI => int_binop!(vals, sp, pos, remaining, |a, b| a ^ b),
                    HotOp::ShlI => {
                        int_binop!(vals, sp, pos, remaining, |a, b| a << (b as u32 & 31))
                    }
                    HotOp::ShrI => {
                        int_binop!(vals, sp, pos, remaining, |a, b| a >> (b as u32 & 31))
                    }
                    HotOp::UshrI => {
                        int_binop!(
                            vals,
                            sp,
                            pos,
                            remaining,
                            |a, b| ((a as u32) >> (b as u32 & 31)) as i32
                        )
                    }
                    HotOp::I2B => {
                        vals[sp - 1] =
                            encode_int_field(i32::from(decode_int_field(vals[sp - 1]) as i8));
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::I2C => {
                        vals[sp - 1] =
                            encode_int_field(i32::from(decode_int_field(vals[sp - 1]) as u16));
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::I2S => {
                        vals[sp - 1] =
                            encode_int_field(i32::from(decode_int_field(vals[sp - 1]) as i16));
                        pos += 1;
                        remaining -= 1;
                    }

                    // 64-bit integer arithmetic & conversions (2-slot wide operands)
                    HotOp::AddL => long_binop!(vals, sp, pos, remaining, |a, b| a.wrapping_add(b)),
                    HotOp::SubL => long_binop!(vals, sp, pos, remaining, |a, b| a.wrapping_sub(b)),
                    HotOp::MulL => long_binop!(vals, sp, pos, remaining, |a, b| a.wrapping_mul(b)),
                    HotOp::DivL => {
                        let b = decode_long_field(vals[sp - 2]);
                        if b == 0 {
                            break;
                        }
                        sp -= 2;
                        vals[sp - 2] =
                            encode_long_field(decode_long_field(vals[sp - 2]).wrapping_div(b));
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::RemL => {
                        let b = decode_long_field(vals[sp - 2]);
                        if b == 0 {
                            break;
                        }
                        sp -= 2;
                        vals[sp - 2] =
                            encode_long_field(decode_long_field(vals[sp - 2]).wrapping_rem(b));
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::NegL => {
                        vals[sp - 2] =
                            encode_long_field(decode_long_field(vals[sp - 2]).wrapping_neg());
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::AndL => long_binop!(vals, sp, pos, remaining, |a, b| a & b),
                    HotOp::OrL => long_binop!(vals, sp, pos, remaining, |a, b| a | b),
                    HotOp::XorL => long_binop!(vals, sp, pos, remaining, |a, b| a ^ b),
                    HotOp::ShlL => {
                        sp -= 1;
                        let (a, b) = (decode_long_field(vals[sp - 2]), decode_int_field(vals[sp]));
                        vals[sp - 2] = encode_long_field(a << (b as u32 & 63));
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::ShrL => {
                        sp -= 1;
                        let (a, b) = (decode_long_field(vals[sp - 2]), decode_int_field(vals[sp]));
                        vals[sp - 2] = encode_long_field(a >> (b as u32 & 63));
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::UshrL => {
                        sp -= 1;
                        let (a, b) = (decode_long_field(vals[sp - 2]), decode_int_field(vals[sp]));
                        vals[sp - 2] = encode_long_field(((a as u64) >> (b as u32 & 63)) as i64);
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::I2L => {
                        let raw = encode_long_field(i64::from(decode_int_field(vals[sp - 1])));
                        sp -= 1;
                        push_wide_raw(vals, tags, &mut sp, raw, TAG_LONG);
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::L2I => {
                        sp -= 1;
                        vals[sp - 1] = encode_int_field(decode_long_field(vals[sp - 1]) as i32);
                        tags[sp - 1] = TAG_INT;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::CmpL => {
                        let (a, b) = (
                            decode_long_field(vals[sp - 4]),
                            decode_long_field(vals[sp - 2]),
                        );
                        sp -= 3;
                        vals[sp - 1] = encode_int_field(match a.cmp(&b) {
                            std::cmp::Ordering::Less => -1,
                            std::cmp::Ordering::Equal => 0,
                            std::cmp::Ordering::Greater => 1,
                        });
                        tags[sp - 1] = TAG_INT;
                        pos += 1;
                        remaining -= 1;
                    }

                    // Float & Double arithmetic
                    HotOp::AddF => float_binop!(vals, sp, pos, remaining, |a, b| a + b),
                    HotOp::SubF => float_binop!(vals, sp, pos, remaining, |a, b| a - b),
                    HotOp::MulF => float_binop!(vals, sp, pos, remaining, |a, b| a * b),
                    HotOp::DivF => float_binop!(vals, sp, pos, remaining, |a, b| a / b),
                    HotOp::RemF => float_binop!(vals, sp, pos, remaining, |a, b| a % b),
                    HotOp::NegF => {
                        vals[sp - 1] =
                            encode_float_field(decode_float_field(vals[sp - 1]) ^ 0x8000_0000);
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::I2F => {
                        vals[sp - 1] =
                            encode_float_field((decode_int_field(vals[sp - 1]) as f32).to_bits());
                        tags[sp - 1] = TAG_FLOAT;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::L2F => {
                        sp -= 1;
                        vals[sp - 1] =
                            encode_float_field((decode_long_field(vals[sp - 1]) as f32).to_bits());
                        tags[sp - 1] = TAG_FLOAT;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::F2I => {
                        vals[sp - 1] = encode_int_field(f32::from_bits(decode_float_field(
                            vals[sp - 1],
                        )) as i32);
                        tags[sp - 1] = TAG_INT;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::F2L => {
                        let raw = encode_long_field(
                            f32::from_bits(decode_float_field(vals[sp - 1])) as i64,
                        );
                        sp -= 1;
                        push_wide_raw(vals, tags, &mut sp, raw, TAG_LONG);
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::CmpF(nan_res) => {
                        sp -= 1;
                        let a = f32::from_bits(decode_float_field(vals[sp - 1]));
                        let b = f32::from_bits(decode_float_field(vals[sp]));
                        vals[sp - 1] =
                            encode_slot_value(compare_floating(a, b, i32::from(nan_res))).0;
                        tags[sp - 1] = TAG_INT;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::AddD => double_binop!(vals, sp, pos, remaining, |a, b| a + b),
                    HotOp::SubD => double_binop!(vals, sp, pos, remaining, |a, b| a - b),
                    HotOp::MulD => double_binop!(vals, sp, pos, remaining, |a, b| a * b),
                    HotOp::DivD => double_binop!(vals, sp, pos, remaining, |a, b| a / b),
                    HotOp::RemD => double_binop!(vals, sp, pos, remaining, |a, b| a % b),
                    HotOp::NegD => {
                        vals[sp - 2] ^= 1u64 << 63;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::I2D => {
                        let raw = f64::from(decode_int_field(vals[sp - 1])).to_bits();
                        sp -= 1;
                        push_wide_raw(vals, tags, &mut sp, raw, TAG_DOUBLE);
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::L2D => {
                        vals[sp - 2] = (decode_long_field(vals[sp - 2]) as f64).to_bits();
                        tags[sp - 2] = TAG_DOUBLE;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::F2D => {
                        let a = f32::from_bits(decode_float_field(vals[sp - 1]));
                        let raw = encode_slot_value(double_result(f64::from(a))).0;
                        sp -= 1;
                        push_wide_raw(vals, tags, &mut sp, raw, TAG_DOUBLE);
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::D2I => {
                        sp -= 1;
                        vals[sp - 1] = encode_int_field(f64::from_bits(decode_double_field(
                            vals[sp - 1],
                        )) as i32);
                        tags[sp - 1] = TAG_INT;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::D2L => {
                        vals[sp - 2] = encode_long_field(f64::from_bits(decode_double_field(
                            vals[sp - 2],
                        )) as i64);
                        tags[sp - 2] = TAG_LONG;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::D2F => {
                        sp -= 1;
                        let a = f64::from_bits(decode_double_field(vals[sp - 1]));
                        vals[sp - 1] = encode_slot_value(float_result(a as f32)).0;
                        tags[sp - 1] = TAG_FLOAT;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::CmpD(nan_res) => {
                        let a = f64::from_bits(decode_double_field(vals[sp - 4]));
                        let b = f64::from_bits(decode_double_field(vals[sp - 2]));
                        sp -= 3;
                        vals[sp - 1] =
                            encode_slot_value(compare_floating(a, b, i32::from(nan_res))).0;
                        tags[sp - 1] = TAG_INT;
                        pos += 1;
                        remaining -= 1;
                    }

                    // Control flow
                    HotOp::Goto(target) => {
                        pos = target as usize;
                        remaining -= 1;
                    }
                    HotOp::ZeroBrEq(t) => zero_br!(vals, sp, pos, remaining, t, ==),
                    HotOp::ZeroBrNe(t) => zero_br!(vals, sp, pos, remaining, t, !=),
                    HotOp::ZeroBrLt(t) => zero_br!(vals, sp, pos, remaining, t, <),
                    HotOp::ZeroBrGe(t) => zero_br!(vals, sp, pos, remaining, t, >=),
                    HotOp::ZeroBrGt(t) => zero_br!(vals, sp, pos, remaining, t, >),
                    HotOp::ZeroBrLe(t) => zero_br!(vals, sp, pos, remaining, t, <=),
                    HotOp::CmpBrEq(t) => cmp_br!(vals, sp, pos, remaining, t, ==),
                    HotOp::CmpBrNe(t) => cmp_br!(vals, sp, pos, remaining, t, !=),
                    HotOp::CmpBrLt(t) => cmp_br!(vals, sp, pos, remaining, t, <),
                    HotOp::CmpBrGe(t) => cmp_br!(vals, sp, pos, remaining, t, >=),
                    HotOp::CmpBrGt(t) => cmp_br!(vals, sp, pos, remaining, t, >),
                    HotOp::CmpBrLe(t) => cmp_br!(vals, sp, pos, remaining, t, <=),
                    HotOp::RefCmpBrEq(target) => {
                        sp -= 2;
                        let eq = tags[sp] == tags[sp + 1] && vals[sp] == vals[sp + 1];
                        pos = if eq { target as usize } else { pos + 1 };
                        remaining -= 1;
                    }
                    HotOp::RefCmpBrNe(target) => {
                        sp -= 2;
                        let ne = tags[sp] != tags[sp + 1] || vals[sp] != vals[sp + 1];
                        pos = if ne { target as usize } else { pos + 1 };
                        remaining -= 1;
                    }
                    HotOp::NullBr(target) => {
                        sp -= 1;
                        pos = if tags[sp] == TAG_NULL {
                            target as usize
                        } else {
                            pos + 1
                        };
                        remaining -= 1;
                    }
                    HotOp::NonNullBr(target) => {
                        sp -= 1;
                        pos = if tags[sp] != TAG_NULL {
                            target as usize
                        } else {
                            pos + 1
                        };
                        remaining -= 1;
                    }
                    HotOp::Switch(id) => {
                        sp -= 1;
                        pos = switches[id as usize].destination(decode_int_field(vals[sp]));
                        remaining -= 1;
                    }

                    // Arrays (O(1) heap lookup + specialized kind arms)
                    HotOp::ArrayLen => {
                        if tags[sp - 1] != TAG_OBJ {
                            break;
                        }
                        let Some(idx) = oc.lookup(objects, ObjectId(vals[sp - 1])) else {
                            break;
                        };
                        let length = hot_operand!(objects[idx].array_len());
                        vals[sp - 1] = encode_int_field(length as i32);
                        tags[sp - 1] = TAG_INT;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::ALoadByte => {
                        if tags[sp - 2] != TAG_OBJ || tags[sp - 1] != TAG_INT {
                            break;
                        }
                        let index = decode_int_field(vals[sp - 1]);
                        let Some(v) =
                            read_byte_array_elem(objects, oc, ObjectId(vals[sp - 2]), index, false)
                        else {
                            break;
                        };
                        sp -= 1;
                        vals[sp - 1] = encode_int_field(v);
                        tags[sp - 1] = TAG_INT;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::ALoadUByte => {
                        if remaining < 3 || tags[sp - 2] != TAG_OBJ || tags[sp - 1] != TAG_INT {
                            break;
                        }
                        let index = decode_int_field(vals[sp - 1]);
                        let Some(v) =
                            read_byte_array_elem(objects, oc, ObjectId(vals[sp - 2]), index, true)
                        else {
                            break;
                        };
                        sp -= 1;
                        vals[sp - 1] = encode_int_field(v);
                        tags[sp - 1] = TAG_INT;
                        pos += 3;
                        remaining -= 3;
                    }
                    HotOp::ALoadInt => {
                        if tags[sp - 2] != TAG_OBJ || tags[sp - 1] != TAG_INT {
                            break;
                        }
                        let index = decode_int_field(vals[sp - 1]);
                        let Some(v) =
                            read_int_array_elem(objects, oc, ObjectId(vals[sp - 2]), index)
                        else {
                            break;
                        };
                        sp -= 1;
                        vals[sp - 1] = encode_int_field(v);
                        tags[sp - 1] = TAG_INT;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::ALoadShort
                    | HotOp::ALoadChar
                    | HotOp::ALoadLong
                    | HotOp::ALoadFloat
                    | HotOp::ALoadDouble => {
                        if tags[sp - 2] != TAG_OBJ || tags[sp - 1] != TAG_INT {
                            break;
                        }
                        let id = ObjectId(vals[sp - 2]);
                        let index = decode_int_field(vals[sp - 1]);
                        let Some(obj_idx) = oc.lookup(objects, id) else {
                            break;
                        };
                        let val = match &objects[obj_idx].body {
                            ObjectBody::ShortArray(a) => {
                                a.get(index as usize).map(|&v| Value::Int(i32::from(v)))
                            }
                            ObjectBody::CharArray(a) => {
                                a.get(index as usize).map(|&v| Value::Int(i32::from(v)))
                            }
                            ObjectBody::LongArray(a) => {
                                a.get(index as usize).map(|&v| Value::Long(v))
                            }
                            ObjectBody::FloatArray(a) => {
                                a.get(index as usize).map(|&v| Value::Float(v))
                            }
                            ObjectBody::DoubleArray(a) => {
                                a.get(index as usize).map(|&v| Value::Double(v))
                            }
                            _ => unreachable!("verified typed array"),
                        };
                        let Some(v) = val else { break };
                        sp -= 2;
                        push_value_raw(vals, tags, &mut sp, v);
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::ALoadRef => {
                        if tags[sp - 2] != TAG_OBJ || tags[sp - 1] != TAG_INT {
                            break;
                        }
                        let Some(obj_idx) = oc.lookup(objects, ObjectId(vals[sp - 2])) else {
                            break;
                        };
                        let index = decode_int_field(vals[sp - 1]);
                        let ObjectBody::ReferenceArray(a) = &objects[obj_idx].body else {
                            unreachable!("verified ref array")
                        };
                        let Some(&elem) = a.get(index as usize) else {
                            break;
                        };
                        sp -= 1;
                        vals[sp - 1] = elem.0;
                        tags[sp - 1] = if elem.0 == 0 { TAG_NULL } else { TAG_OBJ };
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::AStoreByte => {
                        if tags[sp - 3] != TAG_OBJ
                            || tags[sp - 2] != TAG_INT
                            || tags[sp - 1] != TAG_INT
                        {
                            break;
                        }
                        let Some(obj_idx) = oc.lookup(objects, ObjectId(vals[sp - 3])) else {
                            break;
                        };
                        let index = decode_int_field(vals[sp - 2]) as usize;
                        let v = decode_int_field(vals[sp - 1]);
                        let ok = match &mut objects[obj_idx].body {
                            ObjectBody::ByteArray(a) => a.get_mut(index).is_some_and(|s| {
                                *s = v as i8;
                                true
                            }),
                            ObjectBody::BooleanArray(a) => a.get_mut(index).is_some_and(|s| {
                                *s = (v & 1) != 0;
                                true
                            }),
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
                        if tags[sp - 3] != TAG_OBJ
                            || tags[sp - 2] != TAG_INT
                            || tags[sp - 1] != TAG_INT
                        {
                            break;
                        }
                        let Some(obj_idx) = oc.lookup(objects, ObjectId(vals[sp - 3])) else {
                            break;
                        };
                        let ObjectBody::IntArray(a) = &mut objects[obj_idx].body else {
                            unreachable!("verified int array")
                        };
                        let Some(slot) = a.get_mut(decode_int_field(vals[sp - 2]) as usize) else {
                            break;
                        };
                        *slot = decode_int_field(vals[sp - 1]);
                        sp -= 3;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::AStoreShort | HotOp::AStoreChar => {
                        if tags[sp - 3] != TAG_OBJ
                            || tags[sp - 2] != TAG_INT
                            || tags[sp - 1] != TAG_INT
                        {
                            break;
                        }
                        let Some(obj_idx) = oc.lookup(objects, ObjectId(vals[sp - 3])) else {
                            break;
                        };
                        let index = decode_int_field(vals[sp - 2]) as usize;
                        let v = decode_int_field(vals[sp - 1]);
                        let ok = match &mut objects[obj_idx].body {
                            ObjectBody::ShortArray(a) => a.get_mut(index).is_some_and(|s| {
                                *s = v as i16;
                                true
                            }),
                            ObjectBody::CharArray(a) => a.get_mut(index).is_some_and(|s| {
                                *s = v as u16;
                                true
                            }),
                            _ => unreachable!("verified narrow int array"),
                        };
                        if !ok {
                            break;
                        }
                        sp -= 3;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::AStoreFloat => {
                        if tags[sp - 3] != TAG_OBJ
                            || tags[sp - 2] != TAG_INT
                            || tags[sp - 1] != TAG_FLOAT
                        {
                            break;
                        }
                        let Some(obj_idx) = oc.lookup(objects, ObjectId(vals[sp - 3])) else {
                            break;
                        };
                        let index = decode_int_field(vals[sp - 2]) as usize;
                        let ObjectBody::FloatArray(a) = &mut objects[obj_idx].body else {
                            unreachable!("verified float array")
                        };
                        let Some(slot) = a.get_mut(index) else {
                            break;
                        };
                        *slot = decode_float_field(vals[sp - 1]);
                        sp -= 3;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::AStoreLong => {
                        if tags[sp - 4] != TAG_OBJ
                            || tags[sp - 3] != TAG_INT
                            || tags[sp - 2] != TAG_LONG
                            || tags[sp - 1] != TAG_WIDE_TAIL
                        {
                            break;
                        }
                        let Some(obj_idx) = oc.lookup(objects, ObjectId(vals[sp - 4])) else {
                            break;
                        };
                        let index = decode_int_field(vals[sp - 3]) as usize;
                        let ObjectBody::LongArray(a) = &mut objects[obj_idx].body else {
                            unreachable!("verified long array")
                        };
                        let Some(slot) = a.get_mut(index) else {
                            break;
                        };
                        *slot = decode_long_field(vals[sp - 2]);
                        sp -= 4;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::AStoreDouble => {
                        if tags[sp - 4] != TAG_OBJ
                            || tags[sp - 3] != TAG_INT
                            || tags[sp - 2] != TAG_DOUBLE
                            || tags[sp - 1] != TAG_WIDE_TAIL
                        {
                            break;
                        }
                        let Some(obj_idx) = oc.lookup(objects, ObjectId(vals[sp - 4])) else {
                            break;
                        };
                        let index = decode_int_field(vals[sp - 3]) as usize;
                        let ObjectBody::DoubleArray(a) = &mut objects[obj_idx].body else {
                            unreachable!("verified double array")
                        };
                        let Some(slot) = a.get_mut(index) else {
                            break;
                        };
                        *slot = decode_double_field(vals[sp - 2]);
                        sp -= 4;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::AStoreRef => {
                        if tags[sp - 3] != TAG_OBJ || tags[sp - 2] != TAG_INT {
                            break;
                        }
                        if !hot_helpers::try_astore_ref_fast(
                            objects,
                            oc,
                            class_env,
                            ObjectId(vals[sp - 3]),
                            decode_int_field(vals[sp - 2]),
                            vals[sp - 1],
                            tags[sp - 1],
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
                        if tags[sp - 5] != TAG_OBJ
                            || tags[sp - 4] != TAG_INT
                            || tags[sp - 3] != TAG_OBJ
                            || tags[sp - 2] != TAG_INT
                            || tags[sp - 1] != TAG_INT
                        {
                            break;
                        }
                        if !hot_helpers::try_array_copy_fast(
                            objects,
                            oc,
                            ObjectId(vals[sp - 5]),
                            decode_int_field(vals[sp - 4]),
                            ObjectId(vals[sp - 3]),
                            decode_int_field(vals[sp - 2]),
                            decode_int_field(vals[sp - 1]),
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
                        push_value_raw(vals, tags, &mut sp, static_fields[slot as usize]);
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::PutStaticFast {
                        slot,
                        owner_class,
                        narrow,
                    } => {
                        if owner_class != NO_INIT_CLASS
                            && !user_class_initialized[owner_class as usize]
                        {
                            break;
                        }
                        let head = if tags[sp - 1] == TAG_WIDE_TAIL {
                            if !SlotTag::is_wide_head(tags[sp - 2]) {
                                break;
                            }
                            sp - 2
                        } else {
                            sp - 1
                        };
                        let Some(val) = decode_slot_value(vals[head], tags[head]) else {
                            break;
                        };
                        sp = head;
                        let prev = static_fields[slot as usize];
                        static_fields[slot as usize] = narrow.apply(val);
                        if check_incomplete && is_incomplete(objects, prev) {
                            *incomplete_clean = false;
                        }
                        pos += 1;
                        remaining -= 1;
                        if !*incomplete_clean {
                            break;
                        }
                    }
                    HotOp::GetFieldFast {
                        slot,
                        owner_class,
                        kind,
                    } => {
                        if tags[sp - 1] != TAG_OBJ {
                            break;
                        }
                        let Some(obj_idx) = oc.lookup(objects, ObjectId(vals[sp - 1])) else {
                            break;
                        };
                        let (obj_class, expected) =
                            (objects[obj_idx].class, ClassId::User(owner_class));
                        if obj_class != expected && !class_env.is_assignable(obj_class, expected) {
                            break;
                        }
                        let fields = hot_operand!(objects[obj_idx].instance_fields());
                        let width =
                            write_field_slot(vals, tags, sp - 1, kind, fields[slot as usize]);
                        sp = sp - 1 + width;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::ThisGetFieldFast {
                        slot,
                        owner_class,
                        kind,
                    } => {
                        if remaining < 2 || tags[0] != TAG_OBJ {
                            break;
                        }
                        let Some(obj_idx) = oc.lookup(objects, ObjectId(vals[0])) else {
                            break;
                        };
                        let (obj_class, expected) =
                            (objects[obj_idx].class, ClassId::User(owner_class));
                        if obj_class != expected && !class_env.is_assignable(obj_class, expected) {
                            break;
                        }
                        let fields = hot_operand!(objects[obj_idx].instance_fields());
                        sp += write_field_slot(vals, tags, sp, kind, fields[slot as usize]);
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::PutFieldPrimFast {
                        slot,
                        owner_class,
                        narrow,
                    } => {
                        let is_wide = tags[sp - 1] == TAG_WIDE_TAIL;
                        let (recv_idx, val_idx, pop_slots) = if is_wide {
                            (sp - 3, sp - 2, 3)
                        } else {
                            (sp - 2, sp - 1, 2)
                        };
                        if tags[recv_idx] != TAG_OBJ
                            || (is_wide && !SlotTag::is_wide_head(tags[val_idx]))
                        {
                            break;
                        }
                        let Some(obj_idx) = oc.lookup(objects, ObjectId(vals[recv_idx])) else {
                            break;
                        };
                        let (obj_class, expected) =
                            (objects[obj_idx].class, ClassId::User(owner_class));
                        if obj_class != expected && !class_env.is_assignable(obj_class, expected) {
                            break;
                        }
                        let raw = hot_operand!(narrow.apply_slot(vals[val_idx], tags[val_idx]));
                        let fields = hot_operand!(objects[obj_idx].instance_fields_mut());
                        fields[slot as usize] = raw;
                        sp -= pop_slots;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::PutFieldRefFast(field_id) => {
                        if tags[sp - 2] != TAG_OBJ {
                            break;
                        }
                        if !hot_helpers::try_put_field_ref_fast(
                            objects,
                            oc,
                            class_env,
                            &fields[field_id as usize],
                            ObjectId(vals[sp - 2]),
                            vals[sp - 1],
                            tags[sp - 1],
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
                        match tags[sp - 1] {
                            TAG_NULL => {}
                            TAG_OBJ => {
                                let Some(obj_idx) = oc.lookup(objects, ObjectId(vals[sp - 1]))
                                else {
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
                        let is_instance = match tags[sp - 1] {
                            TAG_NULL => false,
                            TAG_OBJ => {
                                let Some(obj_idx) = oc.lookup(objects, ObjectId(vals[sp - 1]))
                                else {
                                    break;
                                };
                                let obj_class = objects[obj_idx].class;
                                obj_class == target || class_env.is_assignable(obj_class, target)
                            }
                            _ => break,
                        };
                        vals[sp - 1] = encode_int_field(i32::from(is_instance));
                        tags[sp - 1] = TAG_INT;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::BoxedIntValue => {
                        if tags[sp - 1] != TAG_OBJ {
                            break;
                        }
                        let Some(v) =
                            hot_helpers::try_boxed_int_value(objects, oc, ObjectId(vals[sp - 1]))
                        else {
                            break;
                        };
                        vals[sp - 1] = encode_int_field(v);
                        tags[sp - 1] = TAG_INT;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::CurrentTimeMillis => {
                        let Some(millis) = monitor_ctx
                            .as_deref()
                            .and_then(|ctx| ctx.current_time_millis)
                        else {
                            break;
                        };
                        push_wide_raw(vals, tags, &mut sp, encode_long_field(millis), TAG_LONG);
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::StringLiteralCached(idx) => {
                        let Some(id) = hot_helpers::try_cached_string_literal(
                            objects,
                            literal_string_ids,
                            idx,
                        ) else {
                            break;
                        };
                        vals[sp] = id.0;
                        tags[sp] = TAG_OBJ;
                        sp += 1;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::MonitorEnter => {
                        let Some(ctx) = monitor_ctx.as_deref_mut() else {
                            break;
                        };
                        if tags[sp - 1] != TAG_OBJ {
                            break;
                        }
                        let Some(obj_idx) = oc.lookup(objects, ObjectId(vals[sp - 1])) else {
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
                        if tags[sp - 1] != TAG_OBJ {
                            break;
                        }
                        let id = ObjectId(vals[sp - 1]);
                        let Some(obj_idx) = oc.lookup(objects, id) else {
                            break;
                        };
                        let implicit_claims = if has_synchronized_methods {
                            let cur_method = &program.methods[method_id];
                            let cur_mon = if !uses_implicit_monitor(cur_method) {
                                None
                            } else if cur_method.is_static {
                                class_reflection::find_class_mirror(
                                    class_env,
                                    objects,
                                    cur_method.owner,
                                )
                            } else {
                                invocation_receiver
                            };
                            monitors::claim_count(program, outer_frames, &objects[obj_idx])
                                + usize::from(cur_mon == Some(id))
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
                        if tags[sp - 1] != TAG_OBJ {
                            break;
                        }
                        let Some(obj_idx) = oc.lookup(objects, ObjectId(vals[sp - 1])) else {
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
                        vals[sp - 1] = encode_int_field(value.as_units().len() as i32);
                        tags[sp - 1] = TAG_INT;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::StringCharAt => {
                        if tags[sp - 2] != TAG_OBJ || tags[sp - 1] != TAG_INT {
                            break;
                        }
                        let Some(obj_idx) = oc.lookup(objects, ObjectId(vals[sp - 2])) else {
                            break;
                        };
                        let index = decode_int_field(vals[sp - 1]);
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
                        vals[sp - 1] = encode_int_field(i32::from(ch));
                        tags[sp - 1] = TAG_INT;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::StringGetChars => {
                        if tags[sp - 5] != TAG_OBJ
                            || tags[sp - 4] != TAG_INT
                            || tags[sp - 3] != TAG_INT
                            || tags[sp - 2] != TAG_OBJ
                            || tags[sp - 1] != TAG_INT
                        {
                            break;
                        }
                        if !hot_helpers::try_string_get_chars_fast(
                            objects,
                            oc,
                            ObjectId(vals[sp - 5]),
                            decode_int_field(vals[sp - 4]),
                            decode_int_field(vals[sp - 3]),
                            ObjectId(vals[sp - 2]),
                            decode_int_field(vals[sp - 1]),
                        ) {
                            break;
                        }
                        sp -= 5;
                        pos += 1;
                        remaining -= 1;
                    }
                    HotOp::CallStaticFast(target, arg_slots) => {
                        let callee_hot =
                            hot_ops::get_or_compile(hot_methods, program, target as usize);
                        if callee_hot.owner_class != NO_INIT_CLASS
                            && !user_class_initialized[callee_hot.owner_class as usize]
                        {
                            break;
                        }
                        if current + 1 + reserved_frames >= MAX_FRAMES {
                            break;
                        }
                        frame_action = FrameAction::CallStatic(target as usize, arg_slots as usize);
                        break;
                    }
                    HotOp::CallVirtualFast(site_id, arg_slots) => {
                        if current + 1 + reserved_frames >= MAX_FRAMES {
                            break;
                        }
                        if let Some(steps) = hot_calls::try_inline_leaf_call(
                            program,
                            hot_methods,
                            call_site_ic,
                            user_class_initialized,
                            objects,
                            oc,
                            vals,
                            tags,
                            local_end,
                            &mut sp,
                            site_id as usize,
                            arg_slots as usize,
                            remaining,
                            monitor_ctx.as_deref(),
                        ) {
                            pos += 1;
                            remaining -= steps;
                            continue;
                        }
                        frame_action =
                            FrameAction::CallVirtual(site_id as usize, arg_slots as usize);
                        break;
                    }
                    HotOp::ReturnInt | HotOp::ReturnFloat | HotOp::ReturnRef => {
                        if current == 0 {
                            break;
                        }
                        match return_kind {
                            FastReturnKind::None => break,
                            FastReturnKind::Plain => {
                                let Some(val) = decode_slot_value(vals[sp - 1], tags[sp - 1])
                                else {
                                    break;
                                };
                                sp -= 1;
                                frame_action = FrameAction::Return(Some(val));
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
                    HotOp::ReturnLong | HotOp::ReturnDouble => {
                        if current == 0 {
                            break;
                        }
                        match return_kind {
                            FastReturnKind::None => break,
                            FastReturnKind::Plain => {
                                if tags[sp - 1] != TAG_WIDE_TAIL
                                    || !SlotTag::is_wide_head(tags[sp - 2])
                                {
                                    break;
                                }
                                let Some(val) = decode_slot_value(vals[sp - 2], tags[sp - 2])
                                else {
                                    break;
                                };
                                sp -= 2;
                                frame_action = FrameAction::Return(Some(val));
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
                        if remaining < 2
                            || tags[a as usize] != TAG_INT
                            || tags[b as usize] != TAG_INT
                        {
                            break;
                        }
                        vals[sp] = vals[a as usize];
                        tags[sp] = TAG_INT;
                        vals[sp + 1] = vals[b as usize];
                        tags[sp + 1] = TAG_INT;
                        sp += 2;
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::LoadIntPush(a, k) => {
                        if remaining < 2 || tags[a as usize] != TAG_INT {
                            break;
                        }
                        vals[sp] = vals[a as usize];
                        tags[sp] = TAG_INT;
                        vals[sp + 1] = encode_int_field(i32::from(k));
                        tags[sp + 1] = TAG_INT;
                        sp += 2;
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::LoadRefLoadInt(a, b) => {
                        if remaining < 2 {
                            break;
                        }
                        let (ia, ib) = (a as usize, b as usize);
                        let ta = tags[ia];
                        if ta < TAG_NULL || tags[ib] != TAG_INT {
                            break;
                        }
                        vals[sp] = vals[ia];
                        tags[sp] = ta;
                        vals[sp + 1] = vals[ib];
                        tags[sp + 1] = TAG_INT;
                        sp += 2;
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::LoadLongLoadLong(a, b) => {
                        if remaining < 2 {
                            break;
                        }
                        let (ia, ib) = (a as usize, b as usize);
                        if tags[ia] != TAG_LONG
                            || tags[ia + 1] != TAG_WIDE_TAIL
                            || tags[ib] != TAG_LONG
                            || tags[ib + 1] != TAG_WIDE_TAIL
                        {
                            break;
                        }
                        push_wide_raw(vals, tags, &mut sp, vals[ia], TAG_LONG);
                        push_wide_raw(vals, tags, &mut sp, vals[ib], TAG_LONG);
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::LoadLongStoreLong(a, b) => {
                        let ia = a as usize;
                        if remaining < 2 || tags[ia] != TAG_LONG || tags[ia + 1] != TAG_WIDE_TAIL {
                            break;
                        }
                        store_wide_fast(
                            vals,
                            tags,
                            local_end,
                            b as usize,
                            vals[ia],
                            TAG_LONG,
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
                        load_long_alu!(vals, sp, pos, remaining, a, |l, r| l.wrapping_add(r))
                    }
                    HotOp::LoadLongSub(a) => {
                        load_long_alu!(vals, sp, pos, remaining, a, |l, r| l.wrapping_sub(r))
                    }
                    HotOp::LoadLongAnd(a) => {
                        load_long_alu!(vals, sp, pos, remaining, a, |l, r| l & r)
                    }
                    HotOp::LoadLongOr(a) => {
                        load_long_alu!(vals, sp, pos, remaining, a, |l, r| l | r)
                    }
                    HotOp::LoadLongXor(a) => {
                        load_long_alu!(vals, sp, pos, remaining, a, |l, r| l ^ r)
                    }
                    HotOp::GetStaticLoadInt {
                        slot,
                        owner_class,
                        local,
                    } => {
                        if remaining < 2
                            || (owner_class != NO_INIT_CLASS
                                && !user_class_initialized[owner_class as usize])
                            || tags[local as usize] != TAG_INT
                        {
                            break;
                        }
                        push_value_raw(vals, tags, &mut sp, static_fields[slot as usize]);
                        vals[sp] = vals[local as usize];
                        tags[sp] = TAG_INT;
                        sp += 1;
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
                        push_value_raw(vals, tags, &mut sp, static_fields[slot as usize]);
                        vals[sp] = encode_int_field(i32::from(imm));
                        tags[sp] = TAG_INT;
                        sp += 1;
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::LoadIntStoreInt(a, b) => {
                        if remaining < 2 || tags[a as usize] != TAG_INT {
                            break;
                        }
                        store_word_fast(
                            vals,
                            tags,
                            local_end,
                            b as usize,
                            vals[a as usize],
                            TAG_INT,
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
                            vals,
                            tags,
                            local_end,
                            a as usize,
                            encode_int_field(i32::from(k)),
                            TAG_INT,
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
                        load_int_alu!(vals, sp, pos, remaining, a, |l, r| l.wrapping_add(r))
                    }
                    HotOp::LoadIntSub(a) => {
                        load_int_alu!(vals, sp, pos, remaining, a, |l, r| l.wrapping_sub(r))
                    }
                    HotOp::LoadIntAnd(a) => {
                        load_int_alu!(vals, sp, pos, remaining, a, |l, r| l & r)
                    }
                    HotOp::LoadIntOr(a) => {
                        load_int_alu!(vals, sp, pos, remaining, a, |l, r| l | r)
                    }
                    HotOp::LoadIntXor(a) => {
                        load_int_alu!(vals, sp, pos, remaining, a, |l, r| l ^ r)
                    }
                    HotOp::PushAdd(k) => {
                        push_int_alu!(vals, sp, pos, remaining, |l| l.wrapping_add(k))
                    }
                    HotOp::PushSub(k) => {
                        push_int_alu!(vals, sp, pos, remaining, |l| l.wrapping_sub(k))
                    }
                    HotOp::PushAnd(k) => push_int_alu!(vals, sp, pos, remaining, |l| l & k),
                    HotOp::PushOr(k) => push_int_alu!(vals, sp, pos, remaining, |l| l | k),
                    HotOp::PushXor(k) => push_int_alu!(vals, sp, pos, remaining, |l| l ^ k),
                    HotOp::PushShl(s) => {
                        push_int_alu!(vals, sp, pos, remaining, |l| l << u32::from(s))
                    }
                    HotOp::PushShr(s) => {
                        push_int_alu!(vals, sp, pos, remaining, |l| l >> u32::from(s))
                    }
                    HotOp::PushUshr(s) => {
                        push_int_alu!(vals, sp, pos, remaining, |l| ((l as u32) >> u32::from(s))
                            as i32)
                    }
                    HotOp::PushShlL(shift) => {
                        if remaining < 2 {
                            break;
                        }
                        vals[sp - 2] =
                            encode_long_field(decode_long_field(vals[sp - 2]) << u32::from(shift));
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::PushShrL(shift) => {
                        if remaining < 2 {
                            break;
                        }
                        vals[sp - 2] =
                            encode_long_field(decode_long_field(vals[sp - 2]) >> u32::from(shift));
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::PushUshrL(shift) => {
                        if remaining < 2 {
                            break;
                        }
                        let lhs = decode_long_field(vals[sp - 2]);
                        vals[sp - 2] = encode_long_field(((lhs as u64) >> u32::from(shift)) as i64);
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::AddStoreInt(a) => {
                        if remaining < 2 {
                            break;
                        }
                        sp -= 2;
                        let sum =
                            decode_int_field(vals[sp]).wrapping_add(decode_int_field(vals[sp + 1]));
                        store_word_fast(
                            vals,
                            tags,
                            local_end,
                            a as usize,
                            encode_int_field(sum),
                            TAG_INT,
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
                        let diff =
                            decode_int_field(vals[sp]).wrapping_sub(decode_int_field(vals[sp + 1]));
                        store_word_fast(
                            vals,
                            tags,
                            local_end,
                            a as usize,
                            encode_int_field(diff),
                            TAG_INT,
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
                        let raw = encode_long_field(i64::from(decode_int_field(vals[a as usize])));
                        push_wide_raw(vals, tags, &mut sp, raw, TAG_LONG);
                        pos += 2;
                        remaining -= 2;
                    }
                    HotOp::LoadIntZeroBrEq(a, target) => {
                        if remaining < 2 {
                            break;
                        }
                        pos = if decode_int_field(vals[a as usize]) == 0 {
                            target as usize
                        } else {
                            pos + 2
                        };
                        remaining -= 2;
                    }
                    HotOp::LoadIntZeroBrNe(a, target) => {
                        if remaining < 2 {
                            break;
                        }
                        pos = if decode_int_field(vals[a as usize]) != 0 {
                            target as usize
                        } else {
                            pos + 2
                        };
                        remaining -= 2;
                    }
                    HotOp::LoadIntCmpBrLt(a, t) => {
                        load_int_cmp_br!(vals, sp, pos, remaining, a, t, <)
                    }
                    HotOp::LoadIntCmpBrGe(a, t) => {
                        load_int_cmp_br!(vals, sp, pos, remaining, a, t, >=)
                    }
                    HotOp::LoadIntCmpBrEq(a, t) => {
                        load_int_cmp_br!(vals, sp, pos, remaining, a, t, ==)
                    }
                    HotOp::LoadIntCmpBrNe(a, t) => {
                        load_int_cmp_br!(vals, sp, pos, remaining, a, t, !=)
                    }
                    HotOp::IncGoto {
                        local,
                        delta,
                        target,
                    } => {
                        if remaining < 2 {
                            break;
                        }
                        let idx = local as usize;
                        vals[idx] = encode_int_field(
                            decode_int_field(vals[idx]).wrapping_add(i32::from(delta)),
                        );
                        pos = target as usize;
                        remaining -= 2;
                    }
                    HotOp::LoadRefLoadIntALoadByte(arr, idx) => {
                        if remaining < 3
                            || tags[arr as usize] != TAG_OBJ
                            || tags[idx as usize] != TAG_INT
                        {
                            break;
                        }
                        let Some(v) = read_byte_array_elem(
                            objects,
                            oc,
                            ObjectId(vals[arr as usize]),
                            decode_int_field(vals[idx as usize]),
                            false,
                        ) else {
                            break;
                        };
                        vals[sp] = encode_int_field(v);
                        tags[sp] = TAG_INT;
                        sp += 1;
                        pos += 3;
                        remaining -= 3;
                    }
                    HotOp::LoadRefLoadIntALoadUByte(arr, idx) => {
                        if remaining < 5
                            || tags[arr as usize] != TAG_OBJ
                            || tags[idx as usize] != TAG_INT
                        {
                            break;
                        }
                        let Some(v) = read_byte_array_elem(
                            objects,
                            oc,
                            ObjectId(vals[arr as usize]),
                            decode_int_field(vals[idx as usize]),
                            true,
                        ) else {
                            break;
                        };
                        vals[sp] = encode_int_field(v);
                        tags[sp] = TAG_INT;
                        sp += 1;
                        pos += 5;
                        remaining -= 5;
                    }
                    HotOp::LoadRefLoadIntALoadInt(arr, idx) => {
                        if remaining < 3
                            || tags[arr as usize] != TAG_OBJ
                            || tags[idx as usize] != TAG_INT
                        {
                            break;
                        }
                        let Some(v) = read_int_array_elem(
                            objects,
                            oc,
                            ObjectId(vals[arr as usize]),
                            decode_int_field(vals[idx as usize]),
                        ) else {
                            break;
                        };
                        vals[sp] = encode_int_field(v);
                        tags[sp] = TAG_INT;
                        sp += 1;
                        pos += 3;
                        remaining -= 3;
                    }
                    HotOp::GetStaticALoadByte {
                        slot,
                        owner_class,
                        local,
                    } => {
                        if remaining < 3
                            || (owner_class != NO_INIT_CLASS
                                && !user_class_initialized[owner_class as usize])
                            || tags[local as usize] != TAG_INT
                        {
                            break;
                        }
                        let Value::Object(arr_id) = static_fields[slot as usize] else {
                            break;
                        };
                        let Some(v) = read_byte_array_elem(
                            objects,
                            oc,
                            arr_id,
                            decode_int_field(vals[local as usize]),
                            false,
                        ) else {
                            break;
                        };
                        vals[sp] = encode_int_field(v);
                        tags[sp] = TAG_INT;
                        sp += 1;
                        pos += 3;
                        remaining -= 3;
                    }
                    HotOp::GetStaticALoadUByte {
                        slot,
                        owner_class,
                        local,
                    } => {
                        if remaining < 5
                            || (owner_class != NO_INIT_CLASS
                                && !user_class_initialized[owner_class as usize])
                            || tags[local as usize] != TAG_INT
                        {
                            break;
                        }
                        let Value::Object(arr_id) = static_fields[slot as usize] else {
                            break;
                        };
                        let Some(v) = read_byte_array_elem(
                            objects,
                            oc,
                            arr_id,
                            decode_int_field(vals[local as usize]),
                            true,
                        ) else {
                            break;
                        };
                        vals[sp] = encode_int_field(v);
                        tags[sp] = TAG_INT;
                        sp += 1;
                        pos += 5;
                        remaining -= 5;
                    }
                }
            }

            frame.position = pos;
            frame.sp = base + sp;

            match frame_action {
                FrameAction::Done => break 'method_loop,
                FrameAction::CallStatic(target, arg_slots) => {
                    if !self.execute_hot_call_static(current, method_id, pos, target, arg_slots) {
                        break 'method_loop;
                    }
                    remaining -= 1;
                }
                FrameAction::CallVirtual(site_id, arg_slots) => {
                    if !self.execute_hot_call_virtual(
                        current,
                        method_id,
                        pos,
                        site_id,
                        arg_slots,
                        &mut obj_cache,
                        monitor_ctx.as_deref_mut(),
                        &mut sync_frame_count,
                    ) {
                        break 'method_loop;
                    }
                    remaining -= 1;
                }
                FrameAction::Return(ret_val) => {
                    if let Err(reason) = self.finish_hot_return(ret_val) {
                        self.fail_step(reason);
                        break 'method_loop;
                    }
                    remaining -= 1;
                }
                FrameAction::ReturnSync { has_value } => {
                    if !self.execute_hot_return_sync(
                        current,
                        has_value,
                        &mut obj_cache,
                        monitor_ctx.as_deref_mut(),
                        &mut sync_frame_count,
                    ) {
                        break 'method_loop;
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
    CallStatic(usize, usize),
    CallVirtual(usize, usize),
    Return(Option<Value>),
    ReturnSync { has_value: bool },
}
