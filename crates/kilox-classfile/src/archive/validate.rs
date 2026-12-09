// SPDX-License-Identifier: GPL-3.0-only
//! ZIP header, extra-field, data-descriptor, and entry-range validation helpers.

use std::ops::Range;

use rawzip::extra_fields::{ExtraFieldId, ExtraFields};

use super::ArchiveError;

pub(super) fn validate_extra_fields(
    mut fields: ExtraFields<'_>,
    allow_legacy_padding: bool,
) -> Result<(), ArchiveError> {
    if fields.any(|(id, _)| id == ExtraFieldId::ZIP64) {
        return Err(ArchiveError::UnsupportedFormat);
    }
    let tail = fields.remaining_bytes();
    // Some legacy packages align stored data by padding the local header
    // after its complete extra fields.
    if tail.is_empty()
        || allow_legacy_padding && tail.len() < 4 && tail.iter().all(|&byte| byte == 0)
    {
        Ok(())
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
