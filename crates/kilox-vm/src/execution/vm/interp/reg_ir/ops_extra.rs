// SPDX-License-Identifier: GPL-3.0-only
//! Outlined float, double, and secondary array execution helpers for `reg_loop`.

use super::super::heap::ObjectHeap;
use super::super::hot_calls::ObjIdxCache;
use super::super::{
    decode_double_field, decode_float_field, decode_int_field, decode_long_field, double_result,
    encode_double_field, encode_float_field, encode_int_field, encode_long_field,
    encode_slot_value, float_result, ObjectBody, ObjectId, ObjectRecord,
};
use super::helpers::{
    write_int_reg, write_wide_reg, write_word_reg, TAG_DOUBLE, TAG_FLOAT, TAG_INT, TAG_LONG,
    TAG_OBJ, TAG_WIDE_TAIL,
};
use super::{ALoadKind, AStoreKind, FloatBinOp, FloatUnaryOp, LongBinOp, RegOp, ShiftKind};

#[inline(always)]
fn cmp_floating_i32<T: PartialOrd>(lhs: T, rhs: T, nan_result: i32) -> i32 {
    use std::cmp::Ordering;
    match lhs.partial_cmp(&rhs) {
        Some(Ordering::Less) => -1,
        Some(Ordering::Equal) => 0,
        Some(Ordering::Greater) => 1,
        None => nan_result,
    }
}

