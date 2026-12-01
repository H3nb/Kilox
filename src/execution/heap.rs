// SPDX-License-Identifier: GPL-3.0-only
//! O(1)-indexed deterministic heap storage for VM `ObjectRecord`s.
//!
//! Records remain stored densely in monotonic `ObjectId` order (preserving
//! deterministic iteration, monitor slot alignment, and checkpoint wire
//! compatibility). Before the first GC compaction, `records[id - 1]` provides
//! direct O(1) indexing with zero auxiliary memory. Once compaction introduces
//! gaps, a deterministic power-of-2 Fibonacci open-addressed table keeps every
//! `ObjectId -> usize` lookup strictly O(1) with load factor <= 50%.

use std::ops::{Deref, DerefMut};

use super::{ObjectId, ObjectRecord};

const FIB_HASH_64: u64 = 0x9e37_79b9_7f4a_7c15;
const MIN_INDEX_CAPACITY: usize = 16;

#[inline(always)]
fn hash_slot(id: u64, shift: u32) -> usize {
    (id.wrapping_mul(FIB_HASH_64) >> shift) as usize
}

/// Read-only object-index lookup abstraction allowing hot paths with
/// `&ObjectHeap` to run in O(1) while cold raw-slice helpers keep compiling.
pub(super) trait ObjectLookup {
    fn find_index(&self, id: ObjectId) -> Option<usize>;
    fn as_records(&self) -> &[ObjectRecord];
}

pub(super) trait ObjectLookupMut: ObjectLookup {
    fn as_records_mut(&mut self) -> &mut [ObjectRecord];
}

impl ObjectLookup for [ObjectRecord] {
    #[inline]
    fn find_index(&self, id: ObjectId) -> Option<usize> {
        if id.0 == 0 {
            return None;
        }
        if let Ok(direct) = usize::try_from(id.0 - 1) {
            if self.get(direct).is_some_and(|object| object.id == id) {
                return Some(direct);
            }
        }
        self.binary_search_by_key(&id.0, |object| object.id.0).ok()
    }

    #[inline(always)]
    fn as_records(&self) -> &[ObjectRecord] {
        self
    }
}

impl ObjectLookupMut for [ObjectRecord] {
    #[inline(always)]
    fn as_records_mut(&mut self) -> &mut [ObjectRecord] {
        self
    }
}

impl ObjectLookup for Vec<ObjectRecord> {
    #[inline]
    fn find_index(&self, id: ObjectId) -> Option<usize> {
        self.as_slice().find_index(id)
    }

    #[inline(always)]
    fn as_records(&self) -> &[ObjectRecord] {
        self.as_slice()
    }
}

impl ObjectLookupMut for Vec<ObjectRecord> {
    #[inline(always)]
    fn as_records_mut(&mut self) -> &mut [ObjectRecord] {
        self.as_mut_slice()
    }
}

#[derive(Debug, Clone)]
pub(super) struct ObjectHeap {
    records: Vec<ObjectRecord>,
    /// Power-of-2 open-addressed table storing `index + 1` (`0` = empty slot).
    /// Empty while `records` is densely aligned (`records[i].id.0 == i + 1`).
    index: Vec<u32>,
    shift: u32,
}

impl Default for ObjectHeap {
    fn default() -> Self {
        Self::new()
    }
}

impl PartialEq for ObjectHeap {
    fn eq(&self, other: &Self) -> bool {
        self.records == other.records
    }
}

impl Eq for ObjectHeap {}

impl Deref for ObjectHeap {
    type Target = [ObjectRecord];

    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.records
    }
}

impl DerefMut for ObjectHeap {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.records
    }
}

impl ObjectLookup for ObjectHeap {
    #[inline(always)]
    fn find_index(&self, id: ObjectId) -> Option<usize> {
        self.index_of(id)
    }

    #[inline(always)]
    fn as_records(&self) -> &[ObjectRecord] {
        &self.records
    }
}

