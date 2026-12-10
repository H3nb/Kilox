// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn empty_dispatch_still_checks_the_receiver_and_invocation_kind() {
    let mut entry = crate::classfile::parse_class(include_bytes!(
        "../../../../tests/fixtures/compiled/EmptyDispatchProof.class"
    ))
    .unwrap();
    let owner = crate::classfile::parse_class(include_bytes!(
        "../../../../tests/fixtures/compiled/EmptyVirtual.class"
    ))
    .unwrap();
    let interface = crate::classfile::parse_class(include_bytes!(
        "../../../../tests/fixtures/compiled/EmptyInterface.class"
    ))
    .unwrap();
    let body = entry
        .methods
        .iter()
        .find(|method| entry.utf8_bytes(method.name_index) == Some(b"virtualCall"))
        .unwrap()
        .code
        .as_ref()
        .unwrap();
    let mut code = body.instructions.to_vec();
    assert_eq!(code[3], 0x2a);
    code[3] = 0x03;
    let (max_stack, max_locals) = (body.max_stack, body.max_locals);
    replace_method_code(&mut entry, b"virtualCall", &code, max_stack, max_locals);
    let roots = [(
        b"EmptyDispatchProof".as_slice(),
        b"answer".as_slice(),
        b"()I".as_slice(),
    )];
    let error = prepare_bundle_program(
        &[entry.clone(), owner.clone(), interface.clone()],
        &roots,
        &[],
        BundleMode::Singleton,
    )
    .unwrap_err();
    assert_eq!(
        error,
        PrepareError {
            pc: 7,
            kind: PrepareErrorKind::TypeMismatch
        }
    );

    let class_index = (1..entry.constant_pool.len() as u16)
        .find(|&index| referenced_class_name(&entry, index, 0).ok() == Some(b"EmptyVirtual"))
        .unwrap();
    let name_and_type_index = entry
        .constant_pool
        .iter()
        .position(|constant| {
            matches!(constant, Constant::NameAndType { name_index, descriptor_index }
            if entry.utf8_bytes(*name_index) == Some(b"<init>")
                && entry.utf8_bytes(*descriptor_index) == Some(b"()V"))
        })
        .unwrap() as u16;
    let [high, low] = (entry.constant_pool.len() as u16).to_be_bytes();
    entry.constant_pool.push(Constant::Methodref {
        class_index,
        name_and_type_index,
    });
    let constructor = [0x2a, 0xb6, high, low, 0x09, 0xad];
    replace_method_code(&mut entry, b"virtualCall", &constructor, 2, 1);
    let error = prepare_bundle_program(
        &[entry, owner, interface],
        &roots,
        &[],
        BundleMode::Singleton,
    )
    .unwrap_err();
    assert_eq!(
        error,
        PrepareError {
            pc: 1,
            kind: PrepareErrorKind::InvalidMethodReference
        }
    );
}

#[test]
fn reference_verification_rejects_int_use_early_identity_use_and_double_init() {
    let mut wrong_type = crate::classfile::parse_class(REFERENCE_IDENTITY).unwrap();
    let echo_index = wrong_type
        .methods
        .iter()
        .position(|method| wrong_type.utf8_bytes(method.name_index) == Some(b"echo".as_slice()))
        .unwrap();
    wrong_type.methods[echo_index]
        .code
        .as_mut()
        .unwrap()
        .instructions = &[0x1a, 0xac]; // iload_0; ireturn on a reference parameter
    assert_eq!(
        prepare_reference(&wrong_type).unwrap_err().kind,
        PrepareErrorKind::TypeMismatch
    );

    let mut early_use = crate::classfile::parse_class(REFERENCE_IDENTITY).unwrap();
    let object_class = class_index(&early_use, b"java/lang/Object");
    let bytes = [
        0xbb,
        (object_class >> 8) as u8,
        object_class as u8,
        0x59, // dup
        0xa5,
        0x00,
        0x05, // compare uninitialized aliases
        0x03,
        0xac,
        0x03,
        0xac,
    ];
    replace_evaluate_code(&mut early_use, &bytes, 2, 1);
    assert_eq!(
        prepare_reference(&early_use).unwrap_err(),
        error(4, PrepareErrorKind::TypeMismatch)
    );

    let mut double_init = crate::classfile::parse_class(REFERENCE_IDENTITY).unwrap();
    let object_class = class_index(&double_init, b"java/lang/Object");
    let constructor = object_constructor_index(&double_init);
    let bytes = [
        0xbb,
        (object_class >> 8) as u8,
        object_class as u8,
        0x59,
        0xb7,
        (constructor >> 8) as u8,
        constructor as u8,
        0xb7,
        (constructor >> 8) as u8,
        constructor as u8,
        0x03,
        0xac,
    ];
    replace_evaluate_code(&mut double_init, &bytes, 2, 1);
    assert_eq!(
        prepare_reference(&double_init).unwrap_err(),
        error(7, PrepareErrorKind::InvalidConstructor)
    );
}

