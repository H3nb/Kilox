// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn throwable_constructor_chain_separates_super_return_from_object_completion() {
    let class = crate::classfile::parse_class(THROWABLE_IDENTITY).unwrap();
    let program = prepare_reference(&class).unwrap();
    let mut vm = IntMachine::new(program.clone());

    assert_eq!(vm.step(), Step::Advanced { next_pc: 0 }); // makeThrowable enters
    let entry_method = vm.frames[0].method;
    let helper_method = vm.frames[1].method;
    assert_eq!(vm.frame_pc(0), Some(3)); // continuation after call
    assert_eq!(vm.frames[1].call_site_pc, Some(0)); // original invokestatic PC
    assert_eq!(vm.step(), Step::Advanced { next_pc: 3 }); // new Throwable
    let Value::UninitializedObject(id) = vm.operand_stack()[0] else {
        panic!("Throwable new must create a VM-owned uninitialized instance")
    };
    assert_eq!(
        heap_object(&vm.objects, id).unwrap().class,
        ClassId::Throwable
    );
    assert!(!heap_object(&vm.objects, id).unwrap().construction_complete);
    assert_eq!(vm.throwable_message(id), None);
    assert_eq!(vm.step(), Step::Advanced { next_pc: 4 }); // dup

    let expected_trace = [
        ThrowableTraceFrame {
            method_id: entry_method,
            pc: vm.frames[1].call_site_pc.unwrap(),
        },
        ThrowableTraceFrame {
            method_id: helper_method,
            pc: vm.pc(),
        },
    ];
    assert_eq!(expected_trace[0].pc, 0);
    assert_eq!(expected_trace[1].pc, 4);
    assert_eq!(
        vm.step(),
        Step::Advanced { next_pc: 0 } // Throwable.<init> enters
    );
    assert_eq!(vm.frames.len(), 3);
    let throwable_constructor = &program.methods[vm.frames[2].method];
    assert_eq!(throwable_constructor.owner, ClassId::Throwable);
    assert!(throwable_constructor.constructor);
    assert_eq!(vm.frames[2].locals[0], Some(Value::UninitializedObject(id)));
    assert_eq!(
        heap_object(&vm.objects, id)
            .unwrap()
            .throwable_trace
            .as_deref(),
        Some(expected_trace.as_slice())
    );
    assert_eq!(vm.throwable_trace(id), None); // hidden until full construction
    assert_eq!(vm.throwable_message(id), None); // likewise not observable yet

    assert_eq!(vm.step(), Step::Advanced { next_pc: 1 }); // Throwable aload_0
    assert_eq!(
        vm.frames[2].operand_stack(),
        &[Value::UninitializedObject(id)]
    );
    assert_eq!(vm.step(), Step::Advanced { next_pc: 0 }); // Object.<init> enters
    assert_eq!(vm.frames.len(), 4);
    let object_constructor = &program.methods[vm.frames[3].method];
    assert_eq!(object_constructor.owner, ClassId::Object);
    assert!(object_constructor.constructor);
    assert_eq!(vm.frames[3].locals[0], Some(Value::UninitializedObject(id)));

    assert_eq!(vm.step(), Step::Advanced { next_pc: 4 }); // Object super returns
    assert_eq!(vm.frames.len(), 3);
    assert_eq!(vm.frames[2].locals[0], Some(Value::Object(id)));
    assert_eq!(
        vm.frames[1].operand_stack(),
        &[Value::UninitializedObject(id)]
    );
    assert!(!heap_object(&vm.objects, id).unwrap().construction_complete);
    assert_eq!(vm.throwable_message(id), None);

    assert_eq!(vm.step(), Step::Advanced { next_pc: 7 }); // Throwable ctor returns
    assert_eq!(vm.frames.len(), 2);
    assert_eq!(vm.operand_stack(), &[Value::Object(id)]);
    assert!(heap_object(&vm.objects, id).unwrap().construction_complete);
    assert_eq!(vm.throwable_message(id), Some(Value::Null));
    let saved_trace = vm.throwable_trace(id).unwrap().to_vec();
    assert_eq!(saved_trace, expected_trace);

    assert_eq!(vm.step(), Step::Advanced { next_pc: 3 }); // helper areturn
    assert_eq!(vm.operand_stack(), &[Value::Object(id)]);
    assert_eq!(vm.run(256), Some(0));
    assert_eq!(vm.object_count(), 2);
    assert_eq!(vm.throwable_trace(id), Some(saved_trace.as_slice()));
    assert_eq!(vm.throwable_message(id), Some(Value::Null));
}

