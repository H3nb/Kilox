// SPDX-License-Identifier: GPL-3.0-only

use super::*;

fn large_field_program(field_count: usize, with_midlet: bool) -> IntProgram {
    let mut environment = ClassEnvironment::one_user_class(b"LargeFieldGuest");
    if with_midlet {
        environment.enable_midlet();
        environment.users[0].superclass = Some(ClassId::Midlet);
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
        checkpoint_identity: None,
    }
}

#[test]
fn rms_scheduler_tokens_preserve_midlet_heap_profile_and_runtime_kind() {
    let identity = ProgramIdentity {
        preparation_mode: CHECKPOINT_SCHEDULER_PREPARATION_MODE,
        entry_class: Vec::new(),
        entry_name: Vec::new(),
        entry_descriptor: Vec::new(),
        launch_entries: Vec::new(),
        callback_entries: Vec::new(),
        class_files: Vec::new(),
    };
    let with_rms = |mut program: IntProgram| {
        if program.methods.is_empty() {
            let template = large_field_program(0, true);
            program.methods = template.methods;
            program.entries = vec![0, 1];
        }
        program.methods[1].instructions = vec![
            Instruction {
                pc: 0,
                op: Op::RmsCall(rms_binding::RmsCall::GetNumRecords),
            },
            Instruction {
                pc: 1,
                op: Op::RmsEnumeration(rms_enumeration::Call::ContinueRefresh),
            },
            Instruction {
                pc: 2,
                op: Op::Push(0),
            },
            Instruction {
                pc: 3,
                op: Op::ReturnInt,
            },
        ];
        program.methods[1].code_len = 4;
        program
    };
    let legacy_midlet = with_rms(large_field_program(0, true));
    let non_midlet = with_rms(large_field_program(0, false));

    assert_eq!(
        scheduler_runtime_version_with_heap_limit(
            &non_midlet,
            &identity,
            DEFAULT_HEAP_OBJECT_RECORDS,
        ),
        SCHEDULER_RMS_ENUMERATION_RUNTIME_VERSION
    );
    assert!(!is_midlet_runtime_version(
        &non_midlet,
        SCHEDULER_RMS_ENUMERATION_RUNTIME_VERSION
    ));
    assert_eq!(
        scheduler_runtime_version_with_heap_limit(
            &legacy_midlet,
            &identity,
            DEFAULT_HEAP_OBJECT_RECORDS,
        ),
        SCHEDULER_RMS_MIDLET_RUNTIME_VERSION
    );
    assert_eq!(
        scheduler_runtime_version_with_heap_limit(
            &legacy_midlet,
            &identity,
            EXPANDED_MIDLET_HEAP_OBJECT_RECORDS,
        ),
        SCHEDULER_RMS_EXPANDED_MIDLET_RUNTIME_VERSION
    );
    assert_eq!(
        scheduler_runtime_version_with_heap_limit(
            &legacy_midlet,
            &identity,
            LARGE_MIDLET_HEAP_OBJECT_RECORDS,
        ),
        SCHEDULER_RMS_LARGE_MIDLET_RUNTIME_VERSION
    );
}

#[test]
fn rms_scheduler_checkpoints_reject_other_midlet_heap_profiles() {
    let program = rms_checkpoint_program(true);
    let identity = ProgramIdentity {
        preparation_mode: CHECKPOINT_MIDLET_PREPARATION_MODE,
        entry_class: Vec::new(),
        entry_name: Vec::new(),
        entry_descriptor: Vec::new(),
        launch_entries: Vec::new(),
        callback_entries: Vec::new(),
        class_files: Vec::new(),
    };
    let profiles = [
        (
            DEFAULT_HEAP_OBJECT_RECORDS,
            SCHEDULER_RMS_MIDLET_RUNTIME_VERSION,
        ),
        (
            EXPANDED_MIDLET_HEAP_OBJECT_RECORDS,
            SCHEDULER_RMS_EXPANDED_MIDLET_RUNTIME_VERSION,
        ),
        (
            LARGE_MIDLET_HEAP_OBJECT_RECORDS,
            SCHEDULER_RMS_LARGE_MIDLET_RUNTIME_VERSION,
        ),
    ];

    for (source_limit, runtime) in profiles {
        let source =
            SchedulerMachine::new_with_object_record_limit(program.clone(), source_limit).unwrap();
        let image = source.checkpoint().unwrap();
        assert_eq!(
            u16::from_be_bytes(image[10..12].try_into().unwrap()),
            runtime
        );

        let mut same_profile =
            SchedulerMachine::new_with_object_record_limit(program.clone(), source_limit).unwrap();
        same_profile.restore_checkpoint(&image).unwrap();
        assert_eq!(same_profile.checkpoint().unwrap(), image);

        for (target_limit, _) in profiles {
            if target_limit == source_limit {
                continue;
            }
            let mut target =
                SchedulerMachine::new_with_object_record_limit(program.clone(), target_limit)
                    .unwrap();
            let before = target.checkpoint().unwrap();
            assert_eq!(
                target.restore_checkpoint(&image),
                Err(CheckpointError::ProgramMismatch)
            );
            assert_eq!(target.checkpoint().unwrap(), before);
        }
    }

    let mut combined_program = program.clone();
    layer_sprite::register_classes(&mut combined_program.class_environment, true);
    layer_sprite::install_fields(
        &mut combined_program.class_environment,
        &mut combined_program.fields,
    )
    .unwrap();
    http_connection::register_classes(&mut combined_program.class_environment);
    rms_binding::register_classes(&mut combined_program.class_environment);
    rms_enumeration::register_classes(&mut combined_program.class_environment);
    let combined_features = HeapFeatures::of(&combined_program);
    assert!(combined_features.rms_enumerations);
    assert!(combined_features.sprite_collisions);
    assert!(combined_features.lcdui);
    assert_eq!(
        combined_features.runtime(),
        RMS_ENUMERATION_CHECKPOINT_RUNTIME_VERSION
    );
    assert_eq!(
        scheduler_runtime_version(&combined_program, &identity),
        SCHEDULER_RMS_MIDLET_RUNTIME_VERSION
    );
    for (object_record_limit, runtime) in profiles {
        let mut source = SchedulerMachine::new_with_object_record_limit(
            combined_program.clone(),
            object_record_limit,
        )
        .unwrap();
        seed_combined_checkpoint_objects(&mut source);
        let image = source.checkpoint().unwrap();
        assert_eq!(
            u16::from_be_bytes(image[10..12].try_into().unwrap()),
            runtime
        );
        assert_eq!(
            scheduler_runtime_version_with_heap_limit(
                &combined_program,
                &identity,
                object_record_limit,
            ),
            runtime
        );

        let mut restored = SchedulerMachine::new_with_object_record_limit(
            combined_program.clone(),
            object_record_limit,
        )
        .unwrap();
        restored.restore_checkpoint(&image).unwrap();
        assert_eq!(restored.checkpoint().unwrap(), image);
    }

    let non_midlet_program = rms_checkpoint_program(false);
    let non_midlet = SchedulerMachine::new(non_midlet_program.clone()).unwrap();
    let image = non_midlet.checkpoint().unwrap();
    assert_eq!(
        u16::from_be_bytes(image[10..12].try_into().unwrap()),
        SCHEDULER_RMS_ENUMERATION_RUNTIME_VERSION
    );
    assert!(!is_midlet_runtime_version(
        &non_midlet_program,
        SCHEDULER_RMS_ENUMERATION_RUNTIME_VERSION
    ));
}

fn seed_combined_checkpoint_objects(machine: &mut SchedulerMachine) {
    let image = push_checkpoint_object(
        machine,
        ClassId::Image,
        ObjectBody::Image(crate::graphics::image::RasterImage::new_mutable(1, 1).unwrap()),
    );
    let store = push_checkpoint_object(
        machine,
        ClassId::RecordStore,
        ObjectBody::RecordStore {
            name: "checkpoint".to_owned(),
            opens: 0,
        },
    );

    let sprite = machine.engine.allocate_object(ClassId::Sprite).unwrap();
    let program = &machine.engine.program;
    let object = heap_object_mut(&mut machine.engine.objects, sprite).unwrap();
    for (owner, name, value) in [
        (ClassId::Layer, b"vm$layerWidth".as_slice(), Value::Int(1)),
        (ClassId::Layer, b"vm$layerHeight", Value::Int(1)),
        (ClassId::Layer, b"vm$layerVisible", Value::Int(1)),
        (ClassId::Sprite, b"vm$spriteFrameWidth", Value::Int(1)),
        (ClassId::Sprite, b"vm$spriteFrameHeight", Value::Int(1)),
        (ClassId::Sprite, b"vm$spriteRawFrameCount", Value::Int(1)),
        (ClassId::Sprite, b"vm$spriteFrame", Value::Int(0)),
        (ClassId::Sprite, b"vm$spriteRefX", Value::Int(0)),
        (ClassId::Sprite, b"vm$spriteRefY", Value::Int(0)),
        (ClassId::Sprite, b"vm$spriteTransform", Value::Int(0)),
        (ClassId::Sprite, b"vm$spriteCollisionX", Value::Int(0)),
        (ClassId::Sprite, b"vm$spriteCollisionY", Value::Int(0)),
        (ClassId::Sprite, b"vm$spriteCollisionWidth", Value::Int(1)),
        (ClassId::Sprite, b"vm$spriteCollisionHeight", Value::Int(1)),
        (ClassId::Sprite, b"vm$spriteImage", Value::Object(image)),
        (ClassId::Sprite, b"vm$spriteSequence", Value::Null),
    ] {
        set_checkpoint_instance_field(program, object, owner, name, value);
    }
    object.construction_complete = true;

    let enumeration = rms_enumeration::checkpoint_test_state(store);
    push_checkpoint_object(
        machine,
        ClassId::RecordEnumerationImpl,
        ObjectBody::RecordEnumeration(enumeration),
    );
}

fn push_checkpoint_object(
    machine: &mut SchedulerMachine,
    class: ClassId,
    body: ObjectBody,
) -> ObjectId {
    let id = machine.engine.available_object_id().unwrap();
    machine.engine.objects.push(ObjectRecord {
        id,
        class,
        construction_complete: true,
        throwable_trace: None,
        body,
    });
    machine.engine.consume_object_id(id);
    id
}

fn set_checkpoint_instance_field(
    program: &IntProgram,
    object: &mut ObjectRecord,
    owner: ClassId,
    name: &[u8],
    value: Value,
) {
    let id = program
        .class_environment
        .class(owner)
        .unwrap()
        .declared_fields
        .iter()
        .copied()
        .find(|id| {
            program
                .fields
                .get(*id)
                .is_some_and(|field| field.name == name && !field.is_static)
        })
        .unwrap();
    let slot = program.fields[id].slot;
    object.instance_fields_mut().unwrap()[slot] = value;
}

fn rms_checkpoint_program(with_midlet: bool) -> IntProgram {
    let mut program = large_field_program(0, with_midlet);
    if program.methods.is_empty() {
        let template = large_field_program(0, true);
        program.methods = template.methods;
        program.entries = vec![0, 1];
    }
    program.methods.push(MethodProgram {
        instructions: vec![
            Instruction {
                pc: 0,
                op: Op::PushNull,
            },
            Instruction {
                pc: 1,
                op: Op::RmsCall(rms_binding::RmsCall::GetNumRecords),
            },
            Instruction { pc: 2, op: Op::Pop },
            Instruction {
                pc: 3,
                op: Op::RmsEnumeration(rms_enumeration::Call::ContinueRefresh),
            },
            Instruction {
                pc: 4,
                op: Op::Push(0),
            },
            Instruction {
                pc: 5,
                op: Op::ReturnInt,
            },
        ],
        code_len: 6,
        max_stack: 1,
        max_locals: 0,
        parameters: Vec::new(),
        return_type: ReturnType::Int,
        owner: ClassId::User(0),
        access_flags: 0x000a,
        is_static: true,
        constructor: false,
        name: b"enumerationProbe".to_vec(),
        descriptor: b"()I".to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    });

    let launch_entries = program
        .entries
        .iter()
        .map(|method_id| {
            let method = &program.methods[*method_id];
            (
                program
                    .class_environment
                    .class_name(method.owner)
                    .unwrap()
                    .to_vec(),
                method.name.clone(),
                method.descriptor.clone(),
            )
        })
        .collect::<Vec<_>>();
    let (entry_class, entry_name, entry_descriptor) = launch_entries[0].clone();
    program.checkpoint_identity = Some(ProgramIdentity {
        preparation_mode: if with_midlet {
            CHECKPOINT_MIDLET_PREPARATION_MODE
        } else {
            CHECKPOINT_SCHEDULER_PREPARATION_MODE
        },
        entry_class,
        entry_name,
        entry_descriptor,
        launch_entries,
        callback_entries: Vec::new(),
        class_files: vec![vec![0]],
    });
    program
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
        user_instance_field_slots(&machine.objects),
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
fn large_profile_admits_4096_records_then_rejects_atomically() {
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
        user_instance_field_slots(&machine.engine.objects),
        Some(LARGE_MIDLET_HEAP_USER_INSTANCE_FIELD_SLOTS)
    );
    assert_eq!(
        machine.step(),
        SchedulerStep::GarbageCollected { objects: 32 }
    );
    assert_eq!(machine.object_count(), baseline_objects);
    assert_eq!(user_instance_field_slots(&machine.engine.objects), Some(0));
    assert!(matches!(machine.step(), SchedulerStep::Advanced { .. }));
    assert_eq!(
        user_instance_field_slots(&machine.engine.objects),
        Some(8_192)
    );
}