impl ObjectLookupMut for ObjectHeap {
    #[inline(always)]
    fn as_records_mut(&mut self) -> &mut [ObjectRecord] {
        &mut self.records
    }
}

impl<'a> IntoIterator for &'a ObjectHeap {
    type Item = &'a ObjectRecord;
    type IntoIter = std::slice::Iter<'a, ObjectRecord>;

    fn into_iter(self) -> Self::IntoIter {
        self.records.iter()
    }
}

impl<'a> IntoIterator for &'a mut ObjectHeap {
    type Item = &'a mut ObjectRecord;
    type IntoIter = std::slice::IterMut<'a, ObjectRecord>;

    fn into_iter(self) -> Self::IntoIter {
        self.records.iter_mut()
    }
}

impl FromIterator<ObjectRecord> for ObjectHeap {
    fn from_iter<T: IntoIterator<Item = ObjectRecord>>(iter: T) -> Self {
        Self::from_vec(iter.into_iter().collect())
    }
}

impl ObjectHeap {
    pub(super) fn new() -> Self {
        Self {
            records: Vec::new(),
            index: Vec::new(),
            shift: 0,
        }
    }

    pub(super) fn from_vec(records: Vec<ObjectRecord>) -> Self {
        let dense = records
            .iter()
            .enumerate()
            .all(|(idx, record)| record.id.0 == (idx as u64) + 1);
        let mut heap = Self {
            records,
            index: Vec::new(),
            shift: 0,
        };
        if !dense {
            heap.rebuild_index();
        }
        heap
    }

    pub(super) fn try_reserve(
        &mut self,
        additional: usize,
    ) -> Result<(), std::collections::TryReserveError> {
        self.records.try_reserve(additional)
    }

    pub(super) fn try_reserve_exact(
        &mut self,
        additional: usize,
    ) -> Result<(), std::collections::TryReserveError> {
        self.records.try_reserve_exact(additional)
    }

    #[inline(always)]
    pub(super) fn index_of(&self, id: ObjectId) -> Option<usize> {
        if id.0 == 0 {
            return None;
        }
        if self.index.is_empty() {
            let direct = usize::try_from(id.0 - 1).ok()?;
            return self
                .records
                .get(direct)
                .is_some_and(|object| object.id == id)
                .then_some(direct);
        }
        let mask = self.index.len() - 1;
        let mut slot = hash_slot(id.0, self.shift);
        loop {
            let entry = self.index[slot];
            if entry == 0 {
                return None;
            }
            let idx = (entry - 1) as usize;
            if self.records[idx].id == id {
                return Some(idx);
            }
            slot = (slot + 1) & mask;
        }
    }

    pub(super) fn push(&mut self, record: ObjectRecord) {
        let idx = self.records.len();
        let id = record.id.0;
        self.records.push(record);
        if self.index.is_empty() {
            if id != (idx as u64) + 1 {
                self.rebuild_index();
            }
            return;
        }
        if self.records.len().saturating_mul(2) > self.index.len() {
            self.rebuild_index();
        } else {
            self.insert_index_entry(id, idx);
        }
    }

    pub(super) fn pop(&mut self) -> Option<ObjectRecord> {
        let popped = self.records.pop()?;
        if !self.index.is_empty() {
            self.remove_index_entry(popped.id.0);
        }
        Some(popped)
    }

    pub(super) fn extend<I: IntoIterator<Item = ObjectRecord>>(&mut self, iter: I) {
        for record in iter {
            self.push(record);
        }
    }

    pub(super) fn retain(&mut self, predicate: impl FnMut(&ObjectRecord) -> bool) {
        let previous_len = self.records.len();
        self.records.retain(predicate);
        if self.records.len() == previous_len && self.index.is_empty() {
            return;
        }
        let dense = self.records.is_empty()
            || self
                .records
                .last()
                .is_some_and(|last| last.id.0 == self.records.len() as u64);
        if dense {
            self.index.clear();
            self.shift = 0;
        } else {
            self.rebuild_index();
        }
    }

