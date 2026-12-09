// SPDX-License-Identifier: GPL-3.0-only
//! Deterministic arena for profile (MIDP) object payloads.
//!
//! Guest objects whose payload belongs to the MIDP profile are stored in
//! typed slabs here instead of `ObjectBody`; the heap record carries only
//! `ObjectBody::ProfileHandle { tag, slot }`. Allocation scans for the
//! lowest free slot (then appends), so slot assignment is deterministic
//! and survives snapshot/fork without any hash-map iteration. Slabs are
//! held by `IntMachine` for now and move behind the profile trait in L3.4.

use crate::execution::midp_ui::font::FontSpec;
use crate::execution::vm::{heap_object, IntMachine, ObjectBody, ObjectId};

pub(in crate::execution) const TAG_DISPLAY: u16 = 2;
pub(in crate::execution) const TAG_RECORD_STORE: u16 = 5;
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

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(in crate::execution) struct MidpObjectArena {
    displays: Vec<Option<DisplayProfile>>,
    record_stores: Vec<Option<RecordStoreProfile>>,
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

fn place<T>(slab: &mut Vec<Option<T>>, slot: u32, value: T) -> bool {
    let index = slot as usize;
    while slab.len() <= index {
        slab.push(None);
    }
    if slab[index].is_some() {
        return false;
    }
    slab[index] = Some(value);
    true
}

fn clear<T>(slab: &mut [Option<T>], slot: u32) {
    if let Some(entry) = slab.get_mut(slot as usize) {
        *entry = None;
    }
}

impl MidpObjectArena {
    pub(in crate::execution) fn new() -> Self {
        Self::default()
    }

    pub(in crate::execution) fn insert_display(&mut self, value: DisplayProfile) -> u32 {
        insert(&mut self.displays, value)
    }

    pub(in crate::execution) fn display(&self, slot: u32) -> Option<&DisplayProfile> {
        get(&self.displays, slot)
    }

    pub(in crate::execution) fn place_display(&mut self, slot: u32, value: DisplayProfile) -> bool {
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
    ) -> bool {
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

    pub(in crate::execution) fn place_font(&mut self, slot: u32, value: FontSpec) -> bool {
        place(&mut self.fonts, slot, value)
    }

    pub(in crate::execution) fn fonts(&self) -> &[Option<FontSpec>] {
        &self.fonts
    }

    /// Drops the payload at `(tag, slot)` when a heap record is reclaimed.
    /// Unknown tags and empty slots are ignored so sweep stays total.
    pub(in crate::execution) fn reclaim(&mut self, tag: u16, slot: u32) {
        match tag {
            TAG_DISPLAY => clear(&mut self.displays, slot),
            TAG_RECORD_STORE => clear(&mut self.record_stores, slot),
            TAG_FONT => clear(&mut self.fonts, slot),
            _ => {}
        }
    }

    /// Heap-accounted bytes for one payload. Only image payloads (added in
    /// L3.3b) contribute; the migrated types here account for zero bytes,
    /// matching their previous `ObjectRecord` accounting.
    pub(in crate::execution) fn memory_bytes(&self, _tag: u16, _slot: u32) -> usize {
        0
    }

    /// Marks every heap edge owned by one payload. `mark` must stay
    /// infallible for the caller; GC collects returned ids afterwards.
    pub(in crate::execution) fn trace_roots(
        &self,
        tag: u16,
        slot: u32,
        mark: &mut dyn FnMut(ObjectId),
    ) {
        match tag {
            TAG_DISPLAY => {
                if let Some(display) = self.display(slot) {
                    mark(display.midlet);
                }
            }
            TAG_RECORD_STORE => {
                if let Some(store) = self.record_store(slot) {
                    for &id in &store.listeners {
                        mark(id);
                    }
                }
            }
            _ => {}
        }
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
        self.midp_arena.display(slot)
    }

    pub(in crate::execution) fn profile_record_store(
        &self,
        id: ObjectId,
    ) -> Option<&RecordStoreProfile> {
        let slot = handle_slot(&self.objects, id, TAG_RECORD_STORE)?;
        self.midp_arena.record_store(slot)
    }

    pub(in crate::execution) fn profile_record_store_mut(
        &mut self,
        id: ObjectId,
    ) -> Option<&mut RecordStoreProfile> {
        let slot = handle_slot(&self.objects, id, TAG_RECORD_STORE)?;
        self.midp_arena.record_store_mut(slot)
    }
}
