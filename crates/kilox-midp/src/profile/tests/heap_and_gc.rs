// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::profile::vm::MidpClass;

fn large_field_program(field_count: usize, with_midlet: bool) -> IntProgram {
    let mut environment = ClassEnvironment::one_user_class(b"LargeFieldGuest");
    if with_midlet {
        environment.enable_midlet();
        environment.users[0].superclass = environment.midp_classes().get(MidpClass::Midlet);
    }
    let fields: Vec<_> = (0..field_count)
        .map(|slot| FieldProgram {
            owner: ClassId::User(0),
            name: b"field".to_vec(),
            descriptor: b"I".to_vec(),
            value_type: ValueType::Int,
            constant_value: None,
            access_flags: 0x0001,
            is_static: false,
            slot,
        })
        .collect();
    environment.users[0].instance_field_count = fields.len();
    environment.users[0].instance_layout = (0..fields.len()).collect();
    environment.users[0].declared_fields = (0..fields.len()).collect();

    let methods = if with_midlet {
        vec![
            MethodProgram {
                instructions: vec![
                    Instruction {
                        pc: 0,
                        op: Op::AllocateObject(ClassId::User(0)),
                    },
                    Instruction { pc: 1, op: Op::Pop },
                    Instruction {
                        pc: 2,
                        op: Op::Push(0),
                    },
                    Instruction {
                        pc: 3,
                        op: Op::ReturnInt,
                    },
                ],
                code_len: 4,
                max_stack: 1,
                max_locals: 0,
                parameters: Vec::new(),
                return_type: ReturnType::Int,
                owner: ClassId::User(0),
                access_flags: 0x0009,
                is_static: true,
                constructor: false,
                name: b"allocate".to_vec(),
                descriptor: b"()I".to_vec(),
                exception_handlers: Vec::new(),
                native_hook: None,
                switches: Vec::new(),
            },
            MethodProgram {
                instructions: vec![
                    Instruction {
                        pc: 0,
                        op: Op::Push(0),
                    },
                    Instruction {
                        pc: 1,
                        op: Op::ReturnInt,
                    },
                ],
                code_len: 2,
                max_stack: 1,
                max_locals: 0,
                parameters: Vec::new(),
                return_type: ReturnType::Int,
                owner: ClassId::User(0),
                access_flags: 0x0009,
                is_static: true,
                constructor: false,
                name: b"idle".to_vec(),
                descriptor: b"()I".to_vec(),
                exception_handlers: Vec::new(),
                native_hook: None,
                switches: Vec::new(),
            },
        ]
    } else {
        Vec::new()
    };
    IntProgram {
        methods,
        entry: 0,
        entries: if with_midlet { vec![0, 1] } else { Vec::new() },
        fields,
        call_sites: Vec::new(),
        class_environment: environment,
        string_literals: Vec::new(),
    }
}

#[test]
fn large_user_instance_field_limit_rejects_without_heap_mutation() {
    let program = large_field_program(8_192, false);
    let mut machine = IntMachine::without_frames_with_object_record_limit(
        program,
        LARGE_MIDLET_HEAP_OBJECT_RECORDS,
    );
    let count_per_object = 8_192;
    for _ in 0..(LARGE_MIDLET_HEAP_USER_INSTANCE_FIELD_SLOTS / count_per_object) {
        machine.allocate_object(ClassId::User(0)).unwrap();
    }
    assert_eq!(
        user_instance_field_slots(
            &machine.objects,
            machine.profile.as_ref(),
            &machine.program.class_environment
        ),
        Some(LARGE_MIDLET_HEAP_USER_INSTANCE_FIELD_SLOTS)
    );
    let object_count = machine.objects.len();
    let next_object_id = machine.next_object_id;
    assert_eq!(
        machine.allocate_object(ClassId::User(0)),
        Err(ExecutionError::UserInstanceFieldLimitExceeded)
    );
    assert_eq!(machine.objects.len(), object_count);
    assert_eq!(machine.next_object_id, next_object_id);
}

