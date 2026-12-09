// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn object_constructor_runs_as_a_frame_and_promotes_the_same_aliases() {
    let class = crate::classfile::parse_class(REFERENCE_IDENTITY).unwrap();
    let program = prepare_reference(&class).unwrap();
    let mut vm = IntMachine::new(program.clone());

    assert_eq!(vm.step(), Step::Advanced { next_pc: 3 }); // new Object
    let Value::UninitializedObject(id) = vm.operand_stack()[0] else {
        panic!("new must create an uninitialized VM-owned object")
    };
    assert_eq!(vm.object_count(), 1);
    assert!(!heap_object(&vm.objects, id).unwrap().construction_complete);
    assert_eq!(vm.throwable_message(id), None);

    assert_eq!(vm.step(), Step::Advanced { next_pc: 4 }); // dup
    assert_eq!(vm.operand_stack(), &[Value::UninitializedObject(id); 2]);
    assert_eq!(vm.step(), Step::Advanced { next_pc: 0 }); // invokespecial enters ctor frame
    assert_eq!(vm.frames.len(), 2);
    let constructor = &program.methods[vm.frames[1].method];
    assert_eq!(constructor.owner, ClassId::Object);
    assert!(constructor.constructor);
    assert_eq!(vm.frames[1].locals[0], Some(Value::UninitializedObject(id)));
    assert_eq!(vm.step(), Step::Advanced { next_pc: 7 }); // Object.<init> return
    assert_eq!(vm.frames.len(), 1);
    assert!(heap_object(&vm.objects, id).unwrap().construction_complete);
    assert_eq!(vm.throwable_message(id), None);
    assert_eq!(vm.operand_stack(), &[Value::Object(id)]);

    assert_eq!(vm.step(), Step::Advanced { next_pc: 8 }); // astore_0
    assert_eq!(vm.step(), Step::Advanced { next_pc: 9 }); // aload_0
    assert_eq!(vm.step(), Step::Advanced { next_pc: 0 }); // invokestatic enters echo
    let echo = &program.methods[vm.frames[1].method];
    assert_eq!(echo.owner, ClassId::User(0));
    assert_eq!(echo.parameters, [ValueType::Reference(ClassId::Object)]);
    assert_eq!(echo.return_type, ReturnType::Reference(ClassId::Object));
    assert_eq!(vm.frames[1].locals[0], Some(Value::Object(id)));
    assert_eq!(vm.step(), Step::Advanced { next_pc: 1 }); // aload_0
    assert_eq!(vm.operand_stack(), &[Value::Object(id)]);
    assert_eq!(vm.step(), Step::Advanced { next_pc: 12 }); // areturn to evaluate
    assert_eq!(vm.operand_stack(), &[Value::Object(id)]);
}

