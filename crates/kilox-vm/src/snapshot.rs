// SPDX-License-Identifier: MPL-2.0
//! Compact, deterministic, zero-dependency binary snapshot wire format.
//!
//! Pre-1.0 policy: snapshots carry a fixed magic header, a single
//! [`SNAPSHOT_SCHEMA_VERSION`], and deterministic program/package digests.
//! Incompatible versions or programs are rejected cleanly without partial
//! state mutation.

use std::fmt;

use kilox_host::{Point, Rect, Surface};

/// Current binary snapshot schema version. Mismatches are rejected cleanly.
///
/// Version 4 encodes all user and profile class IDs as indexed user classes.
/// Earlier snapshots are rejected with [`SnapshotError::UnsupportedVersion`].
pub const SNAPSHOT_SCHEMA_VERSION: u32 = 4;

/// Magic header for standalone `kilox-vm` snapshots (`SchedulerMachine`).
pub const VM_SNAPSHOT_MAGIC: [u8; 8] = *b"KLOXVM\0\0";

/// Upper bound on accepted snapshot bytes (96 MiB) to bound untrusted input.
pub const MAX_SNAPSHOT_BYTES: usize = 96 * 1024 * 1024;

/// Errors returned while encoding or restoring a VM or session snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SnapshotError {
    /// Snapshot bytes are truncated, malformed, or contain invalid discriminants.
    CorruptData,
    /// Snapshot magic bytes do not match the expected format.
    InvalidMagic,
    /// Snapshot schema version does not match [`SNAPSHOT_SCHEMA_VERSION`].
    UnsupportedVersion { found: u32, expected: u32 },
    /// Trailing CRC-32 checksum did not match the snapshot payload.
    ChecksumMismatch,
    /// Snapshot belongs to a different JAR package digest.
    PackageMismatch,
    /// Snapshot belongs to a different prepared `IntProgram` layout or screen geometry.
    ProgramMismatch,
    /// A guest `Graphics3D` render pass is still bound; release it before saving.
    UnresolvedRenderPass,
    /// A live host-callback token is pending and cannot be serialized across sessions.
    UnsupportedPendingHostCall,
    /// Restoring the snapshot would exceed the host's configured heap or resource limits.
    LimitExceeded,
    /// A guest `PackageInputStream` entry is missing or changed size in the package archive.
    MissingResource,
    /// Snapshot heap, frame, monitor, or UI invariants failed validation.
    InvalidState,
    /// Missing, inconsistent or unsupported startup continuation.
    IncompatibleBootPhase,
    /// Durable RMS storage rejected persisting the restored session records.
    RecordStorageCommit,
    /// Underlying VM execution error during surface sync or resource read.
    Execution(crate::execution::ExecutionError),
    /// Host memory allocation failed while reserving snapshot buffers.
    AllocationFailed,
}

impl fmt::Display for SnapshotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CorruptData => f.write_str("corrupt or truncated snapshot data"),
            Self::InvalidMagic => f.write_str("invalid snapshot header magic"),
            Self::UnsupportedVersion { found, expected } => {
                write!(
                    f,
                    "unsupported snapshot schema version {found} (expected {expected})"
                )
            }
            Self::ChecksumMismatch => f.write_str("snapshot checksum mismatch"),
            Self::PackageMismatch => f.write_str("snapshot belongs to a different JAR package"),
            Self::ProgramMismatch => {
                f.write_str("snapshot program layout or screen dimensions do not match")
            }
            Self::UnresolvedRenderPass => {
                f.write_str("cannot save snapshot while a 3D render target is bound")
            }
            Self::UnsupportedPendingHostCall => {
                f.write_str("cannot save snapshot with a pending host callback")
            }
            Self::LimitExceeded => f.write_str("snapshot exceeds configured resource limits"),
            Self::MissingResource => {
                f.write_str("open package resource stream could not be reopened")
            }
            Self::IncompatibleBootPhase => {
                f.write_str("snapshot boot phase is ambiguous or unsupported")
            }
            Self::InvalidState => f.write_str("snapshot failed VM state validation"),
            Self::RecordStorageCommit => {
                f.write_str("failed to commit restored RMS records to durable storage")
            }
            Self::Execution(err) => write!(f, "VM execution error during snapshot: {err:?}"),
            Self::AllocationFailed => f.write_str("snapshot memory allocation failed"),
        }
    }
}

impl std::error::Error for SnapshotError {}

