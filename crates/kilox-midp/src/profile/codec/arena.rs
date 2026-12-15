// SPDX-License-Identifier: GPL-3.0-only
//! Snapshot wire codec for the profile object arena payloads.
//!
//! Heap records carry only `ObjectBody::ProfileHandle { tag, slot }`; the
//! payloads themselves are serialized here as one deterministic block in
//! tag order (image, display, form, player, record store, graphics, font),
//! each slab as a length-prefixed sequence of presence flags and payloads
//! in slot order. Payload encodings are the former inline `ObjectBody`
//! encodings, relocated verbatim.

use std::collections::BTreeMap;

use kilox_graphics::graphics::{GraphicsState, StrokeStyle};

use super::media::{read_player, write_player};
use crate::graphics::image::RasterImage;
use crate::profile::midp_ui::{font::FontSpec, form::FormState, form_items};
use crate::profile::vm::{
    decode_field_value, encode_field_value, ClassId, DisplayProfile, GraphicsProfile,
    GraphicsTarget, IntProgram, MidpObjectArena, ObjectId, RecordStoreProfile,
};
use crate::snapshot::{Decoder, Encoder, SnapshotError};
use kilox_vm::execution::snapshot::objects::{
    read_object_id_vec, read_opt_object_id, read_value, write_object_id_vec, write_opt_object_id,
    write_value, MAX_STORE_NAME_BYTES, MAX_UI_COLLECTION,
};