#[test]
fn large_reflective_allocation_pressure_collects_reclaimable_fields() {
    let mut program = large_field_program(0, true);
    let target_id = ClassId::User(1);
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
    class_reflection::register_classes(&mut program.class_environment);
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
    mirror_record.instance_fields_mut().unwrap()[0] = Value::Int(i32::from(class_tag(target_id)));
    mirror_record.construction_complete = true;
    let frame = machine.contexts[0].frames.last_mut().unwrap();
    frame.stack.push(Value::Object(mirror));
    for _ in 0..(LARGE_MIDLET_HEAP_USER_INSTANCE_FIELD_SLOTS / field_count) {
        machine.engine.allocate_object(target_id).unwrap();
    }

    let frame = machine.contexts[0].frames.last().unwrap();
    let need = gc::allocation_need(&machine.engine, frame, None).unwrap();
    assert!(matches!(need, gc::AllocationNeed::ObjectFields(n) if n == field_count));
    assert!(gc::under_pressure(&machine.engine, need));
    assert_eq!(
        machine.step(),
        SchedulerStep::GarbageCollected { objects: 32 }
    );
    assert_eq!(user_instance_field_slots(&machine.engine.objects), Some(0));

    let frame = machine.contexts[0].frames.last_mut().unwrap();
    frame.stack.clear();
    frame.stack.push(Value::Null);
    let need = gc::allocation_need(&machine.engine, frame, None).unwrap();
    assert!(matches!(need, gc::AllocationNeed::Object));
    frame.stack[0] = Value::Object(mirror);
    machine
        .engine
        .program
        .class_environment
        .reflection_factories
        .remove(&target_id);
    let need = gc::allocation_need(&machine.engine, frame, None).unwrap();
    assert!(matches!(need, gc::AllocationNeed::Object));
}

#[test]
fn large_checkpoint_field_budget_rejects_before_decoding_excess_slots() {
    let program = large_field_program(8_192, false);
    let features = HeapFeatures::of(&program);
    let mut machine = IntMachine::without_frames_with_object_record_limit(
        program.clone(),
        LARGE_MIDLET_HEAP_OBJECT_RECORDS,
    );
    for _ in 0..(LARGE_MIDLET_HEAP_USER_INSTANCE_FIELD_SLOTS / 8_192) {
        machine.allocate_object(ClassId::User(0)).unwrap();
    }
    let mut budget = HeapDecodeBudget {
        object_record_limit: LARGE_MIDLET_HEAP_OBJECT_RECORDS,
        ..Default::default()
    };
    for (index, object) in machine.objects.iter().enumerate() {
        let mut writer = CheckpointWriter::new(1_000_000);
        encode_object_record(&mut writer, index + 1, object, features).unwrap();
        let mut reader = CheckpointReader::new(&writer.bytes);
        let decoded = decode_object_record(
            &mut reader,
            index + 1,
            &program.class_environment,
            features,
            &mut budget,
        )
        .unwrap();
        assert_eq!(decoded, *object);
    }

    let excess = ObjectRecord {
        id: ObjectId(machine.next_object_id),
        class: ClassId::User(0),
        construction_complete: false,
        throwable_trace: None,
        body: ObjectBody::Instance(vec![Value::Int(0); 8_192]),
    };
    let mut writer = CheckpointWriter::new(100_000);
    encode_object_record(&mut writer, 33, &excess, features).unwrap();
    let mut reader = CheckpointReader::new(&writer.bytes);
    assert_eq!(
        decode_object_record(
            &mut reader,
            33,
            &program.class_environment,
            features,
            &mut budget,
        ),
        Err(CheckpointError::InputTooLarge)
    );
    assert_eq!(reader.offset, 5);
}

#[test]
fn optional_random_bootstrap_keeps_existing_typed_array_identity() {
    let mut environment = ClassEnvironment::one_user_class(b"TestGuest");
    assert!(environment.class(ClassId::Random).is_none());
    environment.enable_typed_arrays();
    assert_eq!(environment.typed_arrays.len(), 27);
    let array_class = environment.reference_array_of(ClassId::User(0)).unwrap();
    assert_eq!(array_class, ClassId::TypedArray(20));
    assert_eq!(class_tag(array_class), 0x0214);
    assert_eq!(
        environment.class_name(array_class),
        Some(&b"[LTestGuest;"[..])
    );

    let program = IntProgram {
        methods: Vec::new(),
        entry: 0,
        entries: Vec::new(),
        fields: vec![FieldProgram {
            owner: ClassId::User(0),
            name: b"arrays".to_vec(),
            descriptor: b"[LTestGuest;".to_vec(),
            value_type: ValueType::Reference(array_class),
            constant_value: None,
            access_flags: 0x0001,
            is_static: false,
            slot: 0,
        }],
        call_sites: Vec::new(),
        class_environment: environment,
        string_literals: Vec::new(),
        checkpoint_identity: None,
    };
    let features = HeapFeatures::of(&program);
    assert!(features.typed_arrays);
    assert!(!features.random);
    assert_eq!(features.runtime(), TYPED_ARRAY_CHECKPOINT_RUNTIME_VERSION);
    let identity = ProgramIdentity {
        preparation_mode: CHECKPOINT_REFERENCE_PREPARATION_MODE,
        entry_class: Vec::new(),
        entry_name: Vec::new(),
        entry_descriptor: Vec::new(),
        launch_entries: Vec::new(),
        callback_entries: Vec::new(),
        class_files: Vec::new(),
    };
    assert_eq!(
        legacy_scheduler_runtime_version(&program, &identity),
        SCHEDULER_TYPED_ARRAY_RUNTIME_VERSION
    );
}

#[test]
fn layer_sprite_typed_arrays_preserve_existing_component_identity() {
    let mut environment = ClassEnvironment::one_user_class(b"TestGuest");
    layer_sprite::register_classes(&mut environment, true);
    environment.enable_typed_arrays();

    let user_array = environment.reference_array_of(ClassId::User(0)).unwrap();
    let layer_array = environment.reference_array_of(ClassId::Layer).unwrap();
    let sprite_array = environment.reference_array_of(ClassId::Sprite).unwrap();
    assert_eq!(user_array, ClassId::TypedArray(20));
    assert_eq!(layer_array, ClassId::TypedArray(27));
    assert_eq!(sprite_array, ClassId::TypedArray(28));
    assert_eq!(class_tag(user_array), 0x0214);
    assert_eq!(class_tag(layer_array), 0x021b);
    assert_eq!(class_tag(sprite_array), 0x021c);
}

#[test]
fn platform_request_and_gcf_share_one_connection_not_found_exception() {
    let fixture = include_bytes!("../../tests/fixtures/compiled/PlatformRequestMidlet.class");
    let with_gcf = parse_class(fixture).unwrap();
    let mut without_gcf = with_gcf.clone();
    for constant in &mut without_gcf.constant_pool {
        if matches!(constant, Constant::Utf8(name) if *name == http_connection::NOT_FOUND_NAME) {
            *constant = Constant::Utf8(b"java/io/IOException");
        }
    }
    for (class, gcf) in [(with_gcf, true), (without_gcf, false)] {
        let classes = [class];
        assert!(references_midlet_platform_request(&classes));
        assert_eq!(http_connection::referenced(&classes), gcf);
        let (environment, _) =
            build_class_environment(&classes, true, true, &mut Vec::new()).unwrap();
        let exceptions: Vec<_> = environment
            .bootstrap
            .iter()
            .filter(|class| class.id == ClassId::ConnectionNotFoundException)
            .collect();
        assert_eq!(exceptions.len(), 1);
        assert_eq!(exceptions[0].superclass, Some(ClassId::IoException));
    }
}

#[test]
fn sprite_reference_keeps_unrelated_display_bootstrap_dormant() {
    let program = IntProgram::prepare_class_bundle_from_jar(
        include_bytes!("../../tests/fixtures/sprite-layer-45_3.jar"),
        b"SpriteLayerProof",
        b"run",
        b"()I",
    )
    .unwrap();
    let environment = &program.class_environment;
    assert!(environment.class(ClassId::Layer).is_some());
    assert!(environment.class(ClassId::Sprite).is_some());
    for class in [
        ClassId::Display,
        ClassId::Displayable,
        ClassId::Canvas,
        ClassId::GameCanvas,
    ] {
        assert!(environment.class(class).is_none());
    }
}

#[test]
fn sprite_collision_selects_new_checkpoint_profiles_only_when_used() {
    let sprite = IntProgram::prepare_class_bundle_from_jar(
        include_bytes!("../../tests/fixtures/sprite-collision-45_3.jar"),
        b"SpriteCollisionProof",
        b"run",
        b"()I",
    )
    .unwrap();
    let identity = ProgramIdentity {
        preparation_mode: CHECKPOINT_REFERENCE_PREPARATION_MODE,
        entry_class: Vec::new(),
        entry_name: Vec::new(),
        entry_descriptor: Vec::new(),
        launch_entries: Vec::new(),
        callback_entries: Vec::new(),
        class_files: Vec::new(),
    };
    let sprite_features = HeapFeatures::of(&sprite);
    assert!(sprite_features.sprite_collisions);
    assert_eq!(
        sprite_features.runtime(),
        SPRITE_COLLISION_CHECKPOINT_RUNTIME_VERSION
    );
    assert_eq!(
        scheduler_runtime_version(&sprite, &identity),
        SCHEDULER_SPRITE_COLLISION_RUNTIME_VERSION
    );
    assert_eq!(
        scheduler_runtime_version_with_heap_limit(
            &sprite,
            &identity,
            EXPANDED_MIDLET_HEAP_OBJECT_RECORDS,
        ),
        SCHEDULER_SPRITE_COLLISION_EXPANDED_HEAP_RUNTIME_VERSION
    );
    assert_eq!(
        scheduler_runtime_version_with_heap_limit(
            &sprite,
            &identity,
            LARGE_MIDLET_HEAP_OBJECT_RECORDS,
        ),
        SCHEDULER_SPRITE_COLLISION_LARGE_HEAP_RUNTIME_VERSION
    );

    let mut sprite_midlet = sprite.clone();
    sprite_midlet.class_environment.enable_midlet();
    assert!(is_midlet_runtime_version(
        &sprite_midlet,
        SCHEDULER_SPRITE_COLLISION_RUNTIME_VERSION
    ));

    let mut sprite_http = sprite.clone();
    http_connection::register_classes(&mut sprite_http.class_environment);
    assert_eq!(
        scheduler_runtime_version(&sprite_http, &identity),
        SCHEDULER_SPRITE_COLLISION_HTTP_RUNTIME_VERSION
    );
    let mut sprite_http_midlet = sprite_http.clone();
    sprite_http_midlet.class_environment.enable_midlet();
    assert_eq!(
        scheduler_runtime_version(&sprite_http_midlet, &identity),
        SCHEDULER_SPRITE_COLLISION_HTTP_MIDLET_RUNTIME_VERSION
    );
    assert_eq!(
        scheduler_runtime_version_with_heap_limit(
            &sprite_http_midlet,
            &identity,
            EXPANDED_MIDLET_HEAP_OBJECT_RECORDS,
        ),
        SCHEDULER_SPRITE_COLLISION_HTTP_EXPANDED_MIDLET_RUNTIME_VERSION
    );
    assert_eq!(
        scheduler_runtime_version_with_heap_limit(
            &sprite_http_midlet,
            &identity,
            LARGE_MIDLET_HEAP_OBJECT_RECORDS,
        ),
        SCHEDULER_SPRITE_COLLISION_HTTP_LARGE_MIDLET_RUNTIME_VERSION
    );
    assert_eq!(
        [
            SCHEDULER_SPRITE_COLLISION_RUNTIME_VERSION,
            SCHEDULER_SPRITE_COLLISION_EXPANDED_HEAP_RUNTIME_VERSION,
            SCHEDULER_SPRITE_COLLISION_LARGE_HEAP_RUNTIME_VERSION,
            SCHEDULER_SPRITE_COLLISION_HTTP_RUNTIME_VERSION,
            SCHEDULER_SPRITE_COLLISION_HTTP_MIDLET_RUNTIME_VERSION,
            SCHEDULER_SPRITE_COLLISION_HTTP_EXPANDED_MIDLET_RUNTIME_VERSION,
            SCHEDULER_SPRITE_COLLISION_HTTP_LARGE_MIDLET_RUNTIME_VERSION,
        ],
        [58, 61, 62, 63, 64, 65, 66]
    );

    let plain = IntProgram {
        methods: Vec::new(),
        entry: 0,
        entries: Vec::new(),
        fields: Vec::new(),
        call_sites: Vec::new(),
        class_environment: ClassEnvironment::one_user_class(b"PlainGuest"),
        string_literals: Vec::new(),
        checkpoint_identity: None,
    };
    let plain_features = HeapFeatures::of(&plain);
    assert!(!plain_features.sprite_collisions);
    assert_eq!(
        plain_features.runtime(),
        CHECKPOINT_RUNTIME_SEMANTICS_VERSION
    );
    assert_eq!(
        scheduler_runtime_version(&plain, &identity),
        SCHEDULER_CHECKPOINT_RUNTIME_SEMANTICS_VERSION
    );
}

