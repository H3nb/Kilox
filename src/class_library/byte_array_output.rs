// SPDX-License-Identifier: GPL-3.0-only
//! ByteArrayOutputStream buffer operations derived from the CLDC 1.1 API
//! (12/17/01), including OutputStream.write's low-eight-bit contract.
//!
//! The caller owns buffer/count and any guest array identities. No hidden
//! stream state, host IO, close policy, encoding or guest binding is provided.
//! On growth, install the returned buffer under a new array identity together
//! with its count; the original array and its aliases remain unchanged. A
//! to_byte_array result needs a fresh guest identity even when it is empty.
//! See docs/archive/cldc-library-coverage.md for authority and remaining boundaries.

use std::ops::Range;

pub const DEFAULT_BUFFER_CAPACITY: i32 = 32;
/// Project host policy, aligned with the current maximum byte-array length.
/// Aggregate VM heap accounting remains the caller's responsibility.
pub const MAX_BUFFER_BYTES: usize = 1_048_576;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BufferError {
    InvalidInitialCapacity,
    InvalidCount,
    IndexOutOfBounds,
    LimitExceeded,
    AllocationFailed,
}

/// Count is returned rather than mutated so the caller can commit its fields
/// and any replacement identity together. Errors leave the input buffer intact.
#[derive(Debug, PartialEq, Eq)]
pub enum BufferWrite {
    InPlace { count: i32 },
    Replacement { buffer: Vec<i8>, count: i32 },
}

/// Allocate zero-filled storage for the initial Java byte array. The default
/// constructor uses DEFAULT_BUFFER_CAPACITY; a negative size is rejected.
pub fn new_buffer(initial_capacity: i32) -> Result<Vec<i8>, BufferError> {
    let length =
        usize::try_from(initial_capacity).map_err(|_| BufferError::InvalidInitialCapacity)?;
    zero_buffer(length)
}

/// Validate the protected count against the caller's current buffer.
pub fn size(buffer: &[i8], count: i32) -> Result<i32, BufferError> {
    checked_count(buffer.len(), count)?;
    Ok(count)
}

/// Discard valid output without clearing, replacing or reallocating the buffer.
pub fn reset_count(count: &mut i32) {
    *count = 0;
}

/// Logical array length needed by an append. Callers can check their aggregate
/// allocation budget before invoking a writing operation that may allocate.
/// Growth needs the full replacement length: aliases can retain the old array.
/// Growth is a bounded doubling policy, not a Java-specified capacity formula.
pub fn required_buffer_length(
    buffer_length: usize,
    count: i32,
    additional_bytes: usize,
) -> Result<usize, BufferError> {
    Ok(write_layout(buffer_length, count, additional_bytes)?.capacity)
}

/// Append the low eight bits of value, independently of its sign/high bits.
pub fn write_byte(buffer: &mut [i8], count: i32, value: i32) -> Result<BufferWrite, BufferError> {
    write_bytes(buffer, count, &[value as i8], 0, 1)
}

/// Append a range from a distinct source buffer. Null/guest exception mapping
/// belongs to the caller. All range/state/limit checks precede mutation.
/// If the guest source is the same array, use write_buffer_range instead.
pub fn write_bytes(
    buffer: &mut [i8],
    count: i32,
    source: &[i8],
    offset: i32,
    length: i32,
) -> Result<BufferWrite, BufferError> {
    let range = checked_range(source.len(), offset, length)?;
    let layout = write_layout(buffer.len(), count, range.len())?;
    if layout.capacity == buffer.len() {
        buffer[layout.count..layout.end].copy_from_slice(&source[range]);
        Ok(BufferWrite::InPlace {
            count: layout.end as i32,
        })
    } else {
        let mut replacement = grown_buffer(buffer, layout.capacity)?;
        replacement[layout.count..layout.end].copy_from_slice(&source[range]);
        Ok(BufferWrite::Replacement {
            buffer: replacement,
            count: layout.end as i32,
        })
    }
}

/// Buffer primitive for a source range in the destination's own backing array.
/// The selected pre-write bytes are appended even when ranges overlap. Growth
/// reads the original array and leaves every byte of that original unchanged.
pub fn write_buffer_range(
    buffer: &mut [i8],
    count: i32,
    offset: i32,
    length: i32,
) -> Result<BufferWrite, BufferError> {
    let range = checked_range(buffer.len(), offset, length)?;
    let layout = write_layout(buffer.len(), count, range.len())?;
    if layout.capacity == buffer.len() {
        buffer.copy_within(range, layout.count);
        Ok(BufferWrite::InPlace {
            count: layout.end as i32,
        })
    } else {
        let mut replacement = grown_buffer(buffer, layout.capacity)?;
        replacement[layout.count..layout.end].copy_from_slice(&buffer[range]);
        Ok(BufferWrite::Replacement {
            buffer: replacement,
            count: layout.end as i32,
        })
    }
}

/// Copy exactly the valid prefix into separate owned storage. The source
/// buffer/count and later writes cannot change the returned contents.
pub fn to_byte_array(buffer: &[i8], count: i32) -> Result<Vec<i8>, BufferError> {
    let count = checked_count(buffer.len(), count)?;
    let mut copy = zero_buffer(count)?;
    copy.copy_from_slice(&buffer[..count]);
    Ok(copy)
}

struct WriteLayout {
    count: usize,
    end: usize,
    capacity: usize,
}

fn write_layout(
    buffer_length: usize,
    count: i32,
    additional_bytes: usize,
) -> Result<WriteLayout, BufferError> {
    let count = checked_count(buffer_length, count)?;
    let end = count
        .checked_add(additional_bytes)
        .filter(|end| *end <= MAX_BUFFER_BYTES)
        .ok_or(BufferError::LimitExceeded)?;
    let capacity = if end <= buffer_length {
        buffer_length
    } else {
        buffer_length
            .saturating_mul(2)
            .min(MAX_BUFFER_BYTES)
            .max(end)
    };
    Ok(WriteLayout {
        count,
        end,
        capacity,
    })
}

fn checked_count(buffer_length: usize, count: i32) -> Result<usize, BufferError> {
    if buffer_length > MAX_BUFFER_BYTES {
        return Err(BufferError::LimitExceeded);
    }
    usize::try_from(count)
        .ok()
        .filter(|count| *count <= buffer_length)
        .ok_or(BufferError::InvalidCount)
}

fn checked_range(
    buffer_length: usize,
    offset: i32,
    length: i32,
) -> Result<Range<usize>, BufferError> {
    let offset = usize::try_from(offset).map_err(|_| BufferError::IndexOutOfBounds)?;
    let length = usize::try_from(length).map_err(|_| BufferError::IndexOutOfBounds)?;
    let end = offset
        .checked_add(length)
        .filter(|end| *end <= buffer_length)
        .ok_or(BufferError::IndexOutOfBounds)?;
    Ok(offset..end)
}

fn zero_buffer(length: usize) -> Result<Vec<i8>, BufferError> {
    if length > MAX_BUFFER_BYTES {
        return Err(BufferError::LimitExceeded);
    }
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(length)
        .map_err(|_| BufferError::AllocationFailed)?;
    bytes.resize(length, 0);
    Ok(bytes)
}

fn grown_buffer(buffer: &[i8], length: usize) -> Result<Vec<i8>, BufferError> {
    let mut replacement = zero_buffer(length)?;
    replacement[..buffer.len()].copy_from_slice(buffer);
    Ok(replacement)
}