impl From<crate::execution::ExecutionError> for SnapshotError {
    fn from(error: crate::execution::ExecutionError) -> Self {
        Self::Execution(error)
    }
}

const fn make_crc32_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut crc = i as u32;
        let mut bit = 0;
        while bit < 8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
            bit += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
}

const CRC32_TABLE: [u32; 256] = make_crc32_table();

/// Standard IEEE 802.3 CRC-32 checksum (bit-for-bit compatible with ZIP/PNG CRC-32).
pub fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in bytes {
        crc = (crc >> 8) ^ CRC32_TABLE[((crc ^ u32::from(byte)) & 0xff) as usize];
    }
    !crc
}

/// Fallible little-endian binary writer backed by a caller-owned `Vec<u8>`.
pub struct Encoder<'a> {
    out: &'a mut Vec<u8>,
}

impl<'a> Encoder<'a> {
    pub fn new(out: &'a mut Vec<u8>) -> Self {
        Self { out }
    }

    pub fn reserve(&mut self, additional: usize) -> Result<(), SnapshotError> {
        let next = self
            .out
            .len()
            .checked_add(additional)
            .ok_or(SnapshotError::LimitExceeded)?;
        if next > MAX_SNAPSHOT_BYTES {
            return Err(SnapshotError::LimitExceeded);
        }
        self.out
            .try_reserve(additional)
            .map_err(|_| SnapshotError::AllocationFailed)
    }

    pub fn write_bytes(&mut self, bytes: &[u8]) -> Result<(), SnapshotError> {
        self.reserve(bytes.len())?;
        self.out.extend_from_slice(bytes);
        Ok(())
    }

    pub fn write_u8(&mut self, value: u8) -> Result<(), SnapshotError> {
        self.reserve(1)?;
        self.out.push(value);
        Ok(())
    }

    pub fn write_bool(&mut self, value: bool) -> Result<(), SnapshotError> {
        self.write_u8(u8::from(value))
    }

    pub fn write_u16(&mut self, value: u16) -> Result<(), SnapshotError> {
        self.write_bytes(&value.to_le_bytes())
    }

    pub fn write_i16(&mut self, value: i16) -> Result<(), SnapshotError> {
        self.write_bytes(&value.to_le_bytes())
    }

    pub fn write_u32(&mut self, value: u32) -> Result<(), SnapshotError> {
        self.write_bytes(&value.to_le_bytes())
    }

    pub fn write_i32(&mut self, value: i32) -> Result<(), SnapshotError> {
        self.write_bytes(&value.to_le_bytes())
    }

    pub fn write_u64(&mut self, value: u64) -> Result<(), SnapshotError> {
        self.write_bytes(&value.to_le_bytes())
    }

    pub fn write_i64(&mut self, value: i64) -> Result<(), SnapshotError> {
        self.write_bytes(&value.to_le_bytes())
    }

    /// Encodes a non-negative integer in unsigned LEB128 (compact for small counts/indices).
    pub fn write_var_u64(&mut self, mut value: u64) -> Result<(), SnapshotError> {
        let mut buf = [0u8; 10];
        let mut len = 0;
        loop {
            let mut byte = (value & 0x7f) as u8;
            value >>= 7;
            if value != 0 {
                byte |= 0x80;
            }
            buf[len] = byte;
            len += 1;
            if value == 0 {
                break;
            }
        }
        self.write_bytes(&buf[..len])
    }

    pub fn write_usize(&mut self, value: usize) -> Result<(), SnapshotError> {
        let value = u64::try_from(value).map_err(|_| SnapshotError::LimitExceeded)?;
        self.write_var_u64(value)
    }

    pub fn write_len_bytes(&mut self, bytes: &[u8]) -> Result<(), SnapshotError> {
        self.write_usize(bytes.len())?;
        self.write_bytes(bytes)
    }

    pub fn write_str(&mut self, text: &str) -> Result<(), SnapshotError> {
        self.write_len_bytes(text.as_bytes())
    }

    pub fn write_point(&mut self, point: Point) -> Result<(), SnapshotError> {
        self.write_i32(point.x)?;
        self.write_i32(point.y)
    }

    pub fn write_rect(&mut self, rect: Rect) -> Result<(), SnapshotError> {
        self.write_point(rect.origin)?;
        self.write_u32(rect.width)?;
        self.write_u32(rect.height)
    }

