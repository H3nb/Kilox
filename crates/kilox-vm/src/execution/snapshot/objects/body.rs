// SPDX-License-Identifier: GPL-3.0-only

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;

use kilox_graphics::graphics::{GraphicsState, StrokeStyle};

use super::super::media::{read_player, write_player};
use super::{
    read_object_id_vec, read_opt_object_id, read_value, write_object_id_vec, write_opt_object_id,
    write_value, MAX_RESOURCE_PATH_BYTES, MAX_STORE_NAME_BYTES, MAX_UI_COLLECTION,
};
use crate::archive::MAX_ENTRY_BYTES;
use crate::class_library::string::JavaString;
use crate::execution::cldc::{package_input, strings};
use crate::execution::midp_ui::{font, form, form_items};
use crate::execution::vm::{
    ArrayKind, ClassId, ExecutionError, GraphicsTarget, MidletHeapLimits, ObjectBody, ObjectId,
};
use crate::graphics::image::RasterImage;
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
        ObjectBody::Image(image) => {
            enc.write_u8(12)?;
            enc.write_bool(image.is_mutable())?;
            enc.write_surface(image.surface())?;
        }
        ObjectBody::Display { midlet } => {
            enc.write_u8(13)?;
            enc.write_var_u64(midlet.0)?;
        }
        ObjectBody::Form(form) => {
            enc.write_u8(14)?;
            enc.write_usize(form.fields.len())?;
            for &value in &form.fields {
                write_value(enc, value)?;
            }
            write_opt_object_id(enc, form.title)?;
            write_object_id_vec(enc, &form.items)?;
            write_opt_object_id(enc, form.listener)?;
            write_object_id_vec(enc, &form.commands)?;
            write_opt_object_id(enc, form.command_listener)?;
            enc.write_u32(form.scroll)?;
            enc.write_bool(form.dirty)?;
            enc.write_usize(form.custom_slots.len())?;
            for slot in &form.custom_slots {
                enc.write_var_u64(slot.id.0)?;
                enc.write_i32(slot.origin_x)?;
                enc.write_i32(slot.origin_y)?;
                enc.write_u32(slot.width)?;
                enc.write_u32(slot.height)?;
            }
            write_object_id_vec(enc, &form.shown_custom_items)?;
            write_object_id_vec(enc, &form.pending_state_items)?;
        }
        ObjectBody::Player(player) => {
            enc.write_u8(15)?;
            write_player(enc, player)?;
        }
        ObjectBody::RecordStore {
            name,
            opens,
            listeners,
        } => {
            enc.write_u8(16)?;
            enc.write_str(name)?;
            enc.write_u32(*opens)?;
            write_object_id_vec(enc, listeners)?;
        }
        ObjectBody::Graphics {
            target,
            state,
            font,
        } => {
            enc.write_u8(17)?;
            match *target {
                GraphicsTarget::Image(id) => {
                    enc.write_u8(0)?;
                    enc.write_var_u64(id.0)?;
                }
                GraphicsTarget::Screen { canvas, lease } => {
                    enc.write_u8(1)?;
                    enc.write_var_u64(canvas.0)?;
                    enc.write_u64(lease)?;
                }
            }
            let (w, h) = state.target_dimensions();
            enc.write_u32(w)?;
            enc.write_u32(h)?;
            enc.write_point(state.translation())?;
            enc.write_rect(state.physical_clip())?;
            let argb = (u32::from(state.alpha()) << 24) | state.color();
            enc.write_u32(argb)?;
            enc.write_u8(match state.stroke_style() {
                StrokeStyle::Solid => 0,
                StrokeStyle::Dotted => 1,
            })?;
            write_opt_object_id(enc, *font)?;
        }
        ObjectBody::Font(spec) => {
            enc.write_u8(18)?;
            let (face, style, size) = spec.parts();
            enc.write_u8(face)?;
            enc.write_u8(style)?;
            enc.write_u8(size)?;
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
        12 => {
            let mutable = dec.read_bool()?;
            let surface = dec.read_surface()?;
            Ok(ObjectBody::Image(RasterImage::from_surface(
                surface, mutable,
            )))
        }
        13 => {
            let midlet = dec.read_var_u64()?;
            if midlet == 0 {
                return Err(SnapshotError::InvalidState);
            }
            Ok(ObjectBody::Display {
                midlet: ObjectId(midlet),
            })
        }
        14 => {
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
            let title = read_opt_object_id(dec)?;
            let items = read_object_id_vec(dec, MAX_UI_COLLECTION)?;
            let listener = read_opt_object_id(dec)?;
            let commands = read_object_id_vec(dec, MAX_UI_COLLECTION)?;
            let command_listener = read_opt_object_id(dec)?;
            let scroll = dec.read_u32()?;
            let dirty = dec.read_bool()?;
            let slot_count = dec.read_usize(MAX_UI_COLLECTION)?;
            let mut custom_slots = Vec::new();
            custom_slots
                .try_reserve_exact(slot_count)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            for _ in 0..slot_count {
                custom_slots.push(form_items::CustomItemSlot {
                    id: super::super::vm::read_object_id(dec)?,
                    origin_x: dec.read_i32()?,
                    origin_y: dec.read_i32()?,
                    width: dec.read_u32()?,
                    height: dec.read_u32()?,
                });
            }
            let shown_custom_items = read_object_id_vec(dec, MAX_UI_COLLECTION)?;
            let pending_state_items = read_object_id_vec(dec, MAX_UI_COLLECTION)?;
            Ok(ObjectBody::Form(form::FormState {
                fields,
                title,
                items,
                listener,
                commands,
                command_listener,
                scroll,
                dirty,
                custom_slots,
                shown_custom_items,
                pending_state_items,
            }))
        }
        15 => Ok(ObjectBody::Player(read_player(dec)?)),
        16 => {
            let name = dec.read_string(MAX_STORE_NAME_BYTES)?;
            let opens = dec.read_u32()?;
            let listeners = read_object_id_vec(dec, MAX_UI_COLLECTION)?;
            Ok(ObjectBody::RecordStore {
                name,
                opens,
                listeners,
            })
        }
        17 => {
            let target = match dec.read_u8()? {
                0 => {
                    let id = dec.read_var_u64()?;
                    if id == 0 {
                        return Err(SnapshotError::InvalidState);
                    }
                    GraphicsTarget::Image(ObjectId(id))
                }
                1 => {
                    let canvas = dec.read_var_u64()?;
                    if canvas == 0 {
                        return Err(SnapshotError::InvalidState);
                    }
                    let lease = dec.read_u64()?;
                    GraphicsTarget::Screen {
                        canvas: ObjectId(canvas),
                        lease,
                    }
                }
                _ => return Err(SnapshotError::CorruptData),
            };
            let w = dec.read_u32()?;
            let h = dec.read_u32()?;
            let translation = dec.read_point()?;
            let clip = dec.read_rect()?;
            let argb = dec.read_u32()?;
            let stroke_style = match dec.read_u8()? {
                0 => StrokeStyle::Solid,
                1 => StrokeStyle::Dotted,
                _ => return Err(SnapshotError::CorruptData),
            };
            let mut state = GraphicsState::from_parts((w, h), translation, clip, argb)
                .map_err(|_| SnapshotError::InvalidState)?;
            state.set_stroke_style(stroke_style);
            let font = read_opt_object_id(dec)?;
            Ok(ObjectBody::Graphics {
                target,
                state,
                font,
            })
        }
        18 => {
            let face = dec.read_u8()?;
            let style = dec.read_u8()?;
            let size = dec.read_u8()?;
            let spec =
                font::FontSpec::from_parts(face, style, size).ok_or(SnapshotError::InvalidState)?;
            Ok(ObjectBody::Font(spec))
        }
        _ => Err(SnapshotError::CorruptData),
    }
}
