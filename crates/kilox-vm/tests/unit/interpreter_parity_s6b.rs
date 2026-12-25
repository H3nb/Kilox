// SPDX-License-Identifier: MPL-2.0
//! Focused regression tests for S6b: compact `Box<[u64]>` instance fields,
//! precomputed `ref_slots` GC marking, and lossless snapshot wire compatibility.

use super::vm::unit_test_prelude::*;
use crate::snapshot::{crc32_ieee, SnapshotError};

#[allow(clippy::too_many_arguments)]
fn synthetic_method(
    owner: ClassId,
    name: &[u8],
    descriptor: &[u8],
    is_static: bool,
    constructor: bool,
    max_stack: usize,
    max_locals: usize,
    ops: Vec<Op>,
) -> MethodProgram {
    let instructions: Vec<Instruction> = ops
        .into_iter()
        .enumerate()
        .map(|(pc, op)| Instruction { pc, op })
        .collect();
    let code_len = instructions.len();
    MethodProgram {
        instructions,
        code_len,
        max_stack,
        max_locals,
        parameters: Vec::new(),
        return_type: ReturnType::Int,
        owner,
        access_flags: 0x0001 | if is_static { 0x0008 } else { 0 },
        is_static,
        constructor,
        name: name.to_vec(),
        descriptor: descriptor.to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    }
}

fn instance_field(
    owner: ClassId,
    name: &[u8],
    descriptor: &[u8],
    value_type: ValueType,
    slot: usize,
) -> FieldProgram {
    FieldProgram {
        owner,
        name: name.to_vec(),
        descriptor: descriptor.to_vec(),
        value_type,
        constant_value: None,
        access_flags: 0x0001,
        is_static: false,
        slot,
    }
}

#[test]
fn compact_field_encode_decode_round_trips_every_value_type_losslessly() {
    let int_cases = [0, 1, -1, i32::MIN, i32::MAX, -42_424_242];
    for v in int_cases {
        let raw = encode_field_value(ValueType::Int, Value::Int(v)).unwrap();
        assert_eq!(
            raw >> 32,
            0,
            "int encoding must be zero-extended in low 32 bits"
        );
        assert_eq!(decode_field_value(ValueType::Int, raw), Value::Int(v));
        assert_eq!(decode_int_field(raw), v);
    }

    let float_cases = [
        0x0000_0000u32, // +0.0
        0x8000_0000u32, // -0.0
        0x7f80_0000u32, // +inf
        0xff80_0000u32, // -inf
        0x7fc0_0000u32, // canonical qNaN
        0x7f80_1234u32, // custom sNaN payload
        0xbf80_0000u32, // -1.0
    ];
    for bits in float_cases {
        let raw = encode_field_value(ValueType::Float, Value::Float(bits)).unwrap();
        assert_eq!(
            decode_field_value(ValueType::Float, raw),
            Value::Float(bits)
        );
        assert_eq!(decode_float_field(raw), bits);
    }

    let long_cases = [0i64, 1, -1, i64::MIN, i64::MAX, 0x0123_4567_89ab_cdef];
    for v in long_cases {
        let raw = encode_field_value(ValueType::Long, Value::Long(v)).unwrap();
        assert_eq!(decode_field_value(ValueType::Long, raw), Value::Long(v));
        assert_eq!(decode_long_field(raw), v);
    }

    let double_cases = [
        0x0000_0000_0000_0000u64, // +0.0
        0x8000_0000_0000_0000u64, // -0.0
        0x7ff0_0000_0000_0000u64, // +inf
        0xfff0_0000_0000_0000u64, // -inf
        0x7ff8_0000_0000_0000u64, // canonical qNaN
        0x7ff0_0000_0000_5678u64, // custom sNaN payload
    ];
    for bits in double_cases {
        let raw = encode_field_value(ValueType::Double, Value::Double(bits)).unwrap();
        assert_eq!(
            decode_field_value(ValueType::Double, raw),
            Value::Double(bits)
        );
        assert_eq!(decode_double_field(raw), bits);
    }

    let ref_ty = ValueType::Reference(ClassId::Object);
    assert_eq!(encode_field_value(ref_ty, Value::Null), Some(0));
    assert_eq!(decode_field_value(ref_ty, 0), Value::Null);
    for id in [ObjectId(1), ObjectId(42), ObjectId(u64::MAX)] {
        let raw = encode_field_value(ref_ty, Value::Object(id)).unwrap();
        assert_eq!(raw, id.0);
        assert_eq!(decode_field_value(ref_ty, raw), Value::Object(id));
        assert_eq!(decode_ref_field(raw), Some(id));
    }

    // UninitializedObject, zero ObjectId, and cross-type stores must be rejected.
    assert_eq!(
        encode_field_value(ref_ty, Value::UninitializedObject(ObjectId(5))),
        None
    );
    assert_eq!(encode_field_value(ref_ty, Value::Object(ObjectId(0))), None);
    assert_eq!(encode_field_value(ValueType::Int, Value::Null), None);
    assert_eq!(encode_field_value(ValueType::Int, Value::Long(1)), None);
    assert_eq!(encode_field_value(ValueType::Long, Value::Int(1)), None);
    assert_eq!(encode_field_value(ValueType::Float, Value::Double(1)), None);
    assert_eq!(encode_field_value(ValueType::Double, Value::Float(1)), None);
    assert_eq!(encode_field_value(ref_ty, Value::Int(1)), None);

    // Compact storage cuts per-slot size to 8 bytes (half of Value's 16 bytes).
    assert_eq!(std::mem::size_of::<u64>(), 8);
    assert_eq!(std::mem::size_of::<Box<[u64]>>(), 16);
}

