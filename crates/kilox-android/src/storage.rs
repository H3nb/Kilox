// SPDX-License-Identifier: GPL-3.0-only
use std::fs::{self, File, TryLockError};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use kilox_host::{RecordStorage, RecordStorageError};

// Host-side bound for reading a damaged file. The RMS envelope, including
// its metadata and legacy formats, currently fits in under 300 KiB.
const MAX_BLOB_BYTES: usize = 512 * 1024;

pub(super) struct AppStorage {
    directory: PathBuf,
    _lease: File,
}

impl AppStorage {
    pub(super) fn open(directory: &Path) -> Result<Self, RecordStorageError> {
        if !directory.is_absolute() {
            return Err(RecordStorageError::Io(
                "RMS directory must be an absolute app-private path".into(),
            ));
        }
        fs::create_dir_all(directory).map_err(io_error)?;
        let lease = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(directory.join(".records.lock"))
            .map_err(io_error)?;
        match lease.try_lock() {
            Ok(()) => Ok(Self {
                directory: directory.to_owned(),
                _lease: lease,
            }),
            Err(TryLockError::WouldBlock) => Err(RecordStorageError::Busy),
            Err(TryLockError::Error(error)) => Err(io_error(error)),
        }
    }
}

impl RecordStorage for AppStorage {
    fn load(&self) -> Result<Option<Vec<u8>>, RecordStorageError> {
        let file = match File::open(self.directory.join("records.bin")) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(io_error(error)),
        };
        let mut data = Vec::new();
        data.try_reserve_exact(MAX_BLOB_BYTES + 1)
            .map_err(|_| RecordStorageError::AllocationFailed)?;
        file.take((MAX_BLOB_BYTES + 1) as u64)
            .read_to_end(&mut data)
            .map_err(io_error)?;
        if data.len() > MAX_BLOB_BYTES {
            return Err(RecordStorageError::LimitExceeded);
        }
        Ok(Some(data))
    }

    fn save(&mut self, data: &[u8]) -> Result<(), RecordStorageError> {
        if data.len() > MAX_BLOB_BYTES {
            return Err(RecordStorageError::LimitExceeded);
        }
        let stage = self.directory.join(".records.pending");
        let saved = (|| {
            let mut file = File::create(&stage)?;
            file.write_all(data)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&stage, self.directory.join("records.bin"))
        })();
        if saved.is_err() {
            let _ = fs::remove_file(stage);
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
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn lease_and_atomic_replacement_survive_reopen() {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let directory = std::env::temp_dir().join(format!(
            "kilox-android-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        {
            let mut slot = AppStorage::open(&directory).unwrap();
            assert_eq!(slot.load().unwrap(), None);
            assert!(matches!(
                AppStorage::open(&directory),
                Err(RecordStorageError::Busy)
            ));
            slot.save(b"first").unwrap();
            slot.save(b"second").unwrap();
            assert!(!directory.join(".records.pending").exists());
        }
        {
            let mut slot = AppStorage::open(&directory).unwrap();
            assert_eq!(slot.load().unwrap().as_deref(), Some(b"second".as_slice()));
            let oversized = vec![0; MAX_BLOB_BYTES + 1];
            assert_eq!(
                slot.save(&oversized),
                Err(RecordStorageError::LimitExceeded)
            );
            assert_eq!(slot.load().unwrap().as_deref(), Some(b"second".as_slice()));
            fs::write(directory.join("records.bin"), oversized).unwrap();
            assert_eq!(slot.load(), Err(RecordStorageError::LimitExceeded));
        }
        fs::remove_dir_all(directory).unwrap();
    }
}
