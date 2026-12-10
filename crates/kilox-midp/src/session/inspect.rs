// SPDX-License-Identifier: GPL-3.0-only
//! Host-safe heap inspection, primitive scanning, and typed primitive editing
//! forwarded through `HeadlessSession` and `MidletRuntime`.

#[allow(unused_imports)]
use crate::profile::extensions::*;
use kilox_vm::execution::{
    HeapObjectDetail, HeapObjectSummary, InspectError, InspectedValue, PrimitiveScanHit,
    PrimitiveScanQuery, PrimitiveValue, StaticFieldEntry, WatchAddress,
};

use super::{HeadlessSession, MidletRuntime};

impl HeadlessSession {
    /// Lists declared static fields and their current values in deterministic order.
    pub fn inspect_static_fields(&self, guest_only: bool) -> Vec<StaticFieldEntry> {
        self.scheduler.inspect_static_fields(guest_only)
    }

    /// Resolves a static field index by owner class, field name, and JVM descriptor.
    pub fn find_static_field_index(
        &self,
        owner_class: &str,
        name: &str,
        descriptor: &str,
    ) -> Option<usize> {
        self.scheduler
            .find_static_field_index(owner_class, name, descriptor)
    }

    /// Lists live heap objects in deterministic `ObjectId` order, capped at `max_objects`.
    pub fn inspect_heap_objects(
        &self,
        guest_only: bool,
        max_objects: usize,
    ) -> Vec<HeapObjectSummary> {
        self.scheduler.inspect_heap_objects(guest_only, max_objects)
    }

    /// Inspects a single live heap object and its fields or bounded array slice.
    pub fn inspect_object(
        &self,
        object_id: u64,
        array_offset: usize,
        array_limit: usize,
    ) -> Option<HeapObjectDetail> {
        self.scheduler
            .inspect_object(object_id, array_offset, array_limit)
    }

    /// Reads the current value at a watched static field, instance field, or array element.
    pub fn read_watch_value(&self, address: WatchAddress) -> Result<InspectedValue, InspectError> {
        self.scheduler.read_watch_value(address)
    }

    /// Safely overwrites a primitive static field, instance field, or primitive array element.
    pub fn write_primitive(
        &mut self,
        address: WatchAddress,
        value: PrimitiveValue,
    ) -> Result<(), InspectError> {
        self.scheduler.write_primitive(address, value)
    }

    /// Scans static fields, instance fields, and primitive arrays for values matching `predicate`.
    pub fn scan_primitives(
        &self,
        query: PrimitiveScanQuery,
        predicate: impl Fn(PrimitiveValue) -> bool,
    ) -> Vec<PrimitiveScanHit> {
        self.scheduler.scan_primitives(query, predicate)
    }
}

impl MidletRuntime {
    /// Lists declared static fields and their current values in deterministic order.
    pub fn inspect_static_fields(&self, guest_only: bool) -> Vec<StaticFieldEntry> {
        self.session.inspect_static_fields(guest_only)
    }

    /// Resolves a static field index by owner class, field name, and JVM descriptor.
    pub fn find_static_field_index(
        &self,
        owner_class: &str,
        name: &str,
        descriptor: &str,
    ) -> Option<usize> {
        self.session
            .find_static_field_index(owner_class, name, descriptor)
    }

    /// Lists live heap objects in deterministic `ObjectId` order, capped at `max_objects`.
    pub fn inspect_heap_objects(
        &self,
        guest_only: bool,
        max_objects: usize,
    ) -> Vec<HeapObjectSummary> {
        self.session.inspect_heap_objects(guest_only, max_objects)
    }

    /// Inspects a single live heap object and its fields or bounded array slice.
    pub fn inspect_object(
        &self,
        object_id: u64,
        array_offset: usize,
        array_limit: usize,
    ) -> Option<HeapObjectDetail> {
        self.session
            .inspect_object(object_id, array_offset, array_limit)
    }

    /// Reads the current value at a watched static field, instance field, or array element.
    pub fn read_watch_value(&self, address: WatchAddress) -> Result<InspectedValue, InspectError> {
        self.session.read_watch_value(address)
    }

    /// Safely overwrites a primitive static field, instance field, or primitive array element.
    pub fn write_primitive(
        &mut self,
        address: WatchAddress,
        value: PrimitiveValue,
    ) -> Result<(), InspectError> {
        self.session.write_primitive(address, value)
    }

    /// Scans static fields, instance fields, and primitive arrays for values matching `predicate`.
    pub fn scan_primitives(
        &self,
        query: PrimitiveScanQuery,
        predicate: impl Fn(PrimitiveValue) -> bool,
    ) -> Vec<PrimitiveScanHit> {
        self.session.scan_primitives(query, predicate)
    }
}
