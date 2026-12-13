// SPDX-License-Identifier: GPL-3.0-only
//! Mutating RMS store and record operations enforcing `SessionRecords::limits`.

use super::{
    next_id_after, next_version, record_position, validate_guest_name, Record, RecordError,
    SessionRecords, Store,
};

impl SessionRecords {
    /// Creates or exposes a store, returning whether it was newly created.
    pub fn create_store(&mut self, name: &str) -> Result<bool, RecordError> {
        self.create_store_at(name, 0)
    }

    pub(crate) fn create_store_at(
        &mut self,
        name: &str,
        modified_ms: i64,
    ) -> Result<bool, RecordError> {
        validate_guest_name(name)?;
        let insert_at = match self.store_position(name) {
            Ok(index) => {
                if !self.stores[index].rms_visible {
                    self.stores[index].modified_ms = modified_ms;
                    self.stores[index].rms_visible = true;
                }
                return Ok(false);
            }
            Err(index) => index,
        };
        if self.stores.len() >= self.limits.max_stores {
            return Err(RecordError::LimitExceeded);
        }

        let mut owned_name = String::new();
        owned_name
            .try_reserve_exact(name.len())
            .map_err(|_| RecordError::AllocationFailed)?;
        owned_name.push_str(name);
        self.stores
            .try_reserve(1)
            .map_err(|_| RecordError::AllocationFailed)?;
        self.stores.insert(
            insert_at,
            Store {
                name: owned_name,
                rms_visible: true,
                next_record_id: Some(1),
                version: 1,
                modified_ms,
                records: Vec::new(),
            },
        );
        Ok(true)
    }

    /// Removes a store and all its records. Returns false if the name is absent.
    pub fn delete_store(&mut self, name: &str) -> Result<bool, RecordError> {
        validate_guest_name(name)?;
        let Ok(index) = self.store_position(name) else {
            return Ok(false);
        };
        let store = self.stores.remove(index);
        self.record_count -= store.records.len();
        self.payload_bytes -= store
            .records
            .iter()
            .map(|record| record.payload.len())
            .sum::<usize>();
        Ok(true)
    }

    /// Adds a byte record with a monotonically increasing, never-reused ID.
    ///
    /// The update is atomic within this in-memory session. Durable commit is
    /// still controlled explicitly by the host's `RecordSlot` save operation.
    pub fn add_record(&mut self, name: &str, payload: &[u8]) -> Result<u32, RecordError> {
        self.add_record_at(name, payload, 0)
    }

    pub(crate) fn add_record_at(
        &mut self,
        name: &str,
        payload: &[u8],
        modified_ms: i64,
    ) -> Result<u32, RecordError> {
        validate_guest_name(name)?;
        let store_index = self
            .store_position(name)
            .map_err(|_| RecordError::InvalidKey)?;
        let store = &self.stores[store_index];
        let id = store
            .next_record_id
            .filter(|id| *id <= i32::MAX as u32)
            .ok_or(RecordError::LimitExceeded)?;
        self.check_new_payload(payload.len())?;
        let next_version = next_version(store.version)?;

        let mut data = Vec::new();
        data.try_reserve_exact(payload.len())
            .map_err(|_| RecordError::AllocationFailed)?;
        data.extend_from_slice(payload);
        self.stores[store_index]
            .records
            .try_reserve(1)
            .map_err(|_| RecordError::AllocationFailed)?;
        let Err(insertion) = record_position(&self.stores[store_index], id) else {
            return Err(RecordError::InvalidKey);
        };
        self.stores[store_index]
            .records
            .insert(insertion, Record { id, payload: data });
        self.stores[store_index].rms_visible = true;
        self.stores[store_index].next_record_id = next_id_after(id);
        self.stores[store_index].version = next_version;
        self.stores[store_index].modified_ms = modified_ms;
        self.record_count += 1;
        self.payload_bytes += payload.len();
        Ok(id)
    }

    /// Replaces an existing record and increments the store version.
    pub fn set_record(&mut self, name: &str, id: u32, payload: &[u8]) -> Result<(), RecordError> {
        self.set_record_at(name, id, payload, 0)
    }

    pub(crate) fn set_record_at(
        &mut self,
        name: &str,
        id: u32,
        payload: &[u8],
        modified_ms: i64,
    ) -> Result<(), RecordError> {
        validate_guest_name(name)?;
        if id == 0 {
            return Err(RecordError::InvalidKey);
        }
        let store_index = self
            .store_position(name)
            .map_err(|_| RecordError::InvalidKey)?;
        let record_index =
            record_position(&self.stores[store_index], id).map_err(|_| RecordError::InvalidKey)?;
        let previous_bytes = self.stores[store_index].records[record_index].payload.len();
        let next_payload_bytes = (self.payload_bytes - previous_bytes)
            .checked_add(payload.len())
            .ok_or(RecordError::LimitExceeded)?;
        if payload.len() > self.limits.max_record_bytes
            || next_payload_bytes > self.limits.max_payload_bytes
        {
            return Err(RecordError::LimitExceeded);
        }
        let next_version = next_version(self.stores[store_index].version)?;
        let mut data = Vec::new();
        data.try_reserve_exact(payload.len())
            .map_err(|_| RecordError::AllocationFailed)?;
        data.extend_from_slice(payload);
        self.stores[store_index].records[record_index].payload = data;
        self.stores[store_index].rms_visible = true;
        self.stores[store_index].version = next_version;
        self.stores[store_index].modified_ms = modified_ms;
        self.payload_bytes = next_payload_bytes;
        Ok(())
    }

    /// Deletes an existing record without making its ID available again.
    pub fn delete_record(&mut self, name: &str, id: u32) -> Result<(), RecordError> {
        self.delete_record_at(name, id, 0)
    }

    pub(crate) fn delete_record_at(
        &mut self,
        name: &str,
        id: u32,
        modified_ms: i64,
    ) -> Result<(), RecordError> {
        validate_guest_name(name)?;
        if id == 0 {
            return Err(RecordError::InvalidKey);
        }
        let store_index = self
            .store_position(name)
            .map_err(|_| RecordError::InvalidKey)?;
        let record_index =
            record_position(&self.stores[store_index], id).map_err(|_| RecordError::InvalidKey)?;
        let next_version = next_version(self.stores[store_index].version)?;
        let record = self.stores[store_index].records.remove(record_index);
        self.stores[store_index].rms_visible = true;
        self.stores[store_index].version = next_version;
        self.stores[store_index].modified_ms = modified_ms;
        self.record_count -= 1;
        self.payload_bytes -= record.payload.len();
        Ok(())
    }
}
