// SPDX-License-Identifier: GPL-3.0-only
//! Filesystem-backed RecordStorage for hosts that opt into `std-fs`.

use std::fs::{self, File, TryLockError};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use super::{RecordStorage, RecordStorageError};

const COMMITTED: &str = "records.bin";
const STAGED: &str = ".records.pending";
const LOCK: &str = ".records.lock";

/// Exclusive lease over a host-selected file in an existing private directory.
/// The host selects the size limit. The persisted blob is opaque here.
#[derive(Debug)]
pub struct FileRecordStorage {
    committed: PathBuf,
    staged: PathBuf,
    read_limit: usize,
    _lock: Option<File>,
}

impl FileRecordStorage {
    /// Returns `Ok(None)` when another writer holds the lease.
    pub fn try_open(directory: &Path, max_bytes: usize) -> io::Result<Option<Self>> {
        let directory = fs::canonicalize(directory)?;
        Self::open_paths(
            directory.join(COMMITTED),
            directory.join(STAGED),
            directory.join(LOCK),
            max_bytes,
        )
    }

    /// Opens a named blob in an existing directory. The filename must leave
    /// the adjacent `<name>.pending` and `<name>.lock` paths available.
    /// Returns `Ok(None)` when another writer holds the lease.
    pub fn try_open_file(path: &Path, max_bytes: usize) -> io::Result<Option<Self>> {
        let name = path
            .file_name()
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        let directory = path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let directory = fs::canonicalize(directory)?;
        let mut staged = name.to_os_string();
        staged.push(".pending");
        let mut lock = name.to_os_string();
        lock.push(".lock");
        Self::open_paths(
            directory.join(name),
            directory.join(staged),
            directory.join(lock),
            max_bytes,
        )
    }

    fn open_paths(
        committed: PathBuf,
        staged: PathBuf,
        lock: PathBuf,
        max_bytes: usize,
    ) -> io::Result<Option<Self>> {
        let read_limit = max_bytes
            .checked_add(1)
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        let lock_path = lock;
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)?;
        match classify_lock_result(lock.try_lock())? {
            LockOutcome::Acquired => Ok(Some(Self {
                committed,
                staged,
                read_limit,
                _lock: Some(lock),
            })),
            LockOutcome::Unsupported => {
                // Shared FUSE mounts (such as Android `/storage/emulated/0`) do
                // not implement `flock(2)` and return ENOSYS/EOPNOTSUPP.
                // Atomic staging + rename still protects committed writes.
                drop(lock);
                let _ = fs::remove_file(&lock_path);
                Ok(Some(Self {
                    committed,
                    staged,
                    read_limit,
                    _lock: None,
                }))
            }
            LockOutcome::Busy => Ok(None),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LockOutcome {
    Acquired,
    Unsupported,
    Busy,
}

fn classify_lock_result(result: Result<(), TryLockError>) -> io::Result<LockOutcome> {
    match result {
        Ok(()) => Ok(LockOutcome::Acquired),
        Err(TryLockError::WouldBlock) => Ok(LockOutcome::Busy),
        Err(TryLockError::Error(error)) if error.kind() == io::ErrorKind::Unsupported => {
            Ok(LockOutcome::Unsupported)
        }
        Err(TryLockError::Error(error)) => Err(error),
    }
}

impl RecordStorage for FileRecordStorage {
    fn load(&self) -> Result<Option<Vec<u8>>, RecordStorageError> {
        let file = match File::open(&self.committed) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(io_error(error)),
        };
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(self.read_limit)
            .map_err(|_| RecordStorageError::AllocationFailed)?;
        file.take(self.read_limit as u64)
            .read_to_end(&mut bytes)
            .map_err(io_error)?;
        if bytes.len() == self.read_limit {
            return Err(RecordStorageError::LimitExceeded);
        }
        Ok(Some(bytes))
    }

    fn save(&mut self, bytes: &[u8]) -> Result<(), RecordStorageError> {
        if bytes.len() >= self.read_limit {
            return Err(RecordStorageError::LimitExceeded);
        }
        match fs::remove_file(&self.staged) {
            Ok(()) => (),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            Err(error) => return Err(io_error(error)),
        }
        let mut file = File::create_new(&self.staged).map_err(io_error)?;
        let prepared = file.write_all(bytes).and_then(|()| file.sync_all());
        drop(file);
        let saved = prepared.and_then(|()| fs::rename(&self.staged, &self.committed));
        if saved.is_err() {
            let _ = fs::remove_file(&self.staged);
        }
        saved.map_err(io_error)
    }
}

fn io_error(error: io::Error) -> RecordStorageError {
    RecordStorageError::Io(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_classifier_accepts_unsupported_and_propagates_other_io_errors() {
        assert_eq!(classify_lock_result(Ok(())).unwrap(), LockOutcome::Acquired);
        assert_eq!(
            classify_lock_result(Err(TryLockError::WouldBlock)).unwrap(),
            LockOutcome::Busy
        );
        assert_eq!(
            classify_lock_result(Err(TryLockError::Error(io::Error::from(
                io::ErrorKind::Unsupported
            ))))
            .unwrap(),
            LockOutcome::Unsupported
        );
        let denied = classify_lock_result(Err(TryLockError::Error(io::Error::from(
            io::ErrorKind::PermissionDenied,
        ))))
        .unwrap_err();
        assert_eq!(denied.kind(), io::ErrorKind::PermissionDenied);
    }
}