#[test]
fn ref_slots_gc_mark_ignores_primitive_bits_matching_object_ids_and_clears_weak_referent() {
    let mut env = ClassEnvironment::test_environment();
    let weak_sub = ClassId::User(1);
    let make_ref_class = |id, name: &[u8], sup, is_abstract| ClassInfo {
        id,
        name: name.to_vec(),
        access_flags: if is_abstract { 0x0401 } else { 0x0001 },
        superclass: Some(sup),
        interfaces: Vec::new(),
        is_interface: false,
        is_abstract,
        profile_backed_fields: false,
        instance_field_count: 1,
        instance_layout: vec![0],
        ref_slots: Box::from([0u16]),
        declared_fields: if id == ClassId::Reference {
            vec![0]
        } else {
            Vec::new()
        },
        methods: Vec::new(),
    };
    env.bootstrap.push(make_ref_class(
        ClassId::Reference,
        b"java/lang/ref/Reference",
        ClassId::Object,
        true,
    ));
    env.bootstrap.push(make_ref_class(
        ClassId::WeakReference,
        b"java/lang/ref/WeakReference",
        ClassId::Reference,
        false,
    ));
    env.users.push(ClassInfo {
        id: weak_sub,
        name: b"SubWeak".to_vec(),
        access_flags: 0x0001,
        superclass: Some(ClassId::WeakReference),
        interfaces: Vec::new(),
        is_interface: false,
        is_abstract: false,
        profile_backed_fields: false,
        instance_field_count: 0,
        instance_layout: Vec::new(),
        ref_slots: Box::default(),
        declared_fields: vec![6],
        methods: Vec::new(),
    });
    env.by_name.insert(b"SubWeak".to_vec(), weak_sub);

    let mut fields = vec![
        // 0: Reference.referent
        instance_field(
            ClassId::Reference,
            b"referent",
            b"Ljava/lang/Object;",
            ValueType::Reference(ClassId::Object),
            0,
        ),
        // 1..=5: User(0) fields: int, long, float, double, strong_ref
        instance_field(ClassId::User(0), b"i", b"I", ValueType::Int, 0),
        instance_field(ClassId::User(0), b"l", b"J", ValueType::Long, 1),
        instance_field(ClassId::User(0), b"f", b"F", ValueType::Float, 2),
        instance_field(ClassId::User(0), b"d", b"D", ValueType::Double, 3),
        instance_field(
            ClassId::User(0),
            b"r",
            b"Ljava/lang/Object;",
            ValueType::Reference(ClassId::Object),
            4,
        ),
        // 6: SubWeak.extraStrong (slot 1 after inherited referent at slot 0)
        instance_field(
            weak_sub,
            b"extraStrong",
            b"Ljava/lang/Object;",
            ValueType::Reference(ClassId::Object),
            1,
        ),
    ];
    env.users[0].declared_fields = vec![1, 2, 3, 4, 5];
    rebuild_instance_layouts(&mut env, &mut fields).unwrap();

    assert_eq!(
        env.class(ClassId::User(0)).unwrap().ref_slots.as_ref(),
        &[4]
    );
    assert_eq!(env.class(weak_sub).unwrap().ref_slots.as_ref(), &[0, 1]);

    let program = IntProgram {
        methods: vec![synthetic_method(
            ClassId::User(0),
            b"entry",
            b"()I",
            true,
            false,
            8,
            4,
            vec![Op::Push(0), Op::ReturnInt],
        )],
        entry: 0,
        entries: vec![0],
        fields,
        call_sites: Vec::new(),
        class_environment: env,
        string_literals: Vec::new(),
    };
    let mut vm = IntMachine::new(program);

    // Allocate 4 unreferenced objects whose numeric ObjectIds will be stuffed into
    // primitive fields, plus 1 reachable object, 1 dead weak target, 1 strong
    // sibling held by SubWeak.
    let dead_int = vm.allocate_array(ClassId::ByteArray, 1).unwrap();
    let dead_long = vm.allocate_array(ClassId::ByteArray, 1).unwrap();
    let dead_float = vm.allocate_array(ClassId::ByteArray, 1).unwrap();
    let dead_double = vm.allocate_array(ClassId::ByteArray, 1).unwrap();
    let live_ref = vm.allocate_array(ClassId::ByteArray, 1).unwrap();
    let dead_weak_target = vm.allocate_array(ClassId::ByteArray, 1).unwrap();
    let strong_subweak_edge = vm.allocate_array(ClassId::ByteArray, 1).unwrap();

    let holder = vm.allocate_object(ClassId::User(0)).unwrap();
    {
        let rec = heap_object_mut(&mut vm.objects, holder).unwrap();
        rec.construction_complete = true;
        let slots = rec.instance_fields_mut().unwrap();
        slots[0] = encode_int_field(dead_int.0 as i32);
        slots[1] = encode_long_field(dead_long.0 as i64);
        slots[2] = encode_float_field(dead_float.0 as u32);
        slots[3] = encode_double_field(dead_double.0);
        slots[4] = encode_ref_field(Some(live_ref));
    }

    let sub_weak_obj = vm.allocate_object(weak_sub).unwrap();
    {
        let rec = heap_object_mut(&mut vm.objects, sub_weak_obj).unwrap();
        rec.construction_complete = true;
        rec.set_instance_ref(0, Some(dead_weak_target));
        rec.set_instance_ref(1, Some(strong_subweak_edge));
    }

    // Root only `holder` and `sub_weak_obj`.
    vm.thread_stack
        .push_value(&mut vm.frames[0], Value::Object(holder))
        .unwrap();
    vm.thread_stack
        .push_value(&mut vm.frames[0], Value::Object(sub_weak_obj))
        .unwrap();

    let plan = vm.plan_collection(&[], &[]).unwrap();
    assert_eq!(
        plan.reclaimed, 5,
        "4 primitive-aliased + 1 weak referent must die"
    );
    vm.apply_collection(plan, &mut [], None);

    assert!(heap_object(&vm.objects, dead_int).is_none());
    assert!(heap_object(&vm.objects, dead_long).is_none());
    assert!(heap_object(&vm.objects, dead_float).is_none());
    assert!(heap_object(&vm.objects, dead_double).is_none());
    assert!(heap_object(&vm.objects, dead_weak_target).is_none());
    assert!(heap_object(&vm.objects, live_ref).is_some());
    assert!(heap_object(&vm.objects, strong_subweak_edge).is_some());

    let sub_rec = heap_object(&vm.objects, sub_weak_obj).unwrap();
    assert_eq!(sub_rec.instance_ref(0), Some(None));
    assert_eq!(sub_rec.instance_ref(1), Some(Some(strong_subweak_edge)));
}

