// SPDX-License-Identifier: GPL-3.0-only

#[cfg(feature = "legacy-checkpoint")]
use std::{
    fs,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

use kilox::{
    classfile::parse_class,
    execution::{
        IntMachine, IntProgram, PrepareError, PrepareErrorKind, ReferenceProgramError, Step,
    },
};

const BASE: &[u8] = include_bytes!(
    "fixtures/compiled/protected-invoke/org/j2mevm/protectedproof/ProtectedBase.class"
);
const PEER: &[u8] = include_bytes!(
    "fixtures/compiled/protected-invoke/org/j2mevm/protectedproof/ProtectedPeer.class"
);
const CHILD: &[u8] = include_bytes!(
    "fixtures/compiled/protected-invoke/org/j2mevm/protectedproof/other/ProtectedChild.class"
);
const UNRELATED: &[u8] = include_bytes!(
    "fixtures/compiled/protected-invoke/org/j2mevm/protectedproof/other/UnrelatedProbe.class"
);
const PROOF: &[u8] = include_bytes!(
    "fixtures/compiled/protected-invoke/org/j2mevm/protectedproof/ProtectedAccessProof.class"
);
const BASE_NAME: &[u8] = b"org/j2mevm/protectedproof/ProtectedBase";
const CHILD_NAME: &[u8] = b"org/j2mevm/protectedproof/other/ProtectedChild";
const UNRELATED_NAME: &[u8] = b"org/j2mevm/protectedproof/other/UnrelatedProbe";
const PROOF_NAME: &[u8] = b"org/j2mevm/protectedproof/ProtectedAccessProof";
#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_PROTECTED_INVOKE_CHECKPOINT";

fn program(base: &[u8], owner: &[u8], entry: &[u8]) -> Result<IntProgram, ReferenceProgramError> {
    IntProgram::prepare_class_bundle_from_bytes(
        &[base, PEER, CHILD, UNRELATED, PROOF],
        owner,
        entry,
        b"()I",
    )
}

fn machine() -> IntMachine {
    IntMachine::new(program(BASE, PROOF_NAME, b"answer").unwrap())
}

fn in_protected_super_call(machine: &IntMachine) -> bool {
    let Some(caller_depth) = machine.frames().len().checked_sub(2) else {
        return false;
    };
    let callee_depth = caller_depth + 1;
    machine.frame_method_signature(caller_depth)
        == Some((b"superProtectedValue".as_slice(), b"(I)I".as_slice()))
        && machine.frame_method_signature(callee_depth)
            == Some((b"protectedValue".as_slice(), b"(I)I".as_slice()))
        && machine.method_owner_name(machine.frames()[callee_depth].method_id()) == Some(BASE_NAME)
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn protected_invocation_restore_worker() {
    let Some(file) = std::env::var_os(TRANSFER) else {
        return;
    };
    let mut machine = machine();
    let image = fs::read(file).unwrap();
    machine.restore_checkpoint(&image).unwrap();
    assert!(in_protected_super_call(&machine));
    assert_eq!(machine.checkpoint().unwrap(), image);
    assert_eq!(machine.run(1_000), Some(42));
}

fn inside_protected_super_call() -> IntMachine {
    let mut source = machine();
    for _ in 0..1_000 {
        if in_protected_super_call(&source) {
            break;
        }
        assert!(matches!(source.step(), Step::Advanced { .. }));
    }
    assert!(in_protected_super_call(&source));
    source
}

#[test]
fn protected_calls_dispatch_and_super_call_completes() {
    let mut source = inside_protected_super_call();
    assert_eq!(source.run(1_000), Some(42));
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn protected_calls_dispatch_and_a_super_call_restores_in_a_new_process() {
    let mut source = inside_protected_super_call();
    let image = source.checkpoint().unwrap();
    assert_eq!(source.run(1_000), Some(42));

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("kilox-protected-{}-{nonce}", std::process::id()));
    fs::write(&path, image).unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "protected_invocation_restore_worker",
            "--nocapture",
        ])
        .env(TRANSFER, &path)
        .output()
        .unwrap();
    fs::remove_file(path).unwrap();
    assert!(
        child.status.success(),
        "{} {}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
}

#[test]
fn cross_package_protected_calls_require_access_and_a_subclass_receiver() {
    let base = parse_class(BASE).unwrap();
    let probe = base
        .methods
        .iter()
        .find(|member| {
            base.utf8_bytes(member.name_index) == Some(b"publicProbe")
                && base.utf8_bytes(member.descriptor_index) == Some(b"()I")
        })
        .unwrap();
    assert_eq!(probe.access_flags, 0x0001);
    // The first attribute body follows the 8-byte method_info prefix and
    // the 6-byte attribute header. Preserve every other fixture byte.
    let flags = probe.attributes[0].info_offset - 14;
    let mut protected_base = BASE.to_vec();
    assert_eq!(
        &protected_base[flags..flags + 2],
        &probe.access_flags.to_be_bytes()
    );
    protected_base[flags..flags + 2].copy_from_slice(&0x0004u16.to_be_bytes());

    for (owner, entry, expected) in [
        (
            CHILD_NAME,
            b"receiverProbe".as_slice(),
            PrepareErrorKind::TypeMismatch,
        ),
        (
            UNRELATED_NAME,
            b"unrelatedProbe".as_slice(),
            PrepareErrorKind::InvalidMethodReference,
        ),
    ] {
        let mut public = IntMachine::new(program(BASE, owner, entry).unwrap());
        assert_eq!(public.run(1_000), Some(42));
        let result = program(&protected_base, owner, entry);
        assert!(
            matches!(result, Err(ReferenceProgramError::Prepare(PrepareError { kind, .. })) if kind == expected),
            "expected {expected:?} at {entry:?}"
        );
    }
}
