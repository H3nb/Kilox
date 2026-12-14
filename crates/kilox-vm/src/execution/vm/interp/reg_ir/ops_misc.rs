// SPDX-License-Identifier: GPL-3.0-only
//! Outlined secondary register execution helpers (64-bit longs, category-2 stack
//! shuffles, static fields, type checks, monitors, and misc intrinsics) for `reg_loop`.

use super::super::heap::ObjectHeap;
use super::super::hot_calls::ObjIdxCache;
use super::super::hot_helpers::{self, is_incomplete, is_incomplete_slot, HotMonitorContext};
use super::super::{
    decode_slot_value, encode_float_field, encode_long_field, encode_slot_value, ClassEnvironment,
    IntFrame, IntMachine, IntProgram, ObjectId, ObjectRecord, SlotTag, Value,
};
use super::helpers::{
    monitor_exit_implicit_claims, write_int_reg, write_wide_reg, write_word_reg, TAG_DOUBLE,
    TAG_FLOAT, TAG_LONG, TAG_NULL, TAG_OBJ, TAG_WIDE_TAIL,
};
use super::ops_extra::{
    exec_aload_other, exec_astore_other, exec_double_bin, exec_float_bin, exec_float_unary,
    exec_long_op,
};
use super::{get_or_compile, RegOp, NO_INIT_CLASS};