#[test]
fn compact_instance_snapshot_round_trip_and_type_validation() {
    let mut env = ClassEnvironment::test_environment();
    let mut fields = vec![
        instance_field(ClassId::User(0), b"i", b"I", ValueType::Int, 0),
        instance_field(ClassId::User(0), b"f", b"F", ValueType::Float, 1),
        instance_field(ClassId::User(0), b"l", b"J", ValueType::Long, 2),
        instance_field(ClassId::User(0), b"d", b"D", ValueType::Double, 3),
        instance_field(
            ClassId::User(0),
            b"r1",
            b"Ljava/lang/Object;",
            ValueType::Reference(ClassId::Object),
            4,
        ),
        instance_field(
            ClassId::User(0),
            b"r2",
            b"Ljava/lang/Object;",
            ValueType::Reference(ClassId::Object),
            5,
        ),
    ];
    env.users[0].declared_fields = vec![0, 1, 2, 3, 4, 5];
    rebuild_instance_layouts(&mut env, &mut fields).unwrap();

    let program = IntProgram {
        methods: vec![
            synthetic_method(
                ClassId::User(0),
                b"entryA",
                b"()I",
                true,
                false,
                8,
                4,
                vec![Op::Push(0), Op::ReturnInt],
            ),
            synthetic_method(
                ClassId::User(0),
                b"entryB",
                b"()I",
                true,
                false,
                8,
                4,
                vec![Op::Push(0), Op::ReturnInt],
            ),
        ],
        entry: 0,
        entries: vec![0, 1],
        fields,
        call_sites: Vec::new(),
        class_environment: env,
        string_literals: Vec::new(),
    };
    let mut machine = SchedulerMachine::new(program.clone()).unwrap();
    let arr = machine.engine.allocate_array(ClassId::IntArray, 2).unwrap();
    let obj = machine.engine.allocate_object(ClassId::User(0)).unwrap();
    {
        let rec = heap_object_mut(&mut machine.engine.objects, obj).unwrap();
        rec.construction_complete = true;
        let slots = rec.instance_fields_mut().unwrap();
        slots[0] = encode_int_field(-987_654);
        slots[1] = encode_float_field(0x8000_0000); // -0.0f
        slots[2] = encode_long_field(i64::MIN + 7);
        slots[3] = encode_double_field(0x7ff0_0000_0000_9abc); // custom NaN payload
        slots[4] = encode_ref_field(Some(arr));
        slots[5] = encode_ref_field(None);
    }
    let ctx = &mut machine.contexts[0];
    ctx.thread_stack
        .push_value(&mut ctx.frames[0], Value::Object(obj))
        .unwrap();

    let wire = machine.save_snapshot().unwrap();

    let mut restored = SchedulerMachine::new(program).unwrap();
    restored.restore_snapshot(&wire).unwrap();

    assert_eq!(restored.engine, machine.engine);
    let rec = heap_object(&restored.engine.objects, obj).unwrap();
    assert_eq!(
        rec.instance_value(0, ValueType::Int),
        Some(Value::Int(-987_654))
    );
    assert_eq!(
        rec.instance_value(1, ValueType::Float),
        Some(Value::Float(0x8000_0000))
    );
    assert_eq!(
        rec.instance_value(2, ValueType::Long),
        Some(Value::Long(i64::MIN + 7))
    );
    assert_eq!(
        rec.instance_value(3, ValueType::Double),
        Some(Value::Double(0x7ff0_0000_0000_9abc))
    );
    assert_eq!(
        rec.instance_value(4, ValueType::Reference(ClassId::Object)),
        Some(Value::Object(arr))
    );
    assert_eq!(
        rec.instance_value(5, ValueType::Reference(ClassId::Object)),
        Some(Value::Null)
    );

    // Corrupting the serialized Value tag of a Reference slot to UninitializedObject (tag 6)
    // or a primitive slot to a mismatched type must fail validation cleanly.
    let rechecksum = |buf: &mut [u8]| {
        let split = buf.len() - 4;
        let crc = crc32_ieee(&buf[..split]).to_le_bytes();
        buf[split..].copy_from_slice(&crc);
    };
    let needle = (-987_654i32).to_le_bytes();
    let int_pos = wire
        .windows(5)
        .position(|w| w[0] == 1 && w[1..5] == needle)
        .expect("serialized Int field");
    let mut bad_type_wire = wire.clone();
    // Change Int tag (1) to Float tag (3) for the Int slot.
    bad_type_wire[int_pos] = 3;
    rechecksum(&mut bad_type_wire);
    assert_eq!(
        restored.restore_snapshot(&bad_type_wire),
        Err(SnapshotError::InvalidState)
    );

    // Locate the Reference slot holding `arr` (tag 5 + varint arr.0) after `int_pos` and
    // rewrite tag 5 -> 6 (Value::UninitializedObject).
    let ref_pattern = [5u8, arr.0 as u8];
    let ref_rel = wire[int_pos..]
        .windows(2)
        .position(|w| w == ref_pattern)
        .expect("serialized Object field");
    let mut uninit_wire = wire;
    uninit_wire[int_pos + ref_rel] = 6;
    rechecksum(&mut uninit_wire);
    assert_eq!(
        restored.restore_snapshot(&uninit_wire),
        Err(SnapshotError::InvalidState)
    );
}

