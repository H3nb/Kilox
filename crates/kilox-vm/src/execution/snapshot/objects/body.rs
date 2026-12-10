// SPDX-License-Identifier: GPL-3.0-only

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;

use super::{read_value, write_value, MAX_RESOURCE_PATH_BYTES};
use crate::archive::MAX_ENTRY_BYTES;
use crate::class_library::string::JavaString;
use crate::execution::cldc::{package_input, strings};
use crate::execution::vm::{
    ArrayKind, ClassId, ExecutionError, MidletHeapLimits, ObjectBody, ObjectId, TAG_DISPLAY,
    TAG_FONT, TAG_FORM, TAG_GRAPHICS, TAG_IMAGE, TAG_PLAYER, TAG_RECORD_STORE,
};
use crate::snapshot::{Decoder, Encoder, SnapshotError};

pub(super) fn write_object_body(
    enc: &mut Encoder<'_>,
    body: &ObjectBody,
) -> Result<(), SnapshotError> {
    match body {
        ObjectBody::Instance(fields) => {
            enc.write_u8(0)?;
            enc.write_usize(fields.len())?;
            for &value in fields {
                write_value(enc, value)?;
            }
        }
        ObjectBody::PackageInput(state) => {
            enc.write_u8(1)?;
            let (path, length, position, mark) = state.metadata();
            enc.write_str(path)?;
            enc.write_usize(length)?;
            enc.write_usize(position)?;
            enc.write_usize(mark)?;
        }
        ObjectBody::IntArray(values) => {
            enc.write_u8(2)?;
            enc.write_usize(values.len())?;
            enc.reserve(
                values
                    .len()
                    .checked_mul(4)
                    .ok_or(SnapshotError::LimitExceeded)?,
            )?;
            for &v in values.iter() {
                enc.write_i32(v)?;
            }
        }
        ObjectBody::ByteArray(values) => {
            enc.write_u8(3)?;
            enc.write_usize(values.len())?;
            enc.reserve(values.len())?;
            for &v in values.iter() {
                enc.write_u8(v as u8)?;
            }
        }
        ObjectBody::BooleanArray(values) => {
            enc.write_u8(4)?;
            enc.write_usize(values.len())?;
            enc.reserve(values.len())?;
            for &v in values.iter() {
                enc.write_bool(v)?;
            }
        }
        ObjectBody::CharArray(values) => {
            enc.write_u8(5)?;
            enc.write_usize(values.len())?;
            enc.reserve(
                values
                    .len()
                    .checked_mul(2)
                    .ok_or(SnapshotError::LimitExceeded)?,
            )?;
            for &v in values.iter() {
                enc.write_u16(v)?;
            }
        }
        ObjectBody::ShortArray(values) => {
            enc.write_u8(6)?;
            enc.write_usize(values.len())?;
            enc.reserve(
                values
                    .len()
                    .checked_mul(2)
                    .ok_or(SnapshotError::LimitExceeded)?,
            )?;
            for &v in values.iter() {
                enc.write_i16(v)?;
            }
        }
        ObjectBody::LongArray(values) => {
            enc.write_u8(7)?;
            enc.write_usize(values.len())?;
            enc.reserve(
                values
                    .len()
                    .checked_mul(8)
                    .ok_or(SnapshotError::LimitExceeded)?,
            )?;
            for &v in values.iter() {
                enc.write_i64(v)?;
            }
        }
        ObjectBody::FloatArray(values) => {
            enc.write_u8(8)?;
            enc.write_usize(values.len())?;
            enc.reserve(
                values
                    .len()
                    .checked_mul(4)
                    .ok_or(SnapshotError::LimitExceeded)?,
            )?;
            for &v in values.iter() {
                enc.write_u32(v)?;
            }
        }
        ObjectBody::DoubleArray(values) => {
            enc.write_u8(9)?;
            enc.write_usize(values.len())?;
            enc.reserve(
                values
                    .len()
                    .checked_mul(8)
                    .ok_or(SnapshotError::LimitExceeded)?,
            )?;
            for &v in values.iter() {
                enc.write_u64(v)?;
            }
        }
        ObjectBody::ReferenceArray(values) => {
            enc.write_u8(10)?;
            enc.write_usize(values.len())?;
            for &v in values.iter() {
                enc.write_var_u64(v.0)?;
            }
        }
        ObjectBody::String { value, interned } => {
            enc.write_u8(11)?;
            enc.write_bool(*interned)?;
            let units = value.as_units();
            enc.write_usize(units.len())?;
            enc.reserve(
                units
                    .len()
                    .checked_mul(2)
                    .ok_or(SnapshotError::LimitExceeded)?,
            )?;
            for &u in units {
                enc.write_u16(u)?;
            }
        }
        ObjectBody::ProfileHandle { tag, slot } => {
            enc.write_u8(19)?;
            enc.write_u16(*tag)?;
            enc.write_u32(*slot)?;
        }
    }
    Ok(())
}

