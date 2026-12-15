// SPDX-License-Identifier: GPL-3.0-only
//! Secondary and fast-path register execution helpers (static fields, short/char
//! arrays, category-2 stack shuffles, type checks, monitors, and cached strings)
//! for `reg_loop`.

use super::super::heap::ObjectHeap;
use super::super::hot_calls::ObjIdxCache;
use super::super::hot_helpers::{self, is_incomplete, is_incomplete_slot, HotMonitorContext};
use super::super::{
    decode_int_field, decode_slot_value, encode_slot_value, ClassEnvironment, ClassId, IntFrame,
    IntProgram, ObjectBody, ObjectId, ObjectRecord, SlotTag, Value,
};
use super::helpers::{
    monitor_exit_implicit_claims, write_int_reg, write_wide_reg, write_word_reg, TAG_INT, TAG_NULL,
    TAG_OBJ, TAG_WIDE_TAIL,
};
use super::ops_extra::{exec_aload_other, exec_astore_other, exec_float_op};
use super::{ALoadKind, AStoreKind, RegOp, NO_INIT_CLASS};

#[allow(clippy::too_many_arguments)]
#[inline(always)]
pub(in crate::execution::vm) fn exec_aload_other_fast(
    kind: ALoadKind,
    dst: u8,
    arr: u8,
    idx: u8,
    objects: &ObjectHeap,
    oc: &mut ObjIdxCache,
    vals: &mut [u64],
    tags: &mut [u8],
    local_end: usize,
    check_incomplete: bool,
    clean: &mut bool,
) -> bool {
    match kind {
        ALoadKind::Short | ALoadKind::Char => {
            let (a, i) = (arr as usize, idx as usize);
            if tags[a] != TAG_OBJ || tags[i] != TAG_INT {
                return false;
            }
            let Some(obj_idx) = oc.lookup(objects, ObjectId(vals[a])) else {
                return false;
            };
            let index = decode_int_field(vals[i]) as usize;
            let v = match (kind, &objects[obj_idx].body) {
                (ALoadKind::Short, ObjectBody::ShortArray(elems)) => {
                    let Some(&x) = elems.get(index) else {
                        return false;
                    };
                    i32::from(x)
                }
                (ALoadKind::Char, ObjectBody::CharArray(elems)) => {
                    let Some(&x) = elems.get(index) else {
                        return false;
                    };
                    i32::from(x)
                }
                _ => return false,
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
        _ => exec_aload_other(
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
    }
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
pub(in crate::execution::vm) fn exec_astore_other_fast(
    kind: AStoreKind,
    arr: u8,
    idx: u8,
    val: u8,
    objects: &mut ObjectHeap,
    oc: &mut ObjIdxCache,
    vals: &[u64],
    tags: &[u8],
) -> bool {
    match kind {
        AStoreKind::Short | AStoreKind::Char => {
            let (a, i, v) = (arr as usize, idx as usize, val as usize);
            if tags[a] != TAG_OBJ || tags[i] != TAG_INT || tags[v] != TAG_INT {
                return false;
            }
            let Some(obj_idx) = oc.lookup(objects, ObjectId(vals[a])) else {
                return false;
            };
            let index = decode_int_field(vals[i]) as usize;
            match (kind, &mut objects[obj_idx].body) {
                (AStoreKind::Short, ObjectBody::ShortArray(elems)) => {
                    let Some(slot) = elems.get_mut(index) else {
                        return false;
                    };
                    *slot = decode_int_field(vals[v]) as i16;
                }
                (AStoreKind::Char, ObjectBody::CharArray(elems)) => {
                    let Some(slot) = elems.get_mut(index) else {
                        return false;
                    };
                    *slot = decode_int_field(vals[v]) as u16;
                }
                _ => return false,
            }
            true
        }
        _ => exec_astore_other(
            kind,
            arr as usize,
            idx as usize,
            val as usize,
            objects,
            oc,
            vals,
            tags,
        ),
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
#[inline(always)]
pub(in crate::execution::vm) fn exec_static_op_inline(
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

/// Outlined non-`#[cold]` dispatcher for rare `RegOp`s (floats, doubles,
/// category-2 stack shuffles, `instanceof`, monitors, and cached strings)
/// called directly from the inner `reg_loop` without re-entering `'method_loop`.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(in crate::execution::vm) fn exec_rare_reg_op(
    op: RegOp,
    program: &IntProgram,
    class_env: &ClassEnvironment,
    wide_consts: &[u64],
    literal_string_ids: &[Option<ObjectId>],
    objects: &ObjectHeap,
    oc: &mut ObjIdxCache,
    outer_frames: &[IntFrame],
    method_id: usize,
    invocation_receiver: Option<ObjectId>,
    has_synchronized_methods: bool,
    vals: &mut [u64],
    tags: &mut [u8],
    local_end: usize,
    check_incomplete: bool,
    clean: &mut bool,
    monitor_ctx: Option<&mut HotMonitorContext<'_>>,
) -> bool {
    match op {
        RegOp::LoadConstF32 { .. }
        | RegOp::LoadConstD { .. }
        | RegOp::FloatBin { .. }
        | RegOp::DoubleBin { .. }
        | RegOp::FloatUnary { .. } => exec_float_op(
            op,
            wide_consts,
            vals,
            tags,
            local_end,
            check_incomplete,
            objects,
            clean,
        ),
        RegOp::Pop2 { .. } | RegOp::Dup2 { .. } | RegOp::DupX1 { .. } | RegOp::Swap { .. } => {
            exec_stack_op(op, vals, tags, check_incomplete, objects, clean)
        }
        RegOp::InstanceOf { dst, src, target } => exec_instance_of(
            dst,
            src,
            target,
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
        RegOp::StringLiteralCached { dst, idx } => exec_string_literal_cached(
            dst,
            idx,
            objects,
            literal_string_ids,
            vals,
            tags,
            local_end,
            check_incomplete,
            clean,
        ),
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn exec_instance_of(
    dst: u8,
    src: u8,
    target: ClassId,
    objects: &ObjectHeap,
    oc: &mut ObjIdxCache,
    class_env: &ClassEnvironment,
    vals: &mut [u64],
    tags: &mut [u8],
    local_end: usize,
    check_incomplete: bool,
    clean: &mut bool,
) -> bool {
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

#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn exec_monitor_op(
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
fn exec_string_literal_cached(
    dst: u8,
    idx: u32,
    objects: &ObjectHeap,
    literal_string_ids: &[Option<ObjectId>],
    vals: &mut [u64],
    tags: &mut [u8],
    local_end: usize,
    check_incomplete: bool,
    clean: &mut bool,
) -> bool {
    let Some(id) = hot_helpers::try_cached_string_literal(objects, literal_string_ids, idx) else {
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
