// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    classfile::parse_class,
    execution::{
        IntMachine, IntProgram, PrepareError, PrepareErrorKind, ReferenceProgramError, Step,
    },
};

macro_rules! class {
    ($name:literal) => {
        include_bytes!(concat!(
            "fixtures/compiled/package-methods/org/j2mevm/packageproof/",
            $name,
            ".class"
        ))
    };
}

const BASE: &[u8] = class!("PackageBase");
const BASE_NAME: &[u8] = b"org/j2mevm/packageproof/PackageBase";
const PROOF_NAME: &[u8] = b"org/j2mevm/packageproof/PackageAccessProof";
const FOREIGN_NAME: &[u8] = b"org/j2mevm/packageproof/other/ForeignPackageChild";

fn program(base: &[u8], owner: &[u8], entry: &[u8]) -> Result<IntProgram, ReferenceProgramError> {
    IntProgram::prepare_class_bundle_from_bytes(
        &[
            base,
            class!("PackageAccessProof"),
            class!("PackageChild"),
            class!("PackageTask"),
            class!("PackageTaskImpl"),
            class!("other/ForeignPackageChild"),
        ],
        owner,
        entry,
        b"()I",
    )
}

#[test]
fn package_methods_select_the_right_declaration_and_resume_a_super_call() {
    let program = program(BASE, PROOF_NAME, b"answer").unwrap();
    let mut machine = IntMachine::new(program.clone());
    let mut restored = None;
    for _ in 0..256 {
        if machine.frame_method_signature(1) == Some((b"score".as_slice(), b"()I".as_slice()))
            && machine.frame_method_signature(2) == Some((b"score".as_slice(), b"()I".as_slice()))
            && machine.method_owner_name(machine.frames()[2].method_id()) == Some(BASE_NAME)
        {
            #[cfg(feature = "legacy-checkpoint")]
            {
                let mut target = IntMachine::new(program.clone());
                let image = machine.checkpoint().unwrap();
                target.restore_checkpoint(&image).unwrap();
                assert_eq!(target.checkpoint().unwrap(), image);
            }
            let target = machine.fork_detached();
            restored = Some(target);
            break;
        }
        assert!(matches!(machine.step(), Step::Advanced { .. }));
    }
    let mut restored = restored.expect("same-package super call was not reached");
    assert_eq!(machine.run(256), Some(42));
    assert_eq!(restored.run(256), Some(42));
}

#[test]
fn package_access_is_checked_on_the_resolved_declaration() {
    let class = parse_class(BASE).unwrap();
    for (name, descriptor, entry, expected) in [
        (
            b"publicProbe".as_slice(),
            b"()I".as_slice(),
            b"instanceProbe".as_slice(),
            PrepareErrorKind::InvalidMethodReference,
        ),
        (
            b"publicStatic",
            b"()I",
            b"staticProbe",
            PrepareErrorKind::InvalidMethodReference,
        ),
        (
            b"<init>",
            b"(J)V",
            b"constructorProbe",
            PrepareErrorKind::InvalidConstructor,
        ),
    ] {
        let method = class
            .methods
            .iter()
            .find(|method| {
                class.utf8_bytes(method.name_index) == Some(name)
                    && class.utf8_bytes(method.descriptor_index) == Some(descriptor)
            })
            .unwrap();
        // Start of the method_info header preceding the first attribute.
        let flags = method.attributes[0].info_offset - 14;
        let mut package_only = BASE.to_vec();
        assert_eq!(
            &package_only[flags..flags + 2],
            &method.access_flags.to_be_bytes()
        );
        let without_public = method.access_flags & !1;
        package_only[flags..flags + 2].copy_from_slice(&without_public.to_be_bytes());
        let mut control = IntMachine::new(program(BASE, FOREIGN_NAME, entry).unwrap());
        assert_eq!(control.run(256), Some(6));
        let result = program(&package_only, FOREIGN_NAME, entry);
        assert!(
            matches!(result, Err(ReferenceProgramError::Prepare(PrepareError { kind, .. })) if kind == expected),
            "unexpected result for {entry:?}"
        );
    }

    assert!(matches!(
        program(BASE, BASE_NAME, b"staticProbe"),
        Err(ReferenceProgramError::Prepare(PrepareError {
            kind: PrepareErrorKind::UnsupportedMethod("launch method has unsupported access flags"),
            ..
        }))
    ));
}
