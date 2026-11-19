// SPDX-License-Identifier: GPL-3.0-only
use std::fs::{self, File, TryLockError};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use super::records::{RecordError, SessionRecords, MAX_WIRE_BYTES};

const MAGIC: &[u8; 8] = b"J2MREC\0\0";
const VERSION: u16 = 1;
const HEADER_BYTES: usize = 42;
const MAX_FILE_BYTES: usize = HEADER_BYTES + MAX_WIRE_BYTES + 4;
const COMMITTED_FILE: &str = "records.bin";
const STAGED_FILE: &str = ".records.pending";
const LOCK_FILE: &str = ".records.lock";

#[derive(Debug)]
pub enum RecordSlotError {
    Io(io::Error),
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

/// Exclusive host lease for one application's record directory.
///
/// The caller supplies an existing private directory and keeps the lease
/// from startup load through the last save. All writers must use this lease
/// protocol. Dropping the lease releases its OS lock.
#[derive(Debug)]
pub struct RecordSlot {
    directory: PathBuf,
    _lock: File,
}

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

    pub(super) fn load(
        &self,
        digest: &[u8; 32],
    ) -> Result<Option<SessionRecords>, RecordSlotError> {
        let file = match File::open(self.directory.join(COMMITTED_FILE)) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(MAX_FILE_BYTES + 1)
            .map_err(|_| RecordSlotError::AllocationFailed)?;
        file.take((MAX_FILE_BYTES + 1) as u64)
            .read_to_end(&mut bytes)?;
        decode(&bytes, digest).map(Some)
    }

    pub(super) fn save(
        &mut self,
        digest: &[u8; 32],
        records: &SessionRecords,
    ) -> Result<(), RecordSlotError> {
        // Refuse to overwrite a damaged file or a slot belonging to another package.
        self.load(digest)?;
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(HEADER_BYTES + records.wire_len() + 4)
            .map_err(|_| RecordSlotError::AllocationFailed)?;
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&VERSION.to_be_bytes());
        bytes.extend_from_slice(digest);
        records.encode_into(&mut bytes);
        bytes.extend_from_slice(&rawzip::crc32(&bytes).to_be_bytes());

        let stage = self.directory.join(STAGED_FILE);
        match fs::remove_file(&stage) {
            Ok(()) => (),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            Err(error) => return Err(error.into()),
        }
        let mut file = File::create_new(&stage)?;
        let prepared = file.write_all(&bytes).and_then(|()| file.sync_all());
        drop(file);
        let committed =
            prepared.and_then(|()| fs::rename(&stage, self.directory.join(COMMITTED_FILE)));
        if committed.is_err() {
            let _ = fs::remove_file(stage);
        }
        committed.map_err(RecordSlotError::Io)
    }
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
    if rawzip::crc32(body) != u32::from_be_bytes(*checksum) {
        return Err(RecordSlotError::ChecksumMismatch);
    }
    if &header[10..] != digest {
        return Err(RecordSlotError::PackageMismatch);
    }
    SessionRecords::decode(records).map_err(RecordSlotError::Records)
}
