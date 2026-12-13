// SPDX-License-Identifier: GPL-3.0-only
use kilox::{
    archive::ArchiveError,
    classfile::{ParseError, ParseErrorKind},
    execution::{
        last_prepare_error_detail, IntMachine, IntProgram, PackageProgramError, PrepareErrorKind,
        ReferenceProgramError, SchedulerMachine, SchedulerRunStop, SchedulerTerminalOutcome, Value,
    },
};

const PACKAGE: &[u8] = include_bytes!("../fixtures/package-archive.zip");

const BUNDLE: &[&[u8]] = &[
    include_bytes!("../fixtures/compiled/BundleAction.class"),
    include_bytes!("../fixtures/compiled/BundleBase.class"),
    include_bytes!("../fixtures/compiled/BundleMiddle.class"),
    include_bytes!("../fixtures/compiled/BundleLeft.class"),
    include_bytes!("../fixtures/compiled/BundleRight.class"),
    include_bytes!("../fixtures/compiled/BundleFault.class"),
    include_bytes!("../fixtures/compiled/BundleRoot.class"),
    include_bytes!("../fixtures/compiled/BundleBackground.class"),
];

fn prepare(name: &[u8]) -> IntMachine {
    IntMachine::new(
        IntProgram::prepare_class_bundle_from_bytes(BUNDLE, b"BundleRoot", name, b"()I")
            .unwrap_or_else(|error| panic!("prepare {name:?}: {error:?}")),
    )
}

fn run(name: &[u8], expected: i32) -> IntMachine {
    let mut machine = prepare(name);
    assert_eq!(machine.run(20_000), Some(expected), "{name:?}");
    machine
}

fn minimal_class_with_version(major: u16, minor: u16) -> Vec<u8> {
    class_with_version(
        include_bytes!("../fixtures/compiled/MinimalClass.class"),
        major,
        minor,
    )
}

fn class_with_version(original: &[u8], major: u16, minor: u16) -> Vec<u8> {
    // Keep the manifested original class unchanged; vary only its version header.
    let mut class = original.to_vec();
    assert_eq!(&class[..4], b"\xca\xfe\xba\xbe");
    class[4..6].copy_from_slice(&minor.to_be_bytes());
    class[6..8].copy_from_slice(&major.to_be_bytes());
    class
}

#[test]
fn jar_and_exact_class_bytes_produce_the_same_vm_state() {
    let mut source = IntMachine::new(
        IntProgram::prepare_class_bundle_from_jar(PACKAGE, b"MinimalClass", b"answer", b"()I")
            .unwrap(),
    );
    source.step();
    let class = include_bytes!("../fixtures/compiled/MinimalClass.class");
    let mut restored = IntMachine::new(
        IntProgram::prepare_class_bundle_from_bytes(&[class], b"MinimalClass", b"answer", b"()I")
            .unwrap(),
    );
    restored.step();
    assert_eq!(source, restored);
    assert_eq!(restored.run(20), Some(42));
}

#[test]
fn bundles_execute_legacy_versions_and_allow_mixed_class_versions() {
    for (major, minor) in [(45, 0), (46, 0), (47, 0)] {
        let class = minimal_class_with_version(major, minor);
        let program = IntProgram::prepare_class_bundle_from_bytes(
            &[&class],
            b"MinimalClass",
            b"answer",
            b"()I",
        )
        .unwrap_or_else(|error| panic!("prepare class-file version {major}.{minor}: {error:?}"));
        assert_eq!(IntMachine::new(program).run(20), Some(42));
    }

    let mut mixed_classes: Vec<Vec<u8>> = BUNDLE.iter().map(|class| class.to_vec()).collect();
    mixed_classes[6] = class_with_version(BUNDLE[6], 47, 0);
    mixed_classes[7] = class_with_version(BUNDLE[7], 45, 3);
    let mixed_class_refs: Vec<&[u8]> = mixed_classes.iter().map(Vec::as_slice).collect();
    let program = IntProgram::prepare_class_bundle_from_bytes(
        &mixed_class_refs,
        b"BundleRoot",
        b"process",
        b"()I",
    )
    .unwrap_or_else(|error| panic!("prepare mixed 45.3/47.0 bundle: {error:?}"));
    assert_eq!(IntMachine::new(program).run(20_000), Some(47));
}

