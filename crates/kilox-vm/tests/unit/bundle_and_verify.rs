// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn bundle_hierarchy_orders_parents_and_rejects_cycles() {
    let mut environment = ClassEnvironment::test_environment();
    let mut parent = environment.users[0].clone();
    parent.id = ClassId::User(1);
    parent.name = b"Parent".to_vec();
    parent.superclass = Some(ClassId::Object);
    environment.users[0].superclass = Some(parent.id);
    environment.users.push(parent);

    let order: Vec<usize> = bundle_hierarchy_order(&environment)
        .unwrap()
        .into_iter()
        .filter(|&index| {
            environment.users[index].id == ClassId::User(1)
                || environment.users[index].id == ClassId::User(0)
        })
        .collect();
    assert!(
        order.iter().position(|&index| index == 1) < order.iter().position(|&index| index == 0),
        "parent must precede child in hierarchy order: {order:?}"
    );

    let parent_index = environment
        .users
        .iter()
        .position(|info| info.id == ClassId::User(1))
        .expect("parent slot");
    environment.users[parent_index].superclass = Some(ClassId::User(0));
    assert_eq!(
        bundle_hierarchy_order(&environment).unwrap_err().kind,
        PrepareErrorKind::InvalidClassReference
    );
}

#[test]
fn joining_distinct_wide_local_types_erases_both_slots() {
    let mut states = [Some(FrameShape {
        locals: vec![
            Some(VerificationValue::Long),
            Some(VerificationValue::WideTail),
        ],
        stack: Vec::new(),
        constructor_super_initialized: true,
    })];
    let incoming = FrameShape {
        locals: vec![
            Some(VerificationValue::Double),
            Some(VerificationValue::WideTail),
        ],
        stack: Vec::new(),
        constructor_super_initialized: true,
    };
    let mut pending = VecDeque::new();
    let mut in_queue = [false; 1];
    merge_successor_state(
        &[Instruction {
            pc: 0,
            op: Op::ReturnVoid,
        }],
        &mut states,
        &mut pending,
        &mut in_queue,
        0,
        &incoming,
        &ClassEnvironment::bootstrap(),
    )
    .unwrap();
    assert_eq!(states[0].as_ref().unwrap().locals, [None, None]);
    assert_eq!(pending.pop_front(), Some(0));
}
#[test]
fn legacy_stack_map_float_local_matches_inferred_type() {
    let class = parse_class(include_bytes!(
        "../../../../tests/fixtures/compiled/FloatExecutionProof.class"
    ))
    .unwrap();
    let environment = ClassEnvironment::test_environment();
    let code = Code {
        max_stack: 1,
        max_locals: 1,
        instructions: &[0x0c, 0x43, 0x22, 0xae],
        exceptions: Vec::new(),
        attributes: Vec::new(),
    };
    let method = MethodProgram::decode_typed(
        &code,
        Vec::new(),
        ReturnType::Float,
        ClassId::User(0),
        false,
        false,
        true,
    )
    .unwrap();
    for (tag, expected) in [
        (2, Ok(())),
        (1, Err(PrepareErrorKind::StackMapTypeMismatch)),
    ] {
        let info = [0, 1, 0, 2, 0, 1, tag, 0, 0];
        let frames = stack_map::decode(&info, &method, &class, &environment, false).unwrap();
        assert_eq!(
            method
                .validate_with_environment(&[], &[], &environment, &[], &frames)
                .map_err(|error| error.kind),
            expected
        );
    }
}

#[test]
fn constant_value_initializes_scalar_fields_read_by_guest_getstatic() {
    let producer = include_bytes!("../../../../tests/fixtures/compiled/ConstantValueProof.class");
    let reader = include_bytes!("../../../../tests/fixtures/compiled/ConstantValueReader.class");
    let program = IntProgram::prepare_class_bundle_from_bytes(
        &[producer, reader],
        b"ConstantValueReader",
        b"answer",
        b"()I",
    )
    .unwrap();
    let mut source = IntMachine::new(program);
    for _ in 0..3 {
        assert!(matches!(source.step(), Step::Advanced { .. }));
    }
    assert_eq!(source.operand_stack(), &[Value::Int(42)]);
    assert_eq!(source.run(300), Some(42));
}

