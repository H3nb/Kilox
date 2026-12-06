// SPDX-License-Identifier: GPL-3.0-only
const LEGACY_MAX_NAME_BYTES: usize = 64;
const MAX_STORE_NAME_BYTES: usize = 128;
const MAX_STORE_NAME_CHARS: usize = 32;
const MAX_STORES: usize = 256;
#[doc(hidden)]
pub const MAX_RECORDS: usize = 256;
#[doc(hidden)]
pub const MAX_RECORD_BYTES: usize = 64 * 1024;
#[doc(hidden)]
pub const MAX_PAYLOAD_BYTES: usize = 256 * 1024;
const LEGACY_RECORD_HEADER_BYTES: usize = 1 + 4 + 4;
const STORE_HEADER_BYTES: usize = 2 + MAX_STORE_NAME_BYTES + 4 + 4 + 1 + 2;
const RECORD_HEADER_BYTES: usize = 4 + 4;
const WIRE_MAGIC: &[u8; 4] = b"RMS\x02";
const LEGACY_MAX_WIRE_BYTES: usize =
    2 + MAX_RECORDS * (LEGACY_RECORD_HEADER_BYTES + LEGACY_MAX_NAME_BYTES) + MAX_PAYLOAD_BYTES;
#[doc(hidden)]
pub const MAX_WIRE_BYTES: usize =
    4 + 2 + MAX_STORES * STORE_HEADER_BYTES + MAX_RECORDS * RECORD_HEADER_BYTES + MAX_PAYLOAD_BYTES;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RecordError {
    InvalidKey,
    LimitExceeded,
    AllocationFailed,
    InvalidImage,
}

#[derive(Debug, PartialEq, Eq)]
struct Record {
    id: u32,
    payload: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
struct Store {
    name: String,
    // Retains intentional RMS stores while hiding legacy host-probe keys.
    rms_visible: bool,
    next_record_id: Option<u32>,
    version: u32,
    records: Vec<Record>,
}

/// Bounded, session-owned MIDP-style named stores and byte records.
///
/// The host backend accepts case-sensitive store names of 1–32 Unicode scalar
/// values; that bound is not a verified mapping of Java UTF-16 name semantics.
/// The session holds at most 256 stores and 256 total records, with 256 KiB of
/// record payloads and at most 64 KiB in one record. The lower-level
/// `put`/`remove` methods remain for the existing host probe; they do not model
/// guest `RecordStore` commit or version behavior.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct SessionRecords {
    stores: Vec<Store>,
    record_count: usize,
    payload_bytes: usize,
}

