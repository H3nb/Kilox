// SPDX-License-Identifier: GPL-3.0-only
use j2me_vm::class_library::byte_array_output::{
    new_buffer, required_buffer_length, reset_count, size, to_byte_array, write_buffer_range,
    write_byte, write_bytes, BufferError, BufferWrite, DEFAULT_BUFFER_CAPACITY, MAX_BUFFER_BYTES,
};

#[test]
fn initial_storage_and_single_byte_writes_preserve_the_low_eight_bits() {
    let mut buffer = new_buffer(DEFAULT_BUFFER_CAPACITY).unwrap();
    assert_eq!(buffer, vec![0; 32]);
    assert_eq!(size(&buffer, 0), Ok(0));
    assert_eq!(new_buffer(-1), Err(BufferError::InvalidInitialCapacity));
    assert!(new_buffer(0).unwrap().is_empty());

    let mut count = 0;
    for value in [0x12345680, -1, i32::MIN, 256] {
        let BufferWrite::InPlace { count: next } = write_byte(&mut buffer, count, value).unwrap()
        else {
            panic!("default capacity must suffice")
        };
        count = next;
    }
    assert_eq!(size(&buffer, count), Ok(4));
    assert_eq!(&buffer[..4], &[-128, -1, 0, 0]);

    let mut empty = new_buffer(0).unwrap();
    let BufferWrite::Replacement { buffer, count } = write_byte(&mut empty, 0, -1).unwrap() else {
        panic!("zero-capacity storage must grow")
    };
    assert_eq!(count, 1);
    assert_eq!(buffer[0], -1);
    assert!(empty.is_empty());
}

#[test]
fn in_place_append_and_growth_expose_the_correct_buffer_identity_boundary() {
    let mut original = vec![1, 2, 71, 72];
    let source = [99, -1, 127, 88];
    assert_eq!(
        write_bytes(&mut original, 2, &source, 1, 2),
        Ok(BufferWrite::InPlace { count: 4 })
    );
    assert_eq!(original, [1, 2, -1, 127]);
    assert_eq!(source, [99, -1, 127, 88]);

    let before = original.clone();
    let required = required_buffer_length(original.len(), 4, 1).unwrap();
    let BufferWrite::Replacement { buffer, count } =
        write_byte(&mut original, 4, 0x12345678).unwrap()
    else {
        panic!("a full array must be replaced")
    };
    assert_eq!(count, 5);
    assert_eq!(buffer.len(), required);
    assert_eq!(&buffer[..5], &[1, 2, -1, 127, 120]);
    assert!(buffer[5..].iter().all(|byte| *byte == 0));
    assert_eq!(original, before);
}

#[test]
fn same_buffer_source_ranges_use_pre_write_bytes_with_and_without_growth() {
    let mut buffer = vec![1, 2, 3, 4, 5, 6, 7, 8];
    assert_eq!(
        write_buffer_range(&mut buffer, 3, 2, 4),
        Ok(BufferWrite::InPlace { count: 7 })
    );
    assert_eq!(buffer, [1, 2, 3, 3, 4, 5, 6, 8]);

    let mut original = vec![1, 2, 3, 4, 5];
    let before = original.clone();
    let BufferWrite::Replacement { buffer, count } =
        write_buffer_range(&mut original, 4, 1, 4).unwrap()
    else {
        panic!("self-range append needs a larger array")
    };
    assert_eq!(count, 8);
    assert_eq!(&buffer[..8], &[1, 2, 3, 4, 2, 3, 4, 5]);
    assert_eq!(original, before);
}

#[test]
fn copies_are_independent_and_reset_reuses_storage_without_clearing_it() {
    let mut buffer = new_buffer(8).unwrap();
    assert_eq!(
        write_bytes(&mut buffer, 0, &[1, -1, 3, 4], 0, 4),
        Ok(BufferWrite::InPlace { count: 4 })
    );
    let mut count = 4;
    let mut copy = to_byte_array(&buffer, count).unwrap();
    assert_eq!(copy, [1, -1, 3, 4]);
    copy[0] = 99;
    assert_eq!(buffer[0], 1);

    let before_reset = buffer.clone();
    reset_count(&mut count);
    assert_eq!(size(&buffer, count), Ok(0));
    assert_eq!(buffer, before_reset);
    assert!(to_byte_array(&buffer, count).unwrap().is_empty());
    assert_eq!(
        write_byte(&mut buffer, count, 17),
        Ok(BufferWrite::InPlace { count: 1 })
    );
    assert_eq!(to_byte_array(&buffer, 1).unwrap(), [17]);
    assert_eq!(copy, [99, -1, 3, 4]);
    assert_eq!(&buffer[1..], &before_reset[1..]);
}

#[test]
fn invalid_ranges_counts_and_resource_limits_fail_before_buffer_mutation() {
    let mut buffer = vec![11, 12, 13, 14];
    let before = buffer.clone();
    for (offset, length) in [(-1, 1), (0, -1), (2, 2), (4, 0), (i32::MAX, i32::MAX)] {
        assert_eq!(
            write_bytes(&mut buffer, 2, &[1, 2, 3], offset, length),
            Err(BufferError::IndexOutOfBounds)
        );
        assert_eq!(buffer, before);
    }
    assert_eq!(
        write_buffer_range(&mut buffer, 2, 3, 2),
        Err(BufferError::IndexOutOfBounds)
    );
    assert_eq!(buffer, before);
    for count in [-1, 5] {
        assert_eq!(
            write_byte(&mut buffer, count, 1),
            Err(BufferError::InvalidCount)
        );
        assert_eq!(size(&buffer, count), Err(BufferError::InvalidCount));
        assert_eq!(
            to_byte_array(&buffer, count),
            Err(BufferError::InvalidCount)
        );
        assert_eq!(buffer, before);
    }
    assert_eq!(
        required_buffer_length(4, 4, usize::MAX),
        Err(BufferError::LimitExceeded)
    );
    assert_eq!(
        required_buffer_length(usize::MAX, 0, 0),
        Err(BufferError::LimitExceeded)
    );
    assert_eq!(
        new_buffer(MAX_BUFFER_BYTES as i32 + 1),
        Err(BufferError::LimitExceeded)
    );

    let mut full = vec![7; MAX_BUFFER_BYTES];
    assert_eq!(
        write_byte(&mut full, MAX_BUFFER_BYTES as i32, 8),
        Err(BufferError::LimitExceeded)
    );
    assert!(full.iter().all(|byte| *byte == 7));
    assert_eq!(
        write_bytes(&mut full, MAX_BUFFER_BYTES as i32, &[], 0, 0),
        Ok(BufferWrite::InPlace {
            count: MAX_BUFFER_BYTES as i32
        })
    );
    assert_eq!(
        write_bytes(&mut buffer, 2, &[], 0, 0),
        Ok(BufferWrite::InPlace { count: 2 })
    );
    assert_eq!(buffer, before);
}