#[test]
fn constructor_completion_uses_immutable_receiver_after_local_zero_changes() {
    let methods = vec![
        MethodProgram {
            instructions: vec![
                Instruction {
                    pc: 0,
                    op: Op::AllocateObject(ClassId::User(0)),
                },
                Instruction {
                    pc: 1,
                    op: Op::Duplicate,
                },
                Instruction {
                    pc: 2,
                    op: Op::Call(2),
                },
                Instruction {
                    pc: 3,
                    op: Op::PutStatic(0),
                },
                Instruction {
                    pc: 4,
                    op: Op::AllocateObject(ClassId::User(0)),
                },
                Instruction {
                    pc: 5,
                    op: Op::Duplicate,
                },
                Instruction {
                    pc: 6,
                    op: Op::Call(2),
                },
                Instruction {
                    pc: 7,
                    op: Op::GetStatic(0),
                },
                Instruction {
                    pc: 8,
                    op: Op::ReferenceCompareBranch(Comparison::Equal, 11),
                },
                Instruction {
                    pc: 9,
                    op: Op::Push(0),
                },
                Instruction {
                    pc: 10,
                    op: Op::ReturnInt,
                },
                Instruction {
                    pc: 11,
                    op: Op::Push(1),
                },
                Instruction {
                    pc: 12,
                    op: Op::ReturnInt,
                },
            ],
            code_len: 13,
            max_stack: 2,
            max_locals: 0,
            parameters: Vec::new(),
            return_type: ReturnType::Int,
            owner: ClassId::User(0),
            access_flags: 0x0009,
            is_static: true,
            constructor: false,
            name: b"evaluate".to_vec(),
            descriptor: b"()I".to_vec(),
            exception_handlers: Vec::new(),
            native_hook: None,
            switches: Vec::new(),
        },
        MethodProgram {
            instructions: vec![Instruction {
                pc: 0,
                op: Op::ReturnVoid,
            }],
            code_len: 1,
            max_stack: 0,
            max_locals: 1,
            parameters: Vec::new(),
            return_type: ReturnType::Void,
            owner: ClassId::Object,
            access_flags: 0x0001,
            is_static: false,
            constructor: true,
            name: b"<init>".to_vec(),
            descriptor: b"()V".to_vec(),
            exception_handlers: Vec::new(),
            native_hook: None,
            switches: Vec::new(),
        },
        MethodProgram {
            instructions: vec![
                Instruction {
                    pc: 0,
                    op: Op::LoadReference(0),
                },
                Instruction {
                    pc: 1,
                    op: Op::Call(1),
                },
                Instruction {
                    pc: 2,
                    op: Op::GetStatic(0),
                },
                Instruction {
                    pc: 3,
                    op: Op::StoreReference(0),
                },
                Instruction {
                    pc: 4,
                    op: Op::ReturnVoid,
                },
            ],
            code_len: 5,
            max_stack: 1,
            max_locals: 1,
            parameters: Vec::new(),
            return_type: ReturnType::Void,
            owner: ClassId::User(0),
            access_flags: 0x0001,
            is_static: false,
            constructor: true,
            name: b"<init>".to_vec(),
            descriptor: b"()V".to_vec(),
            exception_handlers: Vec::new(),
            native_hook: None,
            switches: Vec::new(),
        },
    ];
    let fields = vec![FieldProgram {
        owner: ClassId::User(0),
        name: b"other".to_vec(),
        descriptor: b"LGuestStateGraph;".to_vec(),
        value_type: ValueType::Reference(ClassId::User(0)),
        constant_value: None,
        access_flags: 0x0002,
        is_static: true,
        slot: 0,
    }];
    for method in &methods {
        method.validate(&methods, &fields).unwrap();
    }
    let program = IntProgram {
        methods,
        entry: 0,
        entries: vec![0],
        fields,
        call_sites: Vec::new(),
        class_environment: ClassEnvironment::test_environment(),
        string_literals: Vec::new(),
    };
    let mut vm = IntMachine::new(program);

    assert_eq!(vm.run(64), Some(0));
    assert_eq!(vm.object_count(), 2);
    assert!(vm.objects.iter().all(|object| object.construction_complete));
    let Value::Object(first) = vm.static_field(b"other", b"LGuestStateGraph;").unwrap() else {
        panic!("static field retains the first completed object")
    };
    assert!(first.0 > 0 && heap_object(&vm.objects, first).is_some());
}

