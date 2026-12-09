// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn switch_verification_requires_an_int_key_and_checks_every_case() {
    for bytes in [
        vec![
            0x03, 0xaa, 0, 0, 0, 0, 0, 27, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 23, 0, 0, 0, 25, 0x04,
            0xac, 0x05, 0xac, 0x06, 0xac,
        ],
        vec![
            0x03, 0xab, 0, 0, 0, 0, 0, 31, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 27, 0, 0, 0, 1, 0, 0,
            0, 29, 0x04, 0xac, 0x05, 0xac, 0x06, 0xac,
        ],
    ] {
        for (key, expected) in [(0x03, 1), (0x04, 2), (0x02, 3)] {
            let mut code = bytes.clone();
            code[0] = key;
            let mut vm = IntMachine::new(primitive_array_program(&code, 1).unwrap());
            assert_eq!(vm.run(20), Some(expected));
        }
        for key in [0x01, 0x09] {
            let mut code = bytes.clone();
            code[0] = key;
            assert_eq!(
                primitive_array_program(&code, 2).unwrap_err().kind,
                PrepareErrorKind::TypeMismatch
            );
        }
        let mut invalid_case = bytes;
        let case_one = invalid_case.len() - 4;
        invalid_case[case_one] = 0x01;
        assert_eq!(
            primitive_array_program(&invalid_case, 1).unwrap_err().kind,
            PrepareErrorKind::TypeMismatch,
            "the nonselected case must still be verified"
        );
    }
    let code = Code {
        max_stack: 1,
        max_locals: 1,
        instructions: &[
            0x01, 0x4b, 0x03, 0xaa, 0xff, 0xff, 0xff, 0xfd, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 21, 0,
            0, 0, 23, 0x04, 0xac, 0x05, 0xac,
        ],
        exceptions: Vec::new(),
        attributes: Vec::new(),
    };
    let mut method = MethodProgram::decode_typed(
        &code,
        Vec::new(),
        ReturnType::Int,
        ClassId::User(0),
        false,
        false,
        true,
    )
    .unwrap();
    method.validate(&[], &[]).unwrap();
    method.instructions[0].op = Op::AllocateObject(ClassId::Object);
    assert_eq!(
        method.validate(&[], &[]).unwrap_err().kind,
        PrepareErrorKind::InvalidConstructor,
        "a switch backedge must not carry an uninitialized object"
    );
}

#[test]
fn reference_checks_validate_operands_targets_and_instruction_boundaries() {
    let original = crate::classfile::parse_class(REFERENCE_IDENTITY).unwrap();
    let object = class_index(&original, b"java/lang/Object").to_be_bytes();
    let guest = class_index(&original, original.class_name_bytes().unwrap()).to_be_bytes();
    let constructor = object_constructor_index(&original).to_be_bytes();
    let prepare = |class: ClassFile<'_>, bundle| {
        if bundle {
            let roots = [(
                class.class_name_bytes().unwrap(),
                b"evaluate".as_slice(),
                b"()I".as_slice(),
            )];
            prepare_bundle_program(&[class], &roots, &[], BundleMode::Singleton)
        } else {
            prepare_reference(&class)
        }
    };
    for bundle in [false, true] {
        let mut valid = original.clone();
        let code = [
            0x01, 0xc0, object[0], object[1], 0xc1, object[0], object[1], 0xac,
        ];
        replace_evaluate_code(&mut valid, &code, 1, 0);
        assert_eq!(
            IntMachine::new(prepare(valid, bundle).unwrap()).run(20),
            Some(0)
        );
        for opcode in [0xc0, 0xc1] {
            for (code, stack, expected) in [
                (
                    vec![0x03, opcode, object[0], object[1], 0x57, 0x03, 0xac],
                    1,
                    PrepareErrorKind::TypeMismatch,
                ),
                (
                    vec![0x09, opcode, object[0], object[1], 0x57, 0x03, 0xac],
                    2,
                    PrepareErrorKind::TypeMismatch,
                ),
                (
                    vec![
                        0xbb, guest[0], guest[1], opcode, object[0], object[1], 0x57, 0x03, 0xac,
                    ],
                    1,
                    PrepareErrorKind::TypeMismatch,
                ),
                (
                    vec![0x01, opcode, 0, 0, 0x57, 0x03, 0xac],
                    1,
                    PrepareErrorKind::InvalidClassReference,
                ),
                (
                    vec![
                        0x01,
                        opcode,
                        constructor[0],
                        constructor[1],
                        0x57,
                        0x03,
                        0xac,
                    ],
                    1,
                    PrepareErrorKind::InvalidClassReference,
                ),
            ] {
                let mut class = original.clone();
                replace_evaluate_code(&mut class, &code, stack, 0);
                assert_eq!(prepare(class, bundle).unwrap_err().kind, expected);
            }
            let mut truncated = original.clone();
            let code = [0x01, opcode, object[0]];
            replace_evaluate_code(&mut truncated, &code, 1, 0);
            assert!(prepare(truncated, bundle).is_err());
            let mut bad_branch = original.clone();
            let code = [
                0x01, 0xa7, 0, 4, opcode, object[0], object[1], 0x57, 0x03, 0xac,
            ];
            replace_evaluate_code(&mut bad_branch, &code, 1, 0);
            assert!(
                prepare(bad_branch, bundle).is_err(),
                "branch must not enter a type-check operand"
            );
        }
    }
}

