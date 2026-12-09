// SPDX-License-Identifier: GPL-3.0-only
//! Snapshot wire codec for the profile object arena payloads.
//!
//! Heap records carry only `ObjectBody::ProfileHandle { tag, slot }`; the
//! payloads themselves are serialized here as one deterministic block in
//! slab order (display, record store, font), each slab as a length-prefixed
//! sequence of presence flags and payloads in slot order.

use super::{read_object_id_vec, write_object_id_vec, MAX_STORE_NAME_BYTES, MAX_UI_COLLECTION};
use crate::execution::midp_ui::font::FontSpec;
use crate::execution::vm::{DisplayProfile, MidpObjectArena, ObjectId, RecordStoreProfile};
use crate::snapshot::{Decoder, Encoder, SnapshotError};

pub(super) fn write_profile_arena(
    enc: &mut Encoder<'_>,
    arena: &MidpObjectArena,
) -> Result<(), SnapshotError> {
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
    let fonts = arena.fonts();
    enc.write_usize(fonts.len())?;
    for entry in fonts {
        match entry {
            Some(spec) => {
                enc.write_bool(true)?;
                let (face, style, size) = spec.parts();
                enc.write_u8(face)?;
                enc.write_u8(style)?;
                enc.write_u8(size)?;
            }
            None => enc.write_bool(false)?,
        }
    }
    Ok(())
}

pub(super) fn read_profile_arena(
    dec: &mut Decoder<'_>,
    max_slots: usize,
) -> Result<MidpObjectArena, SnapshotError> {
    let mut arena = MidpObjectArena::new();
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
            );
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
            );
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
            let spec =
                FontSpec::from_parts(face, style, size).ok_or(SnapshotError::InvalidState)?;
            if !arena.place_font(slot as u32, spec) {
                return Err(SnapshotError::InvalidState);
            }
        }
    }
    Ok(arena)
}