    pub fn write_surface(&mut self, surface: &Surface) -> Result<(), SnapshotError> {
        let (width, height) = surface.dimensions();
        self.write_u32(width)?;
        self.write_u32(height)?;
        let pixels = surface.pixels();
        self.reserve(
            pixels
                .len()
                .checked_mul(4)
                .ok_or(SnapshotError::LimitExceeded)?,
        )?;
        for &pixel in pixels {
            self.out.extend_from_slice(&pixel.to_le_bytes());
        }
        Ok(())
    }

    pub fn finish_crc32(&mut self) -> Result<(), SnapshotError> {
        let crc = crc32_ieee(self.out);
        self.write_u32(crc)
    }
}

/// Bounds-checked binary reader over an untrusted byte slice.
pub struct Decoder<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Decoder<'a> {
    /// Creates a reader over `bytes` directly (without envelope checksum validation).
    pub fn new(bytes: &'a [u8]) -> Result<Self, SnapshotError> {
        if bytes.len() > MAX_SNAPSHOT_BYTES {
            return Err(SnapshotError::LimitExceeded);
        }
        Ok(Self { bytes, offset: 0 })
    }

    /// Validates the trailing little-endian IEEE CRC-32 and returns a reader over the body.
    pub fn new_checked_crc32(bytes: &'a [u8]) -> Result<Self, SnapshotError> {
        if bytes.len() > MAX_SNAPSHOT_BYTES {
            return Err(SnapshotError::LimitExceeded);
        }
        let (body, checksum) = bytes
            .split_last_chunk::<4>()
            .ok_or(SnapshotError::CorruptData)?;
        let expected = u32::from_le_bytes(*checksum);
        if crc32_ieee(body) != expected {
            return Err(SnapshotError::ChecksumMismatch);
        }
        Ok(Self {
            bytes: body,
            offset: 0,
        })
    }

    pub fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.offset)
    }

    pub fn expect_eof(&self) -> Result<(), SnapshotError> {
        if self.offset == self.bytes.len() {
            Ok(())
        } else {
            Err(SnapshotError::CorruptData)
        }
    }

    pub fn read_slice(&mut self, len: usize) -> Result<&'a [u8], SnapshotError> {
        let end = self
            .offset
            .checked_add(len)
            .ok_or(SnapshotError::CorruptData)?;
        let slice = self
            .bytes
            .get(self.offset..end)
            .ok_or(SnapshotError::CorruptData)?;
        self.offset = end;
        Ok(slice)
    }

    pub fn read_array<const N: usize>(&mut self) -> Result<[u8; N], SnapshotError> {
        let slice = self.read_slice(N)?;
        slice.try_into().map_err(|_| SnapshotError::CorruptData)
    }

    pub fn read_u8(&mut self) -> Result<u8, SnapshotError> {
        Ok(self.read_array::<1>()?[0])
    }

    pub fn read_bool(&mut self) -> Result<bool, SnapshotError> {
        match self.read_u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(SnapshotError::CorruptData),
        }
    }

    pub fn read_u16(&mut self) -> Result<u16, SnapshotError> {
        Ok(u16::from_le_bytes(self.read_array::<2>()?))
    }

    pub fn read_i16(&mut self) -> Result<i16, SnapshotError> {
        Ok(i16::from_le_bytes(self.read_array::<2>()?))
    }

    pub fn read_u32(&mut self) -> Result<u32, SnapshotError> {
        Ok(u32::from_le_bytes(self.read_array::<4>()?))
    }

    pub fn read_i32(&mut self) -> Result<i32, SnapshotError> {
        Ok(i32::from_le_bytes(self.read_array::<4>()?))
    }

    pub fn read_u64(&mut self) -> Result<u64, SnapshotError> {
        Ok(u64::from_le_bytes(self.read_array::<8>()?))
    }

    pub fn read_i64(&mut self) -> Result<i64, SnapshotError> {
        Ok(i64::from_le_bytes(self.read_array::<8>()?))
    }

    pub fn read_var_u64(&mut self) -> Result<u64, SnapshotError> {
        let mut value = 0u64;
        let mut shift = 0u32;
        for _ in 0..10 {
            let byte = self.read_u8()?;
            let low = u64::from(byte & 0x7f);
            if shift == 63 && low > 1 {
                return Err(SnapshotError::CorruptData);
            }
            value |= low << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
            shift += 7;
        }
        Err(SnapshotError::CorruptData)
    }

    pub fn read_usize(&mut self, max: usize) -> Result<usize, SnapshotError> {
        let raw = self.read_var_u64()?;
        let value = usize::try_from(raw).map_err(|_| SnapshotError::LimitExceeded)?;
        if value > max {
            return Err(SnapshotError::LimitExceeded);
        }
        Ok(value)
    }

    pub fn read_len_bytes(&mut self, max: usize) -> Result<Vec<u8>, SnapshotError> {
        let len = self.read_usize(max)?;
        let slice = self.read_slice(len)?;
        let mut out = Vec::new();
        out.try_reserve_exact(len)
            .map_err(|_| SnapshotError::AllocationFailed)?;
        out.extend_from_slice(slice);
        Ok(out)
    }

    pub fn read_string(&mut self, max_bytes: usize) -> Result<String, SnapshotError> {
        let bytes = self.read_len_bytes(max_bytes)?;
        String::from_utf8(bytes).map_err(|_| SnapshotError::CorruptData)
    }

    pub fn read_point(&mut self) -> Result<Point, SnapshotError> {
        Ok(Point {
            x: self.read_i32()?,
            y: self.read_i32()?,
        })
    }

    pub fn read_rect(&mut self) -> Result<Rect, SnapshotError> {
        Ok(Rect {
            origin: self.read_point()?,
            width: self.read_u32()?,
            height: self.read_u32()?,
        })
    }

    pub fn read_surface(&mut self) -> Result<Surface, SnapshotError> {
        let width = self.read_u32()?;
        let height = self.read_u32()?;
        let mut surface =
            Surface::new(width, height, 0).map_err(|_| SnapshotError::LimitExceeded)?;
        let pixel_count = surface.pixels().len();
        let raw_bytes = pixel_count
            .checked_mul(4)
            .ok_or(SnapshotError::LimitExceeded)?;
        let slice = self.read_slice(raw_bytes)?;
        for (dst, &word) in surface
            .pixels_mut()
            .iter_mut()
            .zip(slice.as_chunks::<4>().0)
        {
            *dst = u32::from_le_bytes(word);
        }
        surface.recompute_alpha_class();
        Ok(surface)
    }
}

