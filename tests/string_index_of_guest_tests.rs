// SPDX-License-Identifier: GPL-3.0-only
use kilox::execution::{IntMachine, IntProgram};

const JAR: &[u8] = include_bytes!("fixtures/string-index-of-45_3.jar");

fn machine(entry: &[u8]) -> IntMachine {
    IntMachine::new(
        IntProgram::prepare_class_bundle_from_jar(JAR, b"StringIndexOfProof", entry, b"()I")
            .unwrap(),
    )
}

#[test]
fn cldc_guest_substring_search_obeys_utf16_and_start_position_rules() {
    for entry in [
        b"substringMatches".as_slice(),
        b"fromIndexRules",
        b"nullArguments",
        b"utf16Units",
        b"answer",
    ] {
        let mut vm = machine(entry);
        assert_eq!(
            vm.run(10_000),
            Some(42),
            "{entry:?}: failure={:?}, exception={:?}",
            vm.failure(),
            vm.uncaught_exception()
        );
    }
}