impl IntMachine {
    /// Executes a secondary / non-hot `RegOp` outside the inner dispatch loop so
    /// the inner loop keeps its stack frame tiny and hot registers unspilled.
    // file-size: flat dispatch table
    #[allow(clippy::too_many_arguments)]
    #[cold]
    #[inline(never)]
    pub(in crate::execution::vm) fn exec_secondary_reg_op(
        &mut self,
        op: RegOp,
        current: usize,
        method_id: usize,
        base: usize,
        stack_end: usize,
        local_end: usize,
        check_incomplete: bool,
        oc: &mut ObjIdxCache,
        monitor_ctx: Option<&mut HotMonitorContext<'_>>,
    ) -> bool {
        let program = &self.program;
        let class_env = &program.class_environment;
        let compiled = get_or_compile(&self.hot_methods, program, method_id);
        let Some(reg) = compiled.reg.as_ref() else {
            return false;
        };
        let wide_consts = reg.wide_consts.as_ref();
        let static_fields = self.static_fields.as_mut_slice();
        let user_class_initialized = self.user_class_initialized.as_slice();
        let literal_string_ids = self.literal_string_ids.as_slice();
        let (outer_frames, current_slice) = self.frames.split_at_mut(current);
        let invocation_receiver = current_slice[0].invocation_receiver;
        let has_synchronized_methods = self.has_synchronized_methods;
        let objects = &mut self.objects;
        let clean = &mut self.incomplete_clean;
        let (all_vals, all_tags) = self.thread_stack.slices_mut();
        let vals = &mut all_vals[base..stack_end];
        let tags = &mut all_tags[base..stack_end];

        match op {
            RegOp::LoadConstF32 { dst, bits } => {
                write_word_reg(
                    vals,
                    tags,
                    local_end,
                    dst as usize,
                    encode_float_field(bits),
                    TAG_FLOAT,
                    check_incomplete,
                    objects,
                    clean,
                );
                true
            }
            RegOp::LoadConstL { dst, idx } => {
                write_wide_reg(
                    vals,
                    tags,
                    local_end,
                    dst as usize,
                    wide_consts[idx as usize],
                    TAG_LONG,
                    check_incomplete,
                    objects,
                    clean,
                );
                true
            }
            RegOp::LoadConstD { dst, idx } => {
                write_wide_reg(
                    vals,
                    tags,
                    local_end,
                    dst as usize,
                    wide_consts[idx as usize],
                    TAG_DOUBLE,
                    check_incomplete,
                    objects,
                    clean,
                );
                true
            }
            RegOp::MoveWide { dst, src } => {
                let s = src as usize;
                let t = tags[s];
                if !SlotTag::is_wide_head(t) || tags[s + 1] != TAG_WIDE_TAIL {
                    return false;
                }
                write_wide_reg(
                    vals,
                    tags,
                    local_end,
                    dst as usize,
                    vals[s],
                    t,
                    check_incomplete,
                    objects,
                    clean,
                );
                true
            }
            RegOp::Pop2 { .. } | RegOp::Dup2 { .. } | RegOp::DupX1 { .. } | RegOp::Swap { .. } => {
                exec_stack_op(op, vals, tags, check_incomplete, objects, clean)
            }
            RegOp::LongBin { .. }
            | RegOp::NegL { .. }
            | RegOp::ShiftL { .. }
            | RegOp::ShiftLImm { .. }
            | RegOp::I2L { .. }
            | RegOp::L2I { .. } => {
                exec_long_op(op, vals, tags, local_end, check_incomplete, objects, clean)
            }
            RegOp::FloatBin {
                op: fop,
                dst,
                lhs,
                rhs,
            } => exec_float_bin(
                fop,
                dst as usize,
                lhs as usize,
                rhs as usize,
                vals,
                tags,
                local_end,
                check_incomplete,
                objects,
                clean,
            ),
            RegOp::DoubleBin {
                op: fop,
                dst,
                lhs,
                rhs,
            } => exec_double_bin(
                fop,
                dst as usize,
                lhs as usize,
                rhs as usize,
                vals,
                tags,
                local_end,
                check_incomplete,
                objects,
                clean,
            ),
            RegOp::FloatUnary { op: uop, dst, src } => exec_float_unary(
                uop,
                dst as usize,
                src as usize,
                vals,
                tags,
                local_end,
                check_incomplete,
                objects,
                clean,
            ),
            RegOp::ALoadOther {
                kind,
                dst,
                arr,
                idx,
            } => exec_aload_other(
                kind,
                dst as usize,
                arr as usize,
                idx as usize,
                objects,
                oc,
                vals,
                tags,
                local_end,
                check_incomplete,
                clean,
            ),
            RegOp::AStoreOther {
                kind,
                arr,
                idx,
                val,
            } => exec_astore_other(
                kind,
                arr as usize,
                idx as usize,
                val as usize,
                objects,
                oc,
                vals,
                tags,
            ),
            RegOp::GetStatic { .. } | RegOp::PutStatic { .. } => exec_static_op(
                op,
                static_fields,
                user_class_initialized,
                vals,
                tags,
                local_end,
                check_incomplete,
                objects,
                clean,
            ),
            RegOp::InstanceOf { .. } => exec_type_op(
                op,
                objects,
                oc,
                class_env,
                vals,
                tags,
                local_end,
                check_incomplete,
                clean,
            ),
            RegOp::MonitorEnter { .. } | RegOp::MonitorExit { .. } => exec_monitor_op(
                op,
                program,
                class_env,
                objects,
                oc,
                outer_frames,
                method_id,
                invocation_receiver,
                has_synchronized_methods,
                vals,
                tags,
                monitor_ctx,
            ),
            RegOp::CurrentTimeMillis { .. } | RegOp::StringLiteralCached { .. } => exec_misc_reg(
                op,
                objects,
                oc,
                literal_string_ids,
                monitor_ctx.as_deref(),
                vals,
                tags,
                local_end,
                check_incomplete,
                clean,
            ),
            _ => false,
        }
    }
}

