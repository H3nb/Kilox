// SPDX-License-Identifier: GPL-3.0-only
use super::{
    advance_next, next_after_max_record, next_id_after, record_position, valid_legacy_name,
    validate_guest_name, Record, RecordError, RecordLimits, Store, LEGACY_MAX_NAME_BYTES,
    LEGACY_RECORD_HEADER_BYTES, MAX_STORE_NAME_BYTES, RECORD_HEADER_BYTES, STORE_HEADER_BYTES,
};

const TIMED_MAGIC: &[u8; 4] = b"RMS\x03";
const WIRE_MAGIC: &[u8; 4] = b"RMS\x02";

impl super::SessionRecords {
    /// Inserts or replaces a record for the existing low-level host probe.
    /// A rejected write preserves the old value.
    pub fn put(&mut self, store: &str, id: u32, payload: &[u8]) -> Result<(), RecordError> {
        if !valid_legacy_name(store) || id == 0 {
            return Err(RecordError::InvalidKey);
        }
        let store_position = self.store_position(store);
        let existing_store = store_position.as_ref().ok().copied();
        let existing_record =
            existing_store.and_then(|index| record_position(&self.stores[index], id).ok());
        let replaced_bytes = match (existing_store, existing_record) {
            (Some(store_index), Some(record_index)) => {
                self.stores[store_index].records[record_index].payload.len()
            }
            _ => 0,
        };
        let next_payload_bytes = (self.payload_bytes - replaced_bytes)
            .checked_add(payload.len())
            .ok_or(RecordError::LimitExceeded)?;
        if payload.len() > self.limits.max_record_bytes
            || next_payload_bytes > self.limits.max_payload_bytes
            || existing_record.is_none() && self.record_count >= self.limits.max_records
        {
            return Err(RecordError::LimitExceeded);
        }

        let mut data = Vec::new();
        data.try_reserve_exact(payload.len())
            .map_err(|_| RecordError::AllocationFailed)?;
        data.extend_from_slice(payload);

        match store_position {
            Ok(store_index) => match record_position(&self.stores[store_index], id) {
                Ok(record_index) => {
                    self.stores[store_index].records[record_index].payload = data;
                    self.stores[store_index].next_record_id =
                        advance_next(self.stores[store_index].next_record_id, id);
                }
                Err(position) => {
                    if self.stores[store_index].records.len() >= self.limits.max_records {
                        return Err(RecordError::LimitExceeded);
                    }
                    self.stores[store_index]
                        .records
                        .try_reserve(1)
                        .map_err(|_| RecordError::AllocationFailed)?;
                    self.stores[store_index]
                        .records
                        .insert(position, Record { id, payload: data });
                    self.stores[store_index].next_record_id =
                        advance_next(self.stores[store_index].next_record_id, id);
                    self.record_count += 1;
                }
            },
            Err(store_insert) => {
                if self.stores.len() >= self.limits.max_stores {
                    return Err(RecordError::LimitExceeded);
                }
                let mut owned_store = String::new();
                owned_store
                    .try_reserve_exact(store.len())
                    .map_err(|_| RecordError::AllocationFailed)?;
                owned_store.push_str(store);
                let mut records = Vec::new();
                records
                    .try_reserve_exact(1)
                    .map_err(|_| RecordError::AllocationFailed)?;
                records.push(Record { id, payload: data });
                self.stores
                    .try_reserve(1)
                    .map_err(|_| RecordError::AllocationFailed)?;
                self.stores.insert(
                    store_insert,
                    Store {
                        name: owned_store,
                        rms_visible: false,
                        next_record_id: next_id_after(id),
                        version: 1,
                        modified_ms: 0,
                        records,
                    },
                );
                self.record_count += 1;
            }
        }
        self.payload_bytes = next_payload_bytes;
        Ok(())
    }

    pub fn remove(&mut self, store: &str, id: u32) -> Option<Vec<u8>> {
        let store_index = self.store_position(store).ok()?;
        let record_index = record_position(&self.stores[store_index], id).ok()?;
        let record = self.stores[store_index].records.remove(record_index);
        self.record_count -= 1;
        self.payload_bytes -= record.payload.len();
        if self.stores[store_index].records.is_empty() && !self.stores[store_index].rms_visible {
            self.stores.remove(store_index);
        }
        Some(record.payload)
    }

