// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn package_private_classes_and_interfaces_run_within_their_package() {
    let mut classes = bundle_fixture_classes();
    for class in &mut classes {
        if matches!(
            class.class_name_bytes(),
            Some(name) if name == b"BundleAction" || name == b"BundleBase"
        ) {
            class.access_flags &= !0x0001;
        }
    }
    let roots = [(
        b"BundleRoot".as_slice(),
        b"process".as_slice(),
        b"()I".as_slice(),
    )];
    let program = prepare_bundle_program(&classes, &roots, &[], BundleMode::Singleton).unwrap();
    assert_eq!(IntMachine::new(program).run(20_000), Some(47));
}

#[test]
fn package_private_fields_use_the_declaring_runtime_package() {
    let mut classes = bundle_fixture_classes();
    let base = classes
        .iter_mut()
        .find(|class| class.class_name_bytes() == Some(b"BundleBase".as_slice()))
        .unwrap();
    for field in &mut base.fields {
        field.access_flags &= !0x0007;
    }
    let roots = [(
        b"BundleRoot".as_slice(),
        b"hiddenFieldsAndStatics".as_slice(),
        b"()I".as_slice(),
    )];
    let program = prepare_bundle_program(&classes, &roots, &[], BundleMode::Singleton).unwrap();
    assert_eq!(IntMachine::new(program).run(20_000), Some(45));

    let root = classes
        .iter_mut()
        .find(|class| class.class_name_bytes() == Some(b"BundleRoot".as_slice()))
        .unwrap();
    rename_fixture_class(root, b"BundleRoot", b"other/BundleRoot");
    let roots = [(b"other/BundleRoot".as_slice(), roots[0].1, roots[0].2)];
    assert_eq!(
        prepare_bundle_program(&classes, &roots, &[], BundleMode::Singleton)
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidFieldReference
    );
}

#[test]
fn protected_guest_fields_admit_subclasses_and_reject_unrelated_access() {
    let mut classes = bundle_fixture_classes();
    let base = classes
        .iter_mut()
        .find(|class| class.class_name_bytes() == Some(b"BundleBase".as_slice()))
        .unwrap();
    for field in &mut base.fields {
        field.access_flags = (field.access_flags & !0x0007) | 0x0004;
    }
    let left = classes
        .iter_mut()
        .find(|class| class.class_name_bytes() == Some(b"BundleLeft".as_slice()))
        .unwrap();
    // Both existing field references now resolve to the protected declarations.
    left.fields.clear();
    for class in &mut classes {
        if class
            .constant_pool
            .iter()
            .any(|entry| matches!(entry, Constant::Utf8(name) if *name == b"BundleLeft"))
        {
            rename_fixture_class(class, b"BundleLeft", b"child/BundleLeft");
        }
    }

    let roots = [(
        b"BundleRoot".as_slice(),
        b"virtual".as_slice(),
        b"()I".as_slice(),
    )];
    let program = prepare_bundle_program(&classes, &roots, &[], BundleMode::Singleton).unwrap();
    let mut vm = IntMachine::new(program);
    assert_eq!(vm.run(20_000), Some(40));
    assert_eq!(
        vm.static_field_for_class(b"BundleBase", b"count", b"I"),
        Some(Value::Int(2))
    );

    let root = classes
        .iter_mut()
        .find(|class| class.class_name_bytes() == Some(b"BundleRoot".as_slice()))
        .unwrap();
    rename_fixture_class(root, b"BundleRoot", b"unrelated/BundleRoot");
    let roots = [(
        b"unrelated/BundleRoot".as_slice(),
        b"hiddenFieldsAndStatics".as_slice(),
        b"()I".as_slice(),
    )];
    assert_eq!(
        prepare_bundle_program(&classes, &roots, &[], BundleMode::Singleton)
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidFieldReference
    );

    let left_index = classes
        .iter()
        .position(|class| class.class_name_bytes() == Some(b"child/BundleLeft".as_slice()))
        .unwrap();
    let left = &mut classes[left_index];
    let class_index = |class: &ClassFile<'_>, name: &[u8]| {
        class.constant_pool.iter().position(|entry| {
            matches!(entry, Constant::Class { name_index } if class.utf8_bytes(*name_index) == Some(name))
        }).unwrap() as u16
    };
    let [middle_hi, middle_lo] = class_index(left, b"BundleMiddle").to_be_bytes();
    let [ctor_hi, ctor_lo] =
        method_reference_index(left, b"BundleMiddle", b"<init>", b"()V").to_be_bytes();
    let name_and_type_index = left
        .constant_pool
        .iter()
        .find_map(|entry| {
            let Constant::Fieldref {
                name_and_type_index,
                ..
            } = *entry
            else {
                return None;
            };
            let Constant::NameAndType { name_index, .. } =
                left.constant_pool[name_and_type_index as usize]
            else {
                return None;
            };
            (left.utf8_bytes(name_index) == Some(b"item")).then_some(name_and_type_index)
        })
        .unwrap();
    let class_index = class_index(left, b"BundleBase");
    let [field_hi, field_lo] = (left.constant_pool.len() as u16).to_be_bytes();
    left.constant_pool.push(Constant::Fieldref {
        class_index,
        name_and_type_index,
    });
    // Construct a sibling and access Base.item through the sibling receiver.
    let wrong_receiver = [
        0xbb, middle_hi, middle_lo, 0x59, 0xb7, ctor_hi, ctor_lo, 0xb4, field_hi, field_lo, 0xac,
    ];
    let mut forged_classes = classes;
    replace_method_code(
        &mut forged_classes[left_index],
        b"value",
        &wrong_receiver,
        2,
        1,
    );
    let roots = [(
        b"unrelated/BundleRoot".as_slice(),
        b"virtual".as_slice(),
        b"()I".as_slice(),
    )];
    assert_eq!(
        prepare_bundle_program(&forged_classes, &roots, &[], BundleMode::Singleton)
            .unwrap_err()
            .kind,
        PrepareErrorKind::TypeMismatch
    );
}