#[test]
fn exception_handler_transfer_uses_instruction_entry_locals() {
    let mut environment = ClassEnvironment::one_user_class(b"example/Base");
    environment.users.push(ClassInfo {
        id: ClassId::User(1),
        name: b"example/Child".to_vec(),
        access_flags: 0x0001,
        superclass: Some(ClassId::User(0)),
        interfaces: Vec::new(),
        is_interface: false,
        is_abstract: false,
        profile_backed_fields: false,
        instance_field_count: 0,
        instance_layout: Vec::new(),
        ref_slots: Box::default(),
        declared_fields: Vec::new(),
        methods: Vec::new(),
    });
    environment
        .by_name
        .insert(b"example/Child".to_vec(), ClassId::User(1));
    let method = MethodProgram {
        instructions: vec![
            Instruction {
                pc: 0,
                op: Op::LoadReference(0),
            },
            Instruction {
                pc: 1,
                op: Op::StoreReference(2),
            },
            Instruction {
                pc: 2,
                op: Op::LoadReference(1),
            },
            Instruction {
                pc: 3,
                op: Op::StoreReference(2),
            },
            Instruction {
                pc: 4,
                op: Op::Push(0),
            },
            Instruction {
                pc: 5,
                op: Op::ReturnInt,
            },
            Instruction {
                pc: 6,
                op: Op::StoreReference(3),
            },
            Instruction {
                pc: 7,
                op: Op::LoadReference(2),
            },
            Instruction { pc: 8, op: Op::Pop },
            Instruction {
                pc: 9,
                op: Op::Push(1),
            },
            Instruction {
                pc: 10,
                op: Op::ReturnInt,
            },
        ],
        code_len: 11,
        max_stack: 1,
        max_locals: 4,
        parameters: vec![
            ValueType::Reference(ClassId::User(1)),
            ValueType::Reference(ClassId::User(0)),
        ],
        return_type: ReturnType::Int,
        owner: ClassId::User(0),
        access_flags: 0x0009,
        is_static: true,
        constructor: false,
        name: Vec::new(),
        descriptor: Vec::new(),
        exception_handlers: vec![ExceptionHandlerProgram {
            start_pc: 3,
            end_pc: 4,
            handler_index: 6,
            catch_class: Some(ClassId::Throwable),
        }],
        native_hook: None,
        switches: Vec::new(),
    };
    // The protected store widens local 2 only on normal completion. The
    // handler sees the instruction-entry state, as in CLDC typechecker §3.2.5.
    let inferred = method
        .validate_at_positions_with_environment(&[], &[], &[6], &environment, &[])
        .unwrap();
    assert_eq!(
        inferred[0].locals[2],
        Some(VerificationValue::Reference(ClassId::User(1)))
    );
    assert_eq!(
        inferred[0].stack,
        [VerificationValue::Reference(ClassId::Throwable)]
    );
}