#[test]
fn null_guest_field_receivers_dispatch_npe_without_field_mutation() {
    let method = MethodProgram {
        instructions: vec![
            Instruction {
                pc: 0,
                op: Op::PushNull,
            },
            Instruction {
                pc: 1,
                op: Op::GetField(0, ClassId::User(0)),
            },
            Instruction {
                pc: 2,
                op: Op::ReturnInt,
            },
        ],
        code_len: 3,
        max_stack: 1,
        max_locals: 0,
        parameters: Vec::new(),
        return_type: ReturnType::Int,
        owner: ClassId::User(0),
        access_flags: 0x0009,
        is_static: true,
        constructor: false,
        name: b"evaluate".to_vec(),
        descriptor: b"()I".to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    };
    let fields = vec![FieldProgram {
        owner: ClassId::User(0),
        name: b"payload".to_vec(),
        descriptor: b"I".to_vec(),
        value_type: ValueType::Int,
        constant_value: None,
        access_flags: 0x0002,
        is_static: false,
        slot: 0,
    }];
    method
        .validate(std::slice::from_ref(&method), &fields)
        .unwrap();
    let mut vm = IntMachine::new(IntProgram {
        methods: vec![method],
        entry: 0,
        entries: vec![0],
        fields,
        call_sites: Vec::new(),
        class_environment: ClassEnvironment::test_environment(),
        string_literals: Vec::new(),
    });
    assert_eq!(vm.step(), Step::Advanced { next_pc: 1 });
    assert_eq!(vm.operand_stack(), &[Value::Null]);
    let statics_before = vm.static_fields.clone();

    assert!(matches!(vm.step(), Step::Uncaught(_)));
    assert_eq!(vm.frames(), &[]);
    assert_eq!(vm.static_fields, statics_before);
    let exception = vm.uncaught_exception().expect("guest NPE outcome");
    assert_eq!(
        vm.exception_class_name(exception),
        Some("java.lang.NullPointerException")
    );

    let put_method = MethodProgram {
        instructions: vec![
            Instruction {
                pc: 0,
                op: Op::PushNull,
            },
            Instruction {
                pc: 1,
                op: Op::Push(7),
            },
            Instruction {
                pc: 2,
                op: Op::PutField(0, ClassId::User(0)),
            },
            Instruction {
                pc: 3,
                op: Op::Push(0),
            },
            Instruction {
                pc: 4,
                op: Op::ReturnInt,
            },
        ],
        code_len: 5,
        max_stack: 2,
        max_locals: 0,
        parameters: Vec::new(),
        return_type: ReturnType::Int,
        owner: ClassId::User(0),
        access_flags: 0x0009,
        is_static: true,
        constructor: false,
        name: b"evaluate".to_vec(),
        descriptor: b"()I".to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    };
    put_method
        .validate(std::slice::from_ref(&put_method), &vm.program.fields)
        .unwrap();
    let mut put_vm = IntMachine::new(IntProgram {
        methods: vec![put_method],
        entry: 0,
        entries: vec![0],
        fields: vm.program.fields.clone(),
        call_sites: Vec::new(),
        class_environment: ClassEnvironment::test_environment(),
        string_literals: Vec::new(),
    });
    assert_eq!(put_vm.step(), Step::Advanced { next_pc: 1 });
    assert_eq!(put_vm.step(), Step::Advanced { next_pc: 2 });
    assert_eq!(put_vm.operand_stack(), &[Value::Null, Value::Int(7)]);
    assert!(matches!(put_vm.step(), Step::Uncaught(_)));
    assert_eq!(put_vm.frames(), &[]);
    assert_eq!(
        put_vm.objects.len(),
        1,
        "only the implicit NPE is allocated"
    );
    assert_eq!(put_vm.objects[0].class, ClassId::NullPointerException);
    assert!(put_vm.objects[0].instance_fields().unwrap().is_empty());
    let exception = put_vm.uncaught_exception().expect("guest NPE outcome");
    assert_eq!(
        put_vm.exception_class_name(exception),
        Some("java.lang.NullPointerException")
    );
}
#[test]
fn guest_constructor_and_field_admission_reject_unsupported_shapes() {
    let mut no_super = crate::classfile::parse_class(GUEST_STATE_GRAPH).unwrap();
    replace_method_code(&mut no_super, b"<init>", b"\xb1", 0, 1);
    assert_eq!(
        prepare_reference(&no_super).unwrap_err(),
        error(0, PrepareErrorKind::InvalidConstructor)
    );

    let mut direct_throw = crate::classfile::parse_class(GUEST_STATE_GRAPH).unwrap();
    replace_method_code(&mut direct_throw, b"<init>", b"\x2a\xbf", 1, 1);
    assert_eq!(
        prepare_reference(&direct_throw).unwrap_err(),
        error(
            1,
            PrepareErrorKind::UnsupportedMethod("direct athrow in guest constructor unsupported")
        )
    );

    let mut abstract_guest = crate::classfile::parse_class(GUEST_STATE_GRAPH).unwrap();
    abstract_guest.access_flags = (abstract_guest.access_flags & !0x0010) | 0x0400;
    assert_eq!(
        prepare_reference(&abstract_guest).unwrap_err(),
        error(
            0,
            PrepareErrorKind::UnsupportedMethod("abstract guest allocation unsupported")
        )
    );

    let mut too_many_fields = crate::classfile::parse_class(GUEST_STATE_GRAPH).unwrap();
    let template = too_many_fields.fields[0].clone();
    while too_many_fields.fields.len() <= MAX_FIELDS {
        too_many_fields.fields.push(template.clone());
    }
    assert_eq!(
        prepare_reference(&too_many_fields).unwrap_err().kind,
        PrepareErrorKind::UnsupportedMethod("field count limit")
    );

    let before_super = MethodProgram {
        instructions: vec![
            Instruction {
                pc: 0,
                op: Op::LoadReference(0),
            },
            Instruction {
                pc: 1,
                op: Op::GetField(0, ClassId::User(0)),
            },
            Instruction {
                pc: 2,
                op: Op::NullBranch(true, 4),
            },
            Instruction {
                pc: 3,
                op: Op::ReturnVoid,
            },
            Instruction {
                pc: 4,
                op: Op::ReturnVoid,
            },
        ],
        code_len: 5,
        max_stack: 1,
        max_locals: 1,
        parameters: Vec::new(),
        return_type: ReturnType::Void,
        owner: ClassId::User(0),
        access_flags: 0x0001,
        is_static: false,
        constructor: true,
        name: b"<init>".to_vec(),
        descriptor: b"()V".to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    };
    let instance_field = [FieldProgram {
        owner: ClassId::User(0),
        name: b"payload".to_vec(),
        descriptor: b"I".to_vec(),
        value_type: ValueType::Int,
        constant_value: None,
        access_flags: 0x0002,
        is_static: false,
        slot: 0,
    }];
    assert_eq!(
        before_super
            .validate(std::slice::from_ref(&before_super), &instance_field)
            .unwrap_err(),
        error(1, PrepareErrorKind::TypeMismatch)
    );

    let skipped_super = MethodProgram {
        instructions: vec![
            Instruction {
                pc: 0,
                op: Op::GetStatic(0),
            },
            Instruction {
                pc: 1,
                op: Op::StoreReference(0),
            },
            Instruction {
                pc: 2,
                op: Op::ReturnVoid,
            },
        ],
        code_len: 3,
        max_stack: 1,
        max_locals: 1,
        parameters: Vec::new(),
        return_type: ReturnType::Void,
        owner: ClassId::User(0),
        access_flags: 0x0001,
        is_static: false,
        constructor: true,
        name: b"<init>".to_vec(),
        descriptor: b"()V".to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    };
    let static_reference_field = [FieldProgram {
        owner: ClassId::User(0),
        name: b"root".to_vec(),
        descriptor: b"LGuestStateGraph;".to_vec(),
        value_type: ValueType::Reference(ClassId::User(0)),
        constant_value: None,
        access_flags: 0x0002,
        is_static: true,
        slot: 0,
    }];
    assert_eq!(
        skipped_super
            .validate(
                std::slice::from_ref(&skipped_super),
                &static_reference_field
            )
            .unwrap_err(),
        error(2, PrepareErrorKind::InvalidConstructor)
    );
}