/// Computes the FIPS 180-4 SHA-256 digest of `bytes`.
pub fn sha256(bytes: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256Hasher::new();
    hasher.update(bytes);
    hasher.finalize()
}

/// Minimal pure-Rust FIPS 180-4 SHA-256 hasher for deterministic `IntProgram` layout digests.
pub(crate) struct Sha256Hasher {
    state: [u32; 8],
    block: [u8; 64],
    block_len: usize,
    total_bytes: u64,
}

impl Sha256Hasher {
    pub(crate) fn new() -> Self {
        Self {
            state: [
                0x6a09_e667,
                0xbb67_ae85,
                0x3c6e_f372,
                0xa54f_f53a,
                0x510e_527f,
                0x9b05_688c,
                0x1f83_d9ab,
                0x5be0_cd19,
            ],
            block: [0; 64],
            block_len: 0,
            total_bytes: 0,
        }
    }

    pub(crate) fn update(&mut self, mut data: &[u8]) {
        self.total_bytes = self.total_bytes.wrapping_add(data.len() as u64);
        if self.block_len > 0 {
            let take = (64 - self.block_len).min(data.len());
            self.block[self.block_len..self.block_len + take].copy_from_slice(&data[..take]);
            self.block_len += take;
            data = &data[take..];
            if self.block_len == 64 {
                let block = self.block;
                self.compress(&block);
                self.block_len = 0;
            }
        }
        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            self.compress(&block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.block[..data.len()].copy_from_slice(data);
            self.block_len = data.len();
        }
    }

    pub(crate) fn update_u64(&mut self, value: u64) {
        self.update(&value.to_le_bytes());
    }

    pub(crate) fn update_u16(&mut self, value: u16) {
        self.update(&value.to_le_bytes());
    }

    pub(crate) fn update_len_bytes(&mut self, bytes: &[u8]) {
        self.update_u64(bytes.len() as u64);
        self.update(bytes);
    }

    pub(crate) fn finalize(mut self) -> [u8; 32] {
        let bit_len = self.total_bytes.wrapping_mul(8);
        self.update(&[0x80]);
        if self.block_len > 56 {
            self.block[self.block_len..64].fill(0);
            let block = self.block;
            self.compress(&block);
            self.block_len = 0;
        }
        self.block[self.block_len..56].fill(0);
        self.block[56..64].copy_from_slice(&bit_len.to_be_bytes());
        let block = self.block;
        self.compress(&block);

        let mut out = [0u8; 32];
        for (dst, word) in out.as_chunks_mut::<4>().0.iter_mut().zip(self.state) {
            *dst = word.to_be_bytes();
        }
        out
    }