#[test]
fn constant_value_rejects_malformed_static_metadata_and_ignores_instance_values() {
    let bytes = include_bytes!("../../../../tests/fixtures/compiled/ConstantValueProof.class");
    let class = parse_class(bytes).unwrap();
    let original = class
        .fields
        .iter()
        .find(|field| class.utf8_bytes(field.descriptor_index) == Some(b"I"))
        .unwrap();
    let mut string_literals = Vec::new();
    assert_eq!(
        field_constant_value(&class, original, b"I", false, &mut string_literals).unwrap(),
        None
    );
    assert_eq!(
        field_constant_value(&class, original, b"I", true, &mut string_literals).unwrap(),
        Some(FieldConstantValue::Primitive(Value::Int(42)))
    );
    assert_eq!(
        field_constant_value(&class, original, b"J", true, &mut string_literals)
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidConstantReference
    );

    let mut malformed = original.clone();
    let attribute = malformed
        .attributes
        .iter()
        .find(|attribute| class.utf8_bytes(attribute.name_index) == Some(b"ConstantValue"))
        .unwrap()
        .clone();
    malformed.attributes.push(attribute);
    assert_eq!(
        field_constant_value(&class, &malformed, b"I", true, &mut string_literals)
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidConstantReference
    );
}

#[test]
fn string_constant_value_with_a_wrong_pool_kind_fails_bundle_preflight() {
    let bytes =
        include_bytes!("../../../../tests/fixtures/compiled/StringConstantValueProducer.class");
    let mut class = parse_class(bytes).unwrap();
    let field_index = class
        .fields
        .iter()
        .position(|field| class.utf8_bytes(field.name_index) == Some(b"VALUE".as_slice()))
        .unwrap();
    let constant_index = {
        let field = &class.fields[field_index];
        let attribute = field
            .attributes
            .iter()
            .find(|attribute| {
                class.utf8_bytes(attribute.name_index) == Some(b"ConstantValue".as_slice())
            })
            .unwrap();
        usize::from(u16::from_be_bytes(attribute.info.try_into().unwrap()))
    };
    class.constant_pool[constant_index] = Constant::Integer(7);

    let roots = [(
        b"StringConstantValueProducer".as_slice(),
        b"answer".as_slice(),
        b"()I".as_slice(),
    )];
    assert_eq!(
        prepare_bundle_program(&[class], &roots, &[], BundleMode::Singleton)
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidConstantReference
    );
}