#[inline(never)]
fn exec_stack_op(
    op: RegOp,
    vals: &mut [u64],
    tags: &mut [u8],
    check_incomplete: bool,
    objects: &[ObjectRecord],
    clean: &mut bool,
) -> bool {
    match op {
        RegOp::Pop2 { slot } => {
            let s = slot as usize;
            if tags[s] == TAG_WIDE_TAIL {
                return false;
            }
            if check_incomplete
                && (is_incomplete_slot(objects, vals[s], tags[s])
                    || is_incomplete_slot(objects, vals[s + 1], tags[s + 1]))
            {
                *clean = false;
            }
            true
        }
        RegOp::Dup2 { base } => {
            let b = base as usize;
            if tags[b] == TAG_WIDE_TAIL {
                return false;
            }
            vals[b + 2] = vals[b];
            tags[b + 2] = tags[b];
            vals[b + 3] = vals[b + 1];
            tags[b + 3] = tags[b + 1];
            true
        }
        RegOp::DupX1 { base } => {
            let b = base as usize;
            let (tb, ta) = (tags[b], tags[b + 1]);
            if ta == TAG_WIDE_TAIL
                || tb == TAG_WIDE_TAIL
                || SlotTag::is_wide_head(ta)
                || SlotTag::is_wide_head(tb)
            {
                return false;
            }
            let (vb, va) = (vals[b], vals[b + 1]);
            vals[b] = va;
            tags[b] = ta;
            vals[b + 1] = vb;
            tags[b + 1] = tb;
            vals[b + 2] = va;
            tags[b + 2] = ta;
            true
        }
        RegOp::Swap { base } => {
            let b = base as usize;
            let (t0, t1) = (tags[b], tags[b + 1]);
            if t0 == TAG_WIDE_TAIL
                || t1 == TAG_WIDE_TAIL
                || SlotTag::is_wide_head(t0)
                || SlotTag::is_wide_head(t1)
            {
                return false;
            }
            vals.swap(b, b + 1);
            tags.swap(b, b + 1);
            true
        }
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(in crate::execution::vm) fn exec_static_op(
    op: RegOp,
    static_fields: &mut [Value],
    user_class_initialized: &[bool],
    vals: &mut [u64],
    tags: &mut [u8],
    local_end: usize,
    check_incomplete: bool,
    objects: &[ObjectRecord],
    clean: &mut bool,
) -> bool {
    match op {
        RegOp::GetStatic {
            dst,
            slot,
            owner_class,
        } => {
            if owner_class != NO_INIT_CLASS && !user_class_initialized[owner_class as usize] {
                return false;
            }
            let val = static_fields[slot as usize];
            let (raw, tag) = encode_slot_value(val);
            if val.is_wide() {
                write_wide_reg(
                    vals,
                    tags,
                    local_end,
                    dst as usize,
                    raw,
                    tag as u8,
                    check_incomplete,
                    objects,
                    clean,
                );
            } else {
                write_word_reg(
                    vals,
                    tags,
                    local_end,
                    dst as usize,
                    raw,
                    tag as u8,
                    check_incomplete,
                    objects,
                    clean,
                );
            }
            true
        }
        RegOp::PutStatic {
            src,
            narrow,
            slot,
            owner_class,
        } => {
            if owner_class != NO_INIT_CLASS && !user_class_initialized[owner_class as usize] {
                return false;
            }
            let s = src as usize;
            let t = tags[s];
            if SlotTag::is_wide_head(t) && tags.get(s + 1).copied() != Some(TAG_WIDE_TAIL) {
                return false;
            }
            let Some(val) = decode_slot_value(vals[s], t) else {
                return false;
            };
            let prev = static_fields[slot as usize];
            static_fields[slot as usize] = narrow.apply(val);
            if check_incomplete && is_incomplete(objects, prev) {
                *clean = false;
            }
            true
        }
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(in crate::execution::vm) fn exec_type_op(
    op: RegOp,
    objects: &ObjectHeap,
    oc: &mut ObjIdxCache,
    class_env: &ClassEnvironment,
    vals: &mut [u64],
    tags: &mut [u8],
    local_end: usize,
    check_incomplete: bool,
    clean: &mut bool,
) -> bool {
    match op {
        RegOp::CheckCast { src, target } => {
            let s = src as usize;
            match tags[s] {
                TAG_NULL => true,
                TAG_OBJ => {
                    let Some(obj_idx) = oc.lookup(objects, ObjectId(vals[s])) else {
                        return false;
                    };
                    let obj_class = objects[obj_idx].class;
                    obj_class == target || class_env.is_assignable(obj_class, target)
                }
                _ => false,
            }
        }
        RegOp::InstanceOf { dst, src, target } => {
            let s = src as usize;
            let is_instance = match tags[s] {
                TAG_NULL => false,
                TAG_OBJ => {
                    let Some(obj_idx) = oc.lookup(objects, ObjectId(vals[s])) else {
                        return false;
                    };
                    let obj_class = objects[obj_idx].class;
                    obj_class == target || class_env.is_assignable(obj_class, target)
                }
                _ => return false,
            };
            write_int_reg(
                vals,
                tags,
                local_end,
                dst as usize,
                i32::from(is_instance),
                check_incomplete,
                objects,
                clean,
            );
            true
        }
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(in crate::execution::vm) fn exec_monitor_op(
    op: RegOp,
    program: &IntProgram,
    class_env: &ClassEnvironment,
    objects: &ObjectHeap,
    oc: &mut ObjIdxCache,
    outer_frames: &[IntFrame],
    method_id: usize,
    invocation_receiver: Option<ObjectId>,
    has_synchronized_methods: bool,
    vals: &[u64],
    tags: &[u8],
    monitor_ctx: Option<&mut HotMonitorContext<'_>>,
) -> bool {
    let Some(ctx) = monitor_ctx else {
        return false;
    };
    match op {
        RegOp::MonitorEnter { src } => {
            let s = src as usize;
            if tags[s] != TAG_OBJ {
                return false;
            }
            let Some(obj_idx) = oc.lookup(objects, ObjectId(vals[s])) else {
                return false;
            };
            hot_helpers::try_acquire_uncontended(objects, obj_idx, ctx)
        }
        RegOp::MonitorExit { src } => {
            let s = src as usize;
            if tags[s] != TAG_OBJ {
                return false;
            }
            let id = ObjectId(vals[s]);
            let Some(obj_idx) = oc.lookup(objects, id) else {
                return false;
            };
            let implicit_claims = if has_synchronized_methods {
                monitor_exit_implicit_claims(
                    program,
                    class_env,
                    objects,
                    outer_frames,
                    method_id,
                    invocation_receiver,
                    id,
                    obj_idx,
                )
            } else {
                0
            };
            hot_helpers::try_release_uncontended(objects, obj_idx, implicit_claims + 1, ctx)
        }
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(in crate::execution::vm) fn exec_misc_reg(
    op: RegOp,
    objects: &ObjectHeap,
    oc: &mut ObjIdxCache,
    literal_string_ids: &[Option<ObjectId>],
    monitor_ctx: Option<&HotMonitorContext<'_>>,
    vals: &mut [u64],
    tags: &mut [u8],
    local_end: usize,
    check_incomplete: bool,
    clean: &mut bool,
) -> bool {
    match op {
        RegOp::BoxedIntValue { dst, src } => {
            let s = src as usize;
            if tags[s] != TAG_OBJ {
                return false;
            }
            let Some(v) = hot_helpers::try_boxed_int_value(objects, oc, ObjectId(vals[s])) else {
                return false;
            };
            write_int_reg(
                vals,
                tags,
                local_end,
                dst as usize,
                v,
                check_incomplete,
                objects,
                clean,
            );
            true
        }
        RegOp::CurrentTimeMillis { dst } => {
            let Some(millis) = monitor_ctx.and_then(|ctx| ctx.current_time_millis) else {
                return false;
            };
            write_wide_reg(
                vals,
                tags,
                local_end,
                dst as usize,
                encode_long_field(millis),
                TAG_LONG,
                check_incomplete,
                objects,
                clean,
            );
            true
        }
        RegOp::StringLiteralCached { dst, idx } => {
            let Some(id) = hot_helpers::try_cached_string_literal(objects, literal_string_ids, idx)
            else {
                return false;
            };
            write_word_reg(
                vals,
                tags,
                local_end,
                dst as usize,
                id.0,
                TAG_OBJ,
                check_incomplete,
                objects,
                clean,
            );
            true
        }
        _ => false,
    }
}