#[test]
fn bitwise_verifier_checks_categories_and_long_shift_word_budget() {
    for opcode in [0x78, 0x7a, 0x7c, 0x7e, 0x80, 0x82] {
        verify_typed_test_code(
            &[0x04, 0x05, opcode, 0xac],
            2,
            0,
            Vec::new(),
            ReturnType::Int,
        )
        .unwrap();
    }
    for opcode in [0x7f, 0x81, 0x83] {
        verify_typed_test_code(
            &[0x09, 0x0a, opcode, 0x88, 0xac],
            4,
            0,
            Vec::new(),
            ReturnType::Int,
        )
        .unwrap();
    }
    for opcode in [0x79, 0x7b, 0x7d] {
        verify_typed_test_code(
            &[0x0a, 0x04, opcode, 0x88, 0xac],
            3,
            0,
            Vec::new(),
            ReturnType::Int,
        )
        .unwrap();
    }
    for (bytes, stack) in [
        (&[0x0a, 0x04, 0x7e, 0xac][..], 3),       // long cannot feed iand
        (&[0x0a, 0x04, 0x7f, 0x88, 0xac][..], 3), // land needs two longs
        (&[0x04, 0x0a, 0x79, 0x88, 0xac][..], 3), // reversed long shift types
        (&[0x0a, 0x0a, 0x79, 0x88, 0xac][..], 4), // distance is int, not long
    ] {
        assert_eq!(
            verify_typed_test_code(bytes, stack, 0, Vec::new(), ReturnType::Int)
                .unwrap_err()
                .kind,
            PrepareErrorKind::TypeMismatch,
        );
    }
    assert_eq!(
        verify_typed_test_code(
            &[0x0a, 0x04, 0x79, 0x88, 0xac],
            2,
            0,
            Vec::new(),
            ReturnType::Int,
        )
        .unwrap_err()
        .kind,
        PrepareErrorKind::StackOverflow,
        "a long value and int distance consume three operand words",
    );
    assert_eq!(
        verify_typed_test_code(&[0x04, 0x7e, 0xac], 2, 0, Vec::new(), ReturnType::Int)
            .unwrap_err()
            .kind,
        PrepareErrorKind::StackUnderflow,
    );
}

#[test]
fn legacy_preparers_keep_typed_opcodes_outside_their_subset() {
    for opcode in (0x78..=0x83).chain([
        0x5a, 0x5b, 0x5d, 0x5e, 0x5f, 0x69, 0x6c, 0x6d, 0x70, 0x71, 0x74, 0x92, 0x93, 0xaa, 0xab,
        0xc0, 0xc1,
    ]) {
        let code = Code {
            max_stack: 4,
            max_locals: 0,
            instructions: &[opcode],
            exceptions: Vec::new(),
            attributes: Vec::new(),
        };
        for calls in [false, true] {
            assert_eq!(
                MethodProgram::decode(&code, 0, calls).unwrap_err().kind,
                PrepareErrorKind::UnsupportedOpcode(opcode),
            );
        }
    }
}

