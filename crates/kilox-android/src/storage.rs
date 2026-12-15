// SPDX-License-Identifier: GPL-3.0-only
use std::fs;
use std::io;
use std::path::Path;

use kilox_host::storage::FileRecordStorage;
use kilox_host::RecordStorageError;

// Bound damaged files above `RecordLimits::large()` wire size (~4.3 MiB).
const MAX_BLOB_BYTES: usize = 8 * 1024 * 1024;

pub(super) fn open(directory: &Path) -> Result<FileRecordStorage, RecordStorageError> {
    if !directory.is_absolute() {
        return Err(RecordStorageError::Io(
            "RMS directory must be an absolute app-private path".into(),
        ));
    }
    fs::create_dir_all(directory).map_err(io_error)?;
    FileRecordStorage::try_open(directory, MAX_BLOB_BYTES)
        .map_err(io_error)?
        .ok_or(RecordStorageError::Busy)
}

fn io_error(error: io::Error) -> RecordStorageError {
    RecordStorageError::Io(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use kilox_host::RecordStorage;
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
            let mut slot = open(&directory).unwrap();
            assert_eq!(slot.load().unwrap(), None);
            assert!(matches!(open(&directory), Err(RecordStorageError::Busy)));
            slot.save(b"first").unwrap();
            slot.save(b"second").unwrap();
            assert!(!directory.join(".records.pending").exists());
        }
        {
            let mut slot = open(&directory).unwrap();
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