#[test]
fn exception_dispatch_clears_the_entire_operand_stack() {
    let class = crate::classfile::parse_class(EXCEPTION_IDENTITY).unwrap();
    let mut program = prepare_reference(&class).unwrap();
    let throwable_constructor = program
        .methods
        .iter()
        .position(|method| method.owner == ClassId::Throwable && method.constructor)
        .expect("bootstrap Throwable constructor exists");
    program.methods[0] = MethodProgram {
        instructions: vec![
            Instruction {
                pc: 0,
                op: Op::AllocateObject(ClassId::Throwable),
            },
            Instruction {
                pc: 1,
                op: Op::Duplicate,
            },
            Instruction {
                pc: 2,
                op: Op::Call(throwable_constructor),
            },
            Instruction {
                pc: 3,
                op: Op::StoreReference(0),
            },
            Instruction {
                pc: 4,
                op: Op::Push(77),
            },
            Instruction {
                pc: 5,
                op: Op::LoadReference(0),
            },
            Instruction {
                pc: 6,
                op: Op::Throw,
            },
            Instruction {
                pc: 7,
                op: Op::StoreReference(1),
            },
            Instruction {
                pc: 8,
                op: Op::Push(0),
            },
            Instruction {
                pc: 9,
                op: Op::ReturnInt,
            },
        ],
        code_len: 10,
        max_stack: 2,
        max_locals: 2,
        parameters: Vec::new(),
        return_type: ReturnType::Int,
        owner: ClassId::User(0),
        access_flags: 0x0009,
        is_static: true,
        constructor: false,
        name: Vec::new(),
        descriptor: Vec::new(),
        exception_handlers: vec![ExceptionHandlerProgram {
            start_pc: 6,
            end_pc: 7,
            handler_index: 7,
            catch_class: Some(ClassId::Throwable),
        }],
        native_hook: None,
        switches: Vec::new(),
    };
    let methods = program.methods.clone();
    for method in &methods {
        method.validate(&methods, &program.fields).unwrap();
    }
    let mut vm = IntMachine::new(program);

    for _ in 0..30 {
        if vm.frame_pc(0) == Some(7) {
            break;
        }
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    assert_eq!(vm.frame_pc(0), Some(7));
    let Value::Object(id) = vm.frames()[0].locals()[0].unwrap() else {
        panic!("expected initialized Throwable in local 0")
    };
    assert_eq!(vm.operand_stack(), &[Value::Object(id)]);
    assert_eq!(vm.frames()[0].locals()[1], None);
    assert_eq!(vm.run(10), Some(0));
    assert_eq!(vm.frames().len(), 0);
}

#[test]
fn throwable_constructor_rejects_uninitialized_escape_and_wrong_owner() {
    let class = crate::classfile::parse_class(THROWABLE_IDENTITY).unwrap();
    assert!(matches!(
        IntProgram::prepare_reference_program(&class, b"makeThrowable", b"()Ljava/lang/Object;")
            .unwrap_err()
            .kind,
        PrepareErrorKind::UnsupportedMethod(_)
    ));
    assert!(matches!(
        IntProgram::prepare_reference_program(
            &class,
            b"echo",
            b"(Ljava/lang/Object;)Ljava/lang/Object;"
        )
        .unwrap_err()
        .kind,
        PrepareErrorKind::UnsupportedMethod(_)
    ));
    let echo = method_reference_index(
        &class,
        b"ThrowableIdentity",
        b"echo",
        b"(Ljava/lang/Object;)Ljava/lang/Object;",
    );
    let mut escape = class.clone();
    let make_throwable = escape
        .methods
        .iter()
        .position(|method| {
            escape.utf8_bytes(method.name_index) == Some(b"makeThrowable".as_slice())
        })
        .unwrap();
    let mut escape_code = escape.methods[make_throwable]
        .code
        .as_ref()
        .unwrap()
        .instructions
        .to_vec();
    escape_code[4] = 0xb8; // invokestatic echo consumes an uninitialized receiver
    escape_code[5..7].copy_from_slice(&echo.to_be_bytes());
    replace_method_code(&mut escape, b"makeThrowable", &escape_code, 2, 0);
    assert_eq!(
        prepare_reference(&escape).unwrap_err(),
        error(4, PrepareErrorKind::TypeMismatch)
    );

    let object_init = object_constructor_index(&class);
    let mut wrong_owner = class.clone();
    let mut wrong_owner_code = wrong_owner.methods[make_throwable]
        .code
        .as_ref()
        .unwrap()
        .instructions
        .to_vec();
    wrong_owner_code[5..7].copy_from_slice(&object_init.to_be_bytes());
    replace_method_code(&mut wrong_owner, b"makeThrowable", &wrong_owner_code, 2, 0);
    assert_eq!(
        prepare_reference(&wrong_owner).unwrap_err(),
        error(4, PrepareErrorKind::InvalidConstructor)
    );
}
