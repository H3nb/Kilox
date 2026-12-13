// SPDX-License-Identifier: GPL-3.0-only
//! Deterministic arena for profile (MIDP) object payloads.
//!
//! Guest objects whose payload belongs to the MIDP profile are stored in
//! typed slabs here instead of `ObjectBody`; the heap record carries only
//! `ObjectBody::ProfileHandle { tag, slot }`. Allocation tracks the
//! lowest free slot (then appends), so slot assignment is deterministic
//! and survives snapshot/fork without any hash-map iteration. Slabs are
//! held by `IntMachine` for now and move behind the profile trait in L3.4.

use crate::graphics::image::RasterImage;
use crate::graphics::GraphicsState;
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::midp_media::{player_references, Player};
use crate::profile::midp_ui::font::FontSpec;
use crate::profile::midp_ui::form::FormState;
use crate::profile::vm::{
    heap_object, ExecutionError, GraphicsTarget, IntMachine, ObjectBody, ObjectId, Value,
};
use crate::snapshot::SnapshotError;

pub(crate) const TAG_IMAGE: u16 = 1;
pub(crate) const TAG_DISPLAY: u16 = 2;
pub(crate) const TAG_FORM: u16 = 3;
pub(crate) const TAG_PLAYER: u16 = 4;
pub(crate) const TAG_RECORD_STORE: u16 = 5;
pub(crate) const TAG_GRAPHICS: u16 = 6;
pub(crate) const TAG_FONT: u16 = 7;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DisplayProfile {
    pub(crate) midlet: ObjectId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RecordStoreProfile {
    pub(crate) name: String,
    pub(crate) opens: u32,
    pub(crate) listeners: Vec<ObjectId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GraphicsProfile {
    pub(crate) target: GraphicsTarget,
    pub(crate) state: GraphicsState,
    pub(crate) font: Option<ObjectId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct MidpObjectArena {
    images: Slab<RasterImage>,
    displays: Slab<DisplayProfile>,
    forms: Slab<FormState>,
    players: Slab<Player>,
    record_stores: Slab<RecordStoreProfile>,
    graphics: Slab<GraphicsProfile>,
    fonts: Slab<FontSpec>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Slab<T> {
    slots: Vec<Option<T>>,
    // First hole, or slots.len() for a dense slab. Rebuilt by place during restore.
    first_free: usize,
}

impl<T> Default for Slab<T> {
    fn default() -> Self {
        Self::EMPTY
    }
}

impl<T> Slab<T> {
    const EMPTY: Self = Self {
        slots: Vec::new(),
        first_free: 0,
    };

    fn insert(&mut self, value: T) -> u32 {
        let slot = self.first_free;
        if slot == self.slots.len() {
            self.slots.push(Some(value));
            self.first_free += 1;
        } else {
            self.fill(slot, value);
        }
        slot as u32
    }

    fn fill(&mut self, index: usize, value: T) {
        self.slots[index] = Some(value);
        if self.first_free == index {
            while self.slots.get(self.first_free).is_some_and(Option::is_some) {
                self.first_free += 1;
            }
        }
    }

    fn get(&self, slot: u32) -> Option<&T> {
        self.slots.get(slot as usize)?.as_ref()
    }
    fn get_mut(&mut self, slot: u32) -> Option<&mut T> {
        self.slots.get_mut(slot as usize)?.as_mut()
    }

    fn place(&mut self, slot: u32, value: T) -> Result<bool, SnapshotError> {
        let index = usize::try_from(slot).map_err(|_| SnapshotError::AllocationFailed)?;
        let len = index
            .checked_add(1)
            .ok_or(SnapshotError::AllocationFailed)?;
        if len > self.slots.len() {
            self.slots
                .try_reserve(len - self.slots.len())
                .map_err(|_| SnapshotError::AllocationFailed)?;
            self.slots.resize_with(len, || None);
        }
        if self.slots[index].is_some() {
            return Ok(false);
        }
        self.fill(index, value);
        Ok(true)
    }

    fn clear(&mut self, slot: u32) {
        let index = slot as usize;
        if let Some(entry) = self.slots.get_mut(index) {
            *entry = None;
            while self.slots.last().is_some_and(Option::is_none) {
                self.slots.pop();
            }
            self.first_free = self.first_free.min(index).min(self.slots.len());
        }
    }
}

impl MidpObjectArena {
    pub(super) const EMPTY: Self = Self {
        images: Slab::EMPTY,
        displays: Slab::EMPTY,
        forms: Slab::EMPTY,
        players: Slab::EMPTY,
        record_stores: Slab::EMPTY,
        graphics: Slab::EMPTY,
        fonts: Slab::EMPTY,
    };

    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn insert_display(&mut self, value: DisplayProfile) -> u32 {
        self.displays.insert(value)
    }

    pub(crate) fn display(&self, slot: u32) -> Option<&DisplayProfile> {
        self.displays.get(slot)
    }

    pub(crate) fn place_display(
        &mut self,
        slot: u32,
        value: DisplayProfile,
    ) -> Result<bool, SnapshotError> {
        self.displays.place(slot, value)
    }

    pub(crate) fn displays(&self) -> &[Option<DisplayProfile>] {
        &self.displays.slots
    }

    pub(crate) fn insert_record_store(&mut self, value: RecordStoreProfile) -> u32 {
        self.record_stores.insert(value)
    }

    pub(crate) fn record_store(&self, slot: u32) -> Option<&RecordStoreProfile> {
        self.record_stores.get(slot)
    }

    pub(crate) fn record_store_mut(&mut self, slot: u32) -> Option<&mut RecordStoreProfile> {
        self.record_stores.get_mut(slot)
    }

    pub(crate) fn place_record_store(
        &mut self,
        slot: u32,
        value: RecordStoreProfile,
    ) -> Result<bool, SnapshotError> {
        self.record_stores.place(slot, value)
    }

    pub(crate) fn record_stores(&self) -> &[Option<RecordStoreProfile>] {
        &self.record_stores.slots
    }

    pub(crate) fn insert_font(&mut self, value: FontSpec) -> u32 {
        self.fonts.insert(value)
    }

    pub(crate) fn font(&self, slot: u32) -> Option<&FontSpec> {
        self.fonts.get(slot)
    }

    pub(crate) fn place_font(&mut self, slot: u32, value: FontSpec) -> Result<bool, SnapshotError> {
        self.fonts.place(slot, value)
    }

    pub(crate) fn fonts(&self) -> &[Option<FontSpec>] {
        &self.fonts.slots
    }

    pub(crate) fn insert_image(&mut self, value: RasterImage) -> u32 {
        self.images.insert(value)
    }

    pub(crate) fn image(&self, slot: u32) -> Option<&RasterImage> {
        self.images.get(slot)
    }

    pub(crate) fn image_mut(&mut self, slot: u32) -> Option<&mut RasterImage> {
        self.images.get_mut(slot)
    }

    pub(crate) fn place_image(
        &mut self,
        slot: u32,
        value: RasterImage,
    ) -> Result<bool, SnapshotError> {
        self.images.place(slot, value)
    }

    pub(crate) fn images(&self) -> &[Option<RasterImage>] {
        &self.images.slots
    }

    pub(crate) fn insert_form(&mut self, value: FormState) -> u32 {
        self.forms.insert(value)
    }

    pub(crate) fn form(&self, slot: u32) -> Option<&FormState> {
        self.forms.get(slot)
    }

    pub(crate) fn form_mut(&mut self, slot: u32) -> Option<&mut FormState> {
        self.forms.get_mut(slot)
    }

    pub(crate) fn place_form(
        &mut self,
        slot: u32,
        value: FormState,
    ) -> Result<bool, SnapshotError> {
        self.forms.place(slot, value)
    }

    pub(crate) fn forms(&self) -> &[Option<FormState>] {
        &self.forms.slots
    }

    pub(crate) fn insert_player(&mut self, value: Player) -> u32 {
        self.players.insert(value)
    }

    pub(crate) fn player(&self, slot: u32) -> Option<&Player> {
        self.players.get(slot)
    }

    pub(crate) fn player_mut(&mut self, slot: u32) -> Option<&mut Player> {
        self.players.get_mut(slot)
    }

    pub(crate) fn place_player(&mut self, slot: u32, value: Player) -> Result<bool, SnapshotError> {
        self.players.place(slot, value)
    }

    pub(crate) fn players(&self) -> &[Option<Player>] {
        &self.players.slots
    }

    pub(crate) fn insert_graphics(&mut self, value: GraphicsProfile) -> u32 {
        self.graphics.insert(value)
    }

    pub(crate) fn graphics(&self, slot: u32) -> Option<&GraphicsProfile> {
        self.graphics.get(slot)
    }

    pub(crate) fn graphics_mut(&mut self, slot: u32) -> Option<&mut GraphicsProfile> {
        self.graphics.get_mut(slot)
    }

    pub(crate) fn place_graphics(
        &mut self,
        slot: u32,
        value: GraphicsProfile,
    ) -> Result<bool, SnapshotError> {
        self.graphics.place(slot, value)
    }

    pub(crate) fn graphics_slab(&self) -> &[Option<GraphicsProfile>] {
        &self.graphics.slots
    }

    /// Split borrow of a graphics state and its target image for binding.
    pub(crate) fn bind_graphics_and_image_mut(
        &mut self,
        graphics_slot: u32,
        image_slot: u32,
    ) -> Option<(&mut GraphicsState, &mut RasterImage)> {
        let graphics = self.graphics.get_mut(graphics_slot)?;
        let image = self.images.get_mut(image_slot)?;
        Some((&mut graphics.state, image))
    }

    /// Split borrow of a graphics state and a (different) source image.
    pub(crate) fn bind_graphics_state_and_image(
        &mut self,
        graphics_slot: u32,
        image_slot: u32,
    ) -> Option<(&mut GraphicsState, &RasterImage)> {
        let graphics = self.graphics.get_mut(graphics_slot)?;
        let image = self.images.get(image_slot)?;
        Some((&mut graphics.state, image))
    }

    /// Split borrow of a mutable destination image and immutable source.
    pub(crate) fn image_mut_and_ref(
        &mut self,
        dst_slot: u32,
        src_slot: u32,
    ) -> Option<(&mut RasterImage, &RasterImage)> {
        let images = self.images.slots.as_mut_slice();
        let [dst, src] = images
            .get_disjoint_mut([dst_slot as usize, src_slot as usize])
            .ok()?;
        Some((dst.as_mut()?, src.as_ref()?))
    }

    /// Split borrow for a non-self draw: graphics state, mutable target
    /// image, and immutable source image (distinct slots).
    pub(crate) fn bind_draw_target(
        &mut self,
        graphics_slot: u32,
        target_slot: u32,
        source_slot: u32,
    ) -> Option<(&mut GraphicsState, &mut RasterImage, &RasterImage)> {
        let graphics = self.graphics.get_mut(graphics_slot)?;
        let images = self.images.slots.as_mut_slice();
        let [target, source] = images
            .get_disjoint_mut([target_slot as usize, source_slot as usize])
            .ok()?;
        Some((&mut graphics.state, target.as_mut()?, source.as_ref()?))
    }

    /// Drops the payload at `(tag, slot)` when a heap record is reclaimed.
    /// Unknown tags and empty slots are ignored so sweep stays total.
    pub(crate) fn reclaim(&mut self, tag: u16, slot: u32) {
        match tag {
            TAG_IMAGE => self.images.clear(slot),
            TAG_DISPLAY => self.displays.clear(slot),
            TAG_FORM => self.forms.clear(slot),
            TAG_PLAYER => self.players.clear(slot),
            TAG_RECORD_STORE => self.record_stores.clear(slot),
            TAG_GRAPHICS => self.graphics.clear(slot),
            TAG_FONT => self.fonts.clear(slot),
            _ => {}
        }
    }

    /// Heap-accounted bytes for one payload. Only image payloads contribute
    /// (matching the previous `ObjectRecord::image_bytes` accounting); all
    /// other profile payloads account for zero image bytes.
    pub(crate) fn memory_bytes(&self, tag: u16, slot: u32) -> usize {
        match tag {
            TAG_IMAGE => self
                .image(slot)
                .map_or(0, |image| image.surface().pixels().len() * 4),
            _ => 0,
        }
    }

    /// Visits the heap edges owned by one payload.
    pub(crate) fn trace_roots(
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

fn handle_slot(
    objects: &crate::profile::vm::heap::ObjectHeap,
    id: ObjectId,
    tag: u16,
) -> Option<u32> {
    match heap_object(objects, id)?.body {
        ObjectBody::ProfileHandle { tag: found, slot } if found == tag => Some(slot),
        _ => None,
    }
}

pub(crate) trait ProfileObjectsExt {
    fn profile_display(&self, id: ObjectId) -> Option<&DisplayProfile>;
    fn profile_record_store(&self, id: ObjectId) -> Option<&RecordStoreProfile>;
    fn profile_record_store_mut(&mut self, id: ObjectId) -> Option<&mut RecordStoreProfile>;
    fn profile_image(&self, id: ObjectId) -> Option<&RasterImage>;
    fn profile_player(&self, id: ObjectId) -> Option<&Player>;
    fn profile_player_mut(&mut self, id: ObjectId) -> Option<&mut Player>;
    fn profile_graphics(&self, id: ObjectId) -> Option<&GraphicsProfile>;
    fn profile_graphics_mut(&mut self, id: ObjectId) -> Option<&mut GraphicsProfile>;
}

impl ProfileObjectsExt for IntMachine {
    fn profile_display(&self, id: ObjectId) -> Option<&DisplayProfile> {
        let slot = handle_slot(&self.objects, id, TAG_DISPLAY)?;
        self.profile.arena().display(slot)
    }
    fn profile_record_store(&self, id: ObjectId) -> Option<&RecordStoreProfile> {
        let slot = handle_slot(&self.objects, id, TAG_RECORD_STORE)?;
        self.profile.arena().record_store(slot)
    }
    fn profile_record_store_mut(&mut self, id: ObjectId) -> Option<&mut RecordStoreProfile> {
        let slot = handle_slot(&self.objects, id, TAG_RECORD_STORE)?;
        self.profile.arena_mut().ok()?.record_store_mut(slot)
    }
    fn profile_image(&self, id: ObjectId) -> Option<&RasterImage> {
        let slot = handle_slot(&self.objects, id, TAG_IMAGE)?;
        self.profile.arena().image(slot)
    }
    fn profile_player(&self, id: ObjectId) -> Option<&Player> {
        let slot = handle_slot(&self.objects, id, TAG_PLAYER)?;
        self.profile.arena().player(slot)
    }
    fn profile_player_mut(&mut self, id: ObjectId) -> Option<&mut Player> {
        let slot = handle_slot(&self.objects, id, TAG_PLAYER)?;
        self.profile.arena_mut().ok()?.player_mut(slot)
    }
    fn profile_graphics(&self, id: ObjectId) -> Option<&GraphicsProfile> {
        let slot = handle_slot(&self.objects, id, TAG_GRAPHICS)?;
        self.profile.arena().graphics(slot)
    }
    fn profile_graphics_mut(&mut self, id: ObjectId) -> Option<&mut GraphicsProfile> {
        let slot = handle_slot(&self.objects, id, TAG_GRAPHICS)?;
        self.profile.arena_mut().ok()?.graphics_mut(slot)
    }
}

#[cfg(test)]
mod tests;