#[test]
fn inherited_package_private_final_field_rejects_a_subclass_write() {
    let mut classes = bundle_fixture_classes();
    let base = classes
        .iter_mut()
        .find(|class| class.class_name_bytes() == Some(b"BundleBase".as_slice()))
        .unwrap();
    let base_count = base
        .fields
        .iter()
        .position(|field| base.utf8_bytes(field.name_index) == Some(b"count".as_slice()))
        .unwrap();
    base.fields[base_count].access_flags = 0x0018;

    let left = classes
        .iter_mut()
        .find(|class| class.class_name_bytes() == Some(b"BundleLeft".as_slice()))
        .unwrap();
    let left_count = left
        .fields
        .iter()
        .position(|field| left.utf8_bytes(field.name_index) == Some(b"count".as_slice()))
        .unwrap();
    // Resolve the unchanged BundleLeft.count reference to the inherited field.
    left.fields.remove(left_count);

    let roots = [(
        b"BundleRoot".as_slice(),
        b"virtual".as_slice(),
        b"()I".as_slice(),
    )];
    assert_eq!(
        prepare_bundle_program(&classes, &roots, &[], BundleMode::Singleton)
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidFieldReference
    );
}

#[test]
fn boolean_fields_normalize_writes() {
    let fixture = include_bytes!("../../../../tests/fixtures/compiled/BooleanFieldsProof.class");
    let prepare = |bytes: &[u8]| {
        IntProgram::prepare_class_bundle_from_bytes(
            &[bytes],
            b"BooleanFieldsProof",
            b"answer",
            b"()I",
        )
        .unwrap()
    };
    assert_eq!(IntMachine::new(prepare(fixture)).run(100), Some(42));

    let mut bytes = fixture.to_vec();
    // Substitute iconst_2 before putstatic and iconst_3 before putfield.
    for (store, value) in [(0xb3, 0x05), (0xb5, 0x06)] {
        let pc = bytes
            .windows(3)
            .position(|window| window == [0x04, store, 0x00])
            .expect("fixture stores iconst_1");
        bytes[pc] = value;
    }
    let program = prepare(&bytes);
    let mut source = IntMachine::new(program);
    for _ in 0..100 {
        if source.frame_pc(0) == Some(32) {
            break;
        }
        assert!(matches!(source.step(), Step::Advanced { .. }));
    }
    assert_eq!(source.frame_pc(0), Some(32));
    assert_eq!(source.static_fields[0], Value::Int(0));
    assert_eq!(
        source.objects[0].instance_fields().unwrap()[0],
        Value::Int(1)
    );
    assert_eq!(source.run(100), Some(22));
}

#[test]
fn narrow_scalar_fields_store_canonical_jvm_values() {
    let fixture = include_bytes!("../../../../tests/fixtures/compiled/BooleanFieldsProof.class");
    const NAME: &[u8] = b"BooleanFieldsProof";
    const RAW: i32 = 0x0001_80ff;

    for (descriptor, expected) in [
        (b"B".as_slice(), -1),
        (b"C".as_slice(), 33_023),
        (b"S".as_slice(), -32_513),
    ] {
        let mut class = parse_class(fixture).unwrap();
        for entry in &mut class.constant_pool {
            if matches!(entry, Constant::Utf8(bytes) if *bytes == b"Z") {
                *entry = Constant::Utf8(descriptor);
            }
        }
        let field_index = |name: &[u8]| {
            (1..class.constant_pool.len() as u16)
                .find(|&index| field_reference(&class, index, 0) == Ok((NAME, name, descriptor)))
                .unwrap()
                .to_be_bytes()
        };
        let [static_hi, static_lo] = field_index(b"shared");
        let [instance_hi, instance_lo] = field_index(b"enabled");
        let [class_hi, class_lo] = class.this_class.to_be_bytes();
        let [init_hi, init_lo] =
            method_reference_index(&class, NAME, b"<init>", b"()V").to_be_bytes();
        let [raw_hi, raw_lo] = (class.constant_pool.len() as u16).to_be_bytes();
        class.constant_pool.push(Constant::Integer(RAW));

        // JVM field stores take int operands; the guest deliberately omits a conversion.
        let code = [
            0xbb,
            class_hi,
            class_lo,
            0x59,
            0xb7,
            init_hi,
            init_lo,
            0x4b,
            0x13,
            raw_hi,
            raw_lo,
            0xb3,
            static_hi,
            static_lo,
            0x2a,
            0x13,
            raw_hi,
            raw_lo,
            0xb5,
            instance_hi,
            instance_lo,
            0xb2,
            static_hi,
            static_lo,
            0x2a,
            0xb4,
            instance_hi,
            instance_lo,
            0x60,
            0xac,
        ];
        let mut modified = class;
        replace_method_code(&mut modified, b"answer", &code, 2, 1);
        let roots = [(NAME, b"answer".as_slice(), b"()I".as_slice())];
        let program =
            prepare_bundle_program(&[modified], &roots, &[], BundleMode::Singleton).unwrap();
        let mut vm = IntMachine::new(program);
        assert_eq!(vm.run(100), Some(expected * 2));
        assert_eq!(vm.static_fields[0], Value::Int(expected));
        assert_eq!(
            vm.objects[0].instance_fields().unwrap()[0],
            Value::Int(expected)
        );
    }
}