#[test]
fn dormant_random_class_keeps_array_identity_and_profile() {
    let mut environment = ClassEnvironment::one_user_class(b"TestGuest");
    environment.enable_random();
    environment.enable_typed_arrays();
    assert_eq!(environment.typed_arrays.len(), 27);
    let array_class = environment.reference_array_of(ClassId::User(0)).unwrap();
    assert_eq!(array_class, ClassId::TypedArray(20));

    let program = IntProgram {
        methods: Vec::new(),
        entry: 0,
        entries: Vec::new(),
        fields: vec![FieldProgram {
            owner: ClassId::User(0),
            name: b"arrays".to_vec(),
            descriptor: b"[LTestGuest;".to_vec(),
            value_type: ValueType::Reference(array_class),
            constant_value: None,
            access_flags: 0x0001,
            is_static: false,
            slot: 0,
        }],
        call_sites: Vec::new(),
        class_environment: environment.clone(),
        string_literals: Vec::new(),
        checkpoint_identity: None,
    };
    let features = HeapFeatures::of(&program);
    assert!(features.typed_arrays);
    assert!(!features.random);
    assert_eq!(features.runtime(), TYPED_ARRAY_CHECKPOINT_RUNTIME_VERSION);
    let identity = ProgramIdentity {
        preparation_mode: CHECKPOINT_REFERENCE_PREPARATION_MODE,
        entry_class: Vec::new(),
        entry_name: Vec::new(),
        entry_descriptor: Vec::new(),
        launch_entries: Vec::new(),
        callback_entries: Vec::new(),
        class_files: Vec::new(),
    };
    assert_eq!(
        legacy_scheduler_runtime_version(&program, &identity),
        SCHEDULER_TYPED_ARRAY_RUNTIME_VERSION
    );

    let mut state_fields = Vec::new();
    random::ensure_state_field(&mut environment, &mut state_fields, 0).unwrap();
    let random_program = IntProgram {
        methods: Vec::new(),
        entry: 0,
        entries: Vec::new(),
        fields: state_fields,
        call_sites: Vec::new(),
        class_environment: environment,
        string_literals: Vec::new(),
        checkpoint_identity: None,
    };
    let random_features = HeapFeatures::of(&random_program);
    assert!(random_features.random);
    assert_eq!(random_features.runtime(), RANDOM_CHECKPOINT_RUNTIME_VERSION);
    assert_eq!(
        legacy_scheduler_runtime_version(&random_program, &identity),
        SCHEDULER_RANDOM_RUNTIME_VERSION
    );
}

#[test]
fn bundle_hierarchy_orders_parents_and_rejects_cycles() {
    let mut environment = ClassEnvironment::test_environment();
    let mut parent = environment.users[0].clone();
    parent.id = ClassId::User(1);
    parent.name = b"Parent".to_vec();
    environment.users[0].superclass = Some(parent.id);
    environment.users.push(parent);

    assert_eq!(bundle_hierarchy_order(&environment).unwrap(), [1, 0]);

    environment.users[1].superclass = Some(ClassId::User(0));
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
    merge_successor_state(
        &[Instruction {
            pc: 0,
            op: Op::ReturnVoid,
        }],
        &mut states,
        &mut pending,
        0,
        &incoming,
        &ClassEnvironment::bootstrap(),
    )
    .unwrap();
    assert_eq!(states[0].as_ref().unwrap().locals, [None, None]);
    assert_eq!(pending.pop_front(), Some(0));
}
use std::fs;
use std::io::Write;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const REFERENCE_IDENTITY: &[u8] =
    include_bytes!("../../tests/fixtures/compiled/ReferenceIdentity.class");
const THROWABLE_IDENTITY: &[u8] =
    include_bytes!("../../tests/fixtures/compiled/ThrowableIdentity.class");
const EXCEPTION_IDENTITY: &[u8] =
    include_bytes!("../../tests/fixtures/compiled/ExceptionIdentity.class");
const GUEST_STATE_GRAPH: &[u8] =
    include_bytes!("../../tests/fixtures/compiled/GuestStateGraph.class");
const CHECKPOINT_STATE: &[u8] =
    include_bytes!("../../tests/fixtures/compiled/CheckpointState.class");
const HOST_REQUEST: &[u8] = include_bytes!("../../tests/fixtures/compiled/HostRequest.class");
const NESTED_STATIC_CALLS: &[u8] =
    include_bytes!("../../tests/fixtures/compiled/NestedStaticCalls.class");
const MONITOR_PROOF: &[u8] = include_bytes!("../../tests/fixtures/compiled/MonitorProof.class");
const SERVICE_ARCHIVE: &[u8] = include_bytes!("../../tests/fixtures/service-archive.jar");
const ACCESS_CALLER: &[u8] =
    include_bytes!("../../tests/fixtures/compiled/access/external/AccessCaller.class");
const HIDDEN_BASE: &[u8] =
    include_bytes!("../../tests/fixtures/compiled/access/internal/HiddenBase.class");
const VISIBLE_CHILD: &[u8] =
    include_bytes!("../../tests/fixtures/compiled/access/internal/VisibleChild.class");
const RUNNABLE_PROOF: &[u8] = include_bytes!("../../tests/fixtures/compiled/RunnableProof.class");
const RUNNABLE_ACTION: &[u8] = include_bytes!("../../tests/fixtures/compiled/RunnableAction.class");

#[derive(Clone, Copy)]
struct TestIdentityProvider {
    owner: Result<HostIdentity, HostIdentityError>,
    activation: Result<HostIdentity, HostIdentityError>,
}

impl HostIdentityProvider for TestIdentityProvider {
    fn reserve_owner(&mut self) -> Result<HostIdentity, HostIdentityError> {
        self.owner
    }

    fn reserve_activation(
        &mut self,
        _owner: HostIdentity,
    ) -> Result<HostIdentity, HostIdentityError> {
        self.activation
    }
}

fn test_provider(owner: u8, activation: u8) -> TestIdentityProvider {
    TestIdentityProvider {
        owner: Ok(HostIdentity::new([owner; 16])),
        activation: Ok(HostIdentity::new([activation; 16])),
    }
}

fn bundle_fixture_classes<'a>() -> Vec<ClassFile<'a>> {
    [
        include_bytes!("../../tests/fixtures/compiled/BundleAction.class").as_slice(),
        include_bytes!("../../tests/fixtures/compiled/BundleBase.class").as_slice(),
        include_bytes!("../../tests/fixtures/compiled/BundleMiddle.class").as_slice(),
        include_bytes!("../../tests/fixtures/compiled/BundleLeft.class").as_slice(),
        include_bytes!("../../tests/fixtures/compiled/BundleRight.class").as_slice(),
        include_bytes!("../../tests/fixtures/compiled/BundleFault.class").as_slice(),
        include_bytes!("../../tests/fixtures/compiled/BundleRoot.class").as_slice(),
        include_bytes!("../../tests/fixtures/compiled/BundleBackground.class").as_slice(),
    ]
    .into_iter()
    .map(|bytes| parse_class(bytes).unwrap())
    .collect()
}

fn rename_fixture_class(class: &mut ClassFile<'_>, old: &[u8], new: &'static [u8]) {
    let Some(Constant::Utf8(name)) = class
        .constant_pool
        .iter_mut()
        .find(|constant| matches!(constant, Constant::Utf8(name) if *name == old))
    else {
        panic!("fixture class name {old:?} is absent");
    };
    *name = new;
}

#[test]
fn cldc_runnable_dispatch_executes_and_checkpoints_guest_run() {
    let class_files = [RUNNABLE_PROOF, RUNNABLE_ACTION];
    let program = IntProgram::prepare_class_bundle_from_bytes(
        &class_files,
        b"RunnableProof",
        b"dispatch",
        b"()I",
    )
    .unwrap();
    let environment = &program.class_environment;
    let runnable = environment
        .id_for_name(b"java/lang/Runnable")
        .expect("bootstrap Runnable is registered");
    let action = environment
        .id_for_name(b"RunnableAction")
        .expect("fixture implementation is in the closed bundle");
    let declaration = environment.class(runnable).expect("Runnable metadata");
    assert!(declaration.is_interface && declaration.is_abstract);
    assert_eq!(declaration.methods.len(), 1);
    assert_eq!(declaration.methods[0].name, b"run");
    assert_eq!(declaration.methods[0].descriptor, b"()V");
    assert_eq!(declaration.methods[0].access_flags, 0x0401);
    assert!(program.call_sites.iter().any(|site| {
        site.kind == CallKind::Interface
            && site.owner == runnable
            && site.name == b"run"
            && site.descriptor == b"()V"
            && site.targets.iter().any(|(class, _)| *class == action)
    }));

    let mut source = IntMachine::new(program.clone());
    let mut reached_callback = false;
    for _ in 0..100 {
        if source.frames().len() == 2
            && source.frame_owner_name(1) == Some(b"RunnableAction".as_slice())
            && source.frame_method_signature(1) == Some((b"run".as_slice(), b"()V".as_slice()))
            && source.frame_pc(1).is_some_and(|pc| pc > 0)
        {
            reached_callback = true;
            break;
        }
        assert!(matches!(source.step(), Step::Advanced { .. }));
    }
    assert!(
        reached_callback,
        "guest Runnable.run()V frame was not reached"
    );
    assert_eq!(source.frame_pc(1), Some(3));
    let image = source
        .checkpoint()
        .expect("Runnable callback frame is checkpointable");

    let mut restored = IntMachine::new(program);
    restored.restore_checkpoint(&image).unwrap();
    assert_eq!(restored.run(1_000), Some(42));
}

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
fn boolean_fields_normalize_writes_and_reject_noncanonical_checkpoint_values() {
    let fixture = include_bytes!("../../tests/fixtures/compiled/BooleanFieldsProof.class");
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
    let mut source = IntMachine::new(program.clone());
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

    let mut resumed = IntMachine::new(program.clone());
    resumed
        .restore_checkpoint(&source.checkpoint().unwrap())
        .unwrap();
    assert_eq!(resumed.run(100), Some(22));

    let mut target = IntMachine::new(program);
    let before = target.checkpoint().unwrap();
    let identity = source.program.checkpoint_identity.clone().unwrap();
    source.static_fields[0] = Value::Int(2);
    let invalid_static = encode_checkpoint(&source, &identity).unwrap();
    source.static_fields[0] = Value::Int(0);
    source.objects[0].instance_fields_mut().unwrap()[0] = Value::Int(3);
    let invalid_instance = encode_checkpoint(&source, &identity).unwrap();
    for image in [invalid_static, invalid_instance] {
        assert_eq!(
            target.restore_checkpoint(&image),
            Err(CheckpointError::InvalidObjectGraph)
        );
        assert_eq!(target.checkpoint().unwrap(), before);
    }
}

#[test]
fn narrow_scalar_fields_store_canonical_jvm_values() {
    let fixture = include_bytes!("../../tests/fixtures/compiled/BooleanFieldsProof.class");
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
        assert_eq!(
            validate_object_graph(
                &vm.program,
                &vm.static_fields,
                &vm.objects,
                DEFAULT_HEAP_OBJECT_RECORDS
            ),
            Ok(())
        );
        vm.objects[0].instance_fields_mut().unwrap()[0] = Value::Int(RAW);
        assert_eq!(
            validate_object_graph(
                &vm.program,
                &vm.static_fields,
                &vm.objects,
                DEFAULT_HEAP_OBJECT_RECORDS
            ),
            Err(CheckpointError::InvalidObjectGraph)
        );
    }
}

#[test]
fn checkpoint_float_tag_preserves_bits_and_requires_a_float_profile() {
    for bits in [0x8000_0000, 0x0000_0001, 0x7f80_0000, 0x7fc1_2345] {
        let value = Some(Value::Float(bits));
        let mut writer = CheckpointWriter::new(5);
        encode_value(&mut writer, value).unwrap();
        let mut old_reader = CheckpointReader::new(&writer.bytes);
        assert_eq!(
            decode_value(&mut old_reader, false),
            Err(CheckpointError::InvalidEncoding)
        );
        let mut reader = CheckpointReader::new(&writer.bytes);
        reader.floats = true;
        assert_eq!(decode_value(&mut reader, false).unwrap(), value);
    }
}

#[test]
fn legacy_stack_map_float_local_matches_inferred_type() {
    let class = parse_class(include_bytes!(
        "../../tests/fixtures/compiled/FloatExecutionProof.class"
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
        let frames = stack_map::decode(&info, &method, &class, &environment).unwrap();
        assert_eq!(
            method
                .validate_with_environment(&[], &[], &environment, &[], &frames)
                .map_err(|error| error.kind),
            expected
        );
    }
}

#[test]
fn typed_array_restore_rejects_an_incompatible_element_without_mutation() {
    let class = include_bytes!("../../tests/fixtures/compiled/TypedReferenceArrayProof.class");
    let program = IntProgram::prepare_class_bundle_from_bytes(
        &[class],
        b"TypedReferenceArrayProof",
        b"answer",
        b"()I",
    )
    .unwrap();
    let mut source = IntMachine::new(program.clone());
    for _ in 0..1_000 {
        if source.frame_pc(0) == Some(93) {
            break;
        }
        assert!(matches!(source.step(), Step::Advanced { .. }));
    }
    assert_eq!(source.frame_pc(0), Some(93));
    let Some(Value::Object(receiver)) = source.frames[0].locals[0] else {
        panic!("fixture receiver is missing");
    };
    let Some(Value::Object(strings)) =
        source.static_field(b"staticStrings", b"[Ljava/lang/String;")
    else {
        panic!("fixture String array is missing");
    };
    let ObjectBody::ReferenceArray(elements) =
        &mut heap_object_mut(&mut source.objects, strings).unwrap().body
    else {
        panic!("fixture field does not hold a reference array");
    };
    elements[0] = receiver;
    let forged = encode_checkpoint(
        &source,
        source.program.checkpoint_identity.as_ref().unwrap(),
    )
    .unwrap();

    let mut target = IntMachine::new(program);
    let before = target.checkpoint().unwrap();
    assert_eq!(
        target.restore_checkpoint(&forged),
        Err(CheckpointError::InvalidObjectGraph)
    );
    assert_eq!(target.checkpoint().unwrap(), before);
}

#[test]
fn constant_value_initializes_scalar_fields_read_by_guest_getstatic() {
    let producer = include_bytes!("../../tests/fixtures/compiled/ConstantValueProof.class");
    let reader = include_bytes!("../../tests/fixtures/compiled/ConstantValueReader.class");
    let program = IntProgram::prepare_class_bundle_from_bytes(
        &[producer, reader],
        b"ConstantValueReader",
        b"answer",
        b"()I",
    )
    .unwrap();
    let mut source = IntMachine::new(program.clone());
    for _ in 0..3 {
        assert!(matches!(source.step(), Step::Advanced { .. }));
    }
    assert_eq!(source.operand_stack(), &[Value::Int(42)]);
    let image = source.checkpoint().unwrap();
    let mut restored = IntMachine::new(program);
    restored.restore_checkpoint(&image).unwrap();
    assert_eq!(restored.run(300), Some(42));
}

#[test]
fn constant_value_rejects_malformed_static_metadata_and_ignores_instance_values() {
    let bytes = include_bytes!("../../tests/fixtures/compiled/ConstantValueProof.class");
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
    let bytes = include_bytes!("../../tests/fixtures/compiled/StringConstantValueProducer.class");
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
        build_class_environment(&[base, child], false, false, &mut string_literals)
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidClassReference
    );
}