#[test]
fn large_profile_admits_its_record_budget_then_rejects_atomically() {
    let program = large_field_program(0, false);
    let mut machine = IntMachine::without_frames_with_object_record_limit(
        program,
        LARGE_MIDLET_HEAP_OBJECT_RECORDS,
    );
    for _ in 0..LARGE_MIDLET_HEAP_OBJECT_RECORDS {
        machine.allocate_object(ClassId::User(0)).unwrap();
    }
    assert_eq!(machine.object_count(), LARGE_MIDLET_HEAP_OBJECT_RECORDS);
    let next_object_id = machine.next_object_id;
    assert_eq!(
        machine.allocate_object(ClassId::User(0)),
        Err(ExecutionError::ObjectLimitExceeded)
    );
    assert_eq!(machine.object_count(), LARGE_MIDLET_HEAP_OBJECT_RECORDS);
    assert_eq!(machine.next_object_id, next_object_id);
}

#[test]
fn large_user_instance_field_pressure_collects_reclaimable_objects() {
    let program = large_field_program(8_192, true);
    let mut machine =
        SchedulerMachine::new_with_object_record_limit(program, LARGE_MIDLET_HEAP_OBJECT_RECORDS)
            .unwrap();
    let baseline_objects = machine.object_count();
    for _ in 0..(LARGE_MIDLET_HEAP_USER_INSTANCE_FIELD_SLOTS / 8_192) {
        machine.engine.allocate_object(ClassId::User(0)).unwrap();
    }
    assert_eq!(
        user_instance_field_slots(
            &machine.engine.objects,
            machine.engine.profile.as_ref(),
            &machine.engine.program.class_environment
        ),
        Some(LARGE_MIDLET_HEAP_USER_INSTANCE_FIELD_SLOTS)
    );
    assert_eq!(
        machine.step(),
        SchedulerStep::GarbageCollected { objects: 32 }
    );
    assert_eq!(machine.object_count(), baseline_objects);
    assert_eq!(
        user_instance_field_slots(
            &machine.engine.objects,
            machine.engine.profile.as_ref(),
            &machine.engine.program.class_environment
        ),
        Some(0)
    );
    assert!(matches!(machine.step(), SchedulerStep::Advanced { .. }));
    assert_eq!(
        user_instance_field_slots(
            &machine.engine.objects,
            machine.engine.profile.as_ref(),
            &machine.engine.program.class_environment
        ),
        Some(8_192)
    );
}