impl SessionRecords {
    /// Creates or exposes a store, returning whether it was newly created.
    pub fn create_store(&mut self, name: &str) -> Result<bool, RecordError> {
        validate_guest_name(name)?;
        let insert_at = match self.store_position(name) {
            Ok(index) => {
                self.stores[index].rms_visible = true;
                return Ok(false);
            }
            Err(index) => index,
        };
        if self.stores.len() == MAX_STORES {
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

    /// Lists RMS-visible names in bytewise name order, excluding host-probe keys.
    pub fn store_names<'a>(&'a self) -> impl Iterator<Item = &'a str> + 'a {
        self.stores
            .iter()
            .filter(|store| store.rms_visible)
            .map(|store| store.name.as_str())
    }

    /// Returns a store's version, starting at 1 and incrementing on RMS record operations.
    pub fn store_version(&self, name: &str) -> Result<u32, RecordError> {
        validate_guest_name(name)?;
        self.stores
            .get(
                self.store_position(name)
                    .map_err(|_| RecordError::InvalidKey)?,
            )
            .map(|store| store.version)
            .ok_or(RecordError::InvalidKey)
    }

    /// Returns the number of live records in a store.
    pub fn record_count(&self, name: &str) -> Result<usize, RecordError> {
        validate_guest_name(name)?;
        self.stores
            .get(
                self.store_position(name)
                    .map_err(|_| RecordError::InvalidKey)?,
            )
            .map(|store| store.records.len())
            .ok_or(RecordError::InvalidKey)
    }

    /// Returns the total payload bytes currently stored in a named store.
    pub fn store_size(&self, name: &str) -> Result<usize, RecordError> {
        validate_guest_name(name)?;
        self.stores
            .get(
                self.store_position(name)
                    .map_err(|_| RecordError::InvalidKey)?,
            )
            .map(|store| {
                store
                    .records
                    .iter()
                    .map(|record| record.payload.len())
                    .sum()
            })
            .ok_or(RecordError::InvalidKey)
    }

    /// Returns remaining payload bytes available under the session RMS quota.
    pub fn size_available(&self) -> usize {
        MAX_PAYLOAD_BYTES.saturating_sub(self.payload_bytes)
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

    /// Adds a byte record with a monotonically increasing, never-reused ID.
    ///
    /// The update is atomic within this in-memory session. Durable commit is
    /// still controlled explicitly by the host's `RecordSlot` save operation.
    pub fn add_record(&mut self, name: &str, payload: &[u8]) -> Result<u32, RecordError> {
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
        self.record_count += 1;
        self.payload_bytes += payload.len();
        Ok(id)
    }

    /// Replaces an existing record and increments the store version.
    pub fn set_record(&mut self, name: &str, id: u32, payload: &[u8]) -> Result<(), RecordError> {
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
        if payload.len() > MAX_RECORD_BYTES
            || self.payload_bytes - previous_bytes + payload.len() > MAX_PAYLOAD_BYTES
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
        self.payload_bytes = self.payload_bytes - previous_bytes + payload.len();
        Ok(())
    }

    /// Deletes an existing record without making its ID available again.
    pub fn delete_record(&mut self, name: &str, id: u32) -> Result<(), RecordError> {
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
        self.record_count -= 1;
        self.payload_bytes -= record.payload.len();
        Ok(())
    }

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
        if payload.len() > MAX_RECORD_BYTES
            || self.payload_bytes - replaced_bytes + payload.len() > MAX_PAYLOAD_BYTES
            || existing_record.is_none() && self.record_count == MAX_RECORDS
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
                    if self.stores[store_index].records.len() == MAX_RECORDS {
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
                if self.stores.len() == MAX_STORES {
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
                        records,
                    },
                );
                self.record_count += 1;
            }
        }
        self.payload_bytes = self.payload_bytes - replaced_bytes + payload.len();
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

    fn check_new_payload(&self, payload_len: usize) -> Result<(), RecordError> {
        if payload_len > MAX_RECORD_BYTES
            || self.payload_bytes + payload_len > MAX_PAYLOAD_BYTES
            || self.record_count == MAX_RECORDS
        {
            return Err(RecordError::LimitExceeded);
        }
        Ok(())
    }

    fn store_position(&self, name: &str) -> Result<usize, usize> {
        self.stores
            .binary_search_by(|store| store.name.as_str().cmp(name))
    }

