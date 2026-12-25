// SPDX-License-Identifier: MPL-2.0
//! Register write helpers, `StoreNarrow`, and monitor-claim helper for `reg_loop`.

use super::super::heap::ObjectHeap;
use super::super::hot_calls::ObjIdxCache;
use super::super::hot_helpers::{self, store_wide_fast, store_word_fast};
use super::super::{
    class_reflection, decode_int_field, encode_int_field, monitors, uses_implicit_monitor,
    ClassEnvironment, ClassId, Comparison, FieldStorageKind, IntFrame, IntProgram, ObjectBody,
    ObjectId, ObjectRecord, SlotTag, Value,
};
use super::{CmpCond, StoreNarrow};

pub(in crate::execution::vm) const TAG_EMPTY: u8 = SlotTag::Empty as u8;
pub(in crate::execution::vm) const TAG_INT: u8 = SlotTag::Int as u8;
pub(in crate::execution::vm) const TAG_LONG: u8 = SlotTag::Long as u8;
pub(in crate::execution::vm) const TAG_WIDE_TAIL: u8 = SlotTag::WideTail as u8;
pub(in crate::execution::vm) const TAG_FLOAT: u8 = SlotTag::Float as u8;
pub(in crate::execution::vm) const TAG_DOUBLE: u8 = SlotTag::Double as u8;
pub(in crate::execution::vm) const TAG_NULL: u8 = SlotTag::Null as u8;
pub(in crate::execution::vm) const TAG_OBJ: u8 = SlotTag::Object as u8;

impl CmpCond {
    #[inline(always)]
    pub(super) const fn from_comparison(cmp: Comparison) -> Self {
        match cmp {
            Comparison::Equal => Self::Eq,
            Comparison::NotEqual => Self::Ne,
            Comparison::Less => Self::Lt,
            Comparison::GreaterOrEqual => Self::Ge,
            Comparison::Greater => Self::Gt,
            Comparison::LessOrEqual => Self::Le,
        }
    }

    #[inline(always)]
    pub(super) const fn flip(self) -> Self {
        match self {
            Self::Eq => Self::Eq,
            Self::Ne => Self::Ne,
            Self::Lt => Self::Gt,
            Self::Ge => Self::Le,
            Self::Gt => Self::Lt,
            Self::Le => Self::Ge,
        }
    }

    #[inline(always)]
    pub(in crate::execution::vm) const fn test(self, lhs: i32, rhs: i32) -> bool {
        match self {
            Self::Eq => lhs == rhs,
            Self::Ne => lhs != rhs,
            Self::Lt => lhs < rhs,
            Self::Ge => lhs >= rhs,
            Self::Gt => lhs > rhs,
            Self::Le => lhs <= rhs,
        }
    }
}

impl StoreNarrow {
    #[inline(always)]
    pub(in crate::execution::vm) fn from_descriptor(descriptor: &[u8]) -> Self {
        match descriptor {
            b"Z" => Self::Bool,
            b"B" => Self::Byte,
            b"C" => Self::Char,
            b"S" => Self::Short,
            _ => Self::Identity,
        }
    }

    #[inline(always)]
    pub(in crate::execution::vm) fn apply(self, value: Value) -> Value {
        match (self, value) {
            (Self::Identity, v) => v,
            (Self::Bool, Value::Int(raw)) => Value::Int(raw & 1),
            (Self::Byte, Value::Int(raw)) => Value::Int(i32::from(raw as i8)),
            (Self::Char, Value::Int(raw)) => Value::Int(i32::from(raw as u16)),
            (Self::Short, Value::Int(raw)) => Value::Int(i32::from(raw as i16)),
            (_, v) => v,
        }
    }

    #[inline(always)]
    pub(in crate::execution::vm) fn apply_slot(self, raw: u64, tag: u8) -> Option<u64> {
        match (self, tag) {
            (Self::Identity, 1 | 2 | 4 | 5) => Some(raw),
            (Self::Bool, 1) => Some(((raw as i32) & 1) as u32 as u64),
            (Self::Byte, 1) => Some(i32::from(raw as i8) as u32 as u64),
            (Self::Char, 1) => Some(i32::from(raw as u16) as u32 as u64),
            (Self::Short, 1) => Some(i32::from(raw as i16) as u32 as u64),
            _ => None,
        }
    }
}

#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn write_local_word_cold(
    vals: &mut [u64],
    tags: &mut [u8],
    local_end: usize,
    dst: usize,
    raw: u64,
    tag: u8,
    check_incomplete: bool,
    objects: &[ObjectRecord],
    clean: &mut bool,
) {
    store_word_fast(
        vals,
        tags,
        local_end,
        dst,
        raw,
        tag,
        check_incomplete,
        objects,
        clean,
    );
}

