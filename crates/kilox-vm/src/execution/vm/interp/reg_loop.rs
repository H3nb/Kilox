// SPDX-License-Identifier: MPL-2.0
//! Register-hoisted hot execution loop over compact 8-byte `RegOp` streams.
//!
//! Operates directly over S6c's unified SoA `ThreadStack` `(vals, tags)` slices
//! using 1-byte register indices, O(1) class-init checks, a 2-slot register MRU
//! object-ID cache, and bytecode-verified Track 3 leaf inlining. Any budget
//! shortage or trapping precondition exits cleanly to `interpreter.rs` at
//! `(pc_map[reg_pc], stack_base + entry_depths[reg_pc])` before any mutation.

use std::sync::Arc;

use super::hot_calls::{self, LeafCallOutcome, ObjIdxCache};
use super::hot_helpers::{
    self, is_incomplete_slot, read_byte_array_elem, read_int_array_elem, HotMonitorContext,
};
use super::hot_static::{self, return_action, FrameAction, HotReturnVal, StaticLeafOutcome};
use super::reg_ir::helpers::{
    exec_aload_ref_inline, exec_array_copy_inline, exec_astore_byte_inline, exec_astore_int_inline,
    exec_get_field_inline, exec_put_field_prim_inline, exec_string_char_at_inline,
    exec_string_get_chars_inline, exec_string_length_inline, write_int_reg, write_wide_reg,
    write_word_reg, TAG_EMPTY, TAG_FLOAT, TAG_INT, TAG_LONG, TAG_NULL, TAG_OBJ, TAG_WIDE_TAIL,
};
use super::reg_ir::ops_extra::{exec_float_bin, exec_float_unary, exec_long_op};
use super::reg_ir::ops_misc::{
    exec_aload_other_fast, exec_astore_other_fast, exec_rare_reg_op, exec_static_op_inline,
};
use super::reg_ir::{self, CompiledMethod, IntUnaryOp, RegOp, NO_INIT_CLASS, NO_REG_PC};
use super::{
    decode_int_field, encode_float_field, encode_int_field, encode_long_field,
    uses_implicit_monitor, IntFrame, IntMachine, ObjectId, SlotTag, MAX_FRAMES,
};

impl IntMachine {
    /// Returns true if the current top frame's next instruction can enter `run_hot_burst`.
    #[inline(always)]
    pub(in crate::execution) fn can_enter_hot_burst(&self, frame: &IntFrame) -> bool {
        let compiled = reg_ir::get_or_compile(&self.hot_methods, &self.program, frame.method);
        let Some(reg) = compiled.reg.as_ref() else {
            return false;
        };
        if frame.position == 0
            && frame.call_site_pc.is_none()
            && compiled.owner_class != NO_INIT_CLASS
            && !self.user_class_initialized[compiled.owner_class as usize]
        {
            return false;
        }
        let Some(&reg_pc) = reg.pc_to_reg.get(frame.position) else {
            return false;
        };
        reg_pc != NO_REG_PC && !matches!(reg.ops[reg_pc as usize], RegOp::Fallback)
    }

    /// Execute up to `max_steps` guest instructions via compiled `RegOp` streams,
    /// returning the exact count of guest instructions executed.
    // file-size: flat dispatch table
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
        let mut obj_cache = ObjIdxCache::new();
        let hot_methods = Arc::clone(&self.hot_methods);
        let mut next_compiled: Option<&CompiledMethod> = None;

        'method_loop: while remaining > 0 && self.incomplete_clean {
            let current = self.frames.len() - 1;
            let f = self.frames[current];
            let (method_id, pos, base, stack_base, abs_sp) =
                (f.method, f.position, f.base_slot, f.stack_base, f.sp);
            let max_stack = self.program.methods[method_id].max_stack;
            let Some(stack_end) = stack_base.checked_add(max_stack) else {
                break 'method_loop;
            };
            if abs_sp < stack_base
                || abs_sp > stack_end
                || (self.thread_stack.vals.len() < stack_end
                    && self.thread_stack.ensure_len(stack_end).is_err())
            {
                break 'method_loop;
            }
            let local_end = stack_base - base;

