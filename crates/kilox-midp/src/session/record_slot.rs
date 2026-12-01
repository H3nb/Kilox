// SPDX-License-Identifier: GPL-3.0-only
#[cfg(feature = "fs")]
use std::fs::{self, File, TryLockError};
use std::io;
#[cfg(feature = "fs")]
use std::io::{Read, Write};
#[cfg(feature = "fs")]
use std::path::{Path, PathBuf};

use kilox_host::{RecordStorage, RecordStorageError};

use kilox_vm::records::{RecordError, SessionRecords, MAX_WIRE_BYTES};

const MAGIC: &[u8; 8] = b"J2MREC\0\0";
const VERSION: u16 = 1;
const HEADER_BYTES: usize = 42;
const MAX_FILE_BYTES: usize = HEADER_BYTES + MAX_WIRE_BYTES + 4;
#[cfg(feature = "fs")]
const COMMITTED_FILE: &str = "records.bin";
#[cfg(feature = "fs")]
const STAGED_FILE: &str = ".records.pending";
#[cfg(feature = "fs")]
const LOCK_FILE: &str = ".records.lock";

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
///
/// The caller supplies an existing private directory and keeps the lease
/// from startup load through the last save. All writers must use this lease
/// protocol. Dropping the lease releases its OS lock.
#[cfg(feature = "fs")]
#[derive(Debug)]
pub struct RecordSlot {
    directory: PathBuf,
    _lock: File,
}

#[cfg(feature = "fs")]
impl RecordSlot {
    pub fn open(directory: &Path) -> Result<Self, RecordSlotError> {
        let directory = fs::canonicalize(directory)?;
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(directory.join(LOCK_FILE))?;
        match lock.try_lock() {
            Ok(()) => Ok(Self {
                directory,
                _lock: lock,
            }),
            Err(TryLockError::WouldBlock) => Err(RecordSlotError::Busy),
            Err(TryLockError::Error(error)) => Err(error.into()),
        }
    }
}

#[cfg(feature = "fs")]
impl RecordStorage for RecordSlot {
    fn load(&self) -> Result<Option<Vec<u8>>, RecordStorageError> {
        let file = match File::open(self.directory.join(COMMITTED_FILE)) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(RecordStorageError::Io(error.to_string())),
        };
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(MAX_FILE_BYTES + 1)
            .map_err(|_| RecordStorageError::AllocationFailed)?;
        file.take((MAX_FILE_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|error| RecordStorageError::Io(error.to_string()))?;
        Ok(Some(bytes))
    }

    fn save(&mut self, bytes: &[u8]) -> Result<(), RecordStorageError> {
        let stage = self.directory.join(STAGED_FILE);
        match fs::remove_file(&stage) {
            Ok(()) => (),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            Err(error) => return Err(RecordStorageError::Io(error.to_string())),
        }
        let mut file =
            File::create_new(&stage).map_err(|error| RecordStorageError::Io(error.to_string()))?;
        let prepared = file.write_all(bytes).and_then(|()| file.sync_all());
        drop(file);
        let committed =
            prepared.and_then(|()| fs::rename(&stage, self.directory.join(COMMITTED_FILE)));
        if committed.is_err() {
            let _ = fs::remove_file(stage);
        }
        committed.map_err(|error| RecordStorageError::Io(error.to_string()))
    }
}

pub(super) fn load_from_storage(
    storage: &dyn RecordStorage,
    digest: &[u8; 32],
) -> Result<Option<SessionRecords>, RecordSlotError> {
    let Some(bytes) = storage.load()? else {
        return Ok(None);
    };
    decode(&bytes, digest).map(Some)
}

pub(super) fn save_to_storage(
    storage: &mut dyn RecordStorage,
    digest: &[u8; 32],
    records: &SessionRecords,
) -> Result<(), RecordSlotError> {
    // Refuse to overwrite a damaged blob or a slot belonging to another package.
    load_from_storage(storage, digest)?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(HEADER_BYTES + records.wire_len() + 4)
        .map_err(|_| RecordSlotError::AllocationFailed)?;
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&VERSION.to_be_bytes());
    bytes.extend_from_slice(digest);
    records.encode_into(&mut bytes);
    bytes.extend_from_slice(&crate::crc32_ieee(&bytes).to_be_bytes());
    storage.save(&bytes).map_err(RecordSlotError::from)
}

fn decode(bytes: &[u8], digest: &[u8; 32]) -> Result<SessionRecords, RecordSlotError> {
    if bytes.len() > MAX_FILE_BYTES {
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
    SessionRecords::decode(records).map_err(RecordSlotError::Records)
}