#[test]
fn large_reflective_allocation_pressure_collects_reclaimable_fields() {
    let mut program = large_field_program(0, true);
    let target_id = ClassId::User(program.class_environment.users.len() as u16);
    let field_count = 8_191;
    let field_start = program.fields.len();
    let mut target = program.class_environment.users[0].clone();
    target.id = target_id;
    target.name = b"LargeReflectiveTarget".to_vec();
    target.superclass = Some(ClassId::Object);
    target.instance_field_count = field_count;
    target.instance_layout = (field_start..field_start + field_count).collect();
    target.declared_fields = target.instance_layout.clone();
    target.methods.push(MethodDeclaration {
        name: b"<init>".to_vec(),
        descriptor: b"()V".to_vec(),
        access_flags: 0x0001,
        program_method: Some(2),
    });
    program
        .class_environment
        .by_name
        .insert(target.name.clone(), target_id);
    program.class_environment.users.push(target);
    program
        .fields
        .extend((0..field_count).map(|slot| FieldProgram {
            owner: target_id,
            name: b"field".to_vec(),
            descriptor: b"I".to_vec(),
            value_type: ValueType::Int,
            constant_value: None,
            access_flags: 0x0001,
            is_static: false,
            slot,
        }));
    assert!(class_reflection::register_classes(&mut program.class_environment).is_ok());
    class_reflection::ensure_field(&mut program.class_environment, &mut program.fields, 0).unwrap();
    program
        .class_environment
        .reflection_factories
        .insert(target_id, 0);
    program.methods[0].instructions[0].op = Op::ClassCall(ClassCall::NewInstance);

    let mut machine =
        SchedulerMachine::new_with_object_record_limit(program, LARGE_MIDLET_HEAP_OBJECT_RECORDS)
            .unwrap();
    let mirror = machine.engine.allocate_object(ClassId::Class).unwrap();
    let mirror_record = machine.engine.objects.last_mut().unwrap();
    mirror_record.set_instance_int(0, i32::from(class_reflection::class_tag(target_id)));
    mirror_record.construction_complete = true;
    let ctx = &mut machine.contexts[0];
    let top = ctx.frames.len() - 1;
    ctx.thread_stack
        .push_value(&mut ctx.frames[top], Value::Object(mirror))
        .unwrap();
    for _ in 0..(LARGE_MIDLET_HEAP_USER_INSTANCE_FIELD_SLOTS / field_count) {
        machine.engine.allocate_object(target_id).unwrap();
    }

    let frame = machine.contexts[0].frames.last().unwrap();
    let need = gc::allocation_need(
        &machine.engine,
        &machine.contexts[0].thread_stack,
        frame,
        None,
    )
    .unwrap();
    assert!(matches!(need, gc::AllocationNeed::ObjectFields(n) if n == field_count));
    assert!(gc::under_pressure(&machine.engine, need));
    assert_eq!(
        machine.step(),
        SchedulerStep::GarbageCollected { objects: 32 }
    );
    assert_eq!(
        user_instance_field_slots(
            &machine.engine.objects,
            machine.engine.profile.as_ref(),
            &machine.engine.program.class_environment
        ),
        Some(0)
    );

    let ctx = &mut machine.contexts[0];
    let top = ctx.frames.len() - 1;
    ctx.frames[top].sp = ctx.frames[top].stack_base;
    ctx.thread_stack
        .push_value(&mut ctx.frames[top], Value::Null)
        .unwrap();
    let need = gc::allocation_need(
        &machine.engine,
        &machine.contexts[0].thread_stack,
        machine.contexts[0].frames.last().unwrap(),
        None,
    )
    .unwrap();
    assert!(matches!(need, gc::AllocationNeed::Object));
    let ctx = &mut machine.contexts[0];
    let top = ctx.frames.len() - 1;
    ctx.frames[top].sp = ctx.frames[top].stack_base;
    ctx.thread_stack
        .push_value(&mut ctx.frames[top], Value::Object(mirror))
        .unwrap();
    machine
        .engine
        .program
        .class_environment
        .reflection_factories
        .remove(&target_id);
    let need = gc::allocation_need(
        &machine.engine,
        &machine.contexts[0].thread_stack,
        machine.contexts[0].frames.last().unwrap(),
        None,
    )
    .unwrap();
    assert!(matches!(need, gc::AllocationNeed::Object));
}

#[test]
fn logical_identity_survives_removal_of_earlier_storage_records() {
    let record = |id| ObjectRecord {
        id: ObjectId(id),
        class: ClassId::Object,
        construction_complete: true,
        throwable_trace: None,
        body: ObjectBody::Instance(Box::default()),
    };
    let mut objects = vec![record(1), record(70000), record(u64::MAX - 1)];
    let retained = ObjectId(70000);
    assert_eq!(object_index(&objects, retained), Some(1));
    objects.remove(0);
    assert_eq!(object_index(&objects, retained), Some(0));
    assert_eq!(heap_object(&objects, retained).unwrap().id, retained);
    assert_eq!(
        heap_object(&objects, ObjectId(u64::MAX - 1))
            .unwrap()
            .id
            .logical_id(),
        u64::MAX - 1
    );
    assert!(heap_object(&objects, ObjectId(1)).is_none());
    assert!(heap_object(&objects, ObjectId(0)).is_none());
    assert!(heap_object(&objects, ObjectId(u64::MAX)).is_none());
}