    fn compress(&mut self, block: &[u8; 64]) {
        const K: [u32; 64] = [
            0x428a_2f98,
            0x7137_4491,
            0xb5c0_fbcf,
            0xe9b5_dba5,
            0x3956_c25b,
            0x59f1_11f1,
            0x923f_82a4,
            0xab1c_5ed5,
            0xd807_aa98,
            0x1283_5b01,
            0x2431_85be,
            0x550c_7dc3,
            0x72be_5d74,
            0x80de_b1fe,
            0x9bdc_06a7,
            0xc19b_f174,
            0xe49b_69c1,
            0xefbe_4786,
            0x0fc1_9dc6,
            0x240c_a1cc,
            0x2de9_2c6f,
            0x4a74_84aa,
            0x5cb0_a9dc,
            0x76f9_88da,
            0x983e_5152,
            0xa831_c66d,
            0xb003_27c8,
            0xbf59_7fc7,
            0xc6e0_0bf3,
            0xd5a7_9147,
            0x06ca_6351,
            0x1429_2967,
            0x27b7_0a85,
            0x2e1b_2138,
            0x4d2c_6dfc,
            0x5338_0d13,
            0x650a_7354,
            0x766a_0abb,
            0x81c2_c92e,
            0x9272_2c85,
            0xa2bf_e8a1,
            0xa81a_664b,
            0xc24b_8b70,
            0xc76c_51a3,
            0xd192_e819,
            0xd699_0624,
            0xf40e_3585,
            0x106a_a070,
            0x19a4_c116,
            0x1e37_6c08,
            0x2748_774c,
            0x34b0_bcb5,
            0x391c_0cb3,
            0x4ed8_aa4a,
            0x5b9c_ca4f,
            0x682e_6ff3,
            0x748f_82ee,
            0x78a5_636f,
            0x84c8_7814,
            0x8cc7_0208,
            0x90be_fffa,
            0xa450_6ceb,
            0xbef9_a3f7,
            0xc671_78f2,
        ];
        let mut w = [0u32; 64];
        for (i, &chunk) in block.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(chunk);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_nist_abc_vector() {
        let digest = sha256(b"abc");
        let expected: [u8; 32] = [
            0xba, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea, 0x41, 0x41, 0x40, 0xde, 0x5d, 0xae,
            0x22, 0x23, 0xb0, 0x03, 0x61, 0xa3, 0x96, 0x17, 0x7a, 0x9c, 0xb4, 0x10, 0xff, 0x61,
            0xf2, 0x00, 0x15, 0xad,
        ];
        assert_eq!(digest, expected);
        let empty_expected: [u8; 32] = [
            0xe3, 0xb0, 0xc4, 0x42, 0x98, 0xfc, 0x1c, 0x14, 0x9a, 0xfb, 0xf4, 0xc8, 0x99, 0x6f,
            0xb9, 0x24, 0x27, 0xae, 0x41, 0xe4, 0x64, 0x9b, 0x93, 0x4c, 0xa4, 0x95, 0x99, 0x1b,
            0x78, 0x52, 0xb8, 0x55,
        ];
        assert_eq!(sha256(b""), empty_expected);
    }

    #[test]
    fn crc32_and_varint_roundtrip() {
        assert_eq!(crc32_ieee(b"123456789"), 0xcbf4_3926);
        let mut buf = Vec::new();
        let mut enc = Encoder::new(&mut buf);
        for v in [0u64, 1, 127, 128, 16_384, u32::MAX as u64, u64::MAX] {
            enc.write_var_u64(v).unwrap();
        }
        enc.finish_crc32().unwrap();
        let mut dec = Decoder::new_checked_crc32(&buf).unwrap();
        for expected in [0u64, 1, 127, 128, 16_384, u32::MAX as u64, u64::MAX] {
            assert_eq!(dec.read_var_u64().unwrap(), expected);
        }
        dec.expect_eof().unwrap();

        buf[0] ^= 0x01;
        assert_eq!(
            Decoder::new_checked_crc32(&buf).err(),
            Some(SnapshotError::ChecksumMismatch)
        );
    }
}