    pub(super) fn check_new_payload(&self, payload_len: usize) -> Result<(), RecordError> {
        let next_payload_bytes = self
            .payload_bytes
            .checked_add(payload_len)
            .ok_or(RecordError::LimitExceeded)?;
        if payload_len > self.limits.max_record_bytes
            || next_payload_bytes > self.limits.max_payload_bytes
            || self.record_count >= self.limits.max_records
        {
            return Err(RecordError::LimitExceeded);
        }
        Ok(())
    }

    pub(super) fn store_position(&self, name: &str) -> Result<usize, usize> {
        self.stores
            .binary_search_by(|store| store.name.as_str().cmp(name))
    }

    // Keep the flat and RMS v2 encodings byte-for-byte for untimed data.
    // RMS v3 inserts a signed big-endian millisecond value after each version.
    fn has_timestamps(&self) -> bool {
        self.stores.iter().any(|store| store.modified_ms != 0)
    }

    fn can_encode_legacy(&self) -> bool {
        self.stores.iter().all(|store| {
            !store.records.is_empty()
                && store.name.len() <= LEGACY_MAX_NAME_BYTES
                && !store.rms_visible
                && store.version == 1
                && store.modified_ms == 0
                && store.next_record_id == next_after_max_record(store)
        })
    }

    #[doc(hidden)]
    pub fn wire_len(&self) -> usize {
        if self.can_encode_legacy() {
            2 + self.payload_bytes
                + self
                    .stores
                    .iter()
                    .map(|store| {
                        store.records.len() * (LEGACY_RECORD_HEADER_BYTES + store.name.len())
                    })
                    .sum::<usize>()
        } else {
            4 + 2
                + if self.has_timestamps() {
                    8 * self.stores.len()
                } else {
                    0
                }
                + self
                    .stores
                    .iter()
                    .map(|store| STORE_HEADER_BYTES - MAX_STORE_NAME_BYTES + store.name.len())
                    .sum::<usize>()
                + self.record_count * RECORD_HEADER_BYTES
                + self.payload_bytes
        }
    }

    #[doc(hidden)]
    pub fn encode_into(&self, image: &mut Vec<u8>) {
        if self.can_encode_legacy() {
            image.extend_from_slice(&(self.record_count as u16).to_be_bytes());
            for store in &self.stores {
                for record in &store.records {
                    image.push(store.name.len() as u8);
                    image.extend_from_slice(store.name.as_bytes());
                    image.extend_from_slice(&record.id.to_be_bytes());
                    image.extend_from_slice(&(record.payload.len() as u32).to_be_bytes());
                    image.extend_from_slice(&record.payload);
                }
            }
            return;
        }

        let timed = self.has_timestamps();
        image.extend_from_slice(if timed { TIMED_MAGIC } else { WIRE_MAGIC });
        image.extend_from_slice(&(self.stores.len() as u16).to_be_bytes());
        for store in &self.stores {
            image.extend_from_slice(&(store.name.len() as u16).to_be_bytes());
            image.extend_from_slice(store.name.as_bytes());
            image.extend_from_slice(&store.next_record_id.unwrap_or(0).to_be_bytes());
            image.extend_from_slice(&store.version.to_be_bytes());
            if timed {
                image.extend_from_slice(&store.modified_ms.to_be_bytes());
            }
            image.push(u8::from(store.rms_visible));
            image.extend_from_slice(&(store.records.len() as u16).to_be_bytes());
            for record in &store.records {
                image.extend_from_slice(&record.id.to_be_bytes());
                image.extend_from_slice(&(record.payload.len() as u32).to_be_bytes());
                image.extend_from_slice(&record.payload);
            }
        }
    }

