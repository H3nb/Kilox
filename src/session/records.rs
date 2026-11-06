// SPDX-License-Identifier: GPL-3.0-only
use std::cmp::Ordering;

const MAX_NAME_BYTES: usize = 64;
const MAX_RECORDS: usize = 256;
const MAX_RECORD_BYTES: usize = 64 * 1024;
const MAX_PAYLOAD_BYTES: usize = 256 * 1024;
const RECORD_HEADER_BYTES: usize = 1 + 4 + 4;
pub(super) const MAX_WIRE_BYTES: usize =
    2 + MAX_RECORDS * (RECORD_HEADER_BYTES + MAX_NAME_BYTES) + MAX_PAYLOAD_BYTES;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordError {
    InvalidKey,
    LimitExceeded,
    AllocationFailed,
    InvalidImage,
}

#[derive(Debug, PartialEq, Eq)]
struct Record {
    store: String,
    id: u32,
    payload: Vec<u8>,
}

/// Bounded records owned by a single session.
///
/// The caller supplies a nonempty UTF-8 namespace and nonzero record ID.
/// Each session has space for 256 records and 256 KiB of payloads. A single
/// payload can occupy up to 64 KiB. Empty payloads are valid records.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct SessionRecords {
    records: Vec<Record>,
    payload_bytes: usize,
}

impl SessionRecords {
    pub fn get(&self, store: &str, id: u32) -> Option<&[u8]> {
        let index = self.position(store, id).ok()?;
        Some(&self.records[index].payload)
    }

    /// Inserts or replaces a record. A rejected write preserves the old value.
    pub fn put(&mut self, store: &str, id: u32, payload: &[u8]) -> Result<(), RecordError> {
        if store.is_empty() || store.len() > MAX_NAME_BYTES || store.contains('\0') || id == 0 {
            return Err(RecordError::InvalidKey);
        }
        let position = self.position(store, id);
        let replaced_bytes = position.map_or(0, |index| self.records[index].payload.len());
        if payload.len() > MAX_RECORD_BYTES
            || self.payload_bytes - replaced_bytes + payload.len() > MAX_PAYLOAD_BYTES
            || position.is_err() && self.records.len() == MAX_RECORDS
        {
            return Err(RecordError::LimitExceeded);
        }
        let mut data = Vec::new();
        data.try_reserve_exact(payload.len())
            .map_err(|_| RecordError::AllocationFailed)?;
        data.extend_from_slice(payload);
        match position {
            Ok(index) => self.records[index].payload = data,
            Err(index) => {
                let mut owned_store = String::new();
                owned_store
                    .try_reserve_exact(store.len())
                    .map_err(|_| RecordError::AllocationFailed)?;
                owned_store.push_str(store);
                self.records
                    .try_reserve(1)
                    .map_err(|_| RecordError::AllocationFailed)?;
                self.records.insert(
                    index,
                    Record {
                        store: owned_store,
                        id,
                        payload: data,
                    },
                );
            }
        }
        self.payload_bytes = self.payload_bytes - replaced_bytes + payload.len();
        Ok(())
    }

    pub fn remove(&mut self, store: &str, id: u32) -> Option<Vec<u8>> {
        let index = self.position(store, id).ok()?;
        let payload = self.records.remove(index).payload;
        self.payload_bytes -= payload.len();
        Some(payload)
    }

    fn position(&self, store: &str, id: u32) -> Result<usize, usize> {
        self.records
            .binary_search_by(|record| compare_key(record, store, id))
    }

    pub(super) fn wire_len(&self) -> usize {
        2 + self.payload_bytes
            + self
                .records
                .iter()
                .map(|record| RECORD_HEADER_BYTES + record.store.len())
                .sum::<usize>()
    }

    pub(super) fn encode_into(&self, image: &mut Vec<u8>) {
        image.extend_from_slice(&(self.records.len() as u16).to_be_bytes());
        for record in &self.records {
            image.push(record.store.len() as u8);
            image.extend_from_slice(record.store.as_bytes());
            image.extend_from_slice(&record.id.to_be_bytes());
            image.extend_from_slice(&(record.payload.len() as u32).to_be_bytes());
            image.extend_from_slice(&record.payload);
        }
    }

    pub(super) fn decode(mut bytes: &[u8]) -> Result<Self, RecordError> {
        if bytes.len() > MAX_WIRE_BYTES {
            return Err(RecordError::LimitExceeded);
        }
        let count = usize::from(u16::from_be_bytes(read(&mut bytes)?));
        if count > MAX_RECORDS {
            return Err(RecordError::LimitExceeded);
        }
        let mut result = Self::default();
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
            if result
                .records
                .last()
                .is_some_and(|previous| compare_key(previous, name, id) != Ordering::Less)
            {
                return Err(RecordError::InvalidImage);
            }
            result.put(name, id, payload)?;
        }
        if !bytes.is_empty() {
            return Err(RecordError::InvalidImage);
        }
        Ok(result)
    }
}

fn compare_key(record: &Record, store: &str, id: u32) -> Ordering {
    (record.store.as_str(), record.id).cmp(&(store, id))
}

fn read<const N: usize>(bytes: &mut &[u8]) -> Result<[u8; N], RecordError> {
    let (word, rest) = bytes
        .split_first_chunk::<N>()
        .ok_or(RecordError::InvalidImage)?;
    *bytes = rest;
    Ok(*word)
}
