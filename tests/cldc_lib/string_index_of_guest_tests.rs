// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    classfile::parse_class,
    execution::{IntMachine, IntProgram, Step, Value},
};

const JAR: &[u8] = include_bytes!("../fixtures/string-index-of-45_3.jar");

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

#[test]
fn cldc_guest_string_regions_replacement_and_values_follow_utf16_contracts() {
    const CLASS: &[u8] = include_bytes!("../fixtures/compiled/StringIndexOfProof.class");
    let mut singleton_class = parse_class(CLASS).unwrap();
    // The singleton preparer requires 48.0. The bundle uses the original 45.3 class.
    singleton_class.major_version = 48;
    singleton_class.minor_version = 0;
    for entry in [b"replacement".as_slice(), b"regions", b"staticConversions"] {
        let singleton = IntProgram::prepare_reference_program(&singleton_class, entry, b"()I")
            .expect("prepare singleton String probe");
        for mut vm in [machine(entry), IntMachine::new(singleton)] {
            assert_eq!(
                vm.run(10_000),
                Some(42),
                "{entry:?}: failure={:?}, exception={:?}",
                vm.failure(),
                vm.uncaught_exception()
            );
        }
    }
}

fn inside_object_conversion() -> IntMachine {
    let mut vm = machine(b"objectValue");
    for _ in 0..10_000 {
        assert!(matches!(vm.step(), Step::Advanced { .. }));
        if vm.frame_method_signature(2)
            == Some((b"toString".as_slice(), b"()Ljava/lang/String;".as_slice()))
            && vm.static_field(b"stringCalls", b"I") == Some(Value::Int(1))
        {
            break;
        }
    }
    assert_eq!(
        vm.frame_method_signature(1),
        Some((
            b"valueOf".as_slice(),
            b"(Ljava/lang/Object;)Ljava/lang/String;".as_slice()
        ))
    );
    vm
}

#[test]
fn cldc_object_value_conversion_dispatches_to_the_guest_override() {
    let mut vm = inside_object_conversion();
    assert_eq!(vm.run(10_000), Some(42));
}
