// SPDX-License-Identifier: GPL-3.0-only
use j2me_vm::class_library::integral::{
    integer_to_binary_string, integer_to_hex_string, integer_to_octal_string, integer_to_string,
    long_to_string,
};
use j2me_vm::class_library::string::JavaString;

fn assert_text(actual: JavaString, expected: &str) {
    assert_eq!(
        actual.as_units(),
        expected.encode_utf16().collect::<Vec<_>>()
    );
}

#[test]
fn signed_decimal_preserves_zero_and_full_minimum_magnitudes() {
    assert_text(integer_to_string(0, 10).unwrap(), "0");
    assert_text(integer_to_string(i32::MIN, 10).unwrap(), "-2147483648");
    assert_text(integer_to_string(i32::MAX, 10).unwrap(), "2147483647");
    assert_text(
        long_to_string(i64::MIN, 10).unwrap(),
        "-9223372036854775808",
    );
    assert_text(long_to_string(i64::MAX, 10).unwrap(), "9223372036854775807");
}

#[test]
fn radix_changes_digits_and_out_of_range_radix_uses_decimal() {
    assert_text(integer_to_string(35, 36).unwrap(), "z");
    assert_text(integer_to_string(36, 36).unwrap(), "10");
    assert_text(integer_to_string(-31, 16).unwrap(), "-1f");
    assert_text(long_to_string(511, 8).unwrap(), "777");
    assert_text(long_to_string(i64::MIN, 16).unwrap(), "-8000000000000000");
    for radix in [i32::MIN, -1, 0, 1, 37, i32::MAX] {
        assert_text(integer_to_string(-31, radix).unwrap(), "-31");
        assert_text(
            long_to_string(i64::MIN, radix).unwrap(),
            "-9223372036854775808",
        );
    }
}

#[test]
fn binary_minimum_long_fits_and_signed_format_keeps_its_sign() {
    assert_text(
        long_to_string(i64::MIN, 2).unwrap(),
        "-1000000000000000000000000000000000000000000000000000000000000000",
    );
    assert_text(integer_to_string(-1, 2).unwrap(), "-1");
    assert_text(integer_to_string(5, 2).unwrap(), "101");
}

#[test]
fn unsigned_int_formats_reinterpret_32_bits_without_leading_zeroes_or_sign() {
    assert_text(integer_to_hex_string(-1).unwrap(), "ffffffff");
    assert_text(integer_to_hex_string(i32::MIN).unwrap(), "80000000");
    assert_text(integer_to_hex_string(15).unwrap(), "f");
    assert_text(integer_to_octal_string(-1).unwrap(), "37777777777");
    assert_text(integer_to_octal_string(i32::MIN).unwrap(), "20000000000");
    assert_text(
        integer_to_binary_string(-1).unwrap(),
        "11111111111111111111111111111111",
    );
    assert_text(integer_to_binary_string(5).unwrap(), "101");
    assert_text(integer_to_hex_string(0).unwrap(), "0");
    assert_text(integer_to_octal_string(0).unwrap(), "0");
    assert_text(integer_to_binary_string(0).unwrap(), "0");
}