            let program = &self.program;
            let compiled = next_compiled
                .take()
                .unwrap_or_else(|| reg_ir::get_or_compile(&hot_methods, program, method_id));
            let Some(reg) = compiled.reg.as_ref() else {
                break 'method_loop;
            };
            let Some(&reg_pc_u16) = reg.pc_to_reg.get(pos) else {
                break 'method_loop;
            };
            if reg_pc_u16 == NO_REG_PC {
                break 'method_loop;
            }
            let mut reg_pc = reg_pc_u16 as usize;
            let ops_len = reg.ops.len();
            if reg_pc >= ops_len
                || reg.step_weights.len() != ops_len
                || reg.pc_map.len() != ops_len
                || reg.entry_depths.len() != ops_len
                || abs_sp != stack_base + usize::from(reg.entry_depths[reg_pc])
            {
                break 'method_loop;
            }

            let ops = reg.ops.as_ref();
            let step_weights = reg.step_weights.as_ref();
            let wide_consts = reg.wide_consts.as_ref();
            let class_env = &program.class_environment;
            let call_site_ic = self.call_site_ic.as_mut_slice();
            let oc = &mut obj_cache;
            let return_kind = compiled.return_kind;
            let user_class_initialized = self.user_class_initialized.as_slice();
            let static_fields = self.static_fields.as_mut_slice();
            let literal_string_ids = self.literal_string_ids.as_slice();
            let outer_frames = &self.frames[..current];
            let invocation_receiver = f.invocation_receiver;
            let has_synchronized_methods = self.has_synchronized_methods;
            let objects = &mut self.objects;
            let incomplete_clean = &mut self.incomplete_clean;
            let mut clean = true;
            let (all_vals, all_tags) = self.thread_stack.slices_mut();
            let vals = &mut all_vals[base..stack_end];
            let tags = &mut all_tags[base..stack_end];
            let mut frame_action = FrameAction::Done;

            macro_rules! set_int {
                ($dst:expr, $val:expr) => {
                    write_int_reg(
                        vals,
                        tags,
                        local_end,
                        $dst as usize,
                        $val,
                        check_incomplete,
                        objects,
                        &mut clean,
                    )
                };
            }
            macro_rules! set_word {
                ($dst:expr, $raw:expr, $tag:expr) => {
                    write_word_reg(
                        vals,
                        tags,
                        local_end,
                        $dst as usize,
                        $raw,
                        $tag,
                        check_incomplete,
                        objects,
                        &mut clean,
                    )
                };
            }
            macro_rules! set_wide {
                ($dst:expr, $raw:expr, $tag:expr) => {
                    write_wide_reg(
                        vals,
                        tags,
                        local_end,
                        $dst as usize,
                        $raw,
                        $tag,
                        check_incomplete,
                        objects,
                        &mut clean,
                    )
                };
            }
            macro_rules! step_ok {
                ($ok:expr, $w:expr) => {{
                    if !$ok {
                        break;
                    }
                    reg_pc += 1;
                    remaining -= $w;
                }};
            }
            macro_rules! step_obj {
                ($w:expr, $f:ident($($arg:expr),*)) => {
                    step_ok!($f($($arg,)* objects, oc, vals, tags, local_end, check_incomplete, &mut clean), $w)
                };
            }
            macro_rules! step_reg {
                ($w:expr, $f:ident($($arg:expr),*)) => {
                    step_ok!($f($($arg,)* vals, tags, local_end, check_incomplete, objects, &mut clean), $w)
                };
            }
            macro_rules! step_store {
                ($w:expr, $f:ident($($arg:expr),*)) => {
                    step_ok!($f($($arg,)* objects, oc, vals, tags), $w)
                };
            }
            macro_rules! int_bin {
                ($dst:expr, $lhs:expr, $rhs:expr, $w:expr, |$a:ident, $b:ident| $body:expr) => {{
                    let (l, r) = ($lhs as usize, $rhs as usize);
                    if (tags[l] ^ TAG_INT) | (tags[r] ^ TAG_INT) != 0 {
                        break;
                    }
                    let ($a, $b) = (decode_int_field(vals[l]), decode_int_field(vals[r]));
                    set_int!($dst, $body);
                    reg_pc += 1;
                    remaining -= $w;
                }};
            }
            macro_rules! int_imm {
                ($dst:expr, $src:expr, $w:expr, |$a:ident| $body:expr) => {{
                    let s = $src as usize;
                    if tags[s] != TAG_INT {
                        break;
                    }
                    let $a = decode_int_field(vals[s]);
                    set_int!($dst, $body);
                    reg_pc += 1;
                    remaining -= $w;
                }};
            }