pub(crate) fn write_profile_arena(
    enc: &mut Encoder<'_>,
    arena: &MidpObjectArena,
    form_classes: &BTreeMap<u32, ClassId>,
    program: &IntProgram,
) -> Result<(), SnapshotError> {
    let images = arena.images();
    enc.write_usize(images.len())?;
    for entry in images {
        match entry {
            Some(image) => {
                enc.write_bool(true)?;
                enc.write_bool(image.is_mutable())?;
                enc.write_surface(image.surface())?;
            }
            None => enc.write_bool(false)?,
        }
    }
    let displays = arena.displays();
    enc.write_usize(displays.len())?;
    for entry in displays {
        match entry {
            Some(display) => {
                enc.write_bool(true)?;
                enc.write_var_u64(display.midlet.0)?;
            }
            None => enc.write_bool(false)?,
        }
    }
    let forms = arena.forms();
    enc.write_usize(forms.len())?;
    for (slot_idx, entry) in forms.iter().enumerate() {
        match entry {
            Some(form) => {
                let class = form_classes
                    .get(&(slot_idx as u32))
                    .copied()
                    .ok_or(SnapshotError::InvalidState)?;
                let layout = program
                    .class_environment
                    .class(class)
                    .map(|info| info.instance_layout.as_slice())
                    .ok_or(SnapshotError::InvalidState)?;
                if form.fields.len() != layout.len() {
                    return Err(SnapshotError::InvalidState);
                }
                enc.write_bool(true)?;
                enc.write_usize(form.fields.len())?;
                for (&raw, &field_id) in form.fields.iter().zip(layout.iter()) {
                    let field = program
                        .fields
                        .get(field_id)
                        .ok_or(SnapshotError::InvalidState)?;
                    write_value(enc, decode_field_value(field.value_type, raw))?;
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
            None => enc.write_bool(false)?,
        }
    }
    let players = arena.players();
    enc.write_usize(players.len())?;
    for entry in players {
        match entry {
            Some(player) => {
                enc.write_bool(true)?;
                write_player(enc, player)?;
            }
            None => enc.write_bool(false)?,
        }
    }
    let record_stores = arena.record_stores();
    enc.write_usize(record_stores.len())?;
    for entry in record_stores {
        match entry {
            Some(store) => {
                enc.write_bool(true)?;
                enc.write_str(&store.name)?;
                enc.write_u32(store.opens)?;
                write_object_id_vec(enc, &store.listeners)?;
            }
            None => enc.write_bool(false)?,
        }
    }
    let graphics = arena.graphics_slab();
    enc.write_usize(graphics.len())?;
    for entry in graphics {
        match entry {
            Some(graphics) => {
                enc.write_bool(true)?;
                match graphics.target {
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
                let state = &graphics.state;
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
                write_opt_object_id(enc, graphics.font)?;
            }
            None => enc.write_bool(false)?,
        }
    }
    let fonts = arena.fonts();
    enc.write_usize(fonts.len())?;
    for entry in fonts {
        match entry {
            Some(spec) => {
                enc.write_bool(true)?;
                let (face, style, size, custom_height) = spec.parts();
                enc.write_u8(face)?;
                enc.write_u8(style)?;
                enc.write_u8(size)?;
                enc.write_u8(custom_height)?;
            }
            None => enc.write_bool(false)?,
        }
    }
    Ok(())
}

pub(crate) fn read_profile_arena(
    dec: &mut Decoder<'_>,
    max_slots: usize,
    form_classes: &BTreeMap<u32, ClassId>,
    program: &IntProgram,
) -> Result<MidpObjectArena, SnapshotError> {
    // Only occupied slots are placed, so older snapshots with trailing holes
    // restore to the same canonical slab lengths as newly swept heaps.
    let mut arena = MidpObjectArena::new();
    let image_len = dec.read_usize(max_slots)?;
    for slot in 0..image_len {
        if dec.read_bool()? {
            let mutable = dec.read_bool()?;
            let surface = dec.read_surface()?;
            let placed =
                arena.place_image(slot as u32, RasterImage::from_surface(surface, mutable))?;
            if !placed {
                return Err(SnapshotError::InvalidState);
            }
        }
    }
    let display_len = dec.read_usize(max_slots)?;
    for slot in 0..display_len {
        if dec.read_bool()? {
            let midlet = dec.read_var_u64()?;
            if midlet == 0 {
                return Err(SnapshotError::InvalidState);
            }
            let placed = arena.place_display(
                slot as u32,
                DisplayProfile {
                    midlet: ObjectId(midlet),
                },
            )?;
            if !placed {
                return Err(SnapshotError::InvalidState);
            }
        }
    }
    let form_len = dec.read_usize(max_slots)?;
    for slot in 0..form_len {
        if dec.read_bool()? {
            let class = form_classes
                .get(&(slot as u32))
                .copied()
                .ok_or(SnapshotError::InvalidState)?;
            let layout = program
                .class_environment
                .class(class)
                .map(|info| info.instance_layout.as_slice())
                .ok_or(SnapshotError::InvalidState)?;
            let expected = layout.len();
            let len = dec.read_usize(expected)?;
            if len != expected {
                return Err(SnapshotError::InvalidState);
            }
            let mut fields = Vec::new();
            fields
                .try_reserve_exact(len)
                .map_err(|_| SnapshotError::AllocationFailed)?;
            for &field_id in layout {
                let field = program
                    .fields
                    .get(field_id)
                    .ok_or(SnapshotError::InvalidState)?;
                let value = read_value(dec)?;
                let encoded = encode_field_value(field.value_type, value)
                    .ok_or(SnapshotError::InvalidState)?;
                fields.push(encoded);
            }
            let fields = fields.into_boxed_slice();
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
            let placed = arena.place_form(
                slot as u32,
                FormState {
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
                },
            )?;
            if !placed {
                return Err(SnapshotError::InvalidState);
            }
        }
    }
    let player_len = dec.read_usize(max_slots)?;
    for slot in 0..player_len {
        if dec.read_bool()? {
            let placed = arena.place_player(slot as u32, read_player(dec)?)?;
            if !placed {
                return Err(SnapshotError::InvalidState);
            }
        }
    }
    let store_len = dec.read_usize(max_slots)?;
    for slot in 0..store_len {
        if dec.read_bool()? {
            let name = dec.read_string(MAX_STORE_NAME_BYTES)?;
            let opens = dec.read_u32()?;
            let listeners = read_object_id_vec(dec, MAX_UI_COLLECTION)?;
            let placed = arena.place_record_store(
                slot as u32,
                RecordStoreProfile {
                    name,
                    opens,
                    listeners,
                },
            )?;
            if !placed {
                return Err(SnapshotError::InvalidState);
            }
        }
    }
    let graphics_len = dec.read_usize(max_slots)?;
    for slot in 0..graphics_len {
        if dec.read_bool()? {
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
            let placed = arena.place_graphics(
                slot as u32,
                GraphicsProfile {
                    target,
                    state,
                    font,
                },
            )?;
            if !placed {
                return Err(SnapshotError::InvalidState);
            }
        }
    }
    let font_len = dec.read_usize(max_slots)?;
    for slot in 0..font_len {
        if dec.read_bool()? {
            let face = dec.read_u8()?;
            let style = dec.read_u8()?;
            let size = dec.read_u8()?;
            let custom_height = dec.read_u8()?;
            let spec = FontSpec::from_parts(face, style, size, custom_height)
                .ok_or(SnapshotError::InvalidState)?;
            if !arena.place_font(slot as u32, spec)? {
                return Err(SnapshotError::InvalidState);
            }
        }
    }
    Ok(arena)
}