#[test]
fn compact_instance_hot_and_slow_parity_across_all_field_types() {
    let mut env = ClassEnvironment::test_environment();
    let mut fields = vec![
        instance_field(ClassId::User(0), b"b", b"B", ValueType::Int, 0),
        instance_field(ClassId::User(0), b"c", b"C", ValueType::Int, 1),
        instance_field(ClassId::User(0), b"s", b"S", ValueType::Int, 2),
        instance_field(ClassId::User(0), b"z", b"Z", ValueType::Int, 3),
        instance_field(ClassId::User(0), b"f", b"F", ValueType::Float, 4),
        instance_field(ClassId::User(0), b"l", b"J", ValueType::Long, 5),
        instance_field(ClassId::User(0), b"d", b"D", ValueType::Double, 6),
        instance_field(
            ClassId::User(0),
            b"r",
            b"Ljava/lang/Object;",
            ValueType::Reference(ClassId::Object),
            7,
        ),
    ];
    env.users[0].declared_fields = (0..fields.len()).collect();
    rebuild_instance_layouts(&mut env, &mut fields).unwrap();

    let method = synthetic_method(
        ClassId::User(0),
        b"exercise",
        b"()I",
        true,
        false,
        8,
        2,
        vec![
            // Write every field kind via PutFieldPrimFast / PutFieldRefFast
            Op::LoadReference(0),
            Op::Push(0x12ff),
            Op::PutField(0, ClassId::User(0)), // byte -> -1
            Op::LoadReference(0),
            Op::Push(0x1_80ff),
            Op::PutField(1, ClassId::User(0)), // char -> 0x80ff
            Op::LoadReference(0),
            Op::Push(0x1_80ff),
            Op::PutField(2, ClassId::User(0)), // short -> -32513
            Op::LoadReference(0),
            Op::Push(3),
            Op::PutField(3, ClassId::User(0)), // bool -> 1
            Op::LoadReference(0),
            Op::PushFloat(0xbf80_0000), // -1.0f
            Op::PutField(4, ClassId::User(0)),
            Op::LoadReference(0),
            Op::PushLong(-123_456_789_012),
            Op::PutField(5, ClassId::User(0)),
            Op::LoadReference(0),
            Op::PushDouble(0xc000_0000_0000_0000), // -2.0
            Op::PutField(6, ClassId::User(0)),
            Op::LoadReference(0),
            Op::LoadReference(0),
            Op::PutField(7, ClassId::User(0)),
            // Read back via ThisGetFieldFast + GetFieldFast
            Op::LoadReference(0),
            Op::GetField(0, ClassId::User(0)), // -1
            Op::LoadReference(0),
            Op::GetField(1, ClassId::User(0)), // 33023
            Op::Add,
            Op::LoadReference(0),
            Op::GetField(2, ClassId::User(0)), // -32513
            Op::Add,
            Op::LoadReference(0),
            Op::GetField(3, ClassId::User(0)), // 1
            Op::Add,
            Op::LoadReference(0),
            Op::GetField(4, ClassId::User(0)),
            Op::FloatToInt, // -1
            Op::Add,
            Op::LoadReference(0),
            Op::GetField(5, ClassId::User(0)),
            Op::LongToInt,
            Op::Add,
            Op::LoadReference(0),
            Op::GetField(6, ClassId::User(0)),
            Op::DoubleToInt, // -2
            Op::Add,
            Op::LoadReference(0),
            Op::GetField(7, ClassId::User(0)),
            Op::GetField(3, ClassId::User(0)), // chained GetFieldFast -> 1
            Op::Add,
            Op::ReturnInt,
        ],
    );

    let program = IntProgram {
        methods: vec![method],
        entry: 0,
        entries: vec![0],
        fields,
        call_sites: Vec::new(),
        class_environment: env,
        string_literals: Vec::new(),
    };
    let mut fast = IntMachine::new(program.clone());
    let mut slow = IntMachine::new(program);
    for vm in [&mut fast, &mut slow] {
        let obj = vm.allocate_object(ClassId::User(0)).unwrap();
        heap_object_mut(&mut vm.objects, obj)
            .unwrap()
            .construction_complete = true;
        vm.incomplete_clean = true;
        vm.incomplete_scan_from = vm.next_object_id;
        vm.thread_stack
            .store_local(&vm.frames[0], 0, Value::Object(obj))
            .unwrap();
    }

    let mut hot_steps = 0usize;
    for _ in 0..200 {
        if fast.outcome != MachineOutcome::Running {
            break;
        }
        let frame = fast.frames.last().unwrap();
        let ran_hot = fast.can_enter_hot_burst(frame) && fast.run_hot_burst(1, 0, None) == 1;
        if ran_hot {
            hot_steps += 1;
            let _ = slow.step();
        } else {
            assert_eq!(fast.step(), slow.step());
        }
        assert_eq!(fast.frames, slow.frames);
        assert_eq!(fast.operand_stack(), slow.operand_stack());
        assert_eq!(fast.locals(), slow.locals());
        assert_eq!(fast.objects, slow.objects);
    }
    assert!(
        hot_steps >= 20,
        "expected hot field ops to run in burst loop"
    );
    let expected = (-1i32)
        .wrapping_add(33_023)
        .wrapping_add(-32_513)
        .wrapping_add(1)
        .wrapping_add(-1)
        .wrapping_add((-123_456_789_012i64) as i32)
        .wrapping_add(-2)
        .wrapping_add(1);
    assert_eq!(fast.outcome, MachineOutcome::Returned(expected));
    assert_eq!(slow.outcome, MachineOutcome::Returned(expected));
}