    fn can_encode_legacy(&self) -> bool {
        self.stores.iter().all(|store| {
            !store.records.is_empty()
                && store.name.len() <= LEGACY_MAX_NAME_BYTES
                && !store.rms_visible
                && store.version == 1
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

        image.extend_from_slice(WIRE_MAGIC);
        image.extend_from_slice(&(self.stores.len() as u16).to_be_bytes());
        for store in &self.stores {
            image.extend_from_slice(&(store.name.len() as u16).to_be_bytes());
            image.extend_from_slice(store.name.as_bytes());
            image.extend_from_slice(&store.next_record_id.unwrap_or(0).to_be_bytes());
            image.extend_from_slice(&store.version.to_be_bytes());
            image.push(u8::from(store.rms_visible));
            image.extend_from_slice(&(store.records.len() as u16).to_be_bytes());
            for record in &store.records {
                image.extend_from_slice(&record.id.to_be_bytes());
                image.extend_from_slice(&(record.payload.len() as u32).to_be_bytes());
                image.extend_from_slice(&record.payload);
            }
        }
    }

    /// Builds a bounded independent copy through the canonical session codec.
    #[doc(hidden)]
    pub fn staged_clone(&self) -> Result<Self, RecordError> {
        let wire_len = self.wire_len();
        if wire_len > MAX_WIRE_BYTES {
            return Err(RecordError::LimitExceeded);
        }
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(wire_len)
            .map_err(|_| RecordError::AllocationFailed)?;
        self.encode_into(&mut bytes);
        if bytes.len() != wire_len {
            return Err(RecordError::InvalidImage);
        }
        Self::decode(&bytes)
    }

    #[doc(hidden)]
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordError> {
        if bytes.len() > MAX_WIRE_BYTES {
            return Err(RecordError::LimitExceeded);
        }
        if bytes.starts_with(WIRE_MAGIC) {
            Self::decode_v2(&bytes[WIRE_MAGIC.len()..])
        } else if bytes.len() <= LEGACY_MAX_WIRE_BYTES {
            Self::decode_legacy(bytes)
        } else {
            Err(RecordError::LimitExceeded)
        }
    }

    fn decode_legacy(mut bytes: &[u8]) -> Result<Self, RecordError> {
        let count = usize::from(u16::from_be_bytes(read(&mut bytes)?));
        if count > MAX_RECORDS {
            return Err(RecordError::LimitExceeded);
        }
        let mut result = Self::default();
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

    fn decode_v2(mut bytes: &[u8]) -> Result<Self, RecordError> {
        let store_count = usize::from(u16::from_be_bytes(read(&mut bytes)?));
        if store_count > MAX_STORES {
            return Err(RecordError::LimitExceeded);
        }
        let mut result = Self::default();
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
            let rms_visible = match read::<1>(&mut bytes)? {
                [0] => false,
                [1] => true,
                _ => return Err(RecordError::InvalidImage),
            };
            if rms_visible && validate_guest_name(name).is_err() {
                return Err(RecordError::InvalidImage);
            }
            let count = usize::from(u16::from_be_bytes(read(&mut bytes)?));
            if result.record_count + count > MAX_RECORDS {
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
                if id == 0 || id <= previous_id || len > MAX_RECORD_BYTES {
                    return Err(RecordError::InvalidImage);
                }
                let (payload, rest) = bytes
                    .split_at_checked(len)
                    .ok_or(RecordError::InvalidImage)?;
                bytes = rest;
                if next_record_id.is_some_and(|next| next <= id) {
                    return Err(RecordError::InvalidImage);
                }
                result.payload_bytes += len;
                if result.payload_bytes > MAX_PAYLOAD_BYTES {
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
                records,
            });
        }
        if !bytes.is_empty() {
            return Err(RecordError::InvalidImage);
        }
        Ok(result)
    }
}

fn valid_legacy_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= LEGACY_MAX_NAME_BYTES && !name.contains('\0')
}

fn validate_guest_name(name: &str) -> Result<(), RecordError> {
    if name.is_empty() || name.len() > MAX_STORE_NAME_BYTES {
        return Err(RecordError::InvalidKey);
    }
    if name.chars().count() > MAX_STORE_NAME_CHARS {
        return Err(RecordError::InvalidKey);
    }
    Ok(())
}

fn record_position(store: &Store, id: u32) -> Result<usize, usize> {
    store.records.binary_search_by_key(&id, |record| record.id)
}

fn next_id_after(id: u32) -> Option<u32> {
    id.checked_add(1)
}

fn advance_next(current: Option<u32>, id: u32) -> Option<u32> {
    match current {
        Some(next) if id >= next => next_id_after(id),
        _ => current,
    }
}

fn next_after_max_record(store: &Store) -> Option<u32> {
    store
        .records
        .last()
        .and_then(|record| next_id_after(record.id))
}

fn next_version(version: u32) -> Result<u32, RecordError> {
    version
        .checked_add(1)
        .filter(|next| *next <= i32::MAX as u32)
        .ok_or(RecordError::LimitExceeded)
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