#[test]
fn package_private_class_cannot_be_a_host_entrypoint() {
    let mut classes = bundle_fixture_classes();
    let root = classes
        .iter_mut()
        .find(|class| class.class_name_bytes() == Some(b"BundleRoot".as_slice()))
        .unwrap();
    root.access_flags &= !0x0001;
    let roots = [(
        b"BundleRoot".as_slice(),
        b"process".as_slice(),
        b"()I".as_slice(),
    )];
    assert_eq!(
        prepare_bundle_program(&classes, &roots, &[], BundleMode::Singleton)
            .unwrap_err()
            .kind,
        PrepareErrorKind::UnsupportedMethod("entry class must be public")
    );
}

#[test]
fn cross_package_symbolic_references_reject_package_private_classes() {
    let archive = PackageArchive::open(SERVICE_ARCHIVE).unwrap();
    let proof = archive.read("SessionServiceProof.class").unwrap().unwrap();
    let services = archive
        .read("org/j2mevm/probe/SessionServices.class")
        .unwrap()
        .unwrap();
    let proof = parse_class(&proof).unwrap();
    let mut services = parse_class(&services).unwrap();
    services.access_flags &= !0x0001;
    let classes = [proof, services];
    let roots = [
        (
            b"SessionServiceProof".as_slice(),
            b"boot".as_slice(),
            b"()I".as_slice(),
        ),
        (
            b"SessionServiceProof".as_slice(),
            b"peer".as_slice(),
            b"()I".as_slice(),
        ),
    ];
    assert_eq!(
        prepare_bundle_program(&classes, &roots, &[], BundleMode::Session)
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidMethodReference
    );
}

#[test]
fn package_private_superclass_must_be_accessible_to_subclass() {
    let base = parse_class(HIDDEN_BASE).unwrap();
    let mut child = parse_class(VISIBLE_CHILD).unwrap();
    rename_fixture_class(
        &mut child,
        b"access/internal/VisibleChild",
        b"access/external/VisibleChild",
    );
    let mut string_literals = Vec::new();
    assert_eq!(
        build_class_environment(
            ProfileFactory::default(),
            &[base, child],
            false,
            false,
            &mut string_literals
        )
        .unwrap_err()
        .kind,
        PrepareErrorKind::InvalidClassReference
    );
}

#[test]
fn package_private_interface_must_be_accessible_to_implementing_class() {
    let mut interface = parse_class(include_bytes!(
        "../../../../tests/fixtures/compiled/BundleAction.class"
    ))
    .unwrap();
    interface.access_flags &= !0x0001;
    let base = parse_class(include_bytes!(
        "../../../../tests/fixtures/compiled/BundleBase.class"
    ))
    .unwrap();
    let mut implementor = parse_class(include_bytes!(
        "../../../../tests/fixtures/compiled/BundleLeft.class"
    ))
    .unwrap();
    rename_fixture_class(&mut implementor, b"BundleLeft", b"p/LeftName");
    let mut string_literals = Vec::new();
    assert_eq!(
        build_class_environment(
            ProfileFactory::default(),
            &[interface, base, implementor],
            false,
            false,
            &mut string_literals
        )
        .unwrap_err()
        .kind,
        PrepareErrorKind::InvalidClassReference
    );
}

#[test]
fn public_symbolic_owner_can_inherit_public_member_from_package_private_base() {
    let classes = [
        parse_class(HIDDEN_BASE).unwrap(),
        parse_class(VISIBLE_CHILD).unwrap(),
        parse_class(ACCESS_CALLER).unwrap(),
    ];
    let roots = [(
        b"access/external/AccessCaller".as_slice(),
        b"answer".as_slice(),
        b"()I".as_slice(),
    )];
    let program = prepare_bundle_program(&classes, &roots, &[], BundleMode::Singleton).unwrap();
    assert_eq!(IntMachine::new(program).run(100), Some(42));
}