    fn rebuild_index(&mut self) {
        let cap = self
            .records
            .len()
            .saturating_mul(2)
            .max(MIN_INDEX_CAPACITY)
            .next_power_of_two();
        self.shift = 64 - cap.trailing_zeros();
        self.index.clear();
        self.index.resize(cap, 0);
        for idx in 0..self.records.len() {
            let id = self.records[idx].id.0;
            self.insert_index_entry(id, idx);
        }
    }

    #[inline]
    fn insert_index_entry(&mut self, id: u64, idx: usize) {
        let mask = self.index.len() - 1;
        let mut slot = hash_slot(id, self.shift);
        while self.index[slot] != 0 {
            slot = (slot + 1) & mask;
        }
        self.index[slot] = (idx as u32) + 1;
    }

    /// Backward-shift deletion preserves linear-probing invariants with zero tombstones.
    fn remove_index_entry(&mut self, id: u64) {
        let mask = self.index.len() - 1;
        let mut cur = hash_slot(id, self.shift);
        loop {
            let entry = self.index[cur];
            if entry == 0 {
                return;
            }
            let idx = (entry - 1) as usize;
            if idx == self.records.len() {
                break;
            }
            cur = (cur + 1) & mask;
        }
        let mut next = (cur + 1) & mask;
        while self.index[next] != 0 {
            let entry = self.index[next];
            let next_id = self.records[(entry - 1) as usize].id.0;
            let home = hash_slot(next_id, self.shift);
            if (next.wrapping_sub(home) & mask) >= (next.wrapping_sub(cur) & mask) {
                self.index[cur] = entry;
                cur = next;
            }
            next = (next + 1) & mask;
        }
        self.index[cur] = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::execution::{ClassId, ObjectBody};

    fn record(id: u64) -> ObjectRecord {
        ObjectRecord {
            id: ObjectId(id),
            class: ClassId::Object,
            construction_complete: true,
            throwable_trace: None,
            body: ObjectBody::Instance(Vec::new()),
        }
    }

    #[test]
    fn heap_stays_o1_indexed_across_hundreds_of_gc_cycles_and_pops() {
        let mut heap = ObjectHeap::new();
        let mut next_id = 1u64;
        // Dense mode before any compaction.
        for _ in 0..32 {
            heap.push(record(next_id));
            next_id += 1;
        }
        assert!(heap.index.is_empty());
        assert_eq!(heap.index_of(ObjectId(17)), Some(16));

        // Run 250 compaction/allocation cycles keeping every 3rd object alive.
        for cycle in 0..250u64 {
            for _ in 0..20 {
                heap.push(record(next_id));
                next_id += 1;
            }
            let popped = heap.pop().unwrap();
            assert_eq!(heap.index_of(popped.id), None);
            heap.retain(|obj| obj.id.0 % 3 == 0 || obj.id.0 > next_id.saturating_sub(15));
            assert!(!heap.index.is_empty(), "cycle {cycle} must use O(1) table");
            assert!(heap.index.len() >= heap.len() * 2);
            for (expected_idx, obj) in heap.iter().enumerate() {
                assert_eq!(heap.index_of(obj.id), Some(expected_idx));
            }
            // Deleted IDs must never falsely match.
            assert_eq!(heap.index_of(ObjectId(1)), None);
            assert_eq!(heap.index_of(ObjectId(0)), None);
        }
    }

    #[test]
    fn from_vec_detects_non_contiguous_restored_heaps() {
        let heap = ObjectHeap::from_vec(vec![record(2), record(10), record(99)]);
        assert!(!heap.index.is_empty());
        assert_eq!(heap.index_of(ObjectId(2)), Some(0));
        assert_eq!(heap.index_of(ObjectId(10)), Some(1));
        assert_eq!(heap.index_of(ObjectId(99)), Some(2));
        assert_eq!(heap.index_of(ObjectId(1)), None);
    }
}
