// SPDX-License-Identifier: GPL-3.0-only
//! ZIP header, extra-field, data-descriptor, and entry-range validation helpers.

use std::ops::Range;

use rawzip::extra_fields::{ExtraFieldId, ExtraFields};

use super::ArchiveError;

const JAR_MARKER_EXTRA_ID: u16 = 0xCAFE;
const TRUNCATED_JAR_MARKER: [u8; 2] = JAR_MARKER_EXTRA_ID.to_le_bytes();

#[derive(Clone, Copy)]
pub(super) struct ExtraFieldContext {
    pub compressed_size: u64,
    pub uncompressed_size: u64,
    pub allow_legacy_padding: bool,
    pub allow_truncated_jar_marker: bool,
}

fn is_redundant_zip64(data: &[u8], compressed_size: u64, uncompressed_size: u64) -> bool {
    if compressed_size == u64::from(u32::MAX) || uncompressed_size == u64::from(u32::MAX) {
        return false;
    }
    let Ok(raw) = <[u8; 16]>::try_from(data) else {
        return false;
    };
    let zip64_uncompressed = u64::from_le_bytes([
        raw[0], raw[1], raw[2], raw[3], raw[4], raw[5], raw[6], raw[7],
    ]);
    let zip64_compressed = u64::from_le_bytes([
        raw[8], raw[9], raw[10], raw[11], raw[12], raw[13], raw[14], raw[15],
    ]);
    zip64_uncompressed == uncompressed_size && zip64_compressed == compressed_size
}

pub(super) fn validate_extra_fields(
    mut fields: ExtraFields<'_>,
    ctx: ExtraFieldContext,
) -> Result<bool, ArchiveError> {
    let mut has_jar_marker = false;
    for (id, data) in &mut fields {
        if id == ExtraFieldId::ZIP64 {
            if !is_redundant_zip64(data, ctx.compressed_size, ctx.uncompressed_size) {
                return Err(ArchiveError::UnsupportedFormat);
            }
        } else if id.as_u16() == JAR_MARKER_EXTRA_ID {
            has_jar_marker = true;
        }
    }
    let tail = fields.remaining_bytes();
    // Some legacy packages align stored data by padding the local header
    // after its complete extra fields, or truncate the 0xCAFE JAR marker
    // in the local header by omitting its 2-byte zero length.
    if tail.is_empty()
        || (ctx.allow_legacy_padding && tail.len() < 4 && tail.iter().all(|&byte| byte == 0))
        || (ctx.allow_truncated_jar_marker && tail == TRUNCATED_JAR_MARKER)
    {
        Ok(has_jar_marker)
    } else {
        Err(ArchiveError::Malformed)
    }
}

pub(super) fn descriptor_end(bytes: &[u8], start: usize, expected: [u32; 3]) -> Option<usize> {
    let matches = |body| {
        expected
            .iter()
            .enumerate()
            .all(|(index, word)| read_u32(bytes, body + index * 4) == Some(*word))
    };
    if read_u32(bytes, start) == Some(0x08074b50) && matches(start + 4) {
        Some(start + 16)
    } else {
        matches(start).then_some(start + 12)
    }
}

pub(super) fn verify_entry_ranges(
    ranges: &mut [(Range<usize>, bool)],
    count: usize,
    central_end: usize,
    eocd: usize,
    directory_start: usize,
) -> Result<(), ArchiveError> {
    ranges.sort_unstable_by_key(|(range, _)| range.start);
    let mut cursor = 0usize;
    let mut must_touch = false;
    for (range, next_touch) in ranges.iter() {
        if range.start < cursor || (must_touch && range.start != cursor) {
            return Err(ArchiveError::Malformed);
        }
        cursor = range.end;
        must_touch = *next_touch;
    }
    if ranges.len() != count
        || central_end != eocd
        || cursor > directory_start
        || (must_touch && cursor != directory_start)
    {
        return Err(ArchiveError::Malformed);
    }
    Ok(())
}

pub(super) fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        bytes.get(offset..offset + 2)?.try_into().ok()?,
    ))
}

pub(super) fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        bytes.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_entry_ranges_allows_non_overlapping_gaps_and_rejects_overlap() {
        let mut gapped = vec![(0..10, false), (20..30, false)];
        assert_eq!(verify_entry_ranges(&mut gapped, 2, 100, 100, 50), Ok(()));

        let mut overlapping = vec![(0..25, false), (20..30, false)];
        assert_eq!(
            verify_entry_ranges(&mut overlapping, 2, 100, 100, 50),
            Err(ArchiveError::Malformed)
        );

        let mut missing_desc_gap = vec![(0..10, true), (20..30, false)];
        assert_eq!(
            verify_entry_ranges(&mut missing_desc_gap, 2, 100, 100, 50),
            Err(ArchiveError::Malformed)
        );
    }
}