#[test]
fn method_name_admission_uses_the_historical_ascii_identifier_subset() {
    for name in [
        b"_".as_slice(),
        b"_helper",
        b"$helper",
        b"value2",
        b"assert",
        b"enum",
    ] {
        assert_eq!(method_name_kind(name, 3), Ok(MethodNameKind::Ordinary));
    }
    assert_eq!(
        method_name_kind(b"<init>", 3),
        Ok(MethodNameKind::Constructor)
    );
    assert_eq!(
        method_name_kind(b"<clinit>", 3),
        Ok(MethodNameKind::ClassInitializer)
    );
    for name in [b"class".as_slice(), b"return", b"true", b"false", b"null"] {
        // JVMS §4.2.2 allows Java source keywords/literals as bytecode identifiers
        // (commonly emitted by J2ME obfuscators such as ProGuard/RetroGuard).
        assert_eq!(method_name_kind(name, 3), Ok(MethodNameKind::Ordinary));
    }
    for name in [
        b"".as_slice(),
        b"1value",
        b"bad/name",
        b"bad.name",
        b"bad;name",
        b"bad[name",
        b"bad-name",
    ] {
        assert_eq!(
            method_name_kind(name, 3),
            Err(error(3, PrepareErrorKind::InvalidMethodName))
        );
    }
    assert_eq!(
        method_name_kind(b"eval\x01ate", 3),
        Err(error(
            3,
            PrepareErrorKind::UnsupportedMethod(
                "identifier-ignorable method names are outside this subset"
            )
        ))
    );
    assert_eq!(
        method_name_kind(b"cl\x01ass", 3),
        Err(error(
            3,
            PrepareErrorKind::UnsupportedMethod(
                "identifier-ignorable method names are outside this subset"
            )
        ))
    );
    assert_eq!(
        method_name_kind(b"\xc3\xa9", 3),
        Err(error(
            3,
            PrepareErrorKind::UnsupportedMethod("non-ASCII method names are outside this subset")
        ))
    );

    let ignorable_name = b"eval\x01ate";
    let bytes = rename_utf8_constants(REFERENCE_IDENTITY, b"evaluate", ignorable_name);
    let class = crate::classfile::parse_class(&bytes).unwrap();
    assert_eq!(
        IntProgram::prepare_reference_program(&class, ignorable_name, b"()I").unwrap_err(),
        error(
            0,
            PrepareErrorKind::UnsupportedMethod(
                "identifier-ignorable method names are outside this subset"
            )
        )
    );

    let bad_entry = rename_utf8_constants(REFERENCE_IDENTITY, b"evaluate", b"bad/name");
    let class = crate::classfile::parse_class(&bad_entry).unwrap();
    let expected = error(0, PrepareErrorKind::InvalidMethodName);
    assert_eq!(
        IntProgram::prepare(&class, b"bad/name").unwrap_err(),
        expected
    );
    assert_eq!(
        IntProgram::prepare_with_calls(&class, b"bad/name", b"()I").unwrap_err(),
        expected
    );
    assert_eq!(
        IntProgram::prepare_reference_program(&class, b"bad/name", b"()I").unwrap_err(),
        expected
    );

    let bad_helper_reference = rename_utf8_constants(REFERENCE_IDENTITY, b"echo", b"b/dX");
    let class = crate::classfile::parse_class(&bad_helper_reference).unwrap();
    assert_eq!(
        prepare_reference(&class).unwrap_err(),
        error(9, PrepareErrorKind::InvalidMethodName)
    );

    let bad_w7_reference = rename_utf8_constants(NESTED_STATIC_CALLS, b"increment", b"bad/nameX");
    let class = crate::classfile::parse_class(&bad_w7_reference).unwrap();
    assert_eq!(
        IntProgram::prepare_with_calls(&class, b"evaluate", b"(I)I").unwrap_err(),
        error(1, PrepareErrorKind::InvalidMethodName)
    );
}

#[test]
fn rejects_invalid_shapes_before_execution() {
    for (bytes, stack, expected) in [
        (&[0x60, 0xac][..], 2, PrepareErrorKind::StackUnderflow),
        (&[0x04, 0x68, 0xac][..], 2, PrepareErrorKind::StackUnderflow),
        (&[0x08, 0xac][..], 0, PrepareErrorKind::StackOverflow),
        (&[0x10][..], 1, PrepareErrorKind::TruncatedOperand),
        (&[0x11, 0x01][..], 1, PrepareErrorKind::TruncatedOperand),
        (&[0x03][..], 1, PrepareErrorKind::MissingReturn),
        (&[0xac][..], 1, PrepareErrorKind::InvalidReturnStack),
        (
            &[0x03, 0xac, 0x04][..],
            1,
            PrepareErrorKind::InstructionsAfterReturn,
        ),
        (&[0xb8][..], 1, PrepareErrorKind::UnsupportedOpcode(0xb8)),
    ] {
        assert_eq!(verified(bytes, stack).unwrap_err().kind, expected);
    }
}

#[test]
fn signed_operands_arithmetic_and_budget() {
    // sipush -32768; bipush -1; isub; ireturn
    let mut vm = IntMachine::new(verified(&[0x11, 0x80, 0, 0x10, 0xff, 0x64, 0xac], 2).unwrap());
    assert_eq!(vm.run(2), None);
    assert_eq!(vm.operand_stack(), &[Value::Int(-32768), Value::Int(-1)]);
    assert_eq!(vm.run(2), Some(-32767));
    assert_eq!(vm.step(), Step::AlreadyReturned(-32767));
}