#[test]
fn snapshot_rejects_position_at_len_class_body_mismatch_and_dangling_refs() {
    let env = ClassEnvironment::test_environment();
    let program = IntProgram {
        methods: vec![
            synthetic_method(
                ClassId::User(0),
                b"entryA",
                b"()I",
                true,
                false,
                4,
                2,
                vec![Op::Push(0), Op::ReturnInt],
            ),
            synthetic_method(
                ClassId::User(0),
                b"entryB",
                b"()I",
                true,
                false,
                4,
                2,
                vec![Op::Push(0), Op::ReturnInt],
            ),
        ],
        entry: 0,
        entries: vec![0, 1],
        fields: Vec::new(),
        call_sites: Vec::new(),
        class_environment: env,
        string_literals: Vec::new(),
    };
    let mut machine = SchedulerMachine::new(program.clone()).unwrap();
    let arr = machine.engine.allocate_array(ClassId::IntArray, 1).unwrap();
    let ctx = &mut machine.contexts[0];
    ctx.thread_stack
        .push_value(&mut ctx.frames[0], Value::Object(arr))
        .unwrap();

    // 1) Frame position == instructions.len() must be rejected during restore.
    let mut bad_pos = SchedulerMachine::new(program.clone()).unwrap();
    bad_pos.contexts[0].frames[0].position = program.methods[0].instructions.len();
    let wire_bad_pos = bad_pos.save_snapshot().unwrap();
    let mut restored = SchedulerMachine::new(program.clone()).unwrap();
    assert_eq!(
        restored.restore_snapshot(&wire_bad_pos).err(),
        Some(SnapshotError::InvalidState)
    );

    // 2) ClassId::IntArray carrying ObjectBody::ByteArray must be rejected.
    let mut bad_body = SchedulerMachine::new(program.clone()).unwrap();
    let mismatch = bad_body
        .engine
        .allocate_array(ClassId::IntArray, 1)
        .unwrap();
    heap_object_mut(&mut bad_body.engine.objects, mismatch)
        .unwrap()
        .body = ObjectBody::ByteArray(Box::from([7i8]));
    let wire_bad_body = bad_body.save_snapshot().unwrap();
    assert_eq!(
        restored.restore_snapshot(&wire_bad_body).err(),
        Some(SnapshotError::InvalidState)
    );

    // 3) Dangling ObjectId on a thread stack must be rejected.
    let mut bad_ref = SchedulerMachine::new(program.clone()).unwrap();
    let bad_ctx = &mut bad_ref.contexts[0];
    bad_ctx
        .thread_stack
        .push_value(&mut bad_ctx.frames[0], Value::Object(ObjectId(999)))
        .unwrap();
    let wire_bad_ref = bad_ref.save_snapshot().unwrap();
    assert_eq!(
        restored.restore_snapshot(&wire_bad_ref).err(),
        Some(SnapshotError::InvalidState)
    );

    // 4) Valid baseline snapshot still restores cleanly.
    let valid_wire = machine.save_snapshot().unwrap();
    restored.restore_snapshot(&valid_wire).unwrap();
    assert_eq!(restored.engine, machine.engine);
}
