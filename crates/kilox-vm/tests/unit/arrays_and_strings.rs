// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn byte_store_truncates_even_without_a_preceding_i2b() {
    // new byte[1]; duplicate; store 511 at index 0; load index 0; return.
    let mut vm = IntMachine::new(
        primitive_array_program(
            &[
                0x04, 0xbc, 8, 0x59, 0x03, 0x11, 1, 255, 0x54, 0x03, 0x33, 0xac,
            ],
            4,
        )
        .unwrap(),
    );
    assert_eq!(vm.run(20), Some(-1));
    assert_eq!(vm.byte_array(ObjectId(1)), Some([-1i8].as_slice()));
    assert_eq!(vm.int_array(ObjectId(1)), None);
}

#[test]
fn short_store_truncates_and_load_sign_extends() {
    // Store 16384 * 3 directly into short[1], then load and return it.
    let mut vm = IntMachine::new(
        primitive_array_program(
            &[
                0x04, 0xbc, 9, 0x59, 0x03, 0x11, 0x40, 0, 0x06, 0x68, 0x56, 0x03, 0x35, 0xac,
            ],
            5,
        )
        .unwrap(),
    );
    assert_eq!(vm.run(20), Some(-16_384));
    assert_eq!(vm.objects[0].array_bytes(), Some(2));
    assert_eq!(
        vm.objects[0].body,
        ObjectBody::ShortArray(Box::new([-16_384]))
    );
}

#[test]
fn boolean_array_uses_a_canonical_low_bit_and_copies() {
    for (stored, expected) in [(2u8, 0), (3, 1)] {
        let code = vec![
            0x04, 0xbc, 4, 0x59, 0x03, 0x10, stored, 0x54, 0x03, 0x33, 0xac,
        ];
        let mut vm = IntMachine::new(primitive_array_program(&code, 4).unwrap());
        assert_eq!(vm.run(20), Some(expected));
        assert_eq!(
            vm.objects[0].body,
            ObjectBody::BooleanArray(vec![expected != 0].into_boxed_slice())
        );
        assert_eq!(vm.byte_array(ObjectId(1)), None);
        assert_eq!(vm.objects[0].array_bytes(), Some(1));

        assert_eq!(class_name(ClassId::BooleanArray), Some("[Z"));
    }

    let mut vm =
        IntMachine::new(primitive_array_program(&[0x04, 0xbc, 4, 0x03, 0x33, 0xac], 2).unwrap());
    let source = vm.allocate_array(ClassId::BooleanArray, 3).unwrap();
    let destination = vm.allocate_array(ClassId::BooleanArray, 3).unwrap();
    let mismatched = vm.allocate_array(ClassId::ByteArray, 3).unwrap();
    let ObjectBody::BooleanArray(values) =
        &mut heap_object_mut(&mut vm.objects, source).unwrap().body
    else {
        unreachable!();
    };
    values.copy_from_slice(&[true, false, true]);
    vm.copy_array(Value::Object(source), 0, Value::Object(destination), 0, 3)
        .unwrap();
    assert_eq!(
        heap_object(&vm.objects, destination).unwrap().body,
        ObjectBody::BooleanArray(vec![true, false, true].into_boxed_slice())
    );
    assert_eq!(
        vm.copy_array(Value::Object(source), 0, Value::Object(mismatched), 0, 3),
        Err(crate::execution::vm::NativeFault::Guest(
            ClassId::ArrayStoreException
        ))
    );
}

#[test]
fn arraycopy_reports_missing_heap_object_without_mutating_destination() {
    use crate::execution::vm::NativeFault;

    let mut vm = IntMachine::new(primitive_array_program(&[0x03, 0xac], 1).unwrap());
    let destination = vm.install_byte_array(vec![42]).unwrap();
    let result = vm.copy_array(
        Value::Object(ObjectId(u64::MAX)),
        0,
        Value::Object(destination),
        0,
        1,
    );
    assert_eq!(
        result,
        Err(NativeFault::Host(ExecutionError::InternalInvariant(
            "live array"
        )))
    );
    assert_eq!(vm.byte_array(destination), Some([42].as_slice()));
}

#[test]
fn char_store_truncates_and_load_zero_extends_independent_of_i2c() {
    // JVMS Second Edition caload/castore: unsigned char load, low 16-bit store.
    for (push, expected) in [
        (&[0x02][..], 65535),
        (&[0x11, 0xd8, 0x00][..], 55296),
        (&[0x03][..], 0),
    ] {
        let mut bytes = vec![0x04, 0xbc, 5, 0x59, 0x03];
        bytes.extend_from_slice(push);
        bytes.extend_from_slice(&[0x55, 0x03, 0x34, 0xac]);
        let mut vm = IntMachine::new(primitive_array_program(&bytes, 4).unwrap());
        assert_eq!(vm.run(20), Some(expected));
        assert_eq!(
            vm.char_array(ObjectId(1)),
            Some([expected as u16].as_slice())
        );
        assert_eq!(vm.byte_array(ObjectId(1)), None);
        assert_eq!(vm.objects[0].array_bytes(), Some(2));
    }
}

