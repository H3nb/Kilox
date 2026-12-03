// SPDX-License-Identifier: GPL-3.0-only
//! Host-provided durable byte-blob storage contracts for MIDP RecordStore (RMS).

use std::fmt;

#[cfg(feature = "std-fs")]
mod file;
#[cfg(feature = "std-fs")]
pub use file::FileRecordStorage;

/// Failure reported by an explicitly attached durable record storage backend.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum RecordStorageError {
    /// Backend I/O or host persistence failure.
    Io(String),
    /// Storage slot is currently leased or locked by another instance.
    Busy,
    /// Persisted blob exceeds the allowed size budget.
    LimitExceeded,
    /// Memory allocation failed while loading or staging a blob.
    AllocationFailed,
}

impl fmt::Display for RecordStorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(message) => write!(f, "record storage I/O error: {message}"),
            Self::Busy => f.write_str("record storage is busy or locked"),
            Self::LimitExceeded => f.write_str("record storage payload exceeds size limit"),
            Self::AllocationFailed => f.write_str("record storage allocation failed"),
        }
    }
}

impl std::error::Error for RecordStorageError {}

/// Explicit host-provided durable storage for MIDP RecordStore (RMS) state.
///
/// The MIDP session owns the package-bound RMS wire envelope (header,
/// SHA-256 package digest, CRC32) and delegates only raw byte persistence to
/// the embedding host (local filesystem, Android SAF, iOS sandbox, Web
/// IndexedDB/localStorage, or an in-memory test double).
pub trait RecordStorage: Send {
    /// Loads the last committed RMS blob, or `Ok(None)` if no blob exists yet.
    fn load(&self) -> Result<Option<Vec<u8>>, RecordStorageError>;

    /// Atomically persists the provided RMS blob.
    fn save(&mut self, data: &[u8]) -> Result<(), RecordStorageError>;
}