#[test]
fn typed_integer_ldc_forms_resolve_only_integer_constants() {
    let original = crate::classfile::parse_class(REFERENCE_IDENTITY).unwrap();
    let entry = original
        .methods
        .iter()
        .position(|method| original.utf8_bytes(method.name_index) == Some(b"evaluate"))
        .unwrap();
    for wide in [false, true] {
        let mut class = original.clone();
        if wide {
            while class.constant_pool.len() < 256 {
                class.constant_pool.push(Constant::Integer(0));
            }
        }
        let index = class.constant_pool.len();
        class
            .constant_pool
            .push(Constant::Integer(0x81234567u32 as i32));
        let bytes = if wide {
            vec![0x13, (index >> 8) as u8, index as u8, 0xac]
        } else {
            vec![0x12, index as u8, 0xac]
        };
        assert!(wide || index <= u8::MAX as usize);
        let code = class.methods[entry].code.as_mut().unwrap();
        code.instructions = &bytes;
        code.max_stack = 1;
        code.max_locals = 0;
        code.exceptions.clear();
        code.attributes.clear();
        let mut vm = IntMachine::new(prepare_reference(&class).unwrap());
        assert_eq!(vm.run(10), Some(0x81234567u32 as i32));
        class.constant_pool[index] = Constant::Float(0);
        assert_eq!(
            prepare_reference(&class).unwrap_err().kind,
            PrepareErrorKind::TypeMismatch
        );
        class.constant_pool[index] = Constant::Unusable;
        assert_eq!(
            prepare_reference(&class).unwrap_err().kind,
            PrepareErrorKind::InvalidConstantReference
        );
    }
}

#[test]
fn typed_descriptors_count_argument_words_against_the_jvm_bound() {
    let environment = ClassEnvironment::test_environment();
    for (accepted, rejected) in [
        ("I".repeat(255), "I".repeat(256)),
        (format!("{}I", "J".repeat(127)), "J".repeat(128)),
        (format!("{}I", "D".repeat(127)), "D".repeat(128)),
    ] {
        let signature = format!("({accepted})I");
        let parsed = parse_reference_descriptor_in(signature.as_bytes(), &environment).unwrap();
        assert_eq!(parameter_local_slots(&parsed.0, false), 255);
        assert!(parse_reference_descriptor(signature.as_bytes(), b"TestGuest").is_some());
        let code = Code {
            max_stack: 1,
            max_locals: 256,
            instructions: &[0x03, 0xac],
            exceptions: Vec::new(),
            attributes: Vec::new(),
        };
        let admission = OpcodeAdmission {
            calls: true,
            references: true,
            monitors: false,
            large_methods: false,
        };
        assert!(MethodProgram::decode_typed_with_admission(
            &code,
            parsed.0.clone(),
            ReturnType::Int,
            ClassId::User(0),
            false,
            admission,
            true
        )
        .is_ok());
        assert_eq!(
            MethodProgram::decode_typed_with_admission(
                &code,
                parsed.0,
                ReturnType::Int,
                ClassId::User(0),
                false,
                admission,
                false
            )
            .unwrap_err()
            .kind,
            PrepareErrorKind::UnsupportedMethod("descriptor exceeds JVM parameter slots")
        );
        let too_wide = format!("({rejected})I");
        assert!(parse_reference_descriptor_in(too_wide.as_bytes(), &environment).is_none());
        assert!(parse_reference_descriptor(too_wide.as_bytes(), b"TestGuest").is_none());
    }
}