#[test]
fn primitive_array_admission_rejects_mixed_kinds_and_nonarray_references() {
    for code in [
        &[0x04, 0xbc, 8, 0x03, 0x2e, 0xac][..],
        &[0x04, 0xbc, 10, 0x03, 0x33, 0xac][..],
        &[0x04, 0xbc, 5, 0x03, 0x33, 0xac][..],
        &[0x04, 0xbc, 8, 0x03, 0x34, 0xac][..],
        &[0x04, 0xbc, 5, 0x03, 0x35, 0xac][..],
        &[0x04, 0xbc, 9, 0x03, 0x34, 0xac][..],
        &[0x04, 0xbc, 10, 0x03, 0x03, 0x55, 0x03, 0xac][..],
        &[0x03, 0xbe, 0xac][..],
        &[0x04, 0xbc, 10, 0x03, 0x09, 0x4f, 0x03, 0xac][..],
    ] {
        assert_eq!(
            primitive_array_program(code, 5).unwrap_err().kind,
            PrepareErrorKind::TypeMismatch
        );
    }
    let mut boolean_length =
        IntMachine::new(primitive_array_program(&[0x04, 0xbc, 4, 0xbe, 0xac], 1).unwrap());
    assert_eq!(boolean_length.run(5), Some(1));
    let env = ClassEnvironment::bootstrap();
    for descriptor in [b"L[I;".as_slice(), b"L[B;", b"[[I"] {
        assert!(parse_field_descriptor(descriptor, &env).is_none());
    }
    assert_eq!(
        parse_field_descriptor(b"[Z", &env),
        Some(ValueType::Reference(ClassId::BooleanArray))
    );
    assert_eq!(
        class_id_for_name(b"[Z", b"TestGuest"),
        Some(ClassId::BooleanArray)
    );
    assert_eq!(
        parse_guest_field_descriptor(b"[Z", b"TestGuest"),
        Some(ValueType::Reference(ClassId::BooleanArray))
    );
    assert_eq!(
        parse_guest_field_descriptor(b"Z", b"TestGuest"),
        Some(ValueType::Int)
    );
    assert_eq!(
        parse_field_descriptor(b"[Ljava/lang/Object;", &env),
        Some(ValueType::Reference(ClassId::ObjectArray))
    );
    for descriptor in [b"(L[I;)I".as_slice(), b"()[[I"] {
        assert!(parse_reference_descriptor_in(descriptor, &env).is_none());
    }
    assert_eq!(
        parse_reference_descriptor_in(b"([Z)I", &env),
        Some((
            vec![ValueType::Reference(ClassId::BooleanArray)],
            ReturnType::Int
        ))
    );
    assert!(parse_reference_descriptor(b"([Z)I", b"TestGuest").is_some());
}

#[test]
fn integer_multiplication_wraps_to_the_low_32_bits() {
    // sipush -32768; sipush -32768; imul; iconst_3; imul; ireturn
    let code = [0x11, 0x80, 0, 0x11, 0x80, 0, 0x68, 0x06, 0x68, 0xac];
    let mut vm = IntMachine::new(verified(&code, 2).unwrap());
    assert_eq!(vm.run(3), None);
    assert_eq!(vm.operand_stack(), &[Value::Int(1 << 30)]);
    assert_eq!(vm.run(3), Some(-(1 << 30)));
}

#[test]
fn direct_math_constant_reads_are_exact_and_writes_are_rejected() {
    let bytes = include_bytes!("../../../../tests/fixtures/compiled/MathProof.class");
    let class = crate::classfile::parse_class(bytes).unwrap();
    let owner = (1..class.constant_pool.len() as u16)
        .find(|&index| referenced_class_name(&class, index, 0).ok() == Some(math::CLASS_NAME))
        .unwrap();
    let roots = [(
        b"MathProof".as_slice(),
        b"answer".as_slice(),
        b"()I".as_slice(),
    )];
    for (name, bits) in [
        (b"E".as_slice(), 0x4005_bf0a_8b14_5769),
        (b"PI".as_slice(), 0x4009_21fb_5444_2d18),
    ] {
        let mut class = class.clone();
        let name_index = class.constant_pool.len() as u16;
        class.constant_pool.extend([
            Constant::Utf8(name),
            Constant::Utf8(b"D"),
            Constant::NameAndType {
                name_index,
                descriptor_index: name_index + 1,
            },
            Constant::Fieldref {
                class_index: owner,
                name_and_type_index: name_index + 2,
            },
        ]);
        let [high, low] = (name_index + 3).to_be_bytes();
        let code = [0xb2, high, low, 0x8e, 0xac];
        replace_method_code(&mut class, b"answer", &code, 2, 0);
        let program =
            prepare_bundle_program(&[class.clone()], &roots, &[], BundleMode::Singleton).unwrap();
        let mut vm = IntMachine::new(program);
        assert_eq!(vm.step(), Step::Advanced { next_pc: 3 });
        assert_eq!(vm.operand_stack(), &[Value::Double(bits)]);

        let write = [0x0e, 0xb3, high, low, 0x03, 0xac];
        replace_method_code(&mut class, b"answer", &write, 2, 0);
        assert_eq!(
            prepare_bundle_program(&[class], &roots, &[], BundleMode::Singleton)
                .unwrap_err()
                .kind,
            PrepareErrorKind::InvalidFieldReference
        );
    }
}