pub(super) fn read_object_body<'a, F>(
    dec: &mut Decoder<'_>,
    _class: ClassId,
    expected_fields: usize,
    limits: MidletHeapLimits,
    resource_cache: &mut BTreeMap<String, Arc<Vec<u8>>>,
    read_resource: &mut F,
) -> Result<ObjectBody, SnapshotError>
where
    F: FnMut(&str, usize) -> Result<Option<Cow<'a, [u8]>>, ExecutionError>,
{
    match dec.read_u8()? {
        0 => {
            let len = dec.read_usize(expected_fields)?;
            if len != expected_fields {
                return Err(SnapshotError::InvalidState);
            }
            let mut fields = Vec::new();
            fields
                .try_reserve_exact(len)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            for _ in 0..len {
                fields.push(read_value(dec)?);
            }
            Ok(ObjectBody::Instance(fields))
        }
        1 => {
            let path = dec.read_string(MAX_RESOURCE_PATH_BYTES)?;
            let length = dec.read_usize(MAX_ENTRY_BYTES)?;
            let position = dec.read_usize(length)?;
            let mark = dec.read_usize(length)?;
            let bytes = if let Some(cached) = resource_cache.get(&path) {
                Arc::clone(cached)
            } else {
                let raw =
                    read_resource(&path, MAX_ENTRY_BYTES)?.ok_or(SnapshotError::MissingResource)?;
                let mut owned = Vec::new();
                owned
                    .try_reserve_exact(raw.len())
                    .map_err(|_| SnapshotError::AllocationFailed)?;
                owned.extend_from_slice(&raw);
                let arc = Arc::new(owned);
                resource_cache.insert(path.clone(), Arc::clone(&arc));
                arc
            };
            let state = package_input::State::from_restored(path, length, position, mark, bytes)
                .ok_or(SnapshotError::MissingResource)?;
            Ok(ObjectBody::PackageInput(state))
        }
        2 => {
            let len = dec.read_usize(ArrayKind::Int.element_limit(limits))?;
            let slice = dec.read_slice(len.checked_mul(4).ok_or(SnapshotError::LimitExceeded)?)?;
            let mut out = Vec::new();
            out.try_reserve_exact(len)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            for &b in slice.as_chunks::<4>().0 {
                out.push(i32::from_le_bytes(b));
            }
            Ok(ObjectBody::IntArray(out.into_boxed_slice()))
        }
        3 => {
            let len = dec.read_usize(ArrayKind::Byte.element_limit(limits))?;
            let slice = dec.read_slice(len)?;
            let mut out = Vec::new();
            out.try_reserve_exact(len)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            out.extend(slice.iter().map(|&b| b as i8));
            Ok(ObjectBody::ByteArray(out.into_boxed_slice()))
        }
        4 => {
            let len = dec.read_usize(ArrayKind::Boolean.element_limit(limits))?;
            let slice = dec.read_slice(len)?;
            let mut out = Vec::new();
            out.try_reserve_exact(len)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            for &b in slice {
                match b {
                    0 => out.push(false),
                    1 => out.push(true),
                    _ => return Err(SnapshotError::CorruptData),
                }
            }
            Ok(ObjectBody::BooleanArray(out.into_boxed_slice()))
        }
        5 => {
            let len = dec.read_usize(ArrayKind::Char.element_limit(limits))?;
            let slice = dec.read_slice(len.checked_mul(2).ok_or(SnapshotError::LimitExceeded)?)?;
            let mut out = Vec::new();
            out.try_reserve_exact(len)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            for &b in slice.as_chunks::<2>().0 {
                out.push(u16::from_le_bytes(b));
            }
            Ok(ObjectBody::CharArray(out.into_boxed_slice()))
        }
        6 => {
            let len = dec.read_usize(ArrayKind::Short.element_limit(limits))?;
            let slice = dec.read_slice(len.checked_mul(2).ok_or(SnapshotError::LimitExceeded)?)?;
            let mut out = Vec::new();
            out.try_reserve_exact(len)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            for &b in slice.as_chunks::<2>().0 {
                out.push(i16::from_le_bytes(b));
            }
            Ok(ObjectBody::ShortArray(out.into_boxed_slice()))
        }
        7 => {
            let len = dec.read_usize(ArrayKind::Long.element_limit(limits))?;
            let slice = dec.read_slice(len.checked_mul(8).ok_or(SnapshotError::LimitExceeded)?)?;
            let mut out = Vec::new();
            out.try_reserve_exact(len)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            for &b in slice.as_chunks::<8>().0 {
                out.push(i64::from_le_bytes(b));
            }
            Ok(ObjectBody::LongArray(out.into_boxed_slice()))
        }
        8 => {
            let len = dec.read_usize(ArrayKind::Float.element_limit(limits))?;
            let slice = dec.read_slice(len.checked_mul(4).ok_or(SnapshotError::LimitExceeded)?)?;
            let mut out = Vec::new();
            out.try_reserve_exact(len)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            for &b in slice.as_chunks::<4>().0 {
                out.push(u32::from_le_bytes(b));
            }
            Ok(ObjectBody::FloatArray(out.into_boxed_slice()))
        }
        9 => {
            let len = dec.read_usize(ArrayKind::Double.element_limit(limits))?;
            let slice = dec.read_slice(len.checked_mul(8).ok_or(SnapshotError::LimitExceeded)?)?;
            let mut out = Vec::new();
            out.try_reserve_exact(len)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            for &b in slice.as_chunks::<8>().0 {
                out.push(u64::from_le_bytes(b));
            }
            Ok(ObjectBody::DoubleArray(out.into_boxed_slice()))
        }
        10 => {
            let len = dec.read_usize(ArrayKind::Reference.element_limit(limits))?;
            let mut out = Vec::new();
            out.try_reserve_exact(len)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            for _ in 0..len {
                out.push(ObjectId(dec.read_var_u64()?));
            }
            Ok(ObjectBody::ReferenceArray(out.into_boxed_slice()))
        }
        11 => {
            let interned = dec.read_bool()?;
            let max_units = strings::MAX_STRING_BYTES / 2;
            let len = dec.read_usize(max_units)?;
            let slice = dec.read_slice(len.checked_mul(2).ok_or(SnapshotError::LimitExceeded)?)?;
            let mut units = Vec::new();
            units
                .try_reserve_exact(len)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            for &b in slice.as_chunks::<2>().0 {
                units.push(u16::from_le_bytes(b));
            }
            let value =
                JavaString::from_owned_units(units).map_err(|_| SnapshotError::LimitExceeded)?;
            Ok(ObjectBody::String { value, interned })
        }
        19 => {
            let tag = dec.read_u16()?;
            if !matches!(
                tag,
                TAG_IMAGE
                    | TAG_DISPLAY
                    | TAG_FORM
                    | TAG_PLAYER
                    | TAG_RECORD_STORE
                    | TAG_GRAPHICS
                    | TAG_FONT
            ) {
                return Err(SnapshotError::CorruptData);
            }
            let slot = dec.read_u32()?;
            Ok(ObjectBody::ProfileHandle { tag, slot })
        }
        _ => Err(SnapshotError::CorruptData),
    }
}