#[test]
fn jar_rejects_class_paths_that_disagree_with_the_class_file() {
    let mut changed = PACKAGE.to_vec();
    let name = b"MinimalClass.class";
    for offset in package_name_offsets(name) {
        changed[offset..offset + name.len()].copy_from_slice(b"MinimaXClass.class");
    }
    let error =
        IntProgram::prepare_class_bundle_from_jar(&changed, b"MinimalClass", b"answer", b"()I")
            .unwrap_err();
    assert!(matches!(
        error,
        PackageProgramError::Program(ReferenceProgramError::Prepare(error))
            if error.kind == PrepareErrorKind::InvalidClassReference
    ));
    let detail = last_prepare_error_detail().expect("expected class path mismatch detail");
    assert!(detail.contains("MinimaXClass.class"), "detail: {detail}");
    assert!(detail.contains("MinimalClass"), "detail: {detail}");
}

#[test]
fn jar_checks_remaining_class_budget_before_inflating_an_entry() {
    let mut changed = PACKAGE.to_vec();
    let name = b"data/readme.txt";
    let [local, central] = package_name_offsets(name);
    for offset in [local, central] {
        changed[offset..offset + name.len()].copy_from_slice(b"data/test.class");
    }
    let descriptor = PACKAGE
        .windows(4)
        .enumerate()
        .filter(|(_, window)| *window == b"PK\x07\x08")
        .nth(2)
        .unwrap()
        .0;
    let length = (512u32 * 1024).to_le_bytes();
    changed[central - 22..central - 18].copy_from_slice(&length);
    changed[descriptor + 12..descriptor + 16].copy_from_slice(&length);
    assert_eq!(
        IntProgram::prepare_class_bundle_from_jar(&changed, b"MinimalClass", b"answer", b"()I"),
        Err(PackageProgramError::Archive(ArchiveError::LimitExceeded))
    );
    let detail = last_prepare_error_detail().expect("expected class read detail");
    assert!(detail.contains("data/test.class"), "detail: {detail}");
}

#[test]
fn jar_parse_error_records_failing_class_filename() {
    let bad_class = minimal_class_with_version(8237, 8195);
    let jar = stored_zip(&[("broken/Bad.class", &bad_class)]);
    let err = IntProgram::prepare_class_bundle_from_jar(&jar, b"broken/Bad", b"answer", b"()I")
        .unwrap_err();
    assert_eq!(
        err,
        PackageProgramError::Program(ReferenceProgramError::ClassFile(ParseError {
            offset: 8,
            kind: ParseErrorKind::UnsupportedVersion {
                major: 8237,
                minor: 8195,
            },
        }))
    );
    let detail = last_prepare_error_detail().expect("expected class parse detail");
    assert!(detail.contains("broken/Bad.class"), "detail: {detail}");
    assert!(detail.contains("offset 8"), "detail: {detail}");
    assert!(detail.contains("UnsupportedVersion"), "detail: {detail}");
}