#[test]
fn verifier_join_and_suspended_caller_keep_their_distinct_local_states() {
    let program =
        IntProgram::prepare_reference_program_from_bytes(CHECKPOINT_STATE, b"evaluate", b"()I")
            .unwrap();
    let caller = &program.methods[program.entry];
    let call_position = caller
        .instructions
        .iter()
        .position(|instruction| instruction.pc == 30)
        .unwrap();
    let continuation_position = caller
        .instructions
        .iter()
        .position(|instruction| instruction.pc == 33)
        .unwrap();
    let shapes = caller
        .validate_at_positions(
            &program.methods,
            &program.fields,
            &[call_position, continuation_position],
        )
        .unwrap();
    assert_eq!(
        shapes[0].stack,
        [VerificationValue::Int, VerificationValue::Int]
    );
    assert_eq!(shapes[0].locals[1], None);
    assert_eq!(
        shapes[1].stack,
        [VerificationValue::Int, VerificationValue::Int]
    );

    let mut machine = IntMachine::new(program);
    for _ in 0..100 {
        if machine.frames().len() == 2
            && machine.frame_method_signature(1) == Some((b"helper".as_slice(), b"(I)I".as_slice()))
            && machine.frame_pc(1) == Some(2)
        {
            break;
        }
        assert!(matches!(machine.step(), Step::Advanced { .. }));
    }
    assert_eq!(machine.frame_pc(0), Some(33));
    assert_eq!(machine.frame_operand_stack(0).unwrap(), &[Value::Int(5)]);
    assert_eq!(machine.frame_locals(0).unwrap()[1], Some(Value::Int(99)));
    assert_eq!(machine.frame_locals(1).unwrap(), &[Some(Value::Int(3))]);
    assert_eq!(machine.run(100), Some(13));
}

#[test]
fn wide_load_and_store_keep_each_typed_local_layout() {
    for (initial, store, load, discard, slots) in [
        (0x03, 0x36, 0x15, 0x57, 1), // int
        (0x09, 0x37, 0x16, 0x58, 2), // long
        (0x0b, 0x38, 0x17, 0x57, 1), // float
        (0x0e, 0x39, 0x18, 0x58, 2), // double
        (0x01, 0x3a, 0x19, 0x57, 1), // reference
    ] {
        let bytes = [
            initial, 0xc4, store, 0x01, 0x00, 0xc4, load, 0x01, 0x00, discard, 0x03, 0xac,
        ];
        verify_typed_test_code(&bytes, slots, 256 + slots, Vec::new(), ReturnType::Int).unwrap();
        assert_eq!(
            verify_typed_test_code(&bytes, slots, 255 + slots, Vec::new(), ReturnType::Int),
            Err(error(1, PrepareErrorKind::InvalidLocal))
        );
    }
}

#[test]
fn wide_operands_are_checked_and_never_branch_targets() {
    for bytes in [&[0xc4][..], &[0xc4, 0x15, 0x01], &[0xc4, 0x84, 0, 0, 0xff]] {
        assert_eq!(
            verify_typed_test_code(bytes, 1, 1, Vec::new(), ReturnType::Int),
            Err(error(0, PrepareErrorKind::TruncatedOperand))
        );
    }
    for embedded in [0x10, 0xa9, 0xc4] {
        let bytes = [0xc4, embedded, 0, 0, 0x03, 0xac];
        assert_eq!(
            verify_typed_test_code(&bytes, 1, 1, Vec::new(), ReturnType::Int),
            Err(error(0, PrepareErrorKind::UnsupportedOpcode(0xc4)))
        );
    }
    for target in 4..=8 {
        let bytes = [0xa7, 0, target, 0xc4, 0x84, 0, 0, 0, 1, 0x03, 0xac];
        assert_eq!(
            verify_typed_test_code(&bytes, 1, 1, Vec::new(), ReturnType::Int),
            Err(error(0, PrepareErrorKind::InvalidBranchTarget))
        );
    }
}

#[test]
fn unary_integer_operations_keep_java_narrowing_and_negation() {
    for (bytes, expected) in [
        (&[0x02, 0x92, 0xac][..], 65535),
        (&[0x11, 0x80, 0x00, 0x92, 0xac][..], 32768),
        (&[0x11, 0x80, 0x00, 0x93, 0xac][..], -32768),
        (&[0x11, 0x01, 0xff, 0x93, 0xac][..], 511),
        (&[0x11, 0x01, 0xff, 0x91, 0xac][..], -1),
        (&[0x10, 0xf3, 0x74, 0xac][..], 13),
    ] {
        let mut vm = IntMachine::new(primitive_array_program(bytes, 1).unwrap());
        assert_eq!(vm.run(10), Some(expected));
    }
}