#[test]
fn reference_experiment_rejects_bootstrap_object_shadowing_and_wrong_superclass() {
    let class = crate::classfile::parse_class(REFERENCE_IDENTITY).unwrap();
    let object = class_index(&class, b"java/lang/Object");
    let entry = class_index(&class, b"ReferenceIdentity");

    let mut shadow = class.clone();
    shadow.this_class = object;
    assert_eq!(
        prepare_reference(&shadow).unwrap_err().kind,
        PrepareErrorKind::InvalidClassReference
    );

    for name in [
        b"[I".as_slice(),
        b"[B",
        b"java/lang/IndexOutOfBoundsException",
        b"java/lang/ArrayIndexOutOfBoundsException",
        b"java/lang/NegativeArraySizeException",
        b"java/lang/ArrayStoreException",
        b"java/lang/System",
        b"javax/microedition/lcdui/Image",
        b"javax/microedition/lcdui/Graphics",
        b"java/lang/IllegalArgumentException",
        b"java/lang/IllegalStateException",
        b"java/lang/ArithmeticException",
    ] {
        let mut shadow = class.clone();
        let Constant::Class { name_index } = shadow.constant_pool[entry as usize] else {
            unreachable!()
        };
        shadow.constant_pool[name_index as usize] = Constant::Utf8(name);
        assert_eq!(
            prepare_reference(&shadow).unwrap_err().kind,
            PrepareErrorKind::InvalidClassReference
        );
        assert_eq!(
            build_class_environment(
                ProfileFactory::default(),
                &[shadow],
                false,
                false,
                &mut Vec::new()
            )
            .unwrap_err()
            .kind,
            PrepareErrorKind::InvalidClassReference
        );
    }
    let mut wrong_superclass = class;
    wrong_superclass.super_class = entry;
    assert_eq!(
        prepare_reference(&wrong_superclass).unwrap_err().kind,
        PrepareErrorKind::InvalidClassReference
    );

    let throwable_class = crate::classfile::parse_class(THROWABLE_IDENTITY).unwrap();
    let throwable = class_index(&throwable_class, b"java/lang/Throwable");
    let mut throwable_shadow = throwable_class.clone();
    throwable_shadow.this_class = throwable;
    assert_eq!(
        prepare_reference(&throwable_shadow).unwrap_err().kind,
        PrepareErrorKind::InvalidClassReference
    );
    let mut wrong_bootstrap_parent = throwable_class;
    wrong_bootstrap_parent.super_class = throwable;
    assert_eq!(
        prepare_reference(&wrong_bootstrap_parent).unwrap_err().kind,
        PrepareErrorKind::InvalidClassReference
    );
}