fn stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let offset = out.len() as u32;
        let crc = crc32_ieee(data);
        let size = data.len() as u32;
        let name_bytes = name.as_bytes();
        let name_len = name_bytes.len() as u16;

        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        central.extend_from_slice(b"PK\x01\x02");
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }
    let central_offset = out.len() as u32;
    let central_size = central.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central);
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&central_size.to_le_bytes());
    out.extend_from_slice(&central_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

fn package_name_offsets(name: &[u8]) -> [usize; 2] {
    PACKAGE
        .windows(name.len())
        .enumerate()
        .filter_map(|(offset, bytes)| (bytes == name).then_some(offset))
        .collect::<Vec<_>>()
        .try_into()
        .unwrap()
}

#[test]
fn bundle_runs_inherited_hidden_virtual_interface_constructor_and_exception_paths() {
    run(b"virtual", 30);
    run(b"privateAndSuper", 16);
    run(b"hiddenFieldsAndStatics", 45);
    run(b"interfaceCall", 34);
    run(b"interfaceRight", 28);
    run(b"interfaceLongVoid", 35);
    run(b"guestException", 73);
    run(b"nullVirtual", 61);
    run(b"nullInterface", 62);
    run(b"process", 47);
}

#[test]
fn merged_interface_values_check_dynamic_type_and_keep_hidden_owner_slots() {
    let machine = run(b"interfaceJoin", 29);
    let Value::Object(saved) = machine
        .static_field_for_class(b"BundleRoot", b"saved", b"LBundleAction;")
        .expect("interface-typed static field")
    else {
        panic!("expected the published guest reference");
    };
    assert_eq!(
        machine.object_class_name(saved),
        Some(b"BundleLeft".as_slice())
    );
    assert_eq!(
        machine.instance_field_for_class(saved, b"BundleBase", b"item", b"I"),
        Some(Value::Int(10))
    );
    assert_eq!(
        machine.instance_field_for_class(saved, b"BundleLeft", b"item", b"I"),
        Some(Value::Int(18))
    );
}

#[test]
fn scheduler_roots_are_qualified_by_owner_and_share_one_bundle() {
    let roots = [
        (
            b"BundleRoot".as_slice(),
            b"process".as_slice(),
            b"()I".as_slice(),
        ),
        (
            b"BundleBackground".as_slice(),
            b"process".as_slice(),
            b"()I".as_slice(),
        ),
    ];
    let program = IntProgram::prepare_scheduler_bundle_from_bytes(BUNDLE, &roots)
        .expect("same method descriptor is unique by owner");
    let mut machine = SchedulerMachine::new(program).expect("create both bundle roots");

    let mut saved = false;
    for _ in 0..2_000 {
        let frames = machine.thread_frames(1).expect("first launch context");
        if frames.last().is_some_and(|frame| {
            machine.method_owner_name(frame.method_id()) == Some(b"BundleMiddle".as_slice())
                && machine.thread_frame_method_signature(1, frames.len() - 1)
                    == Some((b"value".as_slice(), b"()I".as_slice()))
        }) {
            assert_eq!(frames.len(), 3);
            assert_eq!(
                machine.thread_frame_owner_name(1, 0),
                Some(b"BundleRoot".as_slice())
            );
            assert_eq!(
                machine.thread_frame_owner_name(1, 1),
                Some(b"BundleLeft".as_slice())
            );
            let left = &frames[1];
            assert_eq!(
                left.invocation_receiver(),
                machine
                    .thread_frame_locals(1, 1)
                    .unwrap()
                    .first()
                    .copied()
                    .flatten()
                    .and_then(|value| match value {
                        Value::Object(id) => Some(id),
                        _ => None,
                    })
            );
            let mut restored = machine;
            assert_eq!(restored.run(20_000), SchedulerRunStop::Complete);
            assert_eq!(
                restored.thread_terminal_outcome(1),
                Some(SchedulerTerminalOutcome::Returned(47))
            );
            assert_eq!(
                restored.thread_terminal_outcome(2),
                Some(SchedulerTerminalOutcome::Returned(7))
            );
            saved = true;
            break;
        }
        assert!(matches!(
            machine.step(),
            kilox::execution::SchedulerStep::Advanced { .. }
        ));
    }
    assert!(saved, "execution reaches the nested virtual receiver");
}

#[test]
fn bundle_preparation_rejects_duplicate_and_missing_dependencies() {
    assert!(matches!(
        IntProgram::prepare_class_bundle_from_bytes(
            &[BUNDLE[0], BUNDLE[0]],
            b"BundleRoot",
            b"virtual",
            b"()I"
        ),
        Err(ReferenceProgramError::Prepare(_))
    ));

    let without_action: Vec<&[u8]> = BUNDLE
        .iter()
        .copied()
        .filter(|class_file| *class_file != BUNDLE[0])
        .collect();
    assert!(matches!(
        IntProgram::prepare_class_bundle_from_bytes(
            &without_action,
            b"BundleRoot",
            b"virtual",
            b"()I"
        ),
        Err(ReferenceProgramError::Prepare(_))
    ));
}