#[test]
fn arithmetic_verifier_rejects_wrong_categories_and_short_stack() {
    for bytes in [
        &[0x0a, 0x0a, 0x6c, 0xac][..],
        &[0x0a, 0x04, 0x6d, 0x88, 0xac][..],
        &[0x0a, 0x92, 0xac][..],
        &[0x01, 0x74, 0xac][..],
    ] {
        assert_eq!(
            verify_typed_test_code(bytes, 4, 0, Vec::new(), ReturnType::Int)
                .unwrap_err()
                .kind,
            PrepareErrorKind::TypeMismatch,
        );
    }
    assert_eq!(
        verify_typed_test_code(&[0x04, 0x70, 0xac], 2, 0, Vec::new(), ReturnType::Int)
            .unwrap_err()
            .kind,
        PrepareErrorKind::StackUnderflow,
    );
    assert_eq!(
        verify_typed_test_code(
            &[0x0a, 0x0a, 0x69, 0x88, 0xac],
            3,
            0,
            Vec::new(),
            ReturnType::Int,
        )
        .unwrap_err()
        .kind,
        PrepareErrorKind::StackOverflow,
    );
}

#[test]
fn constructor_resolution_requires_its_exact_declared_void_signature() {
    let archive = PackageArchive::open(include_bytes!(
        "../../../../tests/fixtures/constructor-arguments-45_3.jar"
    ))
    .unwrap();
    let bytes = [
        "ConstructorBase.class",
        "ConstructorDerived.class",
        "ConstructorFailure.class",
        "ConstructorProof.class",
    ]
    .map(|name| archive.read(name).unwrap().unwrap());
    let original = bytes
        .iter()
        .map(|bytes| parse_class(bytes).unwrap())
        .collect::<Vec<_>>();
    let roots = [(
        b"ConstructorProof".as_slice(),
        b"constructorArgumentsRoot".as_slice(),
        b"()I".as_slice(),
    )];
    prepare_bundle_program(&original, &roots, &[], BundleMode::Singleton).unwrap();
    let mut missing_overload = original.clone();
    let base = &mut missing_overload[0];
    let replacement = base
        .methods
        .iter()
        .find(|method| base.utf8_bytes(method.name_index) == Some(b"<init>".as_slice()))
        .unwrap()
        .descriptor_index;
    let Constant::Methodref {
        name_and_type_index,
        ..
    } = base.constant_pool[object_constructor_index(base) as usize]
    else {
        panic!("Object constructor reference");
    };
    let Constant::NameAndType {
        descriptor_index, ..
    } = &mut base.constant_pool[name_and_type_index as usize]
    else {
        panic!("constructor name and type");
    };
    *descriptor_index = replacement;
    assert_eq!(
        prepare_bundle_program(&missing_overload, &roots, &[], BundleMode::Singleton)
            .unwrap_err()
            .kind,
        PrepareErrorKind::UnresolvedMethod,
        "Object.<init>(IJObject)V must not fall back to Object.<init>()V"
    );
    let mut nonvoid = original;
    let derived = &mut nonvoid[1];
    let replacement = derived
        .methods
        .iter()
        .find(|method| derived.utf8_bytes(method.name_index) == Some(b"value".as_slice()))
        .unwrap()
        .descriptor_index;
    let constructor = derived
        .methods
        .iter()
        .position(|method| {
            derived.utf8_bytes(method.name_index) == Some(b"<init>".as_slice())
                && derived.utf8_bytes(method.descriptor_index) == Some(b"()V".as_slice())
        })
        .unwrap();
    derived.methods[constructor].descriptor_index = replacement;
    assert!(
        matches!(
            prepare_bundle_program(&nonvoid, &roots, &[], BundleMode::Singleton)
                .unwrap_err()
                .kind,
            PrepareErrorKind::UnsupportedMethod(_)
        ),
        "a constructor cannot return an int"
    );
}