#[test]
fn expanded_heap_byte_arrays_share_the_existing_payload_budget() {
    let program = primitive_array_program(&[0x04, 0xbc, 8, 0xbe, 0xac], 1).unwrap();
    let mut vm = IntMachine::without_frames_with_object_record_limit(
        program,
        EXPANDED_MIDLET_HEAP_OBJECT_RECORDS,
    );
    assert_eq!(
        vm.allocate_array(ClassId::CharArray, MAX_ARRAY_PAYLOAD_BYTES / 2 + 1),
        Err(ExecutionError::ArrayLimitExceeded)
    );
    let length = 1_738_360;
    let resource = vm.allocate_array(ClassId::ByteArray, length).unwrap();
    assert_eq!(vm.byte_array(resource).unwrap().len(), length);
    vm.allocate_array(ClassId::ByteArray, MAX_ARRAY_PAYLOAD_BYTES - length)
        .unwrap();
    assert_eq!(
        vm.allocate_array(ClassId::ByteArray, 1),
        Err(ExecutionError::ArrayLimitExceeded)
    );
    assert_eq!(vm.object_count(), 2);
    assert_eq!(vm.next_object_id, 3);
}

#[test]
fn object_limit_failure_leaves_the_failing_new_transition_atomic() {
    let mut class = crate::classfile::parse_class(REFERENCE_IDENTITY).unwrap();
    let object_class = class_index(&class, b"java/lang/Object");
    let constructor = object_constructor_index(&class);
    let mut bytes = Vec::new();
    // Distinct live locals keep every successful allocation reachable at the cap.
    for local in 0..MAX_OBJECTS {
        bytes.extend_from_slice(&[
            0xbb,
            (object_class >> 8) as u8,
            object_class as u8,
            0x59,
            0xb7,
            (constructor >> 8) as u8,
            constructor as u8,
        ]);
        if local < 4 {
            bytes.push(0x4b + local as u8); // astore_0 .. astore_3
        } else {
            bytes.extend_from_slice(&[0x3a, local as u8]); // astore index
        }
    }
    let failing_new_pc = bytes.len();
    bytes.extend_from_slice(&[
        0xbb,
        (object_class >> 8) as u8,
        object_class as u8,
        0x59,
        0xb7,
        (constructor >> 8) as u8,
        constructor as u8,
        0x57,
        0x03,
        0xac,
    ]);
    replace_evaluate_code(&mut class, &bytes, 2, MAX_OBJECTS as u16);
    let program = prepare_reference(&class).unwrap();
    let mut vm = IntMachine::new(program);

    while vm.pc() != failing_new_pc {
        assert!(matches!(
            vm.step(),
            Step::Advanced { .. } | Step::GarbageCollected { .. }
        ));
    }
    assert_eq!(vm.object_count(), MAX_OBJECTS);
    assert_eq!(vm.next_object_id, MAX_OBJECTS as u64 + 1);
    assert_eq!(vm.pc(), failing_new_pc);
    assert_eq!(vm.operand_stack(), &[] as &[Value]);
    assert_eq!(
        &vm.locals()[..MAX_OBJECTS],
        &(0..MAX_OBJECTS)
            .map(|index| Some(Value::Object(ObjectId(index as u64 + 1))))
            .collect::<Vec<_>>(),
    );
    let before_pc = vm.pc();
    let before_stack = vm.operand_stack().to_vec();
    let before_locals = vm.locals().to_vec();
    let before_object_count = vm.object_count();
    let before_next_object_id = vm.next_object_id;

    assert_eq!(vm.step(), Step::Failed(ExecutionError::ObjectLimitExceeded));
    assert_eq!(vm.pc(), before_pc);
    assert_eq!(vm.operand_stack(), before_stack);
    assert_eq!(vm.locals(), before_locals);
    assert_eq!(vm.object_count(), before_object_count);
    assert_eq!(vm.next_object_id, before_next_object_id);
    assert_eq!(vm.failure(), Some(ExecutionError::ObjectLimitExceeded));
}

