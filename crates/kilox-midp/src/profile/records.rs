// SPDX-License-Identifier: GPL-3.0-only

mod codec;
mod limits;
mod store_ops;

pub use limits::RecordLimits;

use limits::{
    LEGACY_MAX_NAME_BYTES, LEGACY_RECORD_HEADER_BYTES, MAX_STORE_NAME_BYTES, MAX_STORE_NAME_CHARS,
    RECORD_HEADER_BYTES, STORE_HEADER_BYTES,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RecordError {
    InvalidKey,
    LimitExceeded,
    AllocationFailed,
    InvalidImage,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Record {
    pub(super) id: u32,
    pub(super) payload: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Store {
    pub(super) name: String,
    // Retains intentional RMS stores while hiding legacy host-probe keys.
    pub(super) rms_visible: bool,
    pub(super) next_record_id: Option<u32>,
    pub(super) version: u32,
    pub(super) modified_ms: i64,
    pub(super) records: Vec<Record>,
}

/// Bounded, session-owned MIDP-style named stores and byte records.
///
/// The host backend accepts case-sensitive store names of 1–32 Unicode scalar
/// values; that bound is not a verified mapping of Java UTF-16 name semantics.
/// By default the session holds at most 256 stores and 256 total records, with
/// 256 KiB of record payloads and at most 64 KiB in one record; hosts may opt
/// into higher bounded ceilings via [`RecordLimits`]. The lower-level
/// `put`/`remove` methods remain for the existing host probe; they do not model
/// guest `RecordStore` commit or version behavior.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct SessionRecords {
    pub(super) stores: Vec<Store>,
    pub(super) record_count: usize,
    pub(super) payload_bytes: usize,
    pub(super) limits: RecordLimits,
}

impl SessionRecords {
    /// Creates an empty record collection enforcing the given bounded ceilings.
    pub fn new_with_limits(limits: RecordLimits) -> Self {
        Self {
            stores: Vec::new(),
            record_count: 0,
            payload_bytes: 0,
            limits: limits.sanitized(),
        }
    }

    /// Returns the active RMS quota ceilings for this session.
    pub fn limits(&self) -> RecordLimits {
        self.limits
    }

    /// Updates the RMS quota ceilings if all currently stored data fits within them.
    pub fn set_limits(&mut self, limits: RecordLimits) -> Result<(), RecordError> {
        let sanitized = limits.sanitized();
        if self.stores.len() > sanitized.max_stores
            || self.record_count > sanitized.max_records
            || self.payload_bytes > sanitized.max_payload_bytes
            || self.stores.iter().any(|store| {
                store
                    .records
                    .iter()
                    .any(|record| record.payload.len() > sanitized.max_record_bytes)
            })
        {
            return Err(RecordError::LimitExceeded);
        }
        self.limits = sanitized;
        Ok(())
    }

    /// Lists RMS-visible names in bytewise name order, excluding host-probe keys.
    pub fn store_names<'a>(&'a self) -> impl Iterator<Item = &'a str> + 'a {
        self.stores
            .iter()
            .filter(|store| store.rms_visible)
            .map(|store| store.name.as_str())
    }

    pub(super) fn store(&self, name: &str) -> Result<&Store, RecordError> {
        validate_guest_name(name)?;
        self.store_position(name)
            .map(|i| &self.stores[i])
            .map_err(|_| RecordError::InvalidKey)
    }

    /// Returns a store's version, starting at 1 and incrementing on RMS record operations.
    pub fn store_version(&self, name: &str) -> Result<u32, RecordError> {
        Ok(self.store(name)?.version)
    }

    pub(crate) fn last_modified(&self, name: &str) -> Result<i64, RecordError> {
        Ok(self.store(name)?.modified_ms)
    }

    /// Returns the number of live records in a store.
    pub fn record_count(&self, name: &str) -> Result<usize, RecordError> {
        Ok(self.store(name)?.records.len())
    }

    /// Returns the total payload bytes currently stored in a named store.
    pub fn store_size(&self, name: &str) -> Result<usize, RecordError> {
        Ok(self
            .store(name)?
            .records
            .iter()
            .map(|record| record.payload.len())
            .sum())
    }

    /// Returns remaining payload bytes available under the session RMS quota.
    pub fn size_available(&self) -> usize {
        self.limits
            .max_payload_bytes
            .saturating_sub(self.payload_bytes)
    }

    pub fn get(&self, store: &str, id: u32) -> Option<&[u8]> {
        let store = self.stores.get(self.store_position(store).ok()?)?;
        let record = store.records.get(record_position(store, id).ok()?)?;
        Some(&record.payload)
    }

    /// Copies the current ordered record IDs and, when requested, their payloads.
    #[doc(hidden)]
    pub fn record_snapshots(
        &self,
        name: &str,
        include_payloads: bool,
    ) -> Result<Vec<(u32, Vec<u8>)>, RecordError> {
        validate_guest_name(name)?;
        let store = self
            .stores
            .get(
                self.store_position(name)
                    .map_err(|_| RecordError::InvalidKey)?,
            )
            .filter(|store| store.rms_visible)
            .ok_or(RecordError::InvalidKey)?;
        let mut snapshots = Vec::new();
        snapshots
            .try_reserve_exact(store.records.len())
            .map_err(|_| RecordError::AllocationFailed)?;
        for record in &store.records {
            let data = if include_payloads {
                let mut data = Vec::new();
                data.try_reserve_exact(record.payload.len())
                    .map_err(|_| RecordError::AllocationFailed)?;
                data.extend_from_slice(&record.payload);
                data
            } else {
                Vec::new()
            };
            snapshots.push((record.id, data));
        }
        Ok(snapshots)
    }

    /// Returns the next ID available to `add_record` for a named store.
    /// Returns `InvalidKey` for a missing store or `LimitExceeded` when IDs are exhausted.
    pub fn next_record_id(&self, name: &str) -> Result<u32, RecordError> {
        validate_guest_name(name)?;
        self.stores
            .get(
                self.store_position(name)
                    .map_err(|_| RecordError::InvalidKey)?,
            )
            .and_then(|store| store.next_record_id)
            .filter(|id| *id <= i32::MAX as u32)
            .ok_or(RecordError::LimitExceeded)
    }
}

pub(super) fn valid_legacy_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= LEGACY_MAX_NAME_BYTES && !name.contains('\0')
}

