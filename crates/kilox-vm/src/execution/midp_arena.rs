// SPDX-License-Identifier: GPL-3.0-only
//! Deterministic arena for profile (MIDP) object payloads.
//!
//! Guest objects whose payload belongs to the MIDP profile are stored in
//! typed slabs here instead of `ObjectBody`; the heap record carries only
//! `ObjectBody::ProfileHandle { tag, slot }`. Allocation scans for the
//! lowest free slot (then appends), so slot assignment is deterministic
//! and survives snapshot/fork without any hash-map iteration. Slabs are
//! held by `IntMachine` for now and move behind the profile trait in L3.4.

use crate::execution::midp_media::{player_references, Player};
use crate::execution::midp_ui::font::FontSpec;
use crate::execution::midp_ui::form::FormState;
use crate::execution::vm::{
    heap_object, heap_object_mut, ExecutionError, GraphicsTarget, IntMachine, ObjectBody, ObjectId,
    Value,
};
use crate::graphics::image::RasterImage;
use crate::graphics::GraphicsState;
use crate::snapshot::SnapshotError;

pub(in crate::execution) const TAG_IMAGE: u16 = 1;
pub(in crate::execution) const TAG_DISPLAY: u16 = 2;
pub(in crate::execution) const TAG_FORM: u16 = 3;
pub(in crate::execution) const TAG_PLAYER: u16 = 4;
pub(in crate::execution) const TAG_RECORD_STORE: u16 = 5;
pub(in crate::execution) const TAG_GRAPHICS: u16 = 6;
pub(in crate::execution) const TAG_FONT: u16 = 7;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) struct DisplayProfile {
    pub(in crate::execution) midlet: ObjectId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) struct RecordStoreProfile {
    pub(in crate::execution) name: String,
    pub(in crate::execution) opens: u32,
    pub(in crate::execution) listeners: Vec<ObjectId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) struct GraphicsProfile {
    pub(in crate::execution) target: GraphicsTarget,
    pub(in crate::execution) state: GraphicsState,
    pub(in crate::execution) font: Option<ObjectId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(in crate::execution) struct MidpObjectArena {
    images: Vec<Option<RasterImage>>,
    displays: Vec<Option<DisplayProfile>>,
    forms: Vec<Option<FormState>>,
    players: Vec<Option<Player>>,
    record_stores: Vec<Option<RecordStoreProfile>>,
    graphics: Vec<Option<GraphicsProfile>>,
    fonts: Vec<Option<FontSpec>>,
}

fn insert<T>(slab: &mut Vec<Option<T>>, value: T) -> u32 {
    if let Some(slot) = slab.iter().position(|entry| entry.is_none()) {
        slab[slot] = Some(value);
        return slot as u32;
    }
    slab.push(Some(value));
    (slab.len() - 1) as u32
}

fn get<T>(slab: &[Option<T>], slot: u32) -> Option<&T> {
    slab.get(slot as usize).and_then(|entry| entry.as_ref())
}

fn get_mut<T>(slab: &mut [Option<T>], slot: u32) -> Option<&mut T> {
    slab.get_mut(slot as usize).and_then(|entry| entry.as_mut())
}

fn place<T>(slab: &mut Vec<Option<T>>, slot: u32, value: T) -> Result<bool, SnapshotError> {
    let index = usize::try_from(slot).map_err(|_| SnapshotError::AllocationFailed)?;
    let len = index
        .checked_add(1)
        .ok_or(SnapshotError::AllocationFailed)?;
    if len > slab.len() {
        slab.try_reserve(len - slab.len())
            .map_err(|_| SnapshotError::AllocationFailed)?;
        slab.resize_with(len, || None);
    }
    if slab[index].is_some() {
        return Ok(false);
    }
    slab[index] = Some(value);
    Ok(true)
}

fn clear<T>(slab: &mut Vec<Option<T>>, slot: u32) {
    if let Some(entry) = slab.get_mut(slot as usize) {
        *entry = None;
        while slab.last().is_some_and(Option::is_none) {
            slab.pop();
        }
    }
}

impl MidpObjectArena {
    pub(super) const EMPTY: Self = Self {
        images: Vec::new(),
        displays: Vec::new(),
        forms: Vec::new(),
        players: Vec::new(),
        record_stores: Vec::new(),
        graphics: Vec::new(),
        fonts: Vec::new(),
    };

    pub(in crate::execution) fn new() -> Self {
        Self::default()
    }

    pub(in crate::execution) fn insert_display(&mut self, value: DisplayProfile) -> u32 {
        insert(&mut self.displays, value)
    }

    pub(in crate::execution) fn display(&self, slot: u32) -> Option<&DisplayProfile> {
        get(&self.displays, slot)
    }

    pub(in crate::execution) fn place_display(
        &mut self,
        slot: u32,
        value: DisplayProfile,
    ) -> Result<bool, SnapshotError> {
        place(&mut self.displays, slot, value)
    }

    pub(in crate::execution) fn displays(&self) -> &[Option<DisplayProfile>] {
        &self.displays
    }

    pub(in crate::execution) fn insert_record_store(&mut self, value: RecordStoreProfile) -> u32 {
        insert(&mut self.record_stores, value)
    }

    pub(in crate::execution) fn record_store(&self, slot: u32) -> Option<&RecordStoreProfile> {
        get(&self.record_stores, slot)
    }

    pub(in crate::execution) fn record_store_mut(
        &mut self,
        slot: u32,
    ) -> Option<&mut RecordStoreProfile> {
        get_mut(&mut self.record_stores, slot)
    }

    pub(in crate::execution) fn place_record_store(
        &mut self,
        slot: u32,
        value: RecordStoreProfile,
    ) -> Result<bool, SnapshotError> {
        place(&mut self.record_stores, slot, value)
    }

    pub(in crate::execution) fn record_stores(&self) -> &[Option<RecordStoreProfile>] {
        &self.record_stores
    }

    pub(in crate::execution) fn insert_font(&mut self, value: FontSpec) -> u32 {
        insert(&mut self.fonts, value)
    }

    pub(in crate::execution) fn font(&self, slot: u32) -> Option<&FontSpec> {
        get(&self.fonts, slot)
    }

    pub(in crate::execution) fn place_font(
        &mut self,
        slot: u32,
        value: FontSpec,
    ) -> Result<bool, SnapshotError> {
        place(&mut self.fonts, slot, value)
    }

    pub(in crate::execution) fn fonts(&self) -> &[Option<FontSpec>] {
        &self.fonts
    }

    pub(in crate::execution) fn insert_image(&mut self, value: RasterImage) -> u32 {
        insert(&mut self.images, value)
    }

    pub(in crate::execution) fn image(&self, slot: u32) -> Option<&RasterImage> {
        get(&self.images, slot)
    }

    pub(in crate::execution) fn image_mut(&mut self, slot: u32) -> Option<&mut RasterImage> {
        get_mut(&mut self.images, slot)
    }

    pub(in crate::execution) fn place_image(
        &mut self,
        slot: u32,
        value: RasterImage,
    ) -> Result<bool, SnapshotError> {
        place(&mut self.images, slot, value)
    }

    pub(in crate::execution) fn images(&self) -> &[Option<RasterImage>] {
        &self.images
    }

    pub(in crate::execution) fn insert_form(&mut self, value: FormState) -> u32 {
        insert(&mut self.forms, value)
    }

    pub(in crate::execution) fn form(&self, slot: u32) -> Option<&FormState> {
        get(&self.forms, slot)
    }

    pub(in crate::execution) fn form_mut(&mut self, slot: u32) -> Option<&mut FormState> {
        get_mut(&mut self.forms, slot)
    }

    pub(in crate::execution) fn place_form(
        &mut self,
        slot: u32,
        value: FormState,
    ) -> Result<bool, SnapshotError> {
        place(&mut self.forms, slot, value)
    }

    pub(in crate::execution) fn forms(&self) -> &[Option<FormState>] {
        &self.forms
    }

    pub(in crate::execution) fn insert_player(&mut self, value: Player) -> u32 {
        insert(&mut self.players, value)
    }

    pub(in crate::execution) fn player(&self, slot: u32) -> Option<&Player> {
        get(&self.players, slot)
    }

    pub(in crate::execution) fn player_mut(&mut self, slot: u32) -> Option<&mut Player> {
        get_mut(&mut self.players, slot)
    }

    pub(in crate::execution) fn place_player(
        &mut self,
        slot: u32,
        value: Player,
    ) -> Result<bool, SnapshotError> {
        place(&mut self.players, slot, value)
    }

    pub(in crate::execution) fn players(&self) -> &[Option<Player>] {
        &self.players
    }

    pub(in crate::execution) fn insert_graphics(&mut self, value: GraphicsProfile) -> u32 {
        insert(&mut self.graphics, value)
    }

    pub(in crate::execution) fn graphics(&self, slot: u32) -> Option<&GraphicsProfile> {
        get(&self.graphics, slot)
    }

    pub(in crate::execution) fn graphics_mut(&mut self, slot: u32) -> Option<&mut GraphicsProfile> {
        get_mut(&mut self.graphics, slot)
    }

    pub(in crate::execution) fn place_graphics(
        &mut self,
        slot: u32,
        value: GraphicsProfile,
    ) -> Result<bool, SnapshotError> {
        place(&mut self.graphics, slot, value)
    }

    pub(in crate::execution) fn graphics_slab(&self) -> &[Option<GraphicsProfile>] {
        &self.graphics
    }

    /// Split borrow of a graphics state and its target image for binding.
    pub(in crate::execution) fn bind_graphics_and_image_mut(
        &mut self,
        graphics_slot: u32,
        image_slot: u32,
    ) -> Option<(&mut GraphicsState, &mut RasterImage)> {
        let graphics = self.graphics.get_mut(graphics_slot as usize)?.as_mut()?;
        let image = self.images.get_mut(image_slot as usize)?.as_mut()?;
        Some((&mut graphics.state, image))
    }

    /// Split borrow of a graphics state and a (different) source image.
    pub(in crate::execution) fn bind_graphics_state_and_image(
        &mut self,
        graphics_slot: u32,
        image_slot: u32,
    ) -> Option<(&mut GraphicsState, &RasterImage)> {
        let graphics = self.graphics.get_mut(graphics_slot as usize)?.as_mut()?;
        let image = self.images.get(image_slot as usize)?.as_ref()?;
        Some((&mut graphics.state, image))
    }

    /// Split borrow of a mutable destination image and immutable source.
    pub(in crate::execution) fn image_mut_and_ref(
        &mut self,
        dst_slot: u32,
        src_slot: u32,
    ) -> Option<(&mut RasterImage, &RasterImage)> {
        let images = self.images.as_mut_slice();
        let [dst, src] = images
            .get_disjoint_mut([dst_slot as usize, src_slot as usize])
            .ok()?;
        Some((dst.as_mut()?, src.as_ref()?))
    }

    /// Split borrow for a non-self draw: graphics state, mutable target
    /// image, and immutable source image (distinct slots).
    pub(in crate::execution) fn bind_draw_target(
        &mut self,
        graphics_slot: u32,
        target_slot: u32,
        source_slot: u32,
    ) -> Option<(&mut GraphicsState, &mut RasterImage, &RasterImage)> {
        let graphics = self.graphics.get_mut(graphics_slot as usize)?.as_mut()?;
        let images = self.images.as_mut_slice();
        let [target, source] = images
            .get_disjoint_mut([target_slot as usize, source_slot as usize])
            .ok()?;
        Some((&mut graphics.state, target.as_mut()?, source.as_ref()?))
    }

    /// Drops the payload at `(tag, slot)` when a heap record is reclaimed.
    /// Unknown tags and empty slots are ignored so sweep stays total.
    pub(in crate::execution) fn reclaim(&mut self, tag: u16, slot: u32) {
        match tag {
            TAG_IMAGE => clear(&mut self.images, slot),
            TAG_DISPLAY => clear(&mut self.displays, slot),
            TAG_FORM => clear(&mut self.forms, slot),
            TAG_PLAYER => clear(&mut self.players, slot),
            TAG_RECORD_STORE => clear(&mut self.record_stores, slot),
            TAG_GRAPHICS => clear(&mut self.graphics, slot),
            TAG_FONT => clear(&mut self.fonts, slot),
            _ => {}
        }
    }

    /// Heap-accounted bytes for one payload. Only image payloads contribute
    /// (matching the previous `ObjectRecord::image_bytes` accounting); all
    /// other profile payloads account for zero image bytes.
    pub(in crate::execution) fn memory_bytes(&self, tag: u16, slot: u32) -> usize {
        match tag {
            TAG_IMAGE => self
                .image(slot)
                .map_or(0, |image| image.surface().pixels().len() * 4),
            _ => 0,
        }
    }

    /// Visits the heap edges owned by one payload.
    pub(in crate::execution) fn trace_roots(
        &self,
        tag: u16,
        slot: u32,
        mark: &mut dyn FnMut(ObjectId) -> Result<(), ExecutionError>,
    ) -> Result<(), ExecutionError> {
        match tag {
            TAG_DISPLAY => {
                if let Some(display) = self.display(slot) {
                    mark(display.midlet)?;
                }
            }
            TAG_FORM => {
                if let Some(form) = self.form(slot) {
                    for value in &form.fields {
                        match value {
                            Value::Object(id) | Value::UninitializedObject(id) => mark(*id)?,
                            _ => {}
                        }
                    }
                    for id in form.object_edges() {
                        mark(id)?;
                    }
                }
            }
            TAG_PLAYER => {
                if let Some(player) = self.player(slot) {
                    for id in player_references(player) {
                        mark(id)?;
                    }
                }
            }
            TAG_RECORD_STORE => {
                if let Some(store) = self.record_store(slot) {
                    for &id in &store.listeners {
                        mark(id)?;
                    }
                }
            }
            TAG_GRAPHICS => {
                if let Some(graphics) = self.graphics(slot) {
                    match graphics.target {
                        GraphicsTarget::Image(image) => mark(image)?,
                        GraphicsTarget::Screen { canvas, .. } => mark(canvas)?,
                    }
                    if let Some(font) = graphics.font {
                        mark(font)?;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// Extracts the `(tag, slot)` of a profile-backed record body, if any.
pub(in crate::execution) fn profile_handle(body: &ObjectBody) -> Option<(u16, u32)> {
    match body {
        ObjectBody::ProfileHandle { tag, slot } => Some((*tag, *slot)),
        _ => None,
    }
}

fn handle_slot(
    objects: &crate::execution::vm::heap::ObjectHeap,
    id: ObjectId,
    tag: u16,
) -> Option<u32> {
    match heap_object(objects, id)?.body {
        ObjectBody::ProfileHandle { tag: found, slot } if found == tag => Some(slot),
        _ => None,
    }
}

impl IntMachine {
    pub(in crate::execution) fn profile_display(&self, id: ObjectId) -> Option<&DisplayProfile> {
        let slot = handle_slot(&self.objects, id, TAG_DISPLAY)?;
        self.profile.arena().display(slot)
    }

    pub(in crate::execution) fn profile_record_store(
        &self,
        id: ObjectId,
    ) -> Option<&RecordStoreProfile> {
        let slot = handle_slot(&self.objects, id, TAG_RECORD_STORE)?;
        self.profile.arena().record_store(slot)
    }

    pub(in crate::execution) fn profile_record_store_mut(
        &mut self,
        id: ObjectId,
    ) -> Option<&mut RecordStoreProfile> {
        let slot = handle_slot(&self.objects, id, TAG_RECORD_STORE)?;
        self.profile.arena_mut().ok()?.record_store_mut(slot)
    }

    pub(in crate::execution) fn profile_image(&self, id: ObjectId) -> Option<&RasterImage> {
        let slot = handle_slot(&self.objects, id, TAG_IMAGE)?;
        self.profile.arena().image(slot)
    }

    pub(in crate::execution) fn profile_player(&self, id: ObjectId) -> Option<&Player> {
        let slot = handle_slot(&self.objects, id, TAG_PLAYER)?;
        self.profile.arena().player(slot)
    }

    pub(in crate::execution) fn profile_player_mut(&mut self, id: ObjectId) -> Option<&mut Player> {
        let slot = handle_slot(&self.objects, id, TAG_PLAYER)?;
        self.profile.arena_mut().ok()?.player_mut(slot)
    }

    pub(in crate::execution) fn profile_graphics(&self, id: ObjectId) -> Option<&GraphicsProfile> {
        let slot = handle_slot(&self.objects, id, TAG_GRAPHICS)?;
        self.profile.arena().graphics(slot)
    }

    pub(in crate::execution) fn profile_graphics_mut(
        &mut self,
        id: ObjectId,
    ) -> Option<&mut GraphicsProfile> {
        let slot = handle_slot(&self.objects, id, TAG_GRAPHICS)?;
        self.profile.arena_mut().ok()?.graphics_mut(slot)
    }

    /// Instance fields of either a plain instance or a Form-backed object
    /// (whose fields live in the arena form payload).
    pub(in crate::execution) fn profile_instance_fields(&self, id: ObjectId) -> Option<&[Value]> {
        let record = heap_object(&self.objects, id)?;
        match &record.body {
            ObjectBody::Instance(fields) => Some(fields),
            ObjectBody::ProfileHandle {
                tag: TAG_FORM,
                slot,
            } => self
                .profile
                .arena()
                .form(*slot)
                .map(|form| form.fields.as_slice()),
            _ => None,
        }
    }

    pub(in crate::execution) fn profile_instance_fields_mut(
        &mut self,
        id: ObjectId,
    ) -> Option<&mut [Value]> {
        let form_slot = match heap_object(&self.objects, id)?.body {
            ObjectBody::ProfileHandle {
                tag: TAG_FORM,
                slot,
            } => Some(slot),
            ObjectBody::Instance(_) => None,
            _ => return None,
        };
        if let Some(slot) = form_slot {
            return self
                .profile
                .arena_mut()
                .ok()?
                .form_mut(slot)
                .map(|form| form.fields.as_mut_slice());
        }
        match &mut heap_object_mut(&mut self.objects, id)?.body {
            ObjectBody::Instance(fields) => Some(fields.as_mut_slice()),
            _ => None,
        }
    }
}