#[test]
fn guest_object_limit_failure_leaves_the_failing_new_transition_atomic() {
    let mut entry_instructions = Vec::new();
    for local in 0..MAX_OBJECTS {
        for op in [
            Op::AllocateObject(ClassId::User(0)),
            Op::Duplicate,
            Op::Call(2),
            Op::StoreReference(local),
        ] {
            let pc = entry_instructions.len();
            entry_instructions.push(Instruction { pc, op });
        }
    }
    let failing_new_pc = entry_instructions.len();
    for op in [
        Op::AllocateObject(ClassId::User(0)),
        Op::Duplicate,
        Op::Call(2),
        Op::Pop,
        Op::Push(0),
        Op::ReturnInt,
    ] {
        let pc = entry_instructions.len();
        entry_instructions.push(Instruction { pc, op });
    }
    let methods = vec![
        MethodProgram {
            code_len: entry_instructions.len(),
            instructions: entry_instructions,
            max_stack: 2,
            max_locals: MAX_OBJECTS,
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
        },
    ];
    for method in &methods {
        method.validate(&methods, &[]).unwrap();
    }
    let mut vm = IntMachine::new(IntProgram {
        methods,
        entry: 0,
        entries: vec![0],
        fields: Vec::new(),
        call_sites: Vec::new(),
        class_environment: ClassEnvironment::test_environment(),
        string_literals: Vec::new(),
    });

    while vm.frames().len() != 1 || vm.frame_pc(0) != Some(failing_new_pc) {
        assert!(matches!(
            vm.step(),
            Step::Advanced { .. } | Step::GarbageCollected { .. }
        ));
    }
    let frames_before = vm.frames().to_vec();
    let objects_before = vm.objects.clone();
    assert_eq!(
        &vm.frame_locals(0).unwrap()[..MAX_OBJECTS],
        &(0..MAX_OBJECTS)
            .map(|index| Some(Value::Object(ObjectId(index as u64 + 1))))
            .collect::<Vec<_>>(),
    );
    assert_eq!(vm.object_count(), MAX_OBJECTS);
    assert_eq!(vm.next_object_id, MAX_OBJECTS as u64 + 1);
    let next_object_id_before = vm.next_object_id;
    assert_eq!(vm.step(), Step::Failed(ExecutionError::ObjectLimitExceeded));
    assert_eq!(vm.frames(), frames_before);
    assert_eq!(vm.frame_pc(0), Some(failing_new_pc));
    assert_eq!(vm.objects, objects_before);
    assert_eq!(vm.object_count(), MAX_OBJECTS);
    assert_eq!(vm.next_object_id, next_object_id_before);
}

#[test]
fn zero_divisor_allocation_limit_preserves_the_faulting_transition() {
    for bytes in [
        &[0x04, 0x03, 0x6c, 0xac][..],
        &[0x04, 0x03, 0x70, 0xac][..],
        &[0x0a, 0x09, 0x6d, 0x88, 0xac][..],
        &[0x0a, 0x09, 0x71, 0x88, 0xac][..],
    ] {
        let mut program = primitive_array_program(bytes, 4).unwrap();
        program.methods[0].max_locals = MAX_OBJECTS;
        program.methods[0]
            .validate(&program.methods, &program.fields)
            .unwrap();
        let mut vm = IntMachine::new(program);
        assert!(matches!(vm.step(), Step::Advanced { .. }));
        assert!(matches!(vm.step(), Step::Advanced { .. }));
        // Valid local references keep the synthetic heap records live at the faulting opcode.
        vm.objects = (0..MAX_OBJECTS)
            .map(|index| ObjectRecord {
                id: ObjectId(index as u64 + 1),
                class: ClassId::Object,
                construction_complete: true,
                throwable_trace: None,
                body: ObjectBody::Instance(Box::default()),
            })
            .collect();
        vm.next_object_id = MAX_OBJECTS as u64 + 1;
        for index in 0..vm.frames[0].local_slots() {
            vm.thread_stack
                .store_local(
                    &vm.frames[0],
                    index,
                    Value::Object(ObjectId(index as u64 + 1)),
                )
                .unwrap();
        }
        let frames = vm.frames.clone();
        let objects = vm.objects.clone();
        let next_object_id = vm.next_object_id;
        assert_eq!(vm.step(), Step::Failed(ExecutionError::ObjectLimitExceeded));
        assert_eq!(vm.frames, frames);
        assert_eq!(vm.objects, objects);
        assert_eq!(vm.next_object_id, next_object_id);
    }
}