#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn write_local_wide_cold(
    vals: &mut [u64],
    tags: &mut [u8],
    local_end: usize,
    dst: usize,
    raw: u64,
    tag: u8,
    check_incomplete: bool,
    objects: &[ObjectRecord],
    clean: &mut bool,
) {
    store_wide_fast(
        vals,
        tags,
        local_end,
        dst,
        raw,
        tag,
        check_incomplete,
        objects,
        clean,
    );
}

/// Writes an `Int` register, taking the cold invalidation helper only when
/// overwriting a local slot holding a wide or reference tag (`tags[dst] > TAG_INT`).
#[allow(clippy::too_many_arguments)]
#[inline(always)]
pub(in crate::execution::vm) fn write_int_reg(
    vals: &mut [u64],
    tags: &mut [u8],
    local_end: usize,
    dst: usize,
    value: i32,
    check_incomplete: bool,
    objects: &[ObjectRecord],
    clean: &mut bool,
) {
    let raw = encode_int_field(value);
    if dst < local_end && tags[dst] > TAG_INT {
        write_local_word_cold(
            vals,
            tags,
            local_end,
            dst,
            raw,
            TAG_INT,
            check_incomplete,
            objects,
            clean,
        );
        return;
    }
    vals[dst] = raw;
    tags[dst] = TAG_INT;
}

/// Writes any 1-slot register (`Int`, `Float`, `Null`, `Object`, `UninitializedObject`).
#[allow(clippy::too_many_arguments)]
#[inline(always)]
pub(in crate::execution::vm) fn write_word_reg(
    vals: &mut [u64],
    tags: &mut [u8],
    local_end: usize,
    dst: usize,
    raw: u64,
    tag: u8,
    check_incomplete: bool,
    objects: &[ObjectRecord],
    clean: &mut bool,
) {
    if dst < local_end {
        let prev = tags[dst];
        if prev > TAG_INT
            && prev != TAG_FLOAT
            && prev != TAG_NULL
            && (check_incomplete || prev != TAG_OBJ)
        {
            write_local_word_cold(
                vals,
                tags,
                local_end,
                dst,
                raw,
                tag,
                check_incomplete,
                objects,
                clean,
            );
            return;
        }
    }
    vals[dst] = raw;
    tags[dst] = tag;
}

/// Writes a 2-slot wide register (`Long` or `Double`) plus its trailing `WideTail`.
#[allow(clippy::too_many_arguments)]
#[inline(always)]
pub(in crate::execution::vm) fn write_wide_reg(
    vals: &mut [u64],
    tags: &mut [u8],
    local_end: usize,
    dst: usize,
    raw: u64,
    tag: u8,
    check_incomplete: bool,
    objects: &[ObjectRecord],
    clean: &mut bool,
) {
    if dst < local_end {
        write_local_wide_cold(
            vals,
            tags,
            local_end,
            dst,
            raw,
            tag,
            check_incomplete,
            objects,
            clean,
        );
        return;
    }
    vals[dst] = raw;
    tags[dst] = tag;
    vals[dst + 1] = 0;
    tags[dst + 1] = TAG_WIDE_TAIL;
}

/// Writes a compact S6b raw field word directly into register `dst`.
#[allow(clippy::too_many_arguments)]
#[inline(always)]
pub(in crate::execution::vm) fn write_field_reg(
    vals: &mut [u64],
    tags: &mut [u8],
    local_end: usize,
    dst: usize,
    kind: FieldStorageKind,
    raw: u64,
    check_incomplete: bool,
    objects: &[ObjectRecord],
    clean: &mut bool,
) {
    match kind {
        FieldStorageKind::Int => write_int_reg(
            vals,
            tags,
            local_end,
            dst,
            raw as u32 as i32,
            check_incomplete,
            objects,
            clean,
        ),
        FieldStorageKind::Float => write_word_reg(
            vals,
            tags,
            local_end,
            dst,
            raw,
            TAG_FLOAT,
            check_incomplete,
            objects,
            clean,
        ),
        FieldStorageKind::Reference => {
            let tag = if raw == 0 { TAG_NULL } else { TAG_OBJ };
            write_word_reg(
                vals,
                tags,
                local_end,
                dst,
                raw,
                tag,
                check_incomplete,
                objects,
                clean,
            );
        }
        FieldStorageKind::Long => write_wide_reg(
            vals,
            tags,
            local_end,
            dst,
            raw,
            TAG_LONG,
            check_incomplete,
            objects,
            clean,
        ),
        FieldStorageKind::Double => write_wide_reg(
            vals,
            tags,
            local_end,
            dst,
            raw,
            TAG_DOUBLE,
            check_incomplete,
            objects,
            clean,
        ),
    }
}