pub(super) fn validate_guest_name(name: &str) -> Result<(), RecordError> {
    if name.is_empty() || name.len() > MAX_STORE_NAME_BYTES {
        return Err(RecordError::InvalidKey);
    }
    if name.chars().count() > MAX_STORE_NAME_CHARS {
        return Err(RecordError::InvalidKey);
    }
    Ok(())
}

pub(super) fn record_position(store: &Store, id: u32) -> Result<usize, usize> {
    store.records.binary_search_by_key(&id, |record| record.id)
}

pub(super) fn next_id_after(id: u32) -> Option<u32> {
    id.checked_add(1)
}

pub(super) fn advance_next(current: Option<u32>, id: u32) -> Option<u32> {
    match current {
        Some(next) if id >= next => next_id_after(id),
        _ => current,
    }
}

pub(super) fn next_after_max_record(store: &Store) -> Option<u32> {
    store
        .records
        .last()
        .and_then(|record| next_id_after(record.id))
}

pub(super) fn next_version(version: u32) -> Result<u32, RecordError> {
    version
        .checked_add(1)
        .filter(|next| *next <= i32::MAX as u32)
        .ok_or(RecordError::LimitExceeded)
}

pub enum RmsMutation<'a> {
    Create(&'a str),
    DeleteStore(&'a str),
    Add(&'a str, &'a [u8]),
    Set(&'a str, u32, &'a [u8]),
    DeleteRecord(&'a str, u32),
}

pub enum RmsServiceError {
    Unavailable,
    Record(RecordError),
    Commit,
}
