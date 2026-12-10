// SPDX-License-Identifier: GPL-3.0-only
//! Safe, deterministic heap inspection, primitive scanning, and typed primitive
//! editing for debuggers, Heap Explorers, and TAS RAM Watch tools.
//!
//! Editing is strictly limited to primitive slots (static fields, instance
//! fields, and primitive arrays) with full type, liveness, and bounds checks;
//! object references and GC invariants can never be corrupted.

use super::SchedulerMachine;

#[path = "inspect/format.rs"]
mod format;
#[path = "inspect/heap_view.rs"]
mod heap_view;
#[path = "inspect/types.rs"]
mod types;
#[path = "inspect/watch.rs"]
mod watch;

pub use types::*;

impl SchedulerMachine {
    pub fn inspect_static_fields(&self, guest_only: bool) -> Vec<StaticFieldEntry> {
        self.engine.inspect_static_fields(guest_only)
    }

    pub fn find_static_field_index(
        &self,
        owner_class: &str,
        name: &str,
        descriptor: &str,
    ) -> Option<usize> {
        self.engine
            .find_static_field_index(owner_class, name, descriptor)
    }

    pub fn inspect_heap_objects(
        &self,
        guest_only: bool,
        max_objects: usize,
    ) -> Vec<HeapObjectSummary> {
        self.engine.inspect_heap_objects(guest_only, max_objects)
    }

    pub fn inspect_object(
        &self,
        object_id: u64,
        array_offset: usize,
        array_limit: usize,
    ) -> Option<HeapObjectDetail> {
        self.engine
            .inspect_object(object_id, array_offset, array_limit)
    }

    pub fn read_watch_value(&self, address: WatchAddress) -> Result<InspectedValue, InspectError> {
        self.engine.read_watch_value(address)
    }

    pub fn write_primitive(
        &mut self,
        address: WatchAddress,
        value: PrimitiveValue,
    ) -> Result<(), InspectError> {
        self.engine.write_primitive(address, value)
    }

    pub fn scan_primitives(
        &self,
        query: PrimitiveScanQuery,
        predicate: impl Fn(PrimitiveValue) -> bool,
    ) -> Vec<PrimitiveScanHit> {
        self.engine.scan_primitives(query, predicate)
    }
}