#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(in crate::execution::vm) fn monitor_exit_implicit_claims(
    program: &IntProgram,
    class_env: &ClassEnvironment,
    objects: &ObjectHeap,
    outer_frames: &[IntFrame],
    method_id: usize,
    invocation_receiver: Option<ObjectId>,
    id: ObjectId,
    obj_idx: usize,
) -> usize {
    let cur_method = &program.methods[method_id];
    let cur_mon = if !uses_implicit_monitor(cur_method) {
        None
    } else if cur_method.is_static {
        class_reflection::find_class_mirror(class_env, objects, cur_method.owner)
    } else {
        invocation_receiver
    };
    monitors::claim_count(program, outer_frames, &objects[obj_idx])
        + usize::from(cur_mon == Some(id))
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
pub(in crate::execution::vm) fn exec_aload_ref_inline(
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
    let (a, i) = (arr as usize, idx as usize);
    if tags[a] != TAG_OBJ || tags[i] != TAG_INT {
        return false;
    }
    let Some(obj_idx) = oc.lookup(objects, ObjectId(vals[a])) else {
        return false;
    };
    let ObjectBody::ReferenceArray(elems) = &objects[obj_idx].body else {
        return false;
    };
    let Some(&elem) = elems.get(decode_int_field(vals[i]) as usize) else {
        return false;
    };
    write_word_reg(
        vals,
        tags,
        local_end,
        dst as usize,
        elem.0,
        if elem.0 == 0 { TAG_NULL } else { TAG_OBJ },
        check_incomplete,
        objects,
        clean,
    );
    true
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
pub(in crate::execution::vm) fn exec_astore_int_inline(
    arr: u8,
    idx: u8,
    val: u8,
    objects: &mut ObjectHeap,
    oc: &mut ObjIdxCache,
    vals: &[u64],
    tags: &[u8],
) -> bool {
    let (a, i, v) = (arr as usize, idx as usize, val as usize);
    if tags[a] != TAG_OBJ || tags[i] != TAG_INT || tags[v] != TAG_INT {
        return false;
    }
    let Some(obj_idx) = oc.lookup(objects, ObjectId(vals[a])) else {
        return false;
    };
    let ObjectBody::IntArray(elems) = &mut objects[obj_idx].body else {
        return false;
    };
    let Some(slot) = elems.get_mut(decode_int_field(vals[i]) as usize) else {
        return false;
    };
    *slot = decode_int_field(vals[v]);
    true
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
pub(in crate::execution::vm) fn exec_astore_byte_inline(
    arr: u8,
    idx: u8,
    val: u8,
    objects: &mut ObjectHeap,
    oc: &mut ObjIdxCache,
    vals: &[u64],
    tags: &[u8],
) -> bool {
    let (a, i, v) = (arr as usize, idx as usize, val as usize);
    if tags[a] != TAG_OBJ || tags[i] != TAG_INT || tags[v] != TAG_INT {
        return false;
    }
    let Some(obj_idx) = oc.lookup(objects, ObjectId(vals[a])) else {
        return false;
    };
    let index = decode_int_field(vals[i]) as usize;
    let val_i32 = decode_int_field(vals[v]);
    match &mut objects[obj_idx].body {
        ObjectBody::ByteArray(elems) => elems.get_mut(index).is_some_and(|s| {
            *s = val_i32 as i8;
            true
        }),
        ObjectBody::BooleanArray(elems) => elems.get_mut(index).is_some_and(|s| {
            *s = (val_i32 & 1) != 0;
            true
        }),
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
pub(in crate::execution::vm) fn exec_array_copy_inline(
    base: u8,
    objects: &mut ObjectHeap,
    oc: &mut ObjIdxCache,
    vals: &[u64],
    tags: &[u8],
    _local_end: usize,
    check_incomplete: bool,
    clean: &mut bool,
) -> bool {
    let b = base as usize;
    if tags[b] != TAG_OBJ
        || tags[b + 1] != TAG_INT
        || tags[b + 2] != TAG_OBJ
        || tags[b + 3] != TAG_INT
        || tags[b + 4] != TAG_INT
    {
        return false;
    }
    hot_helpers::try_array_copy_fast(
        objects,
        oc,
        ObjectId(vals[b]),
        decode_int_field(vals[b + 1]),
        ObjectId(vals[b + 2]),
        decode_int_field(vals[b + 3]),
        decode_int_field(vals[b + 4]),
        check_incomplete,
        clean,
    )
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
pub(in crate::execution::vm) fn exec_get_field_inline(
    dst: u8,
    obj: u8,
    slot: u16,
    owner_class: u16,
    kind: FieldStorageKind,
    class_env: &ClassEnvironment,
    objects: &ObjectHeap,
    oc: &mut ObjIdxCache,
    vals: &mut [u64],
    tags: &mut [u8],
    local_end: usize,
    check_incomplete: bool,
    clean: &mut bool,
) -> bool {
    let o = obj as usize;
    if tags[o] != TAG_OBJ {
        return false;
    }
    let Some(obj_idx) = oc.lookup(objects, ObjectId(vals[o])) else {
        return false;
    };
    let (obj_class, expected) = (objects[obj_idx].class, ClassId::User(owner_class));
    if obj_class != expected && !class_env.is_assignable(obj_class, expected) {
        return false;
    }
    let Some(inst_fields) = objects[obj_idx].instance_fields() else {
        return false;
    };
    write_field_reg(
        vals,
        tags,
        local_end,
        dst as usize,
        kind,
        inst_fields[slot as usize],
        check_incomplete,
        objects,
        clean,
    );
    true
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
pub(in crate::execution::vm) fn exec_put_field_prim_inline(
    obj: u8,
    val: u8,
    slot: u16,
    owner_class: u16,
    narrow: StoreNarrow,
    class_env: &ClassEnvironment,
    objects: &mut ObjectHeap,
    oc: &mut ObjIdxCache,
    vals: &[u64],
    tags: &[u8],
) -> bool {
    let (o, v) = (obj as usize, val as usize);
    let vt = tags[v];
    if tags[o] != TAG_OBJ
        || (SlotTag::is_wide_head(vt) && tags.get(v + 1).copied() != Some(TAG_WIDE_TAIL))
    {
        return false;
    }
    let Some(obj_idx) = oc.lookup(objects, ObjectId(vals[o])) else {
        return false;
    };
    let (obj_class, expected) = (objects[obj_idx].class, ClassId::User(owner_class));
    if obj_class != expected && !class_env.is_assignable(obj_class, expected) {
        return false;
    }
    let Some(raw) = narrow.apply_slot(vals[v], vt) else {
        return false;
    };
    let Some(inst_fields) = objects[obj_idx].instance_fields_mut() else {
        return false;
    };
    inst_fields[slot as usize] = raw;
    true
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
pub(in crate::execution::vm) fn exec_string_length_inline(
    dst: u8,
    src: u8,
    objects: &ObjectHeap,
    oc: &mut ObjIdxCache,
    vals: &mut [u64],
    tags: &mut [u8],
    local_end: usize,
    check_incomplete: bool,
    clean: &mut bool,
) -> bool {
    let s = src as usize;
    if tags[s] != TAG_OBJ {
        return false;
    }
    let Some(obj_idx) = oc.lookup(objects, ObjectId(vals[s])) else {
        return false;
    };
    let ObjectRecord {
        class: ClassId::String,
        construction_complete: true,
        body: ObjectBody::String { value, .. },
        ..
    } = &objects[obj_idx]
    else {
        return false;
    };
    write_int_reg(
        vals,
        tags,
        local_end,
        dst as usize,
        value.as_units().len() as i32,
        check_incomplete,
        objects,
        clean,
    );
    true
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
pub(in crate::execution::vm) fn exec_string_char_at_inline(
    dst: u8,
    str_reg: u8,
    idx: u8,
    objects: &ObjectHeap,
    oc: &mut ObjIdxCache,
    vals: &mut [u64],
    tags: &mut [u8],
    local_end: usize,
    check_incomplete: bool,
    clean: &mut bool,
) -> bool {
    let (sr, ir) = (str_reg as usize, idx as usize);
    if tags[sr] != TAG_OBJ || tags[ir] != TAG_INT {
        return false;
    }
    let Some(obj_idx) = oc.lookup(objects, ObjectId(vals[sr])) else {
        return false;
    };
    let ObjectRecord {
        class: ClassId::String,
        construction_complete: true,
        body: ObjectBody::String { value, .. },
        ..
    } = &objects[obj_idx]
    else {
        return false;
    };
    let Some(&ch) = value.as_units().get(decode_int_field(vals[ir]) as usize) else {
        return false;
    };
    write_int_reg(
        vals,
        tags,
        local_end,
        dst as usize,
        i32::from(ch),
        check_incomplete,
        objects,
        clean,
    );
    true
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
pub(in crate::execution::vm) fn exec_string_get_chars_inline(
    base: u8,
    objects: &mut ObjectHeap,
    oc: &mut ObjIdxCache,
    vals: &[u64],
    tags: &[u8],
) -> bool {
    let b = base as usize;
    if tags[b] != TAG_OBJ
        || tags[b + 1] != TAG_INT
        || tags[b + 2] != TAG_INT
        || tags[b + 3] != TAG_OBJ
        || tags[b + 4] != TAG_INT
    {
        return false;
    }
    hot_helpers::try_string_get_chars_fast(
        objects,
        oc,
        ObjectId(vals[b]),
        decode_int_field(vals[b + 1]),
        decode_int_field(vals[b + 2]),
        ObjectId(vals[b + 3]),
        decode_int_field(vals[b + 4]),
    )
}