            while remaining > 0 && clean {
                let weight = usize::from(step_weights[reg_pc]);
                if remaining < weight {
                    break;
                }
                let op = ops[reg_pc];
                match op {
                    RegOp::Fallback => break,
                    RegOp::Nop => {
                        reg_pc += 1;
                        remaining -= weight;
                    }
                    RegOp::LoadConstI32 { dst, val } => {
                        set_int!(dst, val);
                        reg_pc += 1;
                        remaining -= weight;
                    }
                    RegOp::LoadNull { dst } => {
                        set_word!(dst, 0, TAG_NULL);
                        reg_pc += 1;
                        remaining -= weight;
                    }
                    RegOp::MoveInt { dst, src } => int_imm!(dst, src, weight, |a| a),
                    RegOp::MoveWord { dst, src } => {
                        let s = src as usize;
                        let t = tags[s];
                        if t == TAG_EMPTY || t == TAG_WIDE_TAIL || SlotTag::is_wide_head(t) {
                            break;
                        }
                        set_word!(dst, vals[s], t);
                        reg_pc += 1;
                        remaining -= weight;
                    }
                    RegOp::Inc { reg: r, delta } => {
                        let r = r as usize;
                        if tags[r] != TAG_INT {
                            break;
                        }
                        vals[r] = encode_int_field(
                            decode_int_field(vals[r]).wrapping_add(i32::from(delta)),
                        );
                        reg_pc += 1;
                        remaining -= weight;
                    }
                    RegOp::IncGoto {
                        reg: r,
                        delta,
                        target,
                    } => {
                        let r = r as usize;
                        if tags[r] != TAG_INT {
                            break;
                        }
                        vals[r] = encode_int_field(
                            decode_int_field(vals[r]).wrapping_add(i32::from(delta)),
                        );
                        reg_pc = target as usize;
                        remaining -= weight;
                    }
                    RegOp::Pop { slot } => {
                        let s = slot as usize;
                        if check_incomplete && is_incomplete_slot(objects, vals[s], tags[s]) {
                            clean = false;
                        }
                        reg_pc += 1;
                        remaining -= weight;
                    }
                    RegOp::AddI { dst, lhs, rhs } => {
                        int_bin!(dst, lhs, rhs, weight, |a, b| a.wrapping_add(b))
                    }
                    RegOp::SubI { dst, lhs, rhs } => {
                        int_bin!(dst, lhs, rhs, weight, |a, b| a.wrapping_sub(b))
                    }
                    RegOp::MulI { dst, lhs, rhs } => {
                        int_bin!(dst, lhs, rhs, weight, |a, b| a.wrapping_mul(b))
                    }
                    RegOp::DivI { dst, lhs, rhs } | RegOp::RemI { dst, lhs, rhs } => {
                        let (l, r) = (lhs as usize, rhs as usize);
                        if (tags[l] ^ TAG_INT) | (tags[r] ^ TAG_INT) != 0 {
                            break;
                        }
                        let (a, b) = (decode_int_field(vals[l]), decode_int_field(vals[r]));
                        if b == 0 {
                            break;
                        }
                        let res = if matches!(op, RegOp::DivI { .. }) {
                            a.wrapping_div(b)
                        } else {
                            a.wrapping_rem(b)
                        };
                        set_int!(dst, res);
                        reg_pc += 1;
                        remaining -= weight;
                    }
                    RegOp::AndI { dst, lhs, rhs } => int_bin!(dst, lhs, rhs, weight, |a, b| a & b),
                    RegOp::OrI { dst, lhs, rhs } => int_bin!(dst, lhs, rhs, weight, |a, b| a | b),
                    RegOp::XorI { dst, lhs, rhs } => int_bin!(dst, lhs, rhs, weight, |a, b| a ^ b),
                    RegOp::ShlI { dst, lhs, rhs } => {
                        int_bin!(dst, lhs, rhs, weight, |a, b| a << (b as u32 & 31))
                    }
                    RegOp::ShrI { dst, lhs, rhs } => {
                        int_bin!(dst, lhs, rhs, weight, |a, b| a >> (b as u32 & 31))
                    }
                    RegOp::UshrI { dst, lhs, rhs } => int_bin!(dst, lhs, rhs, weight, |a, b| ((a
                        as u32)
                        >> (b as u32 & 31))
                        as i32),
                    RegOp::IntUnary { op: uop, dst, src } => {
                        int_imm!(dst, src, weight, |a| match uop {
                            IntUnaryOp::Neg => a.wrapping_neg(),
                            IntUnaryOp::I2B => i32::from(a as i8),
                            IntUnaryOp::I2C => i32::from(a as u16),
                            IntUnaryOp::I2S => i32::from(a as i16),
                        })
                    }
                    RegOp::AddIImm { dst, src, imm } => {
                        int_imm!(dst, src, weight, |a| a.wrapping_add(i32::from(imm)))
                    }
                    RegOp::SubIImm { dst, src, imm } => {
                        int_imm!(dst, src, weight, |a| a.wrapping_sub(i32::from(imm)))
                    }
                    RegOp::MulIImm { dst, src, imm } => {
                        int_imm!(dst, src, weight, |a| a.wrapping_mul(i32::from(imm)))
                    }
                    RegOp::AndIImm { dst, src, imm } => {
                        int_imm!(dst, src, weight, |a| a & i32::from(imm))
                    }
                    RegOp::OrIImm { dst, src, imm } => {
                        int_imm!(dst, src, weight, |a| a | i32::from(imm))
                    }
                    RegOp::XorIImm { dst, src, imm } => {
                        int_imm!(dst, src, weight, |a| a ^ i32::from(imm))
                    }
                    RegOp::ShlIImm { dst, src, shift } => {
                        int_imm!(dst, src, weight, |a| a << u32::from(shift))
                    }
                    RegOp::ShrIImm { dst, src, shift } => {
                        int_imm!(dst, src, weight, |a| a >> u32::from(shift))
                    }
                    RegOp::UshrIImm { dst, src, shift } => {
                        int_imm!(dst, src, weight, |a| ((a as u32) >> u32::from(shift))
                            as i32)
                    }
                    RegOp::Goto { target } => {
                        reg_pc = target as usize;
                        remaining -= weight;
                    }
                    RegOp::CmpBr {
                        cond,
                        lhs,
                        rhs,
                        target,
                    } => {
                        let (l, r) = (lhs as usize, rhs as usize);
                        if (tags[l] ^ TAG_INT) | (tags[r] ^ TAG_INT) != 0 {
                            break;
                        }
                        let taken = cond.test(decode_int_field(vals[l]), decode_int_field(vals[r]));
                        reg_pc = if taken { target as usize } else { reg_pc + 1 };
                        remaining -= weight;
                    }
                    RegOp::CmpBrImm {
                        cond,
                        lhs,
                        imm,
                        target,
                    } => {
                        let l = lhs as usize;
                        if tags[l] != TAG_INT {
                            break;
                        }
                        let taken = cond.test(decode_int_field(vals[l]), i32::from(imm));
                        reg_pc = if taken { target as usize } else { reg_pc + 1 };
                        remaining -= weight;
                    }
                    RegOp::RefCmpBr {
                        eq,
                        lhs,
                        rhs,
                        target,
                    } => {
                        let (l, r) = (lhs as usize, rhs as usize);
                        let (tl, tr) = (tags[l], tags[r]);
                        if tl < TAG_NULL || tr < TAG_NULL {
                            break;
                        }
                        let same = tl == tr && (tl == TAG_NULL || vals[l] == vals[r]);
                        reg_pc = if same == eq {
                            target as usize
                        } else {
                            reg_pc + 1
                        };
                        remaining -= weight;
                    }
                    RegOp::NullBr {
                        if_null,
                        src,
                        target,
                    } => {
                        let t = tags[src as usize];
                        if t < TAG_NULL {
                            break;
                        }
                        reg_pc = if (t == TAG_NULL) == if_null {
                            target as usize
                        } else {
                            reg_pc + 1
                        };
                        remaining -= weight;
                    }
                    RegOp::Switch { src, id } => {
                        let s = src as usize;
                        if tags[s] != TAG_INT {
                            break;
                        }
                        let dest_pos = program.methods[method_id].switches[id as usize]
                            .destination(decode_int_field(vals[s]));
                        let Some(&next_reg) =
                            reg.pc_to_reg.get(dest_pos).filter(|&&r| r != NO_REG_PC)
                        else {
                            break;
                        };
                        reg_pc = next_reg as usize;
                        remaining -= weight;
                    }
                    RegOp::ArrayLen { dst, arr } => {
                        let a = arr as usize;
                        if tags[a] != TAG_OBJ {
                            break;
                        }
                        let Some(len) = oc
                            .lookup(objects, ObjectId(vals[a]))
                            .and_then(|i| objects[i].array_len())
                        else {
                            break;
                        };
                        set_int!(dst, len as i32);
                        reg_pc += 1;
                        remaining -= weight;
                    }
                    RegOp::ALoadInt { dst, arr, idx } => {
                        let (a, i) = (arr as usize, idx as usize);
                        if tags[a] != TAG_OBJ || tags[i] != TAG_INT {
                            break;
                        }
                        let Some(v) = read_int_array_elem(
                            objects,
                            oc,
                            ObjectId(vals[a]),
                            decode_int_field(vals[i]),
                        ) else {
                            break;
                        };
                        set_int!(dst, v);
                        reg_pc += 1;
                        remaining -= weight;
                    }
                    RegOp::ALoadByte { dst, arr, idx } | RegOp::ALoadUByte { dst, arr, idx } => {
                        let (a, i) = (arr as usize, idx as usize);
                        if tags[a] != TAG_OBJ || tags[i] != TAG_INT {
                            break;
                        }
                        let Some(v) = read_byte_array_elem(
                            objects,
                            oc,
                            ObjectId(vals[a]),
                            decode_int_field(vals[i]),
                            matches!(op, RegOp::ALoadUByte { .. }),
                        ) else {
                            break;
                        };
                        set_int!(dst, v);
                        reg_pc += 1;
                        remaining -= weight;
                    }
                    RegOp::ALoadRef { dst, arr, idx } => {
                        step_obj!(weight, exec_aload_ref_inline(dst, arr, idx))
                    }
                    RegOp::AStoreInt { arr, idx, val } => {
                        step_store!(weight, exec_astore_int_inline(arr, idx, val))
                    }
                    RegOp::AStoreByte { arr, idx, val } => {
                        step_store!(weight, exec_astore_byte_inline(arr, idx, val))
                    }
                    RegOp::AStoreRef { arr, idx, val } => {
                        let (a, i, v) = (arr as usize, idx as usize, val as usize);
                        step_ok!(
                            tags[a] == TAG_OBJ
                                && tags[i] == TAG_INT
                                && hot_helpers::try_astore_ref_fast(
                                    objects,
                                    oc,
                                    class_env,
                                    ObjectId(vals[a]),
                                    decode_int_field(vals[i]),
                                    vals[v],
                                    tags[v],
                                    check_incomplete,
                                    &mut clean,
                                ),
                            weight
                        );
                    }
                    RegOp::ArrayCopyFast { base: b } => {
                        step_obj!(weight, exec_array_copy_inline(b))
                    }
                    RegOp::GetField {
                        dst,
                        obj,
                        slot,
                        owner_class,
                        kind,
                    } => step_obj!(
                        weight,
                        exec_get_field_inline(dst, obj, slot, owner_class, kind, class_env)
                    ),
                    RegOp::PutFieldPrim {
                        obj,
                        val,
                        slot,
                        owner_class,
                        narrow,
                    } => step_store!(
                        weight,
                        exec_put_field_prim_inline(obj, val, slot, owner_class, narrow, class_env)
                    ),
                    RegOp::PutFieldRef { obj, val, field_id } => {
                        let (o, v) = (obj as usize, val as usize);
                        step_ok!(
                            tags[o] == TAG_OBJ
                                && hot_helpers::try_put_field_ref_fast(
                                    objects,
                                    oc,
                                    class_env,
                                    &program.fields[field_id as usize],
                                    ObjectId(vals[o]),
                                    vals[v],
                                    tags[v],
                                    check_incomplete,
                                    &mut clean,
                                ),
                            weight
                        );
                    }
                    RegOp::StringLength { dst, src } => {
                        step_obj!(weight, exec_string_length_inline(dst, src))
                    }
                    RegOp::StringCharAt { dst, str_reg, idx } => {
                        step_obj!(weight, exec_string_char_at_inline(dst, str_reg, idx))
                    }
                    RegOp::StringGetChars { base: b } => {
                        step_store!(weight, exec_string_get_chars_inline(b))
                    }
                    RegOp::CheckCast { src, target } => {
                        let s = src as usize;
                        match tags[s] {
                            TAG_NULL => {}
                            TAG_OBJ => {
                                let Some(obj_idx) = oc.lookup(objects, ObjectId(vals[s])) else {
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
                        reg_pc += 1;
                        remaining -= weight;
                    }
                    RegOp::BoxedIntValue { dst, src } => {
                        let s = src as usize;
                        if tags[s] != TAG_OBJ {
                            break;
                        }
                        let Some(v) =
                            hot_helpers::try_boxed_int_value(objects, oc, ObjectId(vals[s]))
                        else {
                            break;
                        };
                        set_int!(dst, v);
                        reg_pc += 1;
                        remaining -= weight;
                    }
                    RegOp::CallStatic {
                        target,
                        arg_end,
                        arg_slots,
                    } => match hot_static::try_inline_static_leaf(
                        program,
                        &hot_methods,
                        user_class_initialized,
                        static_fields,
                        vals,
                        tags,
                        arg_end as usize,
                        target as usize,
                        remaining,
                        current + 1 + reserved_frames >= MAX_FRAMES,
                        monitor_ctx.as_deref_mut(),
                    ) {
                        StaticLeafOutcome::Inlined(steps) => {
                            reg_pc += 1;
                            remaining -= steps;
                            continue;
                        }
                        StaticLeafOutcome::PushFrame(callee) => {
                            frame_action = FrameAction::CallStatic(target, arg_slots, callee);
                            break;
                        }
                        StaticLeafOutcome::SlowFallback => break,
                    },
                    RegOp::CallVirtual {
                        site_id,
                        arg_end,
                        arg_slots,
                    } => {
                        if current + 1 + reserved_frames >= MAX_FRAMES {
                            break;
                        }
                        let mut call_sp = arg_end as usize;
                        match hot_calls::try_inline_leaf_call(
                            program,
                            &hot_methods,
                            call_site_ic,
                            user_class_initialized,
                            objects,
                            oc,
                            vals,
                            tags,
                            local_end,
                            &mut call_sp,
                            site_id as usize,
                            arg_slots as usize,
                            remaining,
                            monitor_ctx.as_deref(),
                        ) {
                            LeafCallOutcome::Inlined(steps) => {
                                reg_pc += 1;
                                remaining -= steps;
                                continue;
                            }
                            LeafCallOutcome::PushFrame {
                                target,
                                obj_idx,
                                receiver_id,
                                has_ref_params,
                                compiled: callee,
                            } => {
                                if let (Ok(t32), Ok(o32)) =
                                    (u32::try_from(target), u32::try_from(obj_idx))
                                {
                                    frame_action = FrameAction::CallVirtual {
                                        arg_slots,
                                        has_ref_params,
                                        target: t32,
                                        obj_idx: o32,
                                        receiver_id,
                                        compiled: callee,
                                    };
                                }
                                break;
                            }
                            LeafCallOutcome::SlowFallback => break,
                        }
                    }
                    RegOp::ReturnWord { src } => {
                        let (s, t) = (src as usize, tags[src as usize]);
                        // Never accept tag 8 (UninitializedObject) on the fast return path.
                        if current > 0 && matches!(t, 1 | 4 | 6 | 7) {
                            let val = Some(HotReturnVal::word(vals[s], t));
                            if let Some(act) =
                                return_action(return_kind, has_monitor_ctx, val, weight)
                            {
                                frame_action = act;
                            }
                        }
                        break;
                    }
                    RegOp::ReturnWide { src } => {
                        let (s, t) = (src as usize, tags[src as usize]);
                        if current > 0 && SlotTag::is_wide_head(t) && tags[s + 1] == TAG_WIDE_TAIL {
                            let val = Some(HotReturnVal::wide(vals[s], t));
                            if let Some(act) =
                                return_action(return_kind, has_monitor_ctx, val, weight)
                            {
                                frame_action = act;
                            }
                        }
                        break;
                    }
                    RegOp::ReturnVoid => {
                        if current > 0 {
                            if let Some(act) =
                                return_action(return_kind, has_monitor_ctx, None, weight)
                            {
                                frame_action = act;
                            }
                        }
                        break;
                    }
                    RegOp::LoadConstL { dst, idx } => {
                        set_wide!(dst, wide_consts[idx as usize], TAG_LONG);
                        reg_pc += 1;
                        remaining -= weight;
                    }
                    RegOp::MoveWide { dst, src } => {
                        let s = src as usize;
                        let t = tags[s];
                        if !SlotTag::is_wide_head(t) || tags[s + 1] != TAG_WIDE_TAIL {
                            break;
                        }
                        set_wide!(dst, vals[s], t);
                        reg_pc += 1;
                        remaining -= weight;
                    }
                    RegOp::CurrentTimeMillis { dst } => {
                        let Some(ctx) = monitor_ctx.as_deref_mut() else {
                            break;
                        };
                        let Some(millis) = ctx.current_time_millis else {
                            break;
                        };
                        ctx.saw_clock_read = true;
                        set_wide!(dst, encode_long_field(millis), TAG_LONG);
                        reg_pc += 1;
                        remaining -= weight;
                    }
                    RegOp::GetStatic { .. } | RegOp::PutStatic { .. } => step_reg!(
                        weight,
                        exec_static_op_inline(op, static_fields, user_class_initialized)
                    ),
                    RegOp::ALoadOther {
                        kind,
                        dst,
                        arr,
                        idx,
                    } => step_obj!(weight, exec_aload_other_fast(kind, dst, arr, idx)),
                    RegOp::AStoreOther {
                        kind,
                        arr,
                        idx,
                        val,
                    } => step_store!(weight, exec_astore_other_fast(kind, arr, idx, val)),
                    RegOp::LongBin { .. }
                    | RegOp::NegL { .. }
                    | RegOp::ShiftL { .. }
                    | RegOp::ShiftLImm { .. }
                    | RegOp::I2L { .. }
                    | RegOp::L2I { .. } => step_reg!(weight, exec_long_op(op)),
                    RegOp::LoadConstF32 { dst, bits } => {
                        set_word!(dst, encode_float_field(bits), TAG_FLOAT);
                        reg_pc += 1;
                        remaining -= weight;
                    }
                    RegOp::FloatBin {
                        op: fop,
                        dst,
                        lhs,
                        rhs,
                    } => step_reg!(weight, exec_float_bin(fop, dst, lhs, rhs)),
                    RegOp::FloatUnary { op: uop, dst, src } => {
                        step_reg!(weight, exec_float_unary(uop, dst, src))
                    }
                    RegOp::LoadConstD { .. }
                    | RegOp::DoubleBin { .. }
                    | RegOp::Pop2 { .. }
                    | RegOp::Dup2 { .. }
                    | RegOp::DupX1 { .. }
                    | RegOp::Swap { .. }
                    | RegOp::InstanceOf { .. }
                    | RegOp::MonitorEnter { .. }
                    | RegOp::MonitorExit { .. }
                    | RegOp::StringLiteralCached { .. } => step_ok!(
                        exec_rare_reg_op(
                            op,
                            program,
                            class_env,
                            wide_consts,
                            literal_string_ids,
                            objects,
                            oc,
                            outer_frames,
                            method_id,
                            invocation_receiver,
                            has_synchronized_methods,
                            vals,
                            tags,
                            local_end,
                            check_incomplete,
                            &mut clean,
                            monitor_ctx.as_deref_mut()
                        ),
                        weight
                    ),
                }
            }

            *incomplete_clean = clean;
            let exit_pos = reg.pc_map[reg_pc] as usize;
            let exit_sp = stack_base + usize::from(reg.entry_depths[reg_pc]);
            match frame_action {
                FrameAction::Return(ret_val, weight) => {
                    if let Err(reason) = self.finish_hot_return(ret_val) {
                        self.fail_step(reason);
                        break 'method_loop;
                    }
                    remaining -= weight;
                    continue 'method_loop;
                }
                FrameAction::ReturnSync(ret_val, weight) => {
                    if self.execute_hot_return_sync(
                        current,
                        ret_val,
                        &mut obj_cache,
                        monitor_ctx.as_deref_mut(),
                        &mut sync_frame_count,
                    ) {
                        remaining -= weight;
                        continue 'method_loop;
                    }
                    self.frames[current].position = exit_pos;
                    self.frames[current].sp = exit_sp;
                    break 'method_loop;
                }
                _ => {}
            }

            self.frames[current].position = exit_pos;
            self.frames[current].sp = exit_sp;

            match frame_action {
                FrameAction::Done => break 'method_loop,
                FrameAction::CallStatic(target, arg_slots, callee) => {
                    if !self.execute_hot_call_static(
                        current,
                        method_id,
                        exit_pos,
                        target as usize,
                        arg_slots as usize,
                    ) {
                        break 'method_loop;
                    }
                    next_compiled = Some(callee);
                    remaining -= 1;
                }
                FrameAction::CallVirtual {
                    arg_slots,
                    has_ref_params,
                    target,
                    obj_idx,
                    receiver_id,
                    compiled: callee,
                } => {
                    if !self.execute_hot_call_virtual_resolved(
                        current,
                        method_id,
                        exit_pos,
                        arg_slots as usize,
                        target as usize,
                        obj_idx as usize,
                        receiver_id,
                        has_ref_params,
                        monitor_ctx.as_deref_mut(),
                        &mut sync_frame_count,
                    ) {
                        break 'method_loop;
                    }
                    next_compiled = Some(callee);
                    remaining -= 1;
                }
                FrameAction::Return(..) | FrameAction::ReturnSync(..) => break 'method_loop,
            }
        }

        max_steps - remaining
    }
}