#[test]
fn public_resolution_cannot_admit_a_protected_dispatch_target() {
    let jar = PackageArchive::open(include_bytes!(
        "../../../../tests/fixtures/protected-callbacks.jar"
    ))
    .unwrap();
    let base_bytes = jar.read("ProtectedCallbackBase.class").unwrap().unwrap();
    let child_bytes = jar.read("ProtectedCallbackProof.class").unwrap().unwrap();
    let mut base = crate::classfile::parse_class(&base_bytes).unwrap();
    let mut child = crate::classfile::parse_class(&child_bytes).unwrap();
    let declaration = base
        .methods
        .iter()
        .position(|method| base.utf8_bytes(method.name_index) == Some(b"enter"))
        .unwrap();
    base.methods[declaration].access_flags = 0x0401;
    let reference = child
        .constant_pool
        .iter()
        .position(|constant| {
            let Constant::Methodref {
                name_and_type_index,
                ..
            } = constant
            else {
                return false;
            };
            let Constant::NameAndType { name_index, .. } =
                child.constant_pool[usize::from(*name_and_type_index)]
            else {
                return false;
            };
            child.utf8_bytes(name_index) == Some(b"enter")
        })
        .unwrap();
    let superclass = child.super_class;
    let Constant::Methodref { class_index, .. } = &mut child.constant_pool[reference] else {
        unreachable!()
    };
    // Resolve the call through a public abstract base declaration, then
    // select the concrete child's protected implementation.
    *class_index = superclass;
    assert_eq!(
        prepare_bundle_program(
            &[base, child],
            &[(b"ProtectedCallbackProof", b"callProtected", b"()I")],
            &[],
            BundleMode::Singleton,
        )
        .unwrap_err()
        .kind,
        PrepareErrorKind::InvalidMethodReference
    );
}