    /// Copy the already validated in-memory stores before a durable mutation.
    /// Keep the live payloads independent until the host accepts the commit.
    #[doc(hidden)]
    pub fn staged_clone(&self) -> Result<Self, RecordError> {
        if self.wire_len() > self.limits.max_wire_bytes() {
            return Err(RecordError::LimitExceeded);
        }
        let mut stores = Vec::new();
        stores
            .try_reserve_exact(self.stores.len())
            .map_err(|_| RecordError::AllocationFailed)?;
        for store in &self.stores {
            let mut records = Vec::new();
            records
                .try_reserve_exact(store.records.len())
                .map_err(|_| RecordError::AllocationFailed)?;
            for record in &store.records {
                let mut payload = Vec::new();
                payload
                    .try_reserve_exact(record.payload.len())
                    .map_err(|_| RecordError::AllocationFailed)?;
                payload.extend_from_slice(&record.payload);
                records.push(Record {
                    id: record.id,
                    payload,
                });
            }
            stores.push(Store {
                name: clone_string(&store.name)?,
                rms_visible: store.rms_visible,
                next_record_id: store.next_record_id,
                version: store.version,
                modified_ms: store.modified_ms,
                records,
            });
        }
        Ok(Self {
            stores,
            record_count: self.record_count,
            payload_bytes: self.payload_bytes,
            limits: self.limits,
        })
    }

    #[doc(hidden)]
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordError> {
        Self::decode_with_limits(bytes, RecordLimits::default())
    }

    /// Decodes an RMS wire image while enforcing the provided bounded `limits`.
    #[doc(hidden)]
    pub fn decode_with_limits(bytes: &[u8], limits: RecordLimits) -> Result<Self, RecordError> {
        let limits = limits.sanitized();
        if bytes.len() > limits.max_wire_bytes() {
            return Err(RecordError::LimitExceeded);
        }
        if let Some(data) = bytes.strip_prefix(TIMED_MAGIC) {
            Self::decode_stores(data, true, limits)
        } else if let Some(data) = bytes.strip_prefix(WIRE_MAGIC) {
            Self::decode_stores(data, false, limits)
        } else if bytes.len() <= limits.legacy_max_wire_bytes() {
            Self::decode_legacy(bytes, limits)
        } else {
            Err(RecordError::LimitExceeded)
        }
    }

    fn decode_legacy(mut bytes: &[u8], limits: RecordLimits) -> Result<Self, RecordError> {
        let count = usize::from(u16::from_be_bytes(read(&mut bytes)?));
        if count > limits.max_records {
            return Err(RecordError::LimitExceeded);
        }
        let mut result = Self::new_with_limits(limits);
        let mut previous: Option<(String, u32)> = None;
        for _ in 0..count {
            let [name_len] = read(&mut bytes)?;
            let (name, rest) = bytes
                .split_at_checked(usize::from(name_len))
                .ok_or(RecordError::InvalidImage)?;
            bytes = rest;
            let name = std::str::from_utf8(name).map_err(|_| RecordError::InvalidImage)?;
            let id = u32::from_be_bytes(read(&mut bytes)?);
            let len = usize::try_from(u32::from_be_bytes(read(&mut bytes)?))
                .map_err(|_| RecordError::InvalidImage)?;
            let (payload, rest) = bytes
                .split_at_checked(len)
                .ok_or(RecordError::InvalidImage)?;
            bytes = rest;
            if !valid_legacy_name(name)
                || id == 0
                || previous
                    .as_ref()
                    .is_some_and(|(previous_name, previous_id)| {
                        (previous_name.as_str(), *previous_id) >= (name, id)
                    })
            {
                return Err(RecordError::InvalidImage);
            }
            result.put(name, id, payload)?;
            previous = Some((clone_string(name)?, id));
        }
        if !bytes.is_empty() {
            return Err(RecordError::InvalidImage);
        }
        Ok(result)
    }