#[test]
fn stack_permutations_preserve_order_for_each_jvms_category_form() {
    const A: Value = Value::Int(1);
    const B: Value = Value::Int(2);
    const C: Value = Value::Int(3);
    const D: Value = Value::Int(4);
    const W: Value = Value::Long(1);
    const X: Value = Value::Double(1.0f64.to_bits());
    let cases: &[(u8, &[u8], &[Value])] = &[
        (0x5a, &[4, 5], &[B, A, B]),
        (0x5b, &[4, 5, 6], &[C, A, B, C]),
        (0x5b, &[0x0a, 4], &[A, W, A]),
        (0x5d, &[4, 5, 6], &[B, C, A, B, C]),
        (0x5d, &[4, 0x0f], &[X, A, X]),
        (0x5e, &[4, 5, 6, 7], &[C, D, A, B, C, D]),
        (0x5e, &[4, 5, 0x0a], &[W, A, B, W]),
        (0x5e, &[0x0a, 4, 5], &[A, B, W, A, B]),
        (0x5e, &[0x0a, 0x0f], &[X, W, X]),
        (0x5f, &[4, 5], &[B, A]),
    ];
    let class = parse_class(include_bytes!(
        "../../../../tests/fixtures/compiled/StackOpsProof.class"
    ))
    .unwrap();
    let entry = class
        .methods
        .iter()
        .position(|method| class.utf8_bytes(method.name_index) == Some(b"answer"))
        .unwrap();
    for &(opcode, prefix, expected) in cases {
        let mut bytes = vec![0x02]; // Keep an unrelated operand underneath the permutation.
        bytes.extend_from_slice(prefix);
        bytes.push(opcode);
        let stop = bytes.len();
        bytes.extend(
            expected
                .iter()
                .rev()
                .map(|value| if value.is_wide() { 0x58 } else { 0x57 }),
        );
        bytes.push(0xac); // Return the low sentinel.
        let mut class = class.clone();
        let code = class.methods[entry].code.as_mut().unwrap();
        code.instructions = &bytes;
        code.max_stack = 7;
        let program = prepare_bundle_program(
            &[class],
            &[(b"StackOpsProof", b"answer", b"()I")],
            &[],
            BundleMode::Singleton,
        )
        .unwrap();
        let mut vm = IntMachine::new(program);
        for _ in 0..stop {
            assert!(matches!(vm.step(), Step::Advanced { .. }));
        }
        assert_eq!(vm.operand_stack()[0], Value::Int(-1));
        assert_eq!(&vm.operand_stack()[1..], expected, "opcode 0x{opcode:02x}");
        assert_eq!(vm.run(16), Some(-1));
    }
}

#[test]
fn stack_permutation_verifier_rejects_partial_words_underflow_and_overflow() {
    let cases: &[(&[u8], u16, PrepareErrorKind)] = &[
        (&[0x0a, 0x04, 0x5a], 4, PrepareErrorKind::TypeMismatch),
        (&[0x04, 0x0a, 0x5b], 4, PrepareErrorKind::TypeMismatch),
        (&[0x04, 0x04, 0x5b], 4, PrepareErrorKind::StackUnderflow),
        (&[0x0a, 0x04, 0x5d], 4, PrepareErrorKind::TypeMismatch),
        (&[0x0a, 0x0a, 0x5d], 4, PrepareErrorKind::TypeMismatch),
        (&[0x04, 0x0a, 0x5e], 4, PrepareErrorKind::StackUnderflow),
        (&[0x0a, 0x04, 0x0a, 0x5e], 6, PrepareErrorKind::TypeMismatch),
        (&[0x04, 0x0f, 0x5f], 4, PrepareErrorKind::TypeMismatch),
        (&[0x04, 0x05, 0x5a], 2, PrepareErrorKind::StackOverflow),
    ];
    for (prefix, limit, expected) in cases {
        let mut bytes = prefix.to_vec();
        bytes.push(0xac);
        let error =
            verify_typed_test_code(&bytes, *limit, 0, Vec::new(), ReturnType::Int).unwrap_err();
        assert_eq!(error.pc, prefix.len() - 1);
        assert_eq!(error.kind, *expected, "{prefix:02x?}");
    }
}

#[test]
fn long_verifier_rejects_category_mismatch_and_local_pair_damage() {
    assert_eq!(
        verify_typed_test_code(&[0x0a, 0x59, 0x88, 0xac], 2, 0, Vec::new(), ReturnType::Int)
            .unwrap_err()
            .kind,
        PrepareErrorKind::TypeMismatch,
        "dup cannot copy a category-2 value"
    );

    let category_join = [
        0x03, 0x99, 0x00, 0x07, // ifeq selects the int path at pc 8
        0x09, 0xa7, 0x00, 0x04, // long path jumps to the shared return
        0x03, 0xac,
    ];
    assert_eq!(
        verify_typed_test_code(&category_join, 2, 0, Vec::new(), ReturnType::Int)
            .unwrap_err()
            .kind,
        PrepareErrorKind::TypeMismatch,
        "control-flow joins cannot merge an int and a long"
    );

    assert_eq!(
        verify_typed_test_code(
            &[0x20, 0xad],
            2,
            4,
            vec![ValueType::Int, ValueType::Long],
            ReturnType::Long,
        )
        .unwrap_err()
        .kind,
        PrepareErrorKind::UninitializedLocal,
        "the upper local word cannot be loaded as a long head"
    );

    assert_eq!(
        verify_typed_test_code(
            &[0x09, 0x3f, 0x04, 0x3c, 0x1e, 0xad],
            2,
            2,
            Vec::new(),
            ReturnType::Long,
        )
        .unwrap_err()
        .kind,
        PrepareErrorKind::UninitializedLocal,
        "writing into a long tail invalidates its pair"
    );
}
