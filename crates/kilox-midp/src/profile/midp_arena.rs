// SPDX-License-Identifier: GPL-3.0-only
//! Deterministic arena for profile (MIDP) object payloads.
//!
//! Guest objects whose payload belongs to the MIDP profile are stored in
//! typed slabs here instead of `ObjectBody`; the heap record carries only
//! `ObjectBody::ProfileHandle { tag, slot }`. Allocation scans for the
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

    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn insert_display(&mut self, value: DisplayProfile) -> u32 {
        insert(&mut self.displays, value)
    }

    pub(crate) fn display(&self, slot: u32) -> Option<&DisplayProfile> {
        get(&self.displays, slot)
    }

    pub(crate) fn place_display(
        &mut self,
        slot: u32,
        value: DisplayProfile,
    ) -> Result<bool, SnapshotError> {
        place(&mut self.displays, slot, value)
    }

    pub(crate) fn displays(&self) -> &[Option<DisplayProfile>] {
        &self.displays
    }

    pub(crate) fn insert_record_store(&mut self, value: RecordStoreProfile) -> u32 {
        insert(&mut self.record_stores, value)
    }

    pub(crate) fn record_store(&self, slot: u32) -> Option<&RecordStoreProfile> {
        get(&self.record_stores, slot)
    }

    pub(crate) fn record_store_mut(&mut self, slot: u32) -> Option<&mut RecordStoreProfile> {
        get_mut(&mut self.record_stores, slot)
    }

    pub(crate) fn place_record_store(
        &mut self,
        slot: u32,
        value: RecordStoreProfile,
    ) -> Result<bool, SnapshotError> {
        place(&mut self.record_stores, slot, value)
    }

    pub(crate) fn record_stores(&self) -> &[Option<RecordStoreProfile>] {
        &self.record_stores
    }

    pub(crate) fn insert_font(&mut self, value: FontSpec) -> u32 {
        insert(&mut self.fonts, value)
    }

    pub(crate) fn font(&self, slot: u32) -> Option<&FontSpec> {
        get(&self.fonts, slot)
    }

    pub(crate) fn place_font(&mut self, slot: u32, value: FontSpec) -> Result<bool, SnapshotError> {
        place(&mut self.fonts, slot, value)
    }

    pub(crate) fn fonts(&self) -> &[Option<FontSpec>] {
        &self.fonts
    }

    pub(crate) fn insert_image(&mut self, value: RasterImage) -> u32 {
        insert(&mut self.images, value)
    }

    pub(crate) fn image(&self, slot: u32) -> Option<&RasterImage> {
        get(&self.images, slot)
    }

    pub(crate) fn image_mut(&mut self, slot: u32) -> Option<&mut RasterImage> {
        get_mut(&mut self.images, slot)
    }

    pub(crate) fn place_image(
        &mut self,
        slot: u32,
        value: RasterImage,
    ) -> Result<bool, SnapshotError> {
        place(&mut self.images, slot, value)
    }

    pub(crate) fn images(&self) -> &[Option<RasterImage>] {
        &self.images
    }

    pub(crate) fn insert_form(&mut self, value: FormState) -> u32 {
        insert(&mut self.forms, value)
    }

    pub(crate) fn form(&self, slot: u32) -> Option<&FormState> {
        get(&self.forms, slot)
    }

    pub(crate) fn form_mut(&mut self, slot: u32) -> Option<&mut FormState> {
        get_mut(&mut self.forms, slot)
    }

    pub(crate) fn place_form(
        &mut self,
        slot: u32,
        value: FormState,
    ) -> Result<bool, SnapshotError> {
        place(&mut self.forms, slot, value)
    }

    pub(crate) fn forms(&self) -> &[Option<FormState>] {
        &self.forms
    }

    pub(crate) fn insert_player(&mut self, value: Player) -> u32 {
        insert(&mut self.players, value)
    }

    pub(crate) fn player(&self, slot: u32) -> Option<&Player> {
        get(&self.players, slot)
    }

    pub(crate) fn player_mut(&mut self, slot: u32) -> Option<&mut Player> {
        get_mut(&mut self.players, slot)
    }

    pub(crate) fn place_player(&mut self, slot: u32, value: Player) -> Result<bool, SnapshotError> {
        place(&mut self.players, slot, value)
    }

    pub(crate) fn players(&self) -> &[Option<Player>] {
        &self.players
    }

    pub(crate) fn insert_graphics(&mut self, value: GraphicsProfile) -> u32 {
        insert(&mut self.graphics, value)
    }

    pub(crate) fn graphics(&self, slot: u32) -> Option<&GraphicsProfile> {
        get(&self.graphics, slot)
    }

    pub(crate) fn graphics_mut(&mut self, slot: u32) -> Option<&mut GraphicsProfile> {
        get_mut(&mut self.graphics, slot)
    }

    pub(crate) fn place_graphics(
        &mut self,
        slot: u32,
        value: GraphicsProfile,
    ) -> Result<bool, SnapshotError> {
        place(&mut self.graphics, slot, value)
    }

    pub(crate) fn graphics_slab(&self) -> &[Option<GraphicsProfile>] {
        &self.graphics
    }

    /// Split borrow of a graphics state and its target image for binding.
    pub(crate) fn bind_graphics_and_image_mut(
        &mut self,
        graphics_slot: u32,
        image_slot: u32,
    ) -> Option<(&mut GraphicsState, &mut RasterImage)> {
        let graphics = self.graphics.get_mut(graphics_slot as usize)?.as_mut()?;
        let image = self.images.get_mut(image_slot as usize)?.as_mut()?;
        Some((&mut graphics.state, image))
    }

    /// Split borrow of a graphics state and a (different) source image.
    pub(crate) fn bind_graphics_state_and_image(
        &mut self,
        graphics_slot: u32,
        image_slot: u32,
    ) -> Option<(&mut GraphicsState, &RasterImage)> {
        let graphics = self.graphics.get_mut(graphics_slot as usize)?.as_mut()?;
        let image = self.images.get(image_slot as usize)?.as_ref()?;
        Some((&mut graphics.state, image))
    }

    /// Split borrow of a mutable destination image and immutable source.
    pub(crate) fn image_mut_and_ref(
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
    pub(crate) fn bind_draw_target(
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
    pub(crate) fn reclaim(&mut self, tag: u16, slot: u32) {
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