#[test]
fn package_private_interface_must_be_accessible_to_implementing_class() {
    let mut interface = parse_class(include_bytes!(
        "../../tests/fixtures/compiled/BundleAction.class"
    ))
    .unwrap();
    interface.access_flags &= !0x0001;
    let base = parse_class(include_bytes!(
        "../../tests/fixtures/compiled/BundleBase.class"
    ))
    .unwrap();
    let mut implementor = parse_class(include_bytes!(
        "../../tests/fixtures/compiled/BundleLeft.class"
    ))
    .unwrap();
    rename_fixture_class(&mut implementor, b"BundleLeft", b"p/LeftName");
    let mut string_literals = Vec::new();
    assert_eq!(
        build_class_environment(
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

fn prepare_host_request(entry: &[u8]) -> IntProgram {
    IntProgram::prepare_reference_program_from_bytes(HOST_REQUEST, entry, b"()I")
        .expect("prepare original synthetic host-request fixture")
}

#[derive(Debug, PartialEq, Eq)]
struct HostMachineSnapshot {
    frames: Vec<IntFrame>,
    objects: Vec<ObjectRecord>,
    next_object_id: u64,
    static_fields: Vec<Value>,
    outcome: MachineOutcome,
    pending_host_call: Option<PendingHostCall>,
    next_request_sequence: u64,
    host_binding: HostBindingState,
}

fn host_state_snapshot(machine: &IntMachine) -> HostMachineSnapshot {
    HostMachineSnapshot {
        frames: machine.frames.clone(),
        objects: machine.objects.clone(),
        next_object_id: machine.next_object_id,
        static_fields: machine.static_fields.clone(),
        outcome: machine.outcome,
        pending_host_call: machine.pending_host_call,
        next_request_sequence: machine.next_request_sequence,
        host_binding: machine.host_binding,
    }
}

fn prepare_reference(class: &ClassFile<'_>) -> Result<IntProgram, PrepareError> {
    IntProgram::prepare_reference_program(class, b"evaluate", b"()I")
}

fn rename_utf8_constants(input: &[u8], original: &[u8], replacement: &[u8]) -> Vec<u8> {
    assert_eq!(original.len(), replacement.len());
    let class = crate::classfile::parse_class(input).unwrap();
    let base = input.as_ptr() as usize;
    let offsets: Vec<usize> = class
        .constant_pool
        .iter()
        .filter_map(|constant| match constant {
            Constant::Utf8(bytes) if *bytes == original => Some(bytes.as_ptr() as usize - base),
            _ => None,
        })
        .collect();
    assert!(!offsets.is_empty(), "UTF-8 constant to rename exists");
    let mut renamed = input.to_vec();
    for offset in offsets {
        renamed[offset..offset + replacement.len()].copy_from_slice(replacement);
    }
    renamed
}

fn verified(bytes: &[u8], stack: u16) -> Result<IntProgram, PrepareError> {
    let code = Code {
        max_stack: stack,
        max_locals: 0,
        instructions: bytes,
        exceptions: Vec::new(),
        attributes: Vec::new(),
    };
    IntProgram::verify(&code, 0)
}

#[test]
fn logical_identity_survives_removal_of_earlier_storage_records() {
    let record = |id| ObjectRecord {
        id: ObjectId(id),
        class: ClassId::Object,
        construction_complete: true,
        throwable_trace: None,
        body: ObjectBody::Instance(Vec::new()),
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

fn primitive_array_program(bytes: &[u8], max_stack: u16) -> Result<IntProgram, PrepareError> {
    let code = Code {
        max_stack,
        max_locals: 0,
        instructions: bytes,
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
    )?;
    method.validate(&[], &[])?;
    Ok(IntProgram {
        methods: vec![method],
        entry: 0,
        entries: vec![0],
        fields: Vec::new(),
        call_sites: Vec::new(),
        class_environment: ClassEnvironment::test_environment(),
        string_literals: Vec::new(),
        checkpoint_identity: None,
    })
}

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
fn boolean_array_uses_a_canonical_low_bit_and_round_trips() {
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

        let features = HeapFeatures::of(&vm.program);
        assert!(features.boolean_arrays);
        assert_eq!(features.runtime(), BOOLEAN_ARRAY_CHECKPOINT_RUNTIME_VERSION);
        let identity = ProgramIdentity {
            preparation_mode: CHECKPOINT_REFERENCE_PREPARATION_MODE,
            entry_class: Vec::new(),
            entry_name: Vec::new(),
            entry_descriptor: Vec::new(),
            launch_entries: Vec::new(),
            callback_entries: Vec::new(),
            class_files: Vec::new(),
        };
        assert_eq!(
            scheduler_runtime_version(&vm.program, &identity),
            SCHEDULER_BOOLEAN_ARRAY_RUNTIME_VERSION
        );
        assert_eq!(class_name(ClassId::BooleanArray), Some("[Z"));
        assert_eq!(class_tag(ClassId::BooleanArray), 44);
        let mut writer = CheckpointWriter::new(100);
        encode_object_record(&mut writer, 1, &vm.objects[0], features).unwrap();
        let mut reader = CheckpointReader::new(&writer.bytes);
        let record = decode_object_record(
            &mut reader,
            1,
            &vm.program.class_environment,
            features,
            &mut HeapDecodeBudget::default(),
        )
        .unwrap();
        assert_eq!(record, vm.objects[0]);
        reader.finish().unwrap();

        let prior_profile = HeapFeatures {
            boolean_arrays: false,
            ..features
        };
        assert_eq!(
            decode_object_record(
                &mut CheckpointReader::new(&writer.bytes),
                1,
                &vm.program.class_environment,
                prior_profile,
                &mut HeapDecodeBudget::default(),
            ),
            Err(CheckpointError::InvalidObjectGraph)
        );

        // The wire stores boolean values as exactly 0 or 1, rejecting
        // hostile noncanonical values before constructing a heap record.
        let mut malformed = Vec::new();
        malformed.extend_from_slice(&1u16.to_be_bytes());
        malformed.extend_from_slice(&44u16.to_be_bytes());
        malformed.push(1);
        malformed.extend_from_slice(&1u32.to_be_bytes());
        malformed.push(2);
        malformed.push(0);
        assert_eq!(
            decode_object_record(
                &mut CheckpointReader::new(&malformed),
                1,
                &vm.program.class_environment,
                features,
                &mut HeapDecodeBudget::default(),
            ),
            Err(CheckpointError::InvalidObjectGraph)
        );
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
        Err(ClassId::ArrayStoreException)
    );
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

        let features = HeapFeatures::of(&vm.program);
        assert_eq!(features.runtime(), CHAR_ARRAY_RUNTIME_VERSION);
        let mut writer = CheckpointWriter::new(100);
        encode_object_record(&mut writer, 1, &vm.objects[0], features).unwrap();
        let mut reader = CheckpointReader::new(&writer.bytes);
        let mut budget = HeapDecodeBudget::default();
        let record = decode_object_record(
            &mut reader,
            1,
            &vm.program.class_environment,
            features,
            &mut budget,
        )
        .unwrap();
        assert_eq!(record, vm.objects[0]);
        assert_eq!(budget.array_bytes, 2);
        reader.finish().unwrap();
        let old = HeapFeatures {
            byte_io: false,
            strings: false,
            char_arrays: false,
            short_arrays: false,
            wide_arrays: false,
            fonts: false,
            class_initializers: false,
            ..features
        };
        assert_eq!(
            decode_object_record(
                &mut CheckpointReader::new(&writer.bytes),
                1,
                &vm.program.class_environment,
                old,
                &mut HeapDecodeBudget::default()
            ),
            Err(CheckpointError::InvalidObjectGraph)
        );
    }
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
fn platform_image_and_graphics_subclassing_is_an_explicit_subset_rejection() {
    let original = crate::classfile::parse_class(REFERENCE_IDENTITY).unwrap();
    for name in [
        b"javax/microedition/lcdui/Image".as_slice(),
        b"javax/microedition/lcdui/Graphics",
    ] {
        let mut class = original.clone();
        let name_index = class.constant_pool.len() as u16;
        class.constant_pool.push(Constant::Utf8(name));
        class.super_class = class.constant_pool.len() as u16;
        class.constant_pool.push(Constant::Class { name_index });
        let mut string_literals = Vec::new();
        assert!(matches!(
            build_class_environment(&[class], false, false, &mut string_literals)
                .unwrap_err()
                .kind,
            PrepareErrorKind::UnsupportedMethod(_)
        ));
    }
}

#[test]
fn typed_descriptors_count_argument_words_against_the_frame_bound() {
    let environment = ClassEnvironment::test_environment();
    for (component, accepted, rejected) in [("I", 64, 65), ("J", 32, 33)] {
        let signature = format!("({})I", component.repeat(accepted));
        let parsed = parse_reference_descriptor_in(signature.as_bytes(), &environment).unwrap();
        assert_eq!(parameter_local_slots(&parsed.0, false), MAX_ARGUMENT_SLOTS);
        assert!(parse_reference_descriptor(signature.as_bytes(), b"TestGuest").is_some());
        let code = Code {
            max_stack: 1,
            max_locals: MAX_ARGUMENT_SLOTS as u16,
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
            PrepareErrorKind::InvalidLocal
        );
        let too_wide = format!("({})I", component.repeat(rejected));
        assert!(parse_reference_descriptor_in(too_wide.as_bytes(), &environment).is_none());
        assert!(parse_reference_descriptor(too_wide.as_bytes(), b"TestGuest").is_none());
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
fn expanded_heap_byte_arrays_share_the_existing_payload_budget() {
    let program = primitive_array_program(&[0x04, 0xbc, 8, 0xbe, 0xac], 1).unwrap();
    let mut vm = IntMachine::without_frames_with_object_record_limit(
        program,
        EXPANDED_MIDLET_HEAP_OBJECT_RECORDS,
    );
    assert_eq!(
        vm.allocate_array(ClassId::CharArray, MAX_ARRAY_ELEMENTS + 1),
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
fn char_record_budget_is_checked_before_reading_or_allocating_its_payload() {
    let program = primitive_array_program(&[0x04, 0xbc, 5, 0x03, 0x34, 0xac], 2).unwrap();
    let features = HeapFeatures::of(&program);
    for (length, used, expected) in [
        (
            MAX_ARRAY_ELEMENTS as u32 + 1,
            0,
            CheckpointError::InputTooLarge,
        ),
        (
            1,
            MAX_ARRAY_PAYLOAD_BYTES - 1,
            CheckpointError::InputTooLarge,
        ),
        (2, 0, CheckpointError::InvalidLength),
    ] {
        let mut bytes = vec![0, 1, 0, 24, 1];
        bytes.extend_from_slice(&length.to_be_bytes());
        bytes.extend_from_slice(&[0xd8, 0, 0]);
        let mut budget = HeapDecodeBudget {
            array_bytes: used,
            ..Default::default()
        };
        assert_eq!(
            decode_object_record(
                &mut CheckpointReader::new(&bytes),
                1,
                &program.class_environment,
                features,
                &mut budget
            ),
            Err(expected)
        );
    }
}

#[test]
fn array_record_decode_checks_budget_and_metadata_before_payload_allocation() {
    let env = ClassEnvironment::bootstrap();
    let record = |tag: u16, complete: u8, length: u32, payload: &[u8], trace: u8| {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&1u16.to_be_bytes());
        bytes.extend_from_slice(&tag.to_be_bytes());
        bytes.push(complete);
        bytes.extend_from_slice(&length.to_be_bytes());
        bytes.extend_from_slice(payload);
        bytes.push(trace);
        bytes
    };
    let valid = record(10, 1, 2, &[128, 255], 0);
    let mut budget = HeapDecodeBudget::default();
    let decoded = decode_object_record(
        &mut CheckpointReader::new(&valid),
        1,
        &env,
        HeapFeatures {
            floats: false,
            doubles: false,
            number_format_exceptions: false,
            typed_arrays: false,
            boolean_arrays: false,
            forms: false,
            text_fields: false,
            choices: false,
            alerts: false,
            string_buffers: false,
            random: false,
            byte_io: false,
            strings: false,
            commands: false,
            threads: false,
            char_arrays: false,
            short_arrays: false,
            wide_arrays: false,
            fonts: false,
            class_initializers: false,
            object_arrays: false,
            reference_checks: false,
            ui: false,
            arithmetic_faults: false,
            arrays: true,
            arraycopy: false,
            lcdui: false,
            rms: false,
            rms_enumerations: false,
            timers: false,
            device_lights: false,
            media: false,
            sprite_collisions: false,
        },
        &mut budget,
    )
    .unwrap();
    assert_eq!(
        decoded.body,
        ObjectBody::ByteArray(vec![-128, -1].into_boxed_slice())
    );
    assert_eq!(budget.array_bytes, 2);
    for (bytes, allowed, used, expected) in [
        (valid.clone(), false, 0, CheckpointError::InvalidObjectGraph),
        (
            record(14, 1, 0, &[], 0),
            true,
            0,
            CheckpointError::InvalidObjectGraph,
        ),
        (
            record(9, 0, 0, &[], 0),
            true,
            0,
            CheckpointError::InvalidObjectGraph,
        ),
        (
            record(10, 1, 0, &[], 1),
            true,
            0,
            CheckpointError::InvalidEncoding,
        ),
        (
            record(9, 1, MAX_ARRAY_ELEMENTS as u32 + 1, &[], 0),
            true,
            0,
            CheckpointError::InputTooLarge,
        ),
        (
            record(9, 1, 2, &[], 0),
            true,
            MAX_ARRAY_PAYLOAD_BYTES - 4,
            CheckpointError::InputTooLarge,
        ),
        (
            record(9, 1, 2, &[], 0),
            true,
            0,
            CheckpointError::InvalidLength,
        ),
    ] {
        let mut budget = HeapDecodeBudget {
            array_bytes: used,
            ..Default::default()
        };
        assert_eq!(
            decode_object_record(
                &mut CheckpointReader::new(&bytes),
                1,
                &env,
                HeapFeatures {
                    floats: false,
                    doubles: false,
                    number_format_exceptions: false,
                    typed_arrays: false,
                    boolean_arrays: false,
                    forms: false,
                    text_fields: false,
                    choices: false,
                    alerts: false,
                    string_buffers: false,
                    random: false,
                    byte_io: false,
                    strings: false,
                    commands: false,
                    threads: false,
                    char_arrays: false,
                    short_arrays: false,
                    wide_arrays: false,
                    fonts: false,
                    class_initializers: false,
                    object_arrays: false,
                    reference_checks: false,
                    ui: false,
                    arithmetic_faults: false,
                    arrays: allowed,
                    arraycopy: false,
                    lcdui: false,
                    rms: false,
                    rms_enumerations: false,
                    timers: false,
                    device_lights: false,
                    media: false,
                    sprite_collisions: false,
                },
                &mut budget
            ),
            Err(expected)
        );
    }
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
fn independently_owned_invocation_state() {
    let program = verified(&[0x05, 0x06, 0x60, 0xac], 2).unwrap();
    let mut first = IntMachine::new(program.clone());
    let second = IntMachine::new(program);
    assert_eq!(first.step(), Step::Advanced { next_pc: 1 });
    assert_eq!(first.operand_stack(), &[Value::Int(2)]);
    assert_eq!(second.pc(), 0);
    assert_eq!(second.operand_stack(), &[] as &[Value]);
    assert_eq!(first.run(3), Some(5));
}

fn class_index(class: &ClassFile<'_>, name: &[u8]) -> u16 {
    class
        .constant_pool
        .iter()
        .enumerate()
        .find_map(|(index, constant)| match constant {
            Constant::Class { name_index } if class.utf8_bytes(*name_index) == Some(name) => {
                Some(index as u16)
            }
            _ => None,
        })
        .expect("class reference in original fixture")
}

fn method_reference_index(
    class: &ClassFile<'_>,
    owner: &[u8],
    name: &[u8],
    descriptor: &[u8],
) -> u16 {
    class
        .constant_pool
        .iter()
        .enumerate()
        .find_map(|(index, constant)| {
            let Constant::Methodref {
                class_index,
                name_and_type_index,
            } = constant
            else {
                return None;
            };
            let Constant::NameAndType {
                name_index,
                descriptor_index,
            } = &class.constant_pool[*name_and_type_index as usize]
            else {
                return None;
            };
            (referenced_class_name(class, *class_index, 0).is_ok_and(|value| value == owner)
                && class.utf8_bytes(*name_index) == Some(name)
                && class.utf8_bytes(*descriptor_index) == Some(descriptor))
            .then_some(index as u16)
        })
        .expect("required method reference in original fixture")
}

fn object_constructor_index(class: &ClassFile<'_>) -> u16 {
    method_reference_index(class, b"java/lang/Object", b"<init>", b"()V")
}

fn replace_evaluate_code<'a>(
    class: &mut ClassFile<'a>,
    bytes: &'a [u8],
    max_stack: u16,
    max_locals: u16,
) {
    replace_method_code(class, b"evaluate", bytes, max_stack, max_locals);
}

fn replace_method_code<'a>(
    class: &mut ClassFile<'a>,
    name: &[u8],
    bytes: &'a [u8],
    max_stack: u16,
    max_locals: u16,
) {
    let index = class
        .methods
        .iter()
        .position(|method| class.utf8_bytes(method.name_index) == Some(name))
        .expect("method in original fixture");
    let code = class.methods[index]
        .code
        .as_mut()
        .expect("evaluate Code attribute");
    code.instructions = bytes;
    code.max_stack = max_stack;
    code.max_locals = max_locals;
}

#[test]
fn empty_dispatch_still_checks_the_receiver_and_invocation_kind() {
    let mut entry = crate::classfile::parse_class(include_bytes!(
        "../../tests/fixtures/compiled/EmptyDispatchProof.class"
    ))
    .unwrap();
    let owner = crate::classfile::parse_class(include_bytes!(
        "../../tests/fixtures/compiled/EmptyVirtual.class"
    ))
    .unwrap();
    let interface = crate::classfile::parse_class(include_bytes!(
        "../../tests/fixtures/compiled/EmptyInterface.class"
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
fn direct_math_constant_reads_are_exact_and_writes_are_rejected() {
    let bytes = include_bytes!("../../tests/fixtures/compiled/MathProof.class");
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
        instance_field_count: 0,
        instance_layout: Vec::new(),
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
            build_class_environment(&[shadow], false, false, &mut Vec::new())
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
        checkpoint_identity: None,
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
        &vm.frames()[0].locals()[..MAX_OBJECTS],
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
        checkpoint_identity: None,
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
        checkpoint_identity: None,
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
        checkpoint_identity: None,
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
fn uncaught_helper_exception_unwinds_the_constructor_and_its_caller() {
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
                    op: Op::StoreReference(0),
                },
                Instruction {
                    pc: 4,
                    op: Op::Push(0),
                },
                Instruction {
                    pc: 5,
                    op: Op::ReturnInt,
                },
            ],
            code_len: 6,
            max_stack: 2,
            max_locals: 1,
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
                    op: Op::Call(3),
                },
                Instruction {
                    pc: 3,
                    op: Op::ReturnVoid,
                },
            ],
            code_len: 4,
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
        MethodProgram {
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
                    op: Op::Call(4),
                },
                Instruction {
                    pc: 3,
                    op: Op::Throw,
                },
            ],
            code_len: 4,
            max_stack: 2,
            max_locals: 0,
            parameters: Vec::new(),
            return_type: ReturnType::Void,
            owner: ClassId::User(0),
            access_flags: 0x0009,
            is_static: true,
            constructor: false,
            name: b"raise".to_vec(),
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
            owner: ClassId::Throwable,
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
        checkpoint_identity: None,
    });

    for _ in 0..64 {
        if vm.frames.last().is_some_and(|frame| frame.method == 3) && vm.pc() == 3 {
            break;
        }
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    assert_eq!(vm.frames.last().unwrap().method, 3);
    assert_eq!(vm.pc(), 3);
    assert_eq!(
        vm.frames[0].stack,
        [Value::UninitializedObject(ObjectId(1))]
    );
    assert!(!vm.objects[0].construction_complete);
    assert!(vm.objects[1].construction_complete);
    assert_eq!(vm.step(), Step::Uncaught(ObjectId(2)));
    assert!(vm.frames.is_empty());
    assert_eq!(vm.object_count(), 2);
    let thrown = vm.uncaught_exception().expect("helper's Throwable escapes");
    assert!(
        heap_object(&vm.objects, thrown)
            .unwrap()
            .construction_complete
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
            checkpoint_identity: None,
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
            checkpoint_identity: None,
        })
        .run(10),
        Some(0)
    );
}

#[test]
fn public_resolution_cannot_admit_a_protected_dispatch_target() {
    let jar = PackageArchive::open(include_bytes!(
        "../../tests/fixtures/protected-callbacks.jar"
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
        PrepareErrorKind::UnsupportedMethod("protected guest invocation unsupported")
    );
}

#[test]
fn checkpoint_reuses_current_verifier_facts_without_argument_history() {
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
    assert_eq!(machine.frames()[0].operand_stack(), &[Value::Int(5)]);
    assert_eq!(machine.frames()[0].locals()[1], Some(Value::Int(99)));
    assert_eq!(machine.frames()[1].locals(), &[Some(Value::Int(3))]);
    machine
        .checkpoint()
        .expect("stale local and changed callee argument are valid");
}

#[test]
fn native_echo_suspends_at_call_and_preserves_the_stack_prefix() {
    let mut machine = IntMachine::new(prepare_host_request(b"evaluate"));
    assert_eq!(machine.run(100), None);
    assert_eq!(machine.frame_pc(0), Some(3));
    let before = host_state_snapshot(&machine);
    assert_eq!(
        machine.step(),
        Step::HostPrecondition(HostPreconditionFailure::ActivationRequired)
    );
    assert_eq!(host_state_snapshot(&machine), before);

    let mut provider = test_provider(1, 2);
    assert_eq!(machine.bind_host(&mut provider), Ok(None));
    let Step::HostRequested(request) = machine.step() else {
        panic!("native invocation must suspend and return one request")
    };
    assert_eq!(request.operation, HostOperation::Echo);
    assert_eq!(request.argument, 7);
    assert_eq!(machine.frame_pc(0), Some(6));
    assert_eq!(machine.operand_stack(), &[Value::Int(5)]);
    assert_eq!(machine.step(), Step::AwaitingHost);
    assert_eq!(machine.run(100), None);
    assert_eq!(machine.pending_host_request(), Some(request));
    let before_mismatch = host_state_snapshot(&machine);
    assert_eq!(
        machine.complete_host_request(request.token, 8),
        Err(HostEventError::MismatchedEchoResult)
    );
    assert_eq!(host_state_snapshot(&machine), before_mismatch);
    machine
        .complete_host_request(request.token, 7)
        .expect("matching echo result resumes the saved call");
    assert_eq!(machine.frame_pc(0), Some(6));
    assert_eq!(machine.operand_stack(), &[Value::Int(5), Value::Int(7)]);
    assert_eq!(machine.run(10), Some(12));
}

#[test]
fn native_hook_admission_distinguishes_invalid_and_unsupported_flags() {
    let original = crate::classfile::parse_class(HOST_REQUEST).unwrap();
    let hook_index = original
        .methods
        .iter()
        .position(|method| original.utf8_bytes(method.name_index) == Some(b"hostEcho"))
        .unwrap();

    let mut ignored_reserved = original.clone();
    ignored_reserved.methods[hook_index].access_flags |= 0x0040;
    assert!(IntProgram::prepare_reference_program(&ignored_reserved, b"evaluate", b"()I").is_ok());

    for extra_flag in [0x0001, 0x0010, 0x0020, 0x0800] {
        let mut unsupported = original.clone();
        unsupported.methods[hook_index].access_flags |= extra_flag;
        assert!(matches!(
            IntProgram::prepare_reference_program(&unsupported, b"evaluate", b"()I"),
            Err(PrepareError {
                kind: PrepareErrorKind::UnsupportedNativeMethod("flags outside host-hook subset"),
                ..
            })
        ));
    }

    let mut conflicting_visibility = original.clone();
    conflicting_visibility.methods[hook_index].access_flags |= 0x0003;
    assert_eq!(
        IntProgram::prepare_reference_program(&conflicting_visibility, b"evaluate", b"()I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidMethodAccessFlags
    );

    let mut abstract_native = original.clone();
    abstract_native.methods[hook_index].access_flags |= 0x0400;
    assert_eq!(
        IntProgram::prepare_reference_program(&abstract_native, b"evaluate", b"()I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidMethodAccessFlags
    );

    let mut native_with_code = original;
    native_with_code.methods[hook_index].code = Some(Code {
        max_stack: 0,
        max_locals: 1,
        instructions: &[],
        exceptions: Vec::new(),
        attributes: Vec::new(),
    });
    assert_eq!(
        IntProgram::prepare_reference_program(&native_with_code, b"evaluate", b"()I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidNativeMethod
    );

    let ordinary_code = [0x10, 9, 0xac];
    let mut ordinary_named_hook = crate::classfile::parse_class(HOST_REQUEST).unwrap();
    let ordinary_hook_index = ordinary_named_hook
        .methods
        .iter()
        .position(|method| ordinary_named_hook.utf8_bytes(method.name_index) == Some(b"hostEcho"))
        .unwrap();
    ordinary_named_hook.methods[ordinary_hook_index].access_flags &= !0x0100;
    ordinary_named_hook.methods[ordinary_hook_index].code = Some(Code {
        max_stack: 1,
        max_locals: 1,
        instructions: &ordinary_code,
        exceptions: Vec::new(),
        attributes: Vec::new(),
    });
    let ordinary_program =
        IntProgram::prepare_reference_program(&ordinary_named_hook, b"evaluate", b"()I").unwrap();
    assert_eq!(IntMachine::new(ordinary_program).run(20), Some(14));
}

#[test]
fn callback_owner_activation_and_sequence_are_checked_independently() {
    let mut machine = IntMachine::new(prepare_host_request(b"twice"));
    let mut provider = test_provider(11, 12);
    machine.bind_host(&mut provider).unwrap();
    assert_eq!(machine.run(100), None);
    let first = machine.pending_host_request().unwrap();
    assert_eq!(first.token.sequence(), 1);
    machine.complete_host_request(first.token, 7).unwrap();
    assert_eq!(machine.run(100), None);
    let second = machine.pending_host_request().unwrap();
    assert_eq!(second.token.owner(), first.token.owner());
    assert_eq!(second.token.activation(), first.token.activation());
    assert_eq!(second.token.sequence(), 2);

    let before = host_state_snapshot(&machine);
    let wrong_owner = HostToken {
        owner: HostIdentity::new([99; 16]),
        activation: second.token.activation,
        sequence: second.token.sequence,
    };
    let wrong_activation = HostToken {
        owner: second.token.owner,
        activation: HostIdentity::new([98; 16]),
        sequence: second.token.sequence,
    };
    assert_eq!(
        machine.complete_host_request(wrong_owner, 7),
        Err(HostEventError::StaleToken)
    );
    assert_eq!(
        machine.complete_host_request(wrong_activation, 7),
        Err(HostEventError::StaleToken)
    );
    assert_eq!(
        machine.complete_host_request(first.token, 7),
        Err(HostEventError::StaleToken),
        "sequence 1 cannot satisfy sequence 2"
    );
    assert_eq!(host_state_snapshot(&machine), before);
    machine.complete_host_request(second.token, 7).unwrap();
    assert_eq!(machine.run(10), Some(14));
    assert_eq!(
        machine.complete_host_request(second.token, 7),
        Err(HostEventError::NoPendingRequest)
    );
}

#[test]
fn detached_fork_drops_callback_authority_and_rebind_reissues_only_pure_calls() {
    let mut original = IntMachine::new(prepare_host_request(b"evaluate"));
    let mut original_provider = test_provider(21, 22);
    original.bind_host(&mut original_provider).unwrap();
    assert_eq!(original.run(100), None);
    let original_request = original.pending_host_request().unwrap();

    let mut detached = original.fork_detached();
    assert_ne!(
        detached, original,
        "active authority participates in equality"
    );
    assert_eq!(detached.pending_host_request(), None);
    assert_eq!(
        detached.complete_host_request(original_request.token, 7),
        Err(HostEventError::NoCallbackAuthority)
    );
    let mut detached_provider = test_provider(23, 24);
    let rebound = detached
        .bind_host(&mut detached_provider)
        .unwrap()
        .expect("pure pending call is reissued on binding");
    assert_ne!(rebound.token, original_request.token);
    assert_eq!(original.pending_host_request(), Some(original_request));

    original
        .complete_host_request(original_request.token, 7)
        .unwrap();
    detached.complete_host_request(rebound.token, 7).unwrap();
    assert_eq!(original.run(10), Some(12));
    assert_eq!(detached.run(10), Some(12));

    let mut unsupported = IntMachine::new(prepare_host_request(b"evaluateUnsupported"));
    let mut unsupported_provider = test_provider(31, 32);
    unsupported.bind_host(&mut unsupported_provider).unwrap();
    assert_eq!(unsupported.run(100), None);
    let mut detached_unsupported = unsupported.fork_detached();
    let mut forbidden_provider = test_provider(33, 34);
    assert_eq!(
        detached_unsupported.bind_host(&mut forbidden_provider),
        Err(HostBindingError::UnsupportedPendingResource)
    );
    assert_eq!(detached_unsupported.pending_host_request(), None);
    assert_eq!(
        unsupported.checkpoint(),
        Err(CheckpointError::UnsupportedWhileActive)
    );
}

#[test]
fn retired_host_binding_rejects_late_callbacks_without_mutation() {
    let mut machine = IntMachine::new(prepare_host_request(b"evaluate"));
    let mut provider = test_provider(25, 26);
    machine.bind_host(&mut provider).unwrap();
    assert_eq!(machine.run(100), None);
    let request = machine.pending_host_request().unwrap();

    machine.retire_host().unwrap();
    assert_eq!(machine.pending_host_request(), None);
    let mut fork = machine.fork_detached();
    assert_eq!(fork, machine, "forking a retired machine preserves closure");
    assert_eq!(
        fork.bind_host(&mut provider),
        Err(HostBindingError::Retired)
    );
    let before = host_state_snapshot(&machine);
    assert_eq!(
        machine.complete_host_request(request.token, 7),
        Err(HostEventError::NoCallbackAuthority)
    );
    assert_eq!(host_state_snapshot(&machine), before);
    assert_eq!(
        machine.bind_host(&mut provider),
        Err(HostBindingError::Retired)
    );
    assert_eq!(host_state_snapshot(&machine), before);
}

#[test]
fn exhausted_sequence_and_missing_binding_are_nonterminal_stops() {
    let mut missing = IntMachine::new(prepare_host_request(b"evaluate"));
    assert_eq!(missing.run(100), None);
    let pc = missing.frame_pc(0);
    assert_eq!(
        missing.step(),
        Step::HostPrecondition(HostPreconditionFailure::ActivationRequired)
    );
    assert_eq!(missing.frame_pc(0), pc);
    assert_eq!(missing.outcome, MachineOutcome::Running);

    let mut exhausted = IntMachine::new(prepare_host_request(b"evaluate"));
    let mut provider = test_provider(41, 42);
    exhausted.bind_host(&mut provider).unwrap();
    while exhausted.frame_pc(0) != Some(3) {
        assert!(matches!(exhausted.step(), Step::Advanced { .. }));
    }
    exhausted.next_request_sequence = u64::MAX;
    let before = host_state_snapshot(&exhausted);
    assert_eq!(
        exhausted.step(),
        Step::HostPrecondition(HostPreconditionFailure::RequestSequenceExhausted)
    );
    assert_eq!(exhausted.run(100), None);
    assert_eq!(host_state_snapshot(&exhausted), before);
    assert_eq!(exhausted.outcome, MachineOutcome::Running);
}

#[test]
fn pending_echo_checkpoint_reissues_under_a_fresh_identity() {
    let mut source = IntMachine::new(prepare_host_request(b"evaluate"));
    let mut source_provider = test_provider(51, 52);
    source.bind_host(&mut source_provider).unwrap();
    assert_eq!(source.run(100), None);
    let source_request = source.pending_host_request().unwrap();
    let image = source
        .checkpoint()
        .expect("pure pending request is eligible");

    let mut target = IntMachine::new(prepare_host_request(b"evaluate"));
    let before = host_state_snapshot(&target);
    assert_eq!(
        target.restore_checkpoint(&image),
        Err(CheckpointError::IdentityReservationRequired)
    );
    assert_eq!(host_state_snapshot(&target), before);
    let mut target_provider = test_provider(53, 54);
    let restored_request = target
        .restore_checkpoint_with_provider(&image, &mut target_provider)
        .unwrap()
        .expect("restore reissues host request");
    assert_eq!(restored_request.operation, HostOperation::Echo);
    assert_eq!(restored_request.argument, 7);
    assert_eq!(
        restored_request.token.sequence(),
        source_request.token.sequence()
    );
    assert_ne!(restored_request.token, source_request.token);
    assert_eq!(target.frame_pc(0), Some(6));
    assert_eq!(target.operand_stack(), &[Value::Int(5)]);
    target
        .complete_host_request(restored_request.token, 7)
        .unwrap();
    assert_eq!(target.run(10), Some(12));
}

#[test]
fn pending_echo_checkpoint_preserves_long_caller_prefix() {
    let mut source = IntMachine::new(prepare_host_request(b"longPrefix"));
    let mut source_provider = test_provider(55, 56);
    source.bind_host(&mut source_provider).unwrap();
    assert_eq!(source.run(100), None);
    let source_request = source.pending_host_request().unwrap();
    assert_eq!(source_request.operation, HostOperation::Echo);
    assert_eq!(source.operand_stack(), &[Value::Long(5)]);
    let image = source
        .checkpoint()
        .expect("pending echo with a long caller prefix is eligible");

    let mut target = IntMachine::new(prepare_host_request(b"longPrefix"));
    let mut target_provider = test_provider(57, 58);
    let restored_request = target
        .restore_checkpoint_with_provider(&image, &mut target_provider)
        .unwrap()
        .expect("restore reissues host request with refreshed identity");
    assert_ne!(restored_request.token, source_request.token);
    assert_eq!(target.operand_stack(), &[Value::Long(5)]);
    target
        .complete_host_request(restored_request.token, 7)
        .unwrap();
    assert_eq!(target.run(10), Some(12));
}

fn verify_typed_test_code(
    instructions: &[u8],
    max_stack: u16,
    max_locals: u16,
    parameters: Vec<ValueType>,
    return_type: ReturnType,
) -> Result<(), PrepareError> {
    let code = Code {
        max_stack,
        max_locals,
        instructions,
        exceptions: Vec::new(),
        attributes: Vec::new(),
    };
    let method = MethodProgram::decode_typed(
        &code,
        parameters,
        return_type,
        ClassId::User(0),
        false,
        false,
        true,
    )?;
    method.validate(&[], &[])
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
fn dangling_graphics_callback_arguments_do_not_consume_activation_identity() {
    let archive = PackageArchive::open(include_bytes!(
        "../../tests/fixtures/lcdui-callback-arguments-45_3.jar"
    ))
    .unwrap();
    let program = IntProgram::prepare_constructor_bundle_from_archive(
        &archive,
        b"DrawingCallbackProof",
        &[CallbackEntry {
            receiver_class: b"DrawingCallbackProof",
            name: b"paint",
            descriptor: b"(Ljavax/microedition/lcdui/Graphics;)V",
        }],
    )
    .unwrap();
    let mut vm = SchedulerMachine::new(program).unwrap();
    assert_eq!(vm.run(1_000), SchedulerRunStop::Complete);
    let receiver = vm.launch_receiver().unwrap();
    let fork = vm.engine.fork_detached();
    assert_eq!(
        vm.engine.resolve_host_handle(receiver),
        Some(receiver.object_id)
    );
    assert_eq!(fork.resolve_host_handle(receiver), None);
    assert_eq!(
        fork, vm.engine,
        "timeline scope does not change VM equality"
    );
    let graphics = vm
        .instance_object_field(
            receiver,
            b"graphics",
            b"Ljavax/microedition/lcdui/Graphics;",
        )
        .unwrap();
    let image = vm
        .instance_object_field(receiver, b"image", b"Ljavax/microedition/lcdui/Image;")
        .unwrap();
    let before = vm.checkpoint().unwrap();
    for handle in [receiver, image] {
        assert_eq!(
            vm.activate_typed_callback(0, receiver, b"paint", CallbackArgument::Graphics(handle)),
            Err(SchedulerActivationError::InvalidArgument),
        );
        assert_eq!(vm.checkpoint().unwrap(), before);
        assert_eq!(
            vm.spawn_callback(receiver, b"paint", CallbackArgument::Graphics(handle)),
            Err(SchedulerActivationError::InvalidArgument),
        );
        assert_eq!(vm.checkpoint().unwrap(), before);
    }
    assert_eq!(
        vm.spawn_callback(receiver, b"paint", CallbackArgument::Graphics(graphics)),
        Ok(2)
    );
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
                body: ObjectBody::Instance(Vec::new()),
            })
            .collect();
        vm.next_object_id = MAX_OBJECTS as u64 + 1;
        for (index, local) in vm.frames[0].locals.iter_mut().enumerate() {
            *local = Some(Value::Object(ObjectId(index as u64 + 1)));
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

#[test]
fn arithmetic_fault_trace_requires_the_original_division_instruction() {
    for bytes in [
        &[0x04, 0x03, 0x6c, 0xac][..],
        &[0x04, 0x03, 0x70, 0xac][..],
        &[0x0a, 0x09, 0x6d, 0x88, 0xac][..],
        &[0x0a, 0x09, 0x71, 0x88, 0xac][..],
    ] {
        let mut vm = IntMachine::new(primitive_array_program(bytes, 4).unwrap());
        assert!(matches!(vm.step(), Step::Advanced { .. }));
        assert!(matches!(vm.step(), Step::Advanced { .. }));
        assert_eq!(vm.step(), Step::Uncaught(ObjectId(1)));
        assert_eq!(
            vm.exception_class_name(ObjectId(1)),
            Some("java.lang.ArithmeticException")
        );
        assert_eq!(
            validate_object_graph(&vm.program, &[], &vm.objects, DEFAULT_HEAP_OBJECT_RECORDS),
            Ok(())
        );
        let trace = vm.objects[0].throwable_trace.as_mut().unwrap();
        assert_eq!(trace.last().unwrap().pc, 2);
        trace.last_mut().unwrap().pc = 0;
        assert_eq!(
            validate_object_graph(&vm.program, &[], &vm.objects, DEFAULT_HEAP_OBJECT_RECORDS),
            Err(CheckpointError::InvalidObjectGraph),
            "a pushed constant cannot be an arithmetic fault origin",
        );
    }
}

#[test]
fn constructor_resolution_requires_its_exact_declared_void_signature() {
    let archive = PackageArchive::open(include_bytes!(
        "../../tests/fixtures/constructor-arguments-45_3.jar"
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
fn class_cast_records_and_fault_origins_require_the_prepared_capability() {
    let mut class = crate::classfile::parse_class(REFERENCE_IDENTITY).unwrap();
    let guest = class_index(&class, class.class_name_bytes().unwrap()).to_be_bytes();
    let code = [0x04, 0xbc, 10, 0xc0, guest[0], guest[1], 0x57, 0x03, 0xac];
    replace_evaluate_code(&mut class, &code, 1, 0);
    let mut vm = IntMachine::new(prepare_reference(&class).unwrap());
    assert_eq!(vm.run(20), None);
    let fault = vm.uncaught_exception().unwrap();
    assert_eq!(
        vm.exception_class_name(fault),
        Some("java.lang.ClassCastException")
    );
    assert_eq!(
        validate_object_graph(&vm.program, &[], &vm.objects, DEFAULT_HEAP_OBJECT_RECORDS),
        Ok(())
    );
    let mut exhausted_program = vm.program.clone();
    let entry_method = exhausted_program.entry;
    exhausted_program.methods[entry_method].max_locals = MAX_OBJECTS - 1;
    exhausted_program.methods[entry_method]
        .validate(&exhausted_program.methods, &exhausted_program.fields)
        .unwrap();
    let mut exhausted = IntMachine::new(exhausted_program);
    assert!(matches!(exhausted.step(), Step::Advanced { .. }));
    assert!(matches!(exhausted.step(), Step::Advanced { .. }));
    let Value::Object(array_id) = exhausted.operand_stack()[0] else {
        panic!("the int array remains rooted on the checkcast operand stack")
    };
    let mut objects = Vec::with_capacity(MAX_OBJECTS);
    objects.push(exhausted.objects[0].clone());
    objects.extend((2..=MAX_OBJECTS).map(|id| ObjectRecord {
        id: ObjectId(id as u64),
        class: ClassId::Object,
        construction_complete: true,
        throwable_trace: None,
        body: ObjectBody::Instance(Vec::new()),
    }));
    exhausted.objects = objects;
    exhausted.next_object_id = MAX_OBJECTS as u64 + 1;
    // Local slots root IDs 2..64 while the cast array remains on the operand stack.
    for (index, local) in exhausted.frames[0].locals.iter_mut().enumerate() {
        *local = Some(Value::Object(ObjectId(index as u64 + 2)));
    }
    assert_eq!(array_id, ObjectId(1));
    assert_eq!(exhausted.object_count(), MAX_OBJECTS);
    assert_eq!(exhausted.next_object_id, MAX_OBJECTS as u64 + 1);
    let frames = exhausted.frames.clone();
    let objects = exhausted.objects.clone();
    let next_object_id = exhausted.next_object_id;
    assert_eq!(
        exhausted.step(),
        Step::Failed(ExecutionError::ObjectLimitExceeded)
    );
    assert_eq!(exhausted.frames, frames);
    assert_eq!(exhausted.objects, objects);
    assert_eq!(exhausted.next_object_id, next_object_id);
    let old_features = HeapFeatures {
        byte_io: false,
        strings: false,
        char_arrays: false,
        short_arrays: false,
        wide_arrays: false,
        fonts: false,
        class_initializers: false,
        reference_checks: false,
        ..HeapFeatures::of(&vm.program)
    };
    let bytes = [0, 1, 0, 23, 1];
    assert_eq!(
        decode_object_record(
            &mut CheckpointReader::new(&bytes),
            1,
            &vm.program.class_environment,
            old_features,
            &mut HeapDecodeBudget::default()
        ),
        Err(CheckpointError::InvalidObjectGraph),
    );
    assert_eq!(
        encode_object_record(
            &mut CheckpointWriter::new(100),
            1,
            heap_object(&vm.objects, fault).unwrap(),
            old_features
        ),
        Err(CheckpointError::UnsupportedState)
    );
    let trace = heap_object_mut(&mut vm.objects, fault)
        .unwrap()
        .throwable_trace
        .as_mut()
        .unwrap();
    assert_eq!(trace.last().unwrap().pc, 3);
    trace.last_mut().unwrap().pc = 0;
    assert_eq!(
        validate_object_graph(&vm.program, &[], &vm.objects, DEFAULT_HEAP_OBJECT_RECORDS),
        Err(CheckpointError::InvalidObjectGraph)
    );
}

#[test]
fn arithmetic_exception_records_require_the_prepared_capability() {
    let bytes = [0, 1, 0, 19, 1]; // complete ArithmeticException record prefix
    let mut budget = HeapDecodeBudget::default();
    let environment = ClassEnvironment::test_environment();
    let features = HeapFeatures {
        floats: false,
        doubles: false,
        number_format_exceptions: false,
        typed_arrays: false,
        boolean_arrays: false,
        forms: false,
        text_fields: false,
        choices: false,
        alerts: false,
        string_buffers: false,
        random: false,
        byte_io: false,
        strings: false,
        commands: false,
        threads: false,
        char_arrays: false,
        short_arrays: false,
        wide_arrays: false,
        fonts: false,
        class_initializers: false,
        object_arrays: false,
        reference_checks: false,
        ui: false,
        arithmetic_faults: false,
        arrays: false,
        arraycopy: false,
        lcdui: false,
        rms: false,
        rms_enumerations: false,
        timers: false,
        device_lights: false,
        media: false,
        sprite_collisions: false,
    };
    assert_eq!(
        decode_object_record(
            &mut CheckpointReader::new(&bytes),
            1,
            &environment,
            features,
            &mut budget,
        ),
        Err(CheckpointError::InvalidObjectGraph),
        "reject the class before reading an object body",
    );
    let object = ObjectRecord {
        id: ObjectId(1),
        class: ClassId::ArithmeticException,
        construction_complete: true,
        throwable_trace: None,
        body: ObjectBody::Instance(Vec::new()),
    };
    assert_eq!(
        encode_object_record(&mut CheckpointWriter::new(100), 1, &object, features),
        Err(CheckpointError::UnsupportedState),
    );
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
        "../../tests/fixtures/compiled/StackOpsProof.class"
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

#[test]
fn failed_activation_reservation_preserves_a_bound_target_and_old_callback() {
    let mut source = IntMachine::new(prepare_host_request(b"evaluate"));
    let mut source_provider = test_provider(61, 62);
    source.bind_host(&mut source_provider).unwrap();
    assert_eq!(source.run(100), None);
    let image = source.checkpoint().unwrap();

    for activation_result in [
        Err(HostIdentityError::Unavailable),
        Ok(HostIdentity::new([72; 16])),
    ] {
        let mut target = IntMachine::new(prepare_host_request(b"evaluate"));
        while target.frame_pc(0) != Some(3) {
            assert!(matches!(target.step(), Step::Advanced { .. }));
        }
        let old_owner = HostIdentity::new([71; 16]);
        let old_activation = HostIdentity::new([72; 16]);
        let mut initial = TestIdentityProvider {
            owner: Ok(old_owner),
            activation: Ok(old_activation),
        };
        target.bind_host(&mut initial).unwrap();
        let before = host_state_snapshot(&target);
        let mut reservation = TestIdentityProvider {
            owner: Err(HostIdentityError::Unavailable),
            activation: activation_result,
        };
        let expected = if activation_result.is_err() {
            CheckpointError::IdentityUnavailable
        } else {
            CheckpointError::IdentityCollision
        };
        assert_eq!(
            target.restore_checkpoint_with_provider(&image, &mut reservation),
            Err(expected)
        );
        assert_eq!(host_state_snapshot(&target), before);

        let Step::HostRequested(request) = target.step() else {
            panic!("old binding must remain usable after failed restore")
        };
        assert_eq!(request.token.owner(), old_owner);
        assert_eq!(request.token.activation(), old_activation);
        target.complete_host_request(request.token, 7).unwrap();
        assert_eq!(target.run(10), Some(12));
    }
}

#[test]
fn active_unsupported_request_blocks_restore_before_program_identity() {
    let mut echo = IntMachine::new(prepare_host_request(b"evaluate"));
    let mut echo_provider = test_provider(81, 82);
    echo.bind_host(&mut echo_provider).unwrap();
    assert_eq!(echo.run(100), None);
    let echo_image = echo.checkpoint().unwrap();

    let mut active = IntMachine::new(prepare_host_request(b"evaluateUnsupported"));
    let mut active_provider = test_provider(83, 84);
    active.bind_host(&mut active_provider).unwrap();
    assert_eq!(active.run(100), None);
    let request = active.pending_host_request().unwrap();
    assert_eq!(request.operation, HostOperation::UnsupportedResource);
    let before = host_state_snapshot(&active);
    let mut failed_provider = TestIdentityProvider {
        owner: Err(HostIdentityError::Unavailable),
        activation: Err(HostIdentityError::Unavailable),
    };
    assert_eq!(
        active.restore_checkpoint_with_provider(&echo_image, &mut failed_provider),
        Err(CheckpointError::BusyTarget),
        "target-busy precondition precedes the different selected entry identity"
    );
    assert_eq!(host_state_snapshot(&active), before);
    assert_eq!(
        active.checkpoint(),
        Err(CheckpointError::UnsupportedWhileActive)
    );
    active.cancel_host_request(request.token).unwrap();
    assert_eq!(
        active.host_terminal_outcome(),
        Some(HostTerminalOutcome::Cancelled)
    );
    assert_eq!(
        active.cancel_host_request(request.token),
        Err(HostEventError::NoPendingRequest)
    );
    assert_eq!(active.run(10), None);

    let mut failed = IntMachine::new(prepare_host_request(b"evaluateUnsupported"));
    let mut failed_provider = test_provider(85, 86);
    failed.bind_host(&mut failed_provider).unwrap();
    assert_eq!(failed.run(100), None);
    let failed_request = failed.pending_host_request().unwrap();
    let wrong_token = HostToken {
        sequence: failed_request.token.sequence() + 1,
        ..failed_request.token
    };
    let before = host_state_snapshot(&failed);
    assert_eq!(
        failed.fail_host_request(wrong_token, 23),
        Err(HostEventError::StaleToken)
    );
    assert_eq!(host_state_snapshot(&failed), before);
    failed.fail_host_request(failed_request.token, 23).unwrap();
    assert_eq!(
        failed.host_terminal_outcome(),
        Some(HostTerminalOutcome::Failed(23))
    );
    assert_eq!(
        failed.fail_host_request(failed_request.token, 23),
        Err(HostEventError::NoPendingRequest)
    );
}

#[test]
fn successful_same_target_restore_rotates_activation_without_reusing_old_token() {
    let mut machine = IntMachine::new(prepare_host_request(b"evaluate"));
    let owner = HostIdentity::new([91; 16]);
    let old_activation = HostIdentity::new([92; 16]);
    let mut initial = TestIdentityProvider {
        owner: Ok(owner),
        activation: Ok(old_activation),
    };
    machine.bind_host(&mut initial).unwrap();
    assert_eq!(machine.run(100), None);
    let old_request = machine.pending_host_request().unwrap();
    let image = machine.checkpoint().unwrap();
    machine.complete_host_request(old_request.token, 7).unwrap();
    assert_eq!(machine.frame_pc(0), Some(6));

    let new_activation = HostIdentity::new([93; 16]);
    let mut rotation = TestIdentityProvider {
        owner: Err(HostIdentityError::Unavailable),
        activation: Ok(new_activation),
    };
    let request = machine
        .restore_checkpoint_with_provider(&image, &mut rotation)
        .unwrap()
        .expect("pending call is reissued under the rotated activation");
    assert_eq!(request.token.owner(), owner);
    assert_eq!(request.token.activation(), new_activation);
    assert_eq!(request.token.sequence(), old_request.token.sequence());
    assert_eq!(
        machine.complete_host_request(old_request.token, 7),
        Err(HostEventError::StaleToken)
    );
    machine.complete_host_request(request.token, 7).unwrap();
    assert_eq!(machine.run(10), Some(12));
}

#[test]
fn invalid_pending_callsite_restore_preserves_state_and_live_binding() {
    let mut source = IntMachine::new(prepare_host_request(b"evaluate"));
    let mut source_provider = test_provider(111, 112);
    source.bind_host(&mut source_provider).unwrap();
    assert_eq!(source.run(100), None);
    let mut invalid = source.checkpoint().unwrap();
    let call_site = pending_call_site_offset(&invalid);
    invalid[call_site..call_site + 2].copy_from_slice(&u16::MAX.to_be_bytes());
    let checksum = crc32_parts(&invalid[..16], &invalid[20..]);
    invalid[16..20].copy_from_slice(&checksum.to_be_bytes());

    let mut target = IntMachine::new(prepare_host_request(b"evaluate"));
    while target.frame_pc(0) != Some(3) {
        assert!(matches!(target.step(), Step::Advanced { .. }));
    }
    let owner = HostIdentity::new([113; 16]);
    let activation = HostIdentity::new([114; 16]);
    let mut initial = TestIdentityProvider {
        owner: Ok(owner),
        activation: Ok(activation),
    };
    target.bind_host(&mut initial).unwrap();
    let before = host_state_snapshot(&target);
    let mut no_reservation = TestIdentityProvider {
        owner: Err(HostIdentityError::Unavailable),
        activation: Err(HostIdentityError::Unavailable),
    };
    assert_eq!(
        target.restore_checkpoint_with_provider(&invalid, &mut no_reservation),
        Err(CheckpointError::InvalidFrame)
    );
    assert_eq!(host_state_snapshot(&target), before);
    let Step::HostRequested(request) = target.step() else {
        panic!("failed restore must preserve old bound execution")
    };
    assert_eq!(request.token.owner(), owner);
    assert_eq!(request.token.activation(), activation);
    target.complete_host_request(request.token, 7).unwrap();
    assert_eq!(target.run(10), Some(12));
}

#[test]
fn host_request_process_worker() {
    let Ok(role) = std::env::var("KILOX_W15_ROLE") else {
        return;
    };
    let image_path = std::env::var_os("KILOX_W15_IMAGE").unwrap();
    let alternate_path = std::env::var_os("KILOX_W15_ALTERNATE").unwrap();
    let token_path = std::env::var_os("KILOX_W15_TOKEN").unwrap();
    let report_path = std::env::var_os("KILOX_W15_REPORT").unwrap();
    match role.as_str() {
        "A" => {
            let mut machine = IntMachine::new(prepare_host_request(b"evaluate"));
            let mut provider = test_provider(101, 102);
            machine.bind_host(&mut provider).unwrap();
            assert_eq!(machine.run(100), None);
            let request = machine.pending_host_request().unwrap();
            assert_eq!(request.argument, 7);
            let image = machine.checkpoint().unwrap();
            let mut file = fs::File::create(&image_path).unwrap();
            file.write_all(&image).unwrap();
            file.sync_all().unwrap();
            drop(file);
            fs::write(token_path, encode_test_token(request.token)).unwrap();
            machine.complete_host_request(request.token, 7).unwrap();
            fs::write(report_path, continue_host_request(&mut machine)).unwrap();
        }
        "B" => {
            let mut machine = IntMachine::new(prepare_host_request(b"evaluate"));
            let mut provider = test_provider(103, 104);
            let request = machine
                .restore_checkpoint_with_provider(&fs::read(image_path).unwrap(), &mut provider)
                .unwrap()
                .unwrap();
            let old = decode_test_token(&fs::read(token_path).unwrap());
            assert_ne!(old.owner(), request.token.owner());
            let before = host_state_snapshot(&machine);
            assert_eq!(
                machine.complete_host_request(old, 7),
                Err(HostEventError::StaleToken)
            );
            let owner_only = HostToken {
                owner: old.owner,
                activation: request.token.activation,
                sequence: request.token.sequence,
            };
            assert_eq!(
                machine.complete_host_request(owner_only, 7),
                Err(HostEventError::StaleToken)
            );
            assert_eq!(host_state_snapshot(&machine), before);
            machine.complete_host_request(request.token, 7).unwrap();
            let report = continue_host_request(&mut machine);
            assert_eq!(
                machine.complete_host_request(request.token, 7),
                Err(HostEventError::NoPendingRequest)
            );
            fs::write(report_path, report).unwrap();
        }
        "C" => {
            let mut machine = IntMachine::new(prepare_host_request(b"evaluate"));
            let mut provider = test_provider(105, 106);
            let request = machine
                .restore_checkpoint_with_provider(&fs::read(alternate_path).unwrap(), &mut provider)
                .unwrap()
                .unwrap();
            assert_eq!(request.argument, 8);
            machine.complete_host_request(request.token, 8).unwrap();
            fs::write(report_path, continue_host_request(&mut machine)).unwrap();
        }
        _ => panic!("unknown worker role"),
    }
}

#[test]
fn host_echo_checkpoint_continues_after_producer_process_exits() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after Unix epoch")
        .as_nanos();
    let directory =
        std::env::temp_dir().join(format!("kilox-w15-host-{}-{nonce}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let image = directory.join("image.bin");
    let alternate = directory.join("alternate.bin");
    let token = directory.join("old-token.bin");
    let report_a = directory.join("a.txt");
    let report_b = directory.join("b.txt");
    let report_c = directory.join("c.txt");

    let a = run_host_worker("A", &image, &alternate, &token, &report_a);
    assert!(
        a.status.success(),
        "A failed: {}",
        String::from_utf8_lossy(&a.stderr)
    );
    let baseline = fs::read_to_string(&report_a).unwrap();
    assert!(baseline.contains("result=12\n"));
    let mut changed = fs::read(&image).unwrap();
    set_pending_argument(&mut changed, 8);
    fs::write(&alternate, changed).unwrap();

    // `output` waits for successful process exit before the next process
    // is created. The supervisor itself owns no VM.
    let b = run_host_worker("B", &image, &alternate, &token, &report_b);
    assert!(
        b.status.success(),
        "B failed: {}",
        String::from_utf8_lossy(&b.stderr)
    );
    assert_eq!(fs::read_to_string(&report_b).unwrap(), baseline);

    let c = run_host_worker("C", &image, &alternate, &token, &report_c);
    assert!(
        c.status.success(),
        "C failed: {}",
        String::from_utf8_lossy(&c.stderr)
    );
    let report_c = fs::read_to_string(&report_c).unwrap();
    assert!(report_c.contains("result=13\n"));
    let _ = fs::remove_dir_all(directory);
}

fn run_host_worker(
    role: &str,
    image: &std::path::Path,
    alternate: &std::path::Path,
    token: &std::path::Path,
    report: &std::path::Path,
) -> std::process::Output {
    Command::new(std::env::current_exe().unwrap())
        .arg("--exact")
        .arg("execution::tests::host_request_process_worker")
        .arg("--nocapture")
        .env("KILOX_W15_ROLE", role)
        .env("KILOX_W15_IMAGE", image)
        .env("KILOX_W15_ALTERNATE", alternate)
        .env("KILOX_W15_TOKEN", token)
        .env("KILOX_W15_REPORT", report)
        .output()
        .expect("launch independent worker process")
}

fn continue_host_request(machine: &mut IntMachine) -> String {
    let mut trace = Vec::new();
    for _ in 0..32 {
        let depth = machine.frames.len().checked_sub(1).expect("active frame");
        let method = machine.frame_method_signature(depth).unwrap();
        let method_name = std::str::from_utf8(method.0).unwrap().to_owned();
        let pc = machine.frame_pc(depth).unwrap();
        match machine.step() {
            Step::GarbageCollected { .. } => continue,
            Step::Advanced { .. } => trace.push(format!("{method_name}@{pc}")),
            Step::Returned(value) => {
                trace.push(format!("{method_name}@{pc}"));
                return format!("trace={}\nresult={value}\n", trace.join(","));
            }
            other => panic!("unexpected host continuation step: {other:?}"),
        }
    }
    panic!("host fixture did not finish within its small step bound")
}

fn encode_test_token(token: HostToken) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(40);
    bytes.extend_from_slice(token.owner.as_bytes());
    bytes.extend_from_slice(token.activation.as_bytes());
    bytes.extend_from_slice(&token.sequence.to_be_bytes());
    bytes
}

fn decode_test_token(bytes: &[u8]) -> HostToken {
    assert_eq!(bytes.len(), 40);
    HostToken {
        owner: HostIdentity(bytes[..16].try_into().unwrap()),
        activation: HostIdentity(bytes[16..32].try_into().unwrap()),
        sequence: u64::from_be_bytes(bytes[32..40].try_into().unwrap()),
    }
}

fn set_pending_argument(image: &mut [u8], value: i32) {
    let mut cursor = 20;
    skip_test_identity(image, &mut cursor);
    assert_eq!(image[cursor], 1, "pending outcome");
    cursor += 1 + 8;
    assert_eq!(image[cursor], 1, "hostEcho operation");
    cursor += 1 + 8;
    image[cursor..cursor + 4].copy_from_slice(&value.to_be_bytes());
    let checksum = crc32_parts(&image[..16], &image[20..]);
    image[16..20].copy_from_slice(&checksum.to_be_bytes());
}

fn pending_call_site_offset(image: &[u8]) -> usize {
    let mut cursor = 20;
    skip_test_identity(image, &mut cursor);
    assert_eq!(image[cursor], 1);
    cursor += 1 + 8 + 1 + 8 + 4;
    cursor
}

fn skip_test_identity(image: &[u8], cursor: &mut usize) {
    *cursor += 1;
    let root_count = read_test_u16(image, cursor);
    for _ in 0..root_count {
        for _ in 0..3 {
            let len = read_test_u16(image, cursor);
            *cursor += len;
        }
    }
    let class_count = read_test_u16(image, cursor);
    for _ in 0..class_count {
        let len = read_test_u32(image, cursor);
        *cursor += len;
    }
}

fn read_test_u16(bytes: &[u8], cursor: &mut usize) -> usize {
    let value = u16::from_be_bytes(bytes[*cursor..*cursor + 2].try_into().unwrap()) as usize;
    *cursor += 2;
    value
}

fn read_test_u32(bytes: &[u8], cursor: &mut usize) -> usize {
    let value = u32::from_be_bytes(bytes[*cursor..*cursor + 4].try_into().unwrap()) as usize;
    *cursor += 4;
    value
}

fn owned_monitor_machine(roots: &[(&[u8], &[u8])], reentry_count: u32) -> SchedulerMachine {
    let program = IntProgram::prepare_scheduler_program_from_bytes(MONITOR_PROOF, roots).unwrap();
    let mut machine = SchedulerMachine::new(program).unwrap();
    let fields = machine
        .engine
        .program
        .fields
        .iter()
        .filter(|field| !field.is_static)
        .map(|field| default_value(field.value_type))
        .collect();
    machine.engine.objects.push(ObjectRecord {
        id: ObjectId(1),
        class: ClassId::User(0),
        construction_complete: true,
        throwable_trace: None,
        body: ObjectBody::Instance(fields),
    });
    machine.engine.next_object_id = 2;
    machine.monitors[0] = Some(MonitorRecord {
        owner_thread: Some(1),
        reentry_count,
        entry_queue: VecDeque::new(),
    });
    machine.rebuild_active_monitors();
    machine
}

fn set_selected_frame_at_op(machine: &mut SchedulerMachine, op: Op, stack: Vec<Value>) -> usize {
    let method_id = machine.contexts[0].frames[0].method;
    let position = machine.engine.program.methods[method_id]
        .instructions
        .iter()
        .position(|instruction| instruction.op == op)
        .expect("fixture method contains requested instruction");
    let frame = &mut machine.contexts[0].frames[0];
    frame.position = position;
    frame.stack = stack;
    method_id
}

fn assert_scheduler_failure_preserved_state(
    machine: &mut SchedulerMachine,
    method_id: usize,
    pc: usize,
    reason: ExecutionError,
) {
    let frame_before = machine.contexts[0].frames.clone();
    let objects_before = machine.engine.objects.clone();
    let statics_before = machine.engine.static_fields.clone();
    let monitors_before = machine.monitors.clone();
    let ready_before = machine.ready.clone();
    let selected_before = machine.selected;
    let quantum_before = machine.remaining_quantum;
    let expected = SchedulerFailure {
        thread_id: 1,
        method_id,
        pc,
        reason,
    };

    assert_eq!(machine.step(), SchedulerStep::ExecutionFailed(expected));
    assert_eq!(machine.contexts[0].frames, frame_before);
    assert_eq!(machine.engine.objects, objects_before);
    assert_eq!(machine.engine.static_fields, statics_before);
    assert_eq!(machine.monitors, monitors_before);
    assert_eq!(machine.ready, ready_before);
    assert_eq!(machine.selected, selected_before);
    assert_eq!(machine.remaining_quantum, quantum_before);
    assert_eq!(machine.step(), SchedulerStep::AlreadyFailed(expected));
}

#[test]
fn monitor_terminal_refusal_and_reentry_overflow_leave_guest_state_unchanged() {
    let return_roots = &[
        (b"busy".as_slice(), b"()I".as_slice()),
        (b"contender", b"()I"),
    ];
    let mut returning = owned_monitor_machine(return_roots, 1);
    let method_id = set_selected_frame_at_op(&mut returning, Op::ReturnInt, vec![Value::Int(7)]);
    let pc = returning.engine.program.methods[method_id].instructions
        [returning.contexts[0].frames[0].position]
        .pc;
    assert_scheduler_failure_preserved_state(
        &mut returning,
        method_id,
        pc,
        ExecutionError::UnsupportedMonitorTermination,
    );

    let entry_roots = &[(b"owner".as_slice(), b"()I".as_slice()), (b"busy", b"()I")];
    let mut reentering = owned_monitor_machine(entry_roots, u32::MAX);
    let method_id = set_selected_frame_at_op(
        &mut reentering,
        Op::MonitorEnter,
        vec![Value::Object(ObjectId(1))],
    );
    let pc = reentering.engine.program.methods[method_id].instructions
        [reentering.contexts[0].frames[0].position]
        .pc;
    assert_scheduler_failure_preserved_state(
        &mut reentering,
        method_id,
        pc,
        ExecutionError::MonitorReentryLimitExceeded,
    );
}

#[test]
fn uncaught_null_throw_while_holding_monitor_fails_before_exception_allocation() {
    let roots = &[(b"fail".as_slice(), b"()I".as_slice()), (b"busy", b"()I")];
    let mut machine = owned_monitor_machine(roots, 1);
    let method_id = set_selected_frame_at_op(&mut machine, Op::Throw, vec![Value::Null]);
    let pc = machine.engine.program.methods[method_id].instructions
        [machine.contexts[0].frames[0].position]
        .pc;
    assert_scheduler_failure_preserved_state(
        &mut machine,
        method_id,
        pc,
        ExecutionError::UnsupportedMonitorTermination,
    );
    assert_eq!(machine.engine.objects.len(), 1);
}

#[test]
fn explicit_exit_cannot_consume_a_synchronized_method_claim() {
    let jar = include_bytes!("../../tests/fixtures/synchronized-methods-45_3.jar");
    let mut program = IntProgram::prepare_scheduler_bundle_from_jar(
        jar,
        &[
            (b"SynchronizedMethodProof", b"owner", b"()I"),
            (b"SynchronizedMethodProof", b"contender", b"()I"),
        ],
    )
    .unwrap();
    let method = program
        .methods
        .iter_mut()
        .find(|method| method.name == b"enter")
        .unwrap();
    method.instructions = vec![
        Instruction {
            pc: 0,
            op: Op::LoadReference(0),
        },
        Instruction {
            pc: 1,
            op: Op::MonitorExit,
        },
        Instruction {
            pc: 2,
            op: Op::Push(17),
        },
        Instruction {
            pc: 3,
            op: Op::ReturnInt,
        },
    ];

    let mut machine = SchedulerMachine::new(program).unwrap();
    assert_eq!(machine.run(20_000), SchedulerRunStop::Complete);
    assert_eq!(
        machine.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(41))
    );
    let exception = machine
        .thread_uncaught_exception(2)
        .expect("explicit exit must raise a guest exception");
    assert_eq!(
        machine.exception_class_name(exception),
        Some("java.lang.IllegalMonitorStateException")
    );
    assert!(machine.failure().is_none());
}
