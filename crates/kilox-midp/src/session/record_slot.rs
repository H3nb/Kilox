// SPDX-License-Identifier: MPL-2.0
use std::io;
#[cfg(feature = "fs")]
use std::path::Path;

#[allow(unused_imports)]
use crate::profile::extensions::*;
#[cfg(feature = "fs")]
use kilox_host::storage::FileRecordStorage;
use kilox_host::{RecordStorage, RecordStorageError};

use crate::records::{RecordError, RecordLimits, SessionRecords};

const MAGIC: &[u8; 8] = b"J2MREC\0\0";
const VERSION: u16 = 1;
const HEADER_BYTES: usize = 42;

const fn max_file_bytes(limits: RecordLimits) -> usize {
    HEADER_BYTES + limits.max_wire_bytes() + 4
}

#[derive(Debug)]
#[non_exhaustive]
pub enum RecordSlotError {
    Io(io::Error),
    Storage(RecordStorageError),
    Busy,
    InvalidImage,
    UnsupportedVersion,
    ChecksumMismatch,
    PackageMismatch,
    AllocationFailed,
    RecordsInUse,
    /// An import requires a fresh runtime before execution or restore.
    NotFresh,
    AlreadyAttached,
    Records(RecordError),
}

impl From<io::Error> for RecordSlotError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<RecordStorageError> for RecordSlotError {
    fn from(error: RecordStorageError) -> Self {
        match error {
            RecordStorageError::Io(message) => Self::Io(io::Error::other(message)),
            RecordStorageError::Busy => Self::Busy,
            RecordStorageError::LimitExceeded => Self::InvalidImage,
            RecordStorageError::AllocationFailed => Self::AllocationFailed,
            other => Self::Storage(other),
        }
    }
}

/// Exclusive host lease for one application's record directory.
#[cfg(feature = "fs")]
#[derive(Debug)]
pub struct RecordSlot(FileRecordStorage);

#[cfg(feature = "fs")]
impl RecordSlot {
    pub fn open(directory: &Path) -> Result<Self, RecordSlotError> {
        Self::open_with_limits(directory, RecordLimits::default())
    }

    pub fn open_with_limits(
        directory: &Path,
        limits: RecordLimits,
    ) -> Result<Self, RecordSlotError> {
        FileRecordStorage::try_open(directory, max_file_bytes(limits))?
            .map(Self)
            .ok_or(RecordSlotError::Busy)
    }
}

#[cfg(feature = "fs")]
impl RecordStorage for RecordSlot {
    fn load(&self) -> Result<Option<Vec<u8>>, RecordStorageError> {
        self.0.load()
    }

    fn save(&mut self, bytes: &[u8]) -> Result<(), RecordStorageError> {
        self.0.save(bytes)
    }
}

pub(super) fn load_from_storage(
    storage: &dyn RecordStorage,
    digest: &[u8; 32],
    limits: RecordLimits,
) -> Result<Option<SessionRecords>, RecordSlotError> {
    let Some(bytes) = storage.load()? else {
        return Ok(None);
    };
    decode(&bytes, digest, limits).map(Some)
}

pub(super) fn save_to_storage(
    storage: &mut dyn RecordStorage,
    digest: &[u8; 32],
    records: &SessionRecords,
) -> Result<(), RecordSlotError> {
    // Refuse to overwrite a damaged blob or a slot belonging to another package.
    load_from_storage(storage, digest, records.limits())?;
    storage
        .save(&encode(digest, records)?)
        .map_err(RecordSlotError::from)
}

pub(super) fn encode(
    digest: &[u8; 32],
    records: &SessionRecords,
) -> Result<Vec<u8>, RecordSlotError> {
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(HEADER_BYTES + records.wire_len() + 4)
        .map_err(|_| RecordSlotError::AllocationFailed)?;
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&VERSION.to_be_bytes());
    bytes.extend_from_slice(digest);
    records.encode_into(&mut bytes);
    bytes.extend_from_slice(&crate::crc32_ieee(&bytes).to_be_bytes());
    Ok(bytes)
}

pub(super) fn decode(
    bytes: &[u8],
    digest: &[u8; 32],
    limits: RecordLimits,
) -> Result<SessionRecords, RecordSlotError> {
    if bytes.len() > max_file_bytes(limits) {
        return Err(RecordSlotError::InvalidImage);
    }
    let (body, checksum) = bytes
        .split_last_chunk::<4>()
        .ok_or(RecordSlotError::InvalidImage)?;
    let (header, records) = body
        .split_first_chunk::<HEADER_BYTES>()
        .ok_or(RecordSlotError::InvalidImage)?;
    if &header[..8] != MAGIC {
        return Err(RecordSlotError::InvalidImage);
    }
    if header[8..10] != VERSION.to_be_bytes() {
        return Err(RecordSlotError::UnsupportedVersion);
    }
    if crate::crc32_ieee(body) != u32::from_be_bytes(*checksum) {
        return Err(RecordSlotError::ChecksumMismatch);
    }
    if &header[10..] != digest {
        return Err(RecordSlotError::PackageMismatch);
    }
    SessionRecords::decode_with_limits(records, limits).map_err(RecordSlotError::Records)
}