    fn decode_stores(
        mut bytes: &[u8],
        timed: bool,
        limits: RecordLimits,
    ) -> Result<Self, RecordError> {
        let store_count = usize::from(u16::from_be_bytes(read(&mut bytes)?));
        if store_count > limits.max_stores {
            return Err(RecordError::LimitExceeded);
        }
        let mut result = Self::new_with_limits(limits);
        result
            .stores
            .try_reserve_exact(store_count)
            .map_err(|_| RecordError::AllocationFailed)?;
        let mut previous_name: Option<String> = None;
        for _ in 0..store_count {
            let name_len = usize::from(u16::from_be_bytes(read(&mut bytes)?));
            if name_len == 0 || name_len > MAX_STORE_NAME_BYTES {
                return Err(RecordError::InvalidImage);
            }
            let (name_bytes, rest) = bytes
                .split_at_checked(name_len)
                .ok_or(RecordError::InvalidImage)?;
            bytes = rest;
            let name = std::str::from_utf8(name_bytes).map_err(|_| RecordError::InvalidImage)?;
            if !valid_legacy_name(name) && validate_guest_name(name).is_err() {
                return Err(RecordError::InvalidImage);
            }
            if previous_name
                .as_ref()
                .is_some_and(|previous| previous.as_str() >= name)
            {
                return Err(RecordError::InvalidImage);
            }
            let next_record_id = match u32::from_be_bytes(read(&mut bytes)?) {
                0 => None,
                id => Some(id),
            };
            let version = u32::from_be_bytes(read(&mut bytes)?);
            if version == 0 || version > i32::MAX as u32 {
                return Err(RecordError::InvalidImage);
            }
            let modified_ms = if timed {
                i64::from_be_bytes(read(&mut bytes)?)
            } else {
                0
            };
            let rms_visible = match read::<1>(&mut bytes)? {
                [0] => false,
                [1] => true,
                _ => return Err(RecordError::InvalidImage),
            };
            if rms_visible && validate_guest_name(name).is_err() {
                return Err(RecordError::InvalidImage);
            }
            let count = usize::from(u16::from_be_bytes(read(&mut bytes)?));
            if result.record_count.saturating_add(count) > limits.max_records {
                return Err(RecordError::LimitExceeded);
            }
            if !rms_visible && count == 0 {
                return Err(RecordError::InvalidImage);
            }
            let mut records = Vec::new();
            records
                .try_reserve_exact(count)
                .map_err(|_| RecordError::AllocationFailed)?;
            let mut previous_id = 0;
            for _ in 0..count {
                let id = u32::from_be_bytes(read(&mut bytes)?);
                let len = usize::try_from(u32::from_be_bytes(read(&mut bytes)?))
                    .map_err(|_| RecordError::InvalidImage)?;
                if id == 0 || id <= previous_id {
                    return Err(RecordError::InvalidImage);
                }
                if len > limits.max_record_bytes {
                    return Err(RecordError::LimitExceeded);
                }
                let (payload, rest) = bytes
                    .split_at_checked(len)
                    .ok_or(RecordError::InvalidImage)?;
                bytes = rest;
                if next_record_id.is_some_and(|next| next <= id) {
                    return Err(RecordError::InvalidImage);
                }
                result.payload_bytes = result
                    .payload_bytes
                    .checked_add(len)
                    .ok_or(RecordError::LimitExceeded)?;
                if result.payload_bytes > limits.max_payload_bytes {
                    return Err(RecordError::LimitExceeded);
                }
                let mut owned_payload = Vec::new();
                owned_payload
                    .try_reserve_exact(len)
                    .map_err(|_| RecordError::AllocationFailed)?;
                owned_payload.extend_from_slice(payload);
                records.push(Record {
                    id,
                    payload: owned_payload,
                });
                previous_id = id;
            }
            let mut owned_name = String::new();
            owned_name
                .try_reserve_exact(name.len())
                .map_err(|_| RecordError::AllocationFailed)?;
            owned_name.push_str(name);
            result.record_count += count;
            previous_name = Some(clone_string(name)?);
            result.stores.push(Store {
                name: owned_name,
                rms_visible,
                next_record_id,
                version,
                modified_ms,
                records,
            });
        }
        if !bytes.is_empty() {
            return Err(RecordError::InvalidImage);
        }
        Ok(result)
    }
}

fn clone_string(value: &str) -> Result<String, RecordError> {
    let mut owned = String::new();
    owned
        .try_reserve_exact(value.len())
        .map_err(|_| RecordError::AllocationFailed)?;
    owned.push_str(value);
    Ok(owned)
}

fn read<const N: usize>(bytes: &mut &[u8]) -> Result<[u8; N], RecordError> {
    let (word, rest) = bytes
        .split_first_chunk::<N>()
        .ok_or(RecordError::InvalidImage)?;
    *bytes = rest;
    Ok(*word)
}
