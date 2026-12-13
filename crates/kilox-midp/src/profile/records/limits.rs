// SPDX-License-Identifier: GPL-3.0-only
//! Configurable bounded RMS quota ceilings for `SessionRecords`.

pub(super) const LEGACY_MAX_NAME_BYTES: usize = 64;
pub(super) const MAX_STORE_NAME_BYTES: usize = 128;
pub(super) const MAX_STORE_NAME_CHARS: usize = 32;
pub(super) const MAX_STORES: usize = 256;

#[doc(hidden)]
pub const MAX_RECORDS: usize = 256;
#[doc(hidden)]
pub const MAX_RECORD_BYTES: usize = 64 * 1024;
#[doc(hidden)]
pub const MAX_PAYLOAD_BYTES: usize = 256 * 1024;

/// Absolute upper bounds enforced on all RMS configurations and wire images.
pub const HARD_MAX_STORES: usize = 512;
pub const HARD_MAX_RECORDS: usize = 16_384;
pub const HARD_MAX_RECORD_BYTES: usize = 4 * 1024 * 1024;
pub const HARD_MAX_PAYLOAD_BYTES: usize = 16 * 1024 * 1024;

pub(super) const LEGACY_RECORD_HEADER_BYTES: usize = 1 + 4 + 4;
pub(super) const STORE_HEADER_BYTES: usize = 2 + MAX_STORE_NAME_BYTES + 4 + 4 + 1 + 2;
pub(super) const RECORD_HEADER_BYTES: usize = 4 + 4;

/// Configurable per-session RMS storage ceilings.
///
/// Defaults match Kilox's conservative MIDP 2.0 baseline (256 stores, 256 records,
/// 64 KiB per record, 256 KiB total payload). Hosts can opt into higher ceilings
/// such as [`RecordLimits::large`] for browsers or RPGs while remaining clamped
/// below [`HARD_MAX_STORES`], [`HARD_MAX_RECORDS`], [`HARD_MAX_RECORD_BYTES`],
/// and [`HARD_MAX_PAYLOAD_BYTES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordLimits {
    pub max_stores: usize,
    pub max_records: usize,
    pub max_record_bytes: usize,
    pub max_payload_bytes: usize,
}

impl Default for RecordLimits {
    fn default() -> Self {
        Self {
            max_stores: MAX_STORES,
            max_records: MAX_RECORDS,
            max_record_bytes: MAX_RECORD_BYTES,
            max_payload_bytes: MAX_PAYLOAD_BYTES,
        }
    }
}

impl RecordLimits {
    /// Absolute hard cap on the number of RMS stores per session.
    pub const HARD_MAX_STORES: usize = HARD_MAX_STORES;
    /// Absolute hard cap on the number of RMS records per session.
    pub const HARD_MAX_RECORDS: usize = HARD_MAX_RECORDS;
    /// Absolute hard cap on a single RMS record payload in bytes.
    pub const HARD_MAX_RECORD_BYTES: usize = HARD_MAX_RECORD_BYTES;
    /// Absolute hard cap on total RMS payload bytes per session.
    pub const HARD_MAX_PAYLOAD_BYTES: usize = HARD_MAX_PAYLOAD_BYTES;

    /// Higher opt-in RMS capacity preset for storage-heavy MIDlets (e.g., browsers and RPGs).
    pub const fn large() -> Self {
        Self {
            max_stores: MAX_STORES,
            max_records: 4_096,
            max_record_bytes: 512 * 1024,
            max_payload_bytes: 4 * 1024 * 1024,
        }
    }

    /// Clamps every field to the hard safety ceilings so untrusted inputs stay bounded.
    pub const fn sanitized(self) -> Self {
        let max_stores = if self.max_stores > HARD_MAX_STORES {
            HARD_MAX_STORES
        } else {
            self.max_stores
        };
        let max_records = if self.max_records > HARD_MAX_RECORDS {
            HARD_MAX_RECORDS
        } else {
            self.max_records
        };
        let max_payload_bytes = if self.max_payload_bytes > HARD_MAX_PAYLOAD_BYTES {
            HARD_MAX_PAYLOAD_BYTES
        } else {
            self.max_payload_bytes
        };
        let max_record_bytes = if self.max_record_bytes > HARD_MAX_RECORD_BYTES {
            HARD_MAX_RECORD_BYTES
        } else {
            self.max_record_bytes
        };
        let max_record_bytes = if max_record_bytes > max_payload_bytes {
            max_payload_bytes
        } else {
            max_record_bytes
        };
        Self {
            max_stores,
            max_records,
            max_record_bytes,
            max_payload_bytes,
        }
    }

    /// Maximum encoded RMS wire size permitted under these limits.
    pub const fn max_wire_bytes(self) -> usize {
        let limits = self.sanitized();
        4 + 2
            + limits.max_stores * (STORE_HEADER_BYTES + 8)
            + limits.max_records * RECORD_HEADER_BYTES
            + limits.max_payload_bytes
    }

    pub(super) const fn legacy_max_wire_bytes(self) -> usize {
        let limits = self.sanitized();
        2 + limits.max_records * (LEGACY_RECORD_HEADER_BYTES + LEGACY_MAX_NAME_BYTES)
            + limits.max_payload_bytes
    }
}
