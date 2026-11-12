// SPDX-License-Identifier: GPL-3.0-only
use j2me_vm::class_library::random::JavaRandom;

// Vectors were derived from the CLDC 1.1 API's prescribed recurrence using
// independent arbitrary-precision arithmetic, not an external VM or its tests.
#[test]
fn seeded_int_sequence_wraps_java_int_and_advances_exactly_once() {
    let mut random = JavaRandom::new(0);
    let expected = [
        -1_155_484_576,
        -723_955_400,
        1_033_096_058,
        -1_690_734_402,
        -1_557_280_266,
        1_327_362_106,
    ];
    for value in expected {
        assert_eq!(random.next_int(), value);
    }
    assert_eq!(random.state_bits(), 86_990_003_003_491);
}

#[test]
fn next_long_sign_extends_the_low_draw_and_consumes_two_draws() {
    let mut random = JavaRandom::new(0);
    assert_eq!(random.next_long(), -4_962_768_465_676_381_896);
    assert_eq!(random.next_int(), 1_033_096_058);

    let mut mixed = JavaRandom::new(1);
    assert_eq!(mixed.next_int(), -1_155_869_325);
    assert_eq!(mixed.next_long(), 1_853_403_699_951_111_791);
}

#[test]
fn set_seed_restarts_and_only_the_low_48_seed_bits_contribute() {
    let mut random = JavaRandom::new(-1);
    assert_eq!(random.next_int(), 1_155_099_827);
    random.next_long();
    random.set_seed(-1);
    assert_eq!(random.next_int(), 1_155_099_827);

    let mut same_low_bits = JavaRandom::new((1i64 << 48) - 1);
    assert_eq!(same_low_bits.next_int(), 1_155_099_827);
    assert_eq!(same_low_bits, random);
    assert_eq!(JavaRandom::new(7), JavaRandom::new((1i64 << 48) + 7));
}

#[test]
fn raw_state_boundary_preserves_continuation_and_rejects_high_bits() {
    assert_eq!(JavaRandom::from_state_bits(1 << 48), None);
    assert_eq!(JavaRandom::from_state_bits(u64::MAX), None);
    let mut zero = JavaRandom::from_state_bits(0).unwrap();
    assert_eq!(zero.next_int(), 0);
    assert_eq!(zero.state_bits(), 11);
    let mut maximum = JavaRandom::from_state_bits((1 << 48) - 1).unwrap();
    assert_eq!(maximum.next_int(), -384_749);

    let mut original = JavaRandom::new(0);
    original.next_int();
    let mut resumed = JavaRandom::from_state_bits(original.state_bits()).unwrap();
    assert_eq!(resumed.next_long(), original.next_long());
    assert_eq!(resumed.next_int(), original.next_int());
    assert_eq!(resumed, original);
}