#[test]
fn integer_zero_branch_forms_are_enabled_only_for_reference_programs() {
    let bytes = [0x03, 0x99, 0x00, 0x05, 0x04, 0xac, 0x03, 0xac];
    let code = Code {
        max_stack: 1,
        max_locals: 0,
        instructions: &bytes,
        exceptions: Vec::new(),
        attributes: Vec::new(),
    };
    let legacy = MethodProgram::decode_typed(
        &code,
        Vec::new(),
        ReturnType::Int,
        ClassId::User(0),
        false,
        false,
        false,
    )
    .unwrap_err();
    assert_eq!(legacy, error(1, PrepareErrorKind::UnsupportedOpcode(0x99)));

    let method = MethodProgram::decode_typed(
        &code,
        Vec::new(),
        ReturnType::Int,
        ClassId::User(0),
        false,
        true,
        true,
    )
    .unwrap();
    method.validate(std::slice::from_ref(&method), &[]).unwrap();
    assert_eq!(
        IntMachine::new(IntProgram {
            methods: vec![method],
            entry: 0,
            entries: vec![0],
            fields: Vec::new(),
            call_sites: Vec::new(),
            class_environment: ClassEnvironment::test_environment(),
            string_literals: Vec::new(),
        })
        .run(10),
        Some(0)
    );

    let invalid_target = [0x03, 0x99, 0x00, 0x01, 0x04, 0xac];
    let bad_code = Code {
        max_stack: 1,
        max_locals: 0,
        instructions: &invalid_target,
        exceptions: Vec::new(),
        attributes: Vec::new(),
    };
    assert_eq!(
        MethodProgram::decode_typed(
            &bad_code,
            Vec::new(),
            ReturnType::Int,
            ClassId::User(0),
            false,
            true,
            true,
        )
        .unwrap_err(),
        error(1, PrepareErrorKind::InvalidBranchTarget)
    );
    for opcode in 0x99..=0x9e {
        let bytes = [0x03, opcode, 0x00, 0x03, 0x04, 0xac];
        let branch_code = Code {
            max_stack: 1,
            max_locals: 0,
            instructions: &bytes,
            exceptions: Vec::new(),
            attributes: Vec::new(),
        };
        let method = MethodProgram::decode_typed(
            &branch_code,
            Vec::new(),
            ReturnType::Int,
            ClassId::User(0),
            false,
            true,
            true,
        )
        .unwrap();
        method.validate(std::slice::from_ref(&method), &[]).unwrap();
        assert_eq!(
            MethodProgram::decode(&branch_code, 0, false).unwrap_err(),
            error(1, PrepareErrorKind::UnsupportedOpcode(opcode))
        );
    }

    let signed_less = [
        0x10, 0xff, 0x9b, 0x00, 0x07, 0x04, 0xa7, 0x00, 0x04, 0x03, 0xac,
    ];
    let code = Code {
        max_stack: 1,
        max_locals: 0,
        instructions: &signed_less,
        exceptions: Vec::new(),
        attributes: Vec::new(),
    };
    let method = MethodProgram::decode_typed(
        &code,
        Vec::new(),
        ReturnType::Int,
        ClassId::User(0),
        false,
        false,
        true,
    )
    .unwrap();
    method.validate(std::slice::from_ref(&method), &[]).unwrap();
    assert_eq!(
        IntMachine::new(IntProgram {
            methods: vec![method],
            entry: 0,
            entries: vec![0],
            fields: Vec::new(),
            call_sites: Vec::new(),
            class_environment: ClassEnvironment::test_environment(),
            string_literals: Vec::new(),
        })
        .run(10),
        Some(0)
    );
}

#[test]
fn areturn_requires_a_reference_descriptor_and_operand() {
    let reference = ReturnType::Reference(ClassId::Object);
    let null_return = [0x01, 0xb0]; // aconst_null; areturn
    let integer_return = [0x03, 0xb0]; // iconst_0; areturn
    assert_eq!(
        verify_typed_test_code(&integer_return, 1, 0, vec![], ReturnType::Int),
        Err(error(1, PrepareErrorKind::InvalidReturnStack))
    );
    assert_eq!(
        verify_typed_test_code(&integer_return, 1, 0, vec![], reference),
        Err(error(1, PrepareErrorKind::TypeMismatch))
    );
    verify_typed_test_code(&null_return, 1, 0, vec![], reference).unwrap();
}