// file-size: flat dispatch table
#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(in crate::execution::vm) fn exec_long_op(
    op: RegOp,
    vals: &mut [u64],
    tags: &mut [u8],
    local_end: usize,
    check_incomplete: bool,
    objects: &[ObjectRecord],
    clean: &mut bool,
) -> bool {
    match op {
        RegOp::LongBin {
            op: lop,
            dst,
            lhs,
            rhs,
        } => {
            let (l, r) = (lhs as usize, rhs as usize);
            if tags[l] != TAG_LONG
                || tags[l + 1] != TAG_WIDE_TAIL
                || tags[r] != TAG_LONG
                || tags[r + 1] != TAG_WIDE_TAIL
            {
                return false;
            }
            let (a, b) = (decode_long_field(vals[l]), decode_long_field(vals[r]));
            if lop == LongBinOp::Cmp {
                let res = match a.cmp(&b) {
                    std::cmp::Ordering::Less => -1,
                    std::cmp::Ordering::Equal => 0,
                    std::cmp::Ordering::Greater => 1,
                };
                write_int_reg(
                    vals,
                    tags,
                    local_end,
                    dst as usize,
                    res,
                    check_incomplete,
                    objects,
                    clean,
                );
                return true;
            }
            let res = match lop {
                LongBinOp::Add => a.wrapping_add(b),
                LongBinOp::Sub => a.wrapping_sub(b),
                LongBinOp::Mul => a.wrapping_mul(b),
                LongBinOp::Div if b != 0 => a.wrapping_div(b),
                LongBinOp::Rem if b != 0 => a.wrapping_rem(b),
                LongBinOp::And => a & b,
                LongBinOp::Or => a | b,
                LongBinOp::Xor => a ^ b,
                _ => return false,
            };
            write_wide_reg(
                vals,
                tags,
                local_end,
                dst as usize,
                encode_long_field(res),
                TAG_LONG,
                check_incomplete,
                objects,
                clean,
            );
            true
        }
        RegOp::NegL { dst, src } => {
            let s = src as usize;
            if tags[s] != TAG_LONG || tags[s + 1] != TAG_WIDE_TAIL {
                return false;
            }
            let raw = encode_long_field(decode_long_field(vals[s]).wrapping_neg());
            write_wide_reg(
                vals,
                tags,
                local_end,
                dst as usize,
                raw,
                TAG_LONG,
                check_incomplete,
                objects,
                clean,
            );
            true
        }
        RegOp::ShiftL {
            kind,
            dst,
            lhs,
            rhs,
        } => {
            let (l, r) = (lhs as usize, rhs as usize);
            if tags[l] != TAG_LONG || tags[l + 1] != TAG_WIDE_TAIL || tags[r] != TAG_INT {
                return false;
            }
            let (a, sh) = (
                decode_long_field(vals[l]),
                decode_int_field(vals[r]) as u32 & 63,
            );
            let res = match kind {
                ShiftKind::Shl => a << sh,
                ShiftKind::Shr => a >> sh,
                ShiftKind::Ushr => ((a as u64) >> sh) as i64,
            };
            write_wide_reg(
                vals,
                tags,
                local_end,
                dst as usize,
                encode_long_field(res),
                TAG_LONG,
                check_incomplete,
                objects,
                clean,
            );
            true
        }
        RegOp::ShiftLImm {
            kind,
            dst,
            src,
            shift,
        } => {
            let s = src as usize;
            if tags[s] != TAG_LONG || tags[s + 1] != TAG_WIDE_TAIL {
                return false;
            }
            let (a, sh) = (decode_long_field(vals[s]), u32::from(shift));
            let res = match kind {
                ShiftKind::Shl => a << sh,
                ShiftKind::Shr => a >> sh,
                ShiftKind::Ushr => ((a as u64) >> sh) as i64,
            };
            write_wide_reg(
                vals,
                tags,
                local_end,
                dst as usize,
                encode_long_field(res),
                TAG_LONG,
                check_incomplete,
                objects,
                clean,
            );
            true
        }
        RegOp::I2L { dst, src } => {
            let s = src as usize;
            if tags[s] != TAG_INT {
                return false;
            }
            let raw = encode_long_field(i64::from(decode_int_field(vals[s])));
            write_wide_reg(
                vals,
                tags,
                local_end,
                dst as usize,
                raw,
                TAG_LONG,
                check_incomplete,
                objects,
                clean,
            );
            true
        }
        RegOp::L2I { dst, src } => {
            let s = src as usize;
            if tags[s] != TAG_LONG || tags[s + 1] != TAG_WIDE_TAIL {
                return false;
            }
            write_int_reg(
                vals,
                tags,
                local_end,
                dst as usize,
                decode_long_field(vals[s]) as i32,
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
pub(in crate::execution::vm) fn exec_float_op(
    op: RegOp,
    wide_consts: &[u64],
    vals: &mut [u64],
    tags: &mut [u8],
    local_end: usize,
    check_incomplete: bool,
    objects: &[ObjectRecord],
    clean: &mut bool,
) -> bool {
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
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn exec_float_bin(
    op: FloatBinOp,
    dst: usize,
    lhs: usize,
    rhs: usize,
    vals: &mut [u64],
    tags: &mut [u8],
    local_end: usize,
    check_incomplete: bool,
    objects: &[ObjectRecord],
    clean: &mut bool,
) -> bool {
    if tags[lhs] != TAG_FLOAT || tags[rhs] != TAG_FLOAT {
        return false;
    }
    let a = f32::from_bits(decode_float_field(vals[lhs]));
    let b = f32::from_bits(decode_float_field(vals[rhs]));
    match op {
        FloatBinOp::CmpLt | FloatBinOp::CmpGt => {
            let nan_res = if op == FloatBinOp::CmpLt { -1 } else { 1 };
            write_int_reg(
                vals,
                tags,
                local_end,
                dst,
                cmp_floating_i32(a, b, nan_res),
                check_incomplete,
                objects,
                clean,
            );
        }
        _ => {
            let res = match op {
                FloatBinOp::Add => a + b,
                FloatBinOp::Sub => a - b,
                FloatBinOp::Mul => a * b,
                FloatBinOp::Div => a / b,
                FloatBinOp::Rem => a % b,
                FloatBinOp::CmpLt | FloatBinOp::CmpGt => return false,
            };
            let (raw, tag) = encode_slot_value(float_result(res));
            write_word_reg(
                vals,
                tags,
                local_end,
                dst,
                raw,
                tag as u8,
                check_incomplete,
                objects,
                clean,
            );
        }
    }
    true
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn exec_double_bin(
    op: FloatBinOp,
    dst: usize,
    lhs: usize,
    rhs: usize,
    vals: &mut [u64],
    tags: &mut [u8],
    local_end: usize,
    check_incomplete: bool,
    objects: &[ObjectRecord],
    clean: &mut bool,
) -> bool {
    if tags[lhs] != TAG_DOUBLE
        || tags[lhs + 1] != TAG_WIDE_TAIL
        || tags[rhs] != TAG_DOUBLE
        || tags[rhs + 1] != TAG_WIDE_TAIL
    {
        return false;
    }
    let a = f64::from_bits(decode_double_field(vals[lhs]));
    let b = f64::from_bits(decode_double_field(vals[rhs]));
    match op {
        FloatBinOp::CmpLt | FloatBinOp::CmpGt => {
            let nan_res = if op == FloatBinOp::CmpLt { -1 } else { 1 };
            write_int_reg(
                vals,
                tags,
                local_end,
                dst,
                cmp_floating_i32(a, b, nan_res),
                check_incomplete,
                objects,
                clean,
            );
        }
        _ => {
            let res = match op {
                FloatBinOp::Add => a + b,
                FloatBinOp::Sub => a - b,
                FloatBinOp::Mul => a * b,
                FloatBinOp::Div => a / b,
                FloatBinOp::Rem => a % b,
                FloatBinOp::CmpLt | FloatBinOp::CmpGt => return false,
            };
            let (raw, tag) = encode_slot_value(double_result(res));
            write_wide_reg(
                vals,
                tags,
                local_end,
                dst,
                raw,
                tag as u8,
                check_incomplete,
                objects,
                clean,
            );
        }
    }
    true
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn exec_float_unary(
    op: FloatUnaryOp,
    dst: usize,
    src: usize,
    vals: &mut [u64],
    tags: &mut [u8],
    local_end: usize,
    check_incomplete: bool,
    objects: &[ObjectRecord],
    clean: &mut bool,
) -> bool {
    let (raw, tag, wide) = match op {
        FloatUnaryOp::NegF if tags[src] == TAG_FLOAT => (
            encode_float_field(decode_float_field(vals[src]) ^ 0x8000_0000),
            TAG_FLOAT,
            false,
        ),
        FloatUnaryOp::I2F if tags[src] == TAG_INT => (
            encode_float_field((decode_int_field(vals[src]) as f32).to_bits()),
            TAG_FLOAT,
            false,
        ),
        FloatUnaryOp::L2F if tags[src] == TAG_LONG && tags[src + 1] == TAG_WIDE_TAIL => (
            encode_float_field((decode_long_field(vals[src]) as f32).to_bits()),
            TAG_FLOAT,
            false,
        ),
        FloatUnaryOp::F2I if tags[src] == TAG_FLOAT => (
            encode_int_field(f32::from_bits(decode_float_field(vals[src])) as i32),
            TAG_INT,
            false,
        ),
        FloatUnaryOp::F2L if tags[src] == TAG_FLOAT => (
            encode_long_field(f32::from_bits(decode_float_field(vals[src])) as i64),
            TAG_LONG,
            true,
        ),
        FloatUnaryOp::NegD if tags[src] == TAG_DOUBLE && tags[src + 1] == TAG_WIDE_TAIL => (
            decode_double_field(vals[src]) ^ (1u64 << 63),
            TAG_DOUBLE,
            true,
        ),
        FloatUnaryOp::I2D if tags[src] == TAG_INT => (
            encode_double_field(f64::from(decode_int_field(vals[src])).to_bits()),
            TAG_DOUBLE,
            true,
        ),
        FloatUnaryOp::L2D if tags[src] == TAG_LONG && tags[src + 1] == TAG_WIDE_TAIL => (
            encode_double_field((decode_long_field(vals[src]) as f64).to_bits()),
            TAG_DOUBLE,
            true,
        ),
        FloatUnaryOp::F2D if tags[src] == TAG_FLOAT => {
            let a = f32::from_bits(decode_float_field(vals[src]));
            let (raw, tag) = encode_slot_value(double_result(f64::from(a)));
            (raw, tag as u8, true)
        }
        FloatUnaryOp::D2I if tags[src] == TAG_DOUBLE && tags[src + 1] == TAG_WIDE_TAIL => (
            encode_int_field(f64::from_bits(decode_double_field(vals[src])) as i32),
            TAG_INT,
            false,
        ),
        FloatUnaryOp::D2L if tags[src] == TAG_DOUBLE && tags[src + 1] == TAG_WIDE_TAIL => (
            encode_long_field(f64::from_bits(decode_double_field(vals[src])) as i64),
            TAG_LONG,
            true,
        ),
        FloatUnaryOp::D2F if tags[src] == TAG_DOUBLE && tags[src + 1] == TAG_WIDE_TAIL => {
            let a = f64::from_bits(decode_double_field(vals[src]));
            let (raw, tag) = encode_slot_value(float_result(a as f32));
            (raw, tag as u8, false)
        }
        _ => return false,
    };
    if wide {
        write_wide_reg(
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
    } else {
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
    true
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(in crate::execution::vm) fn exec_aload_other(
    kind: ALoadKind,
    dst: usize,
    arr: usize,
    idx: usize,
    objects: &ObjectHeap,
    oc: &mut ObjIdxCache,
    vals: &mut [u64],
    tags: &mut [u8],
    local_end: usize,
    check_incomplete: bool,
    clean: &mut bool,
) -> bool {
    if tags[arr] != TAG_OBJ || tags[idx] != TAG_INT {
        return false;
    }
    let Some(obj_idx) = oc.lookup(objects, ObjectId(vals[arr])) else {
        return false;
    };
    let index = decode_int_field(vals[idx]) as usize;
    let (raw, tag, wide) = match (kind, &objects[obj_idx].body) {
        (ALoadKind::Short, ObjectBody::ShortArray(a)) => {
            let Some(&v) = a.get(index) else {
                return false;
            };
            (encode_int_field(i32::from(v)), TAG_INT, false)
        }
        (ALoadKind::Char, ObjectBody::CharArray(a)) => {
            let Some(&v) = a.get(index) else {
                return false;
            };
            (encode_int_field(i32::from(v)), TAG_INT, false)
        }
        (ALoadKind::Long, ObjectBody::LongArray(a)) => {
            let Some(&v) = a.get(index) else {
                return false;
            };
            (encode_long_field(v), TAG_LONG, true)
        }
        (ALoadKind::Float, ObjectBody::FloatArray(a)) => {
            let Some(&v) = a.get(index) else {
                return false;
            };
            (encode_float_field(v), TAG_FLOAT, false)
        }
        (ALoadKind::Double, ObjectBody::DoubleArray(a)) => {
            let Some(&v) = a.get(index) else {
                return false;
            };
            (encode_double_field(v), TAG_DOUBLE, true)
        }
        _ => return false,
    };
    if wide {
        write_wide_reg(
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
    } else {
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
    true
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(in crate::execution::vm) fn exec_astore_other(
    kind: AStoreKind,
    arr: usize,
    idx: usize,
    val: usize,
    objects: &mut ObjectHeap,
    oc: &mut ObjIdxCache,
    vals: &[u64],
    tags: &[u8],
) -> bool {
    if tags[arr] != TAG_OBJ || tags[idx] != TAG_INT {
        return false;
    }
    let tag_ok = match kind {
        AStoreKind::Short | AStoreKind::Char => tags[val] == TAG_INT,
        AStoreKind::Float => tags[val] == TAG_FLOAT,
        AStoreKind::Long => tags[val] == TAG_LONG && tags[val + 1] == TAG_WIDE_TAIL,
        AStoreKind::Double => tags[val] == TAG_DOUBLE && tags[val + 1] == TAG_WIDE_TAIL,
    };
    if !tag_ok {
        return false;
    }
    let Some(obj_idx) = oc.lookup(objects, ObjectId(vals[arr])) else {
        return false;
    };
    let index = decode_int_field(vals[idx]) as usize;
    match (kind, &mut objects[obj_idx].body) {
        (AStoreKind::Short, ObjectBody::ShortArray(a)) => {
            let Some(slot) = a.get_mut(index) else {
                return false;
            };
            *slot = decode_int_field(vals[val]) as i16;
        }
        (AStoreKind::Char, ObjectBody::CharArray(a)) => {
            let Some(slot) = a.get_mut(index) else {
                return false;
            };
            *slot = decode_int_field(vals[val]) as u16;
        }
        (AStoreKind::Float, ObjectBody::FloatArray(a)) => {
            let Some(slot) = a.get_mut(index) else {
                return false;
            };
            *slot = decode_float_field(vals[val]);
        }
        (AStoreKind::Long, ObjectBody::LongArray(a)) => {
            let Some(slot) = a.get_mut(index) else {
                return false;
            };
            *slot = decode_long_field(vals[val]);
        }
        (AStoreKind::Double, ObjectBody::DoubleArray(a)) => {
            let Some(slot) = a.get_mut(index) else {
                return false;
            };
            *slot = decode_double_field(vals[val]);
        }
        _ => return false,
    }
    true
}
