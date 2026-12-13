// SPDX-License-Identifier: GPL-3.0-only

use super::vm::unit_test_prelude::*;

struct FixedTime;

impl SessionServiceHandler for FixedTime {
    fn now_nanos(&self) -> u64 {
        0
    }

    fn call(
        &mut self,
        _: SessionService,
        _: [i32; 3],
    ) -> Result<SessionCallOutcome, ExecutionError> {
        Err(ExecutionError::SessionServiceUnavailable)
    }
}

fn assert_slice_parity(program: IntProgram, quantum: u8, label: &str) -> SchedulerMachine {
    let mut hot = SchedulerMachine::new(program.clone()).unwrap();
    let mut slow = SchedulerMachine::new(program).unwrap();
    hot.set_quantum(quantum);
    slow.set_quantum(quantum);
    for (slice, steps) in [1, 2, 3, 5, 7, 13, 31, 127, 1_009]
        .into_iter()
        .cycle()
        .take(4_000)
        .enumerate()
    {
        let hot_stop = hot.run_with_session(steps, &mut FixedTime);
        let slow_stop = slow.run_with(steps, |vm| vm.step_with_session(Some(&mut FixedTime)));
        assert_eq!(
            hot_stop, slow_stop,
            "{label}: stop diverged at slice {slice}"
        );
        assert!(
            hot == slow,
            "{label}: scheduler state diverged at slice {slice}"
        );
        if matches!(
            hot_stop,
            SchedulerRunStop::Complete
                | SchedulerRunStop::Quiescent
                | SchedulerRunStop::ExecutionFailed(_)
        ) {
            return hot;
        }
        assert_eq!(hot_stop, SchedulerRunStop::BudgetExhausted, "{label}");
    }
    panic!("{label}: parity fixture did not finish");
}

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
    let return_type = if descriptor.ends_with(b")V") {
        ReturnType::Void
    } else {
        ReturnType::Int
    };
    MethodProgram {
        code_len: ops.len(),
        instructions: ops
            .into_iter()
            .enumerate()
            .map(|(pc, op)| Instruction { pc, op })
            .collect(),
        max_stack,
        max_locals,
        parameters: Vec::new(),
        return_type,
        owner,
        access_flags: if is_static { 0x0009 } else { 0x0001 },
        is_static,
        constructor,
        name: name.to_vec(),
        descriptor: descriptor.to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    }
}

#[test]
fn cha_devirtualization_and_polymorphic_mic_switching_preserve_parity() {
    let mut env = ClassEnvironment::test_environment();
    let base_cls = ClassId::User(0);
    let sub_a = env.register_profile_class(ClassInfo::profile(b"SubA", 0x0001, Some(base_cls)));
    let sub_b = env.register_profile_class(ClassInfo::profile(b"SubB", 0x0001, Some(base_cls)));
    let leaf_cls = env.register_profile_class(ClassInfo::profile(
        b"LeafOnly",
        0x0001,
        Some(ClassId::Object),
    ));
    env.guest_class_count = env.users.len();

    let entry_ops = vec![
        Op::AllocateObject(base_cls),
        Op::Duplicate,
        Op::Call(6),
        Op::StoreReference(0),
        Op::AllocateObject(sub_a),
        Op::Duplicate,
        Op::Call(7),
        Op::StoreReference(1),
        Op::AllocateObject(sub_b),
        Op::Duplicate,
        Op::Call(8),
        Op::StoreReference(2),
        Op::AllocateObject(leaf_cls),
        Op::Duplicate,
        Op::Call(9),
        Op::StoreReference(3),
        Op::Push(0),
        Op::StoreInt(4),
        Op::Push(0),
        Op::StoreInt(5),
        // loop (pc 20): while i < 4
        Op::LoadInt(5),
        Op::Push(4),
        Op::CompareBranch(Comparison::GreaterOrEqual, 57),
        // CHA monomorphic calls on Base, SubA, SubB (site 0): +7 +7 +7 = +21
        Op::LoadInt(4),
        Op::LoadReference(0),
        Op::CallInstance(0),
        Op::Add,
        Op::LoadReference(1),
        Op::CallInstance(0),
        Op::Add,
        Op::LoadReference(2),
        Op::CallInstance(0),
        Op::Add,
        // Polymorphic MIC calls (site 2): SubA, SubA (hit), SubB (miss), SubB (hit), Base (miss), SubA (miss)
        // +10 +10 +20 +20 +5 +10 = +75
        Op::LoadReference(1),
        Op::CallInstance(2),
        Op::Add,
        Op::LoadReference(1),
        Op::CallInstance(2),
        Op::Add,
        Op::LoadReference(2),
        Op::CallInstance(2),
        Op::Add,
        Op::LoadReference(2),
        Op::CallInstance(2),
        Op::Add,
        Op::LoadReference(0),
        Op::CallInstance(2),
        Op::Add,
        Op::LoadReference(1),
        Op::CallInstance(2),
        Op::Add,
        // Single-target leaf class (site 3): +100
        Op::LoadReference(3),
        Op::CallInstance(3),
        Op::Add,
        Op::StoreInt(4),
        Op::Increment(5, 1),
        Op::Goto(20),
        // done (pc 60): return acc = 4 * (21 + 75 + 100) = 784
        Op::LoadInt(4),
        Op::ReturnInt,
    ];
    let ctor = |cls, super_ctor: Option<usize>| {
        let ops = match super_ctor {
            Some(super_id) => vec![Op::LoadReference(0), Op::Call(super_id), Op::ReturnVoid],
            None => vec![Op::ReturnVoid],
        };
        synthetic_method(cls, b"<init>", b"()V", false, true, 1, 1, ops)
    };
    let methods = vec![
        synthetic_method(base_cls, b"entry", b"()I", true, false, 4, 6, entry_ops),
        synthetic_method(
            base_cls,
            b"common",
            b"()I",
            false,
            false,
            1,
            1,
            vec![Op::Push(7), Op::ReturnInt],
        ),
        synthetic_method(
            base_cls,
            b"tag",
            b"()I",
            false,
            false,
            1,
            1,
            vec![Op::Push(5), Op::ReturnInt],
        ),
        synthetic_method(
            sub_a,
            b"tag",
            b"()I",
            false,
            false,
            1,
            1,
            vec![Op::Push(10), Op::ReturnInt],
        ),
        synthetic_method(
            sub_b,
            b"tag",
            b"()I",
            false,
            false,
            1,
            1,
            vec![Op::Push(20), Op::ReturnInt],
        ),
        synthetic_method(
            leaf_cls,
            b"only",
            b"()I",
            false,
            false,
            1,
            1,
            vec![Op::Push(100), Op::ReturnInt],
        ),
        ctor(base_cls, Some(10)),
        ctor(sub_a, Some(6)),
        ctor(sub_b, Some(6)),
        ctor(leaf_cls, Some(10)),
        ctor(ClassId::Object, None),
    ];
    let mut call_sites = vec![
        CallSiteProgram {
            owner: base_cls,
            kind: CallKind::Virtual,
            name: b"common".to_vec(),
            descriptor: b"()I".to_vec(),
            parameters: Vec::new(),
            return_type: ReturnType::Int,
            targets: vec![(base_cls, 1), (sub_a, 1), (sub_b, 1)],
            monomorphic_target: None,
        },
        // Incomplete virtual site (SubB omitted) must NOT devirtualize.
        CallSiteProgram {
            owner: base_cls,
            kind: CallKind::Virtual,
            name: b"partial".to_vec(),
            descriptor: b"()I".to_vec(),
            parameters: Vec::new(),
            return_type: ReturnType::Int,
            targets: vec![(base_cls, 1), (sub_a, 1)],
            monomorphic_target: None,
        },
        CallSiteProgram {
            owner: base_cls,
            kind: CallKind::Virtual,
            name: b"tag".to_vec(),
            descriptor: b"()I".to_vec(),
            parameters: Vec::new(),
            return_type: ReturnType::Int,
            targets: vec![(base_cls, 2), (sub_a, 3), (sub_b, 4)],
            monomorphic_target: None,
        },
        CallSiteProgram {
            owner: leaf_cls,
            kind: CallKind::Virtual,
            name: b"only".to_vec(),
            descriptor: b"()I".to_vec(),
            parameters: Vec::new(),
            return_type: ReturnType::Int,
            targets: vec![(leaf_cls, 5)],
            monomorphic_target: None,
        },
    ];
    CallSiteProgram::finalize_monomorphic_targets(&mut call_sites, &env);
    assert_eq!(call_sites[0].monomorphic_target, Some(1));
    assert_eq!(call_sites[1].monomorphic_target, None);
    assert_eq!(call_sites[1].target_for_assignable(sub_b), None);
    assert_eq!(call_sites[2].monomorphic_target, None);
    assert_eq!(call_sites[3].monomorphic_target, Some(5));

    let program = IntProgram {
        methods,
        entry: 0,
        entries: vec![0, 0],
        fields: Vec::new(),
        call_sites,
        class_environment: env,
        string_literals: Vec::new(),
    };
    let vm = assert_slice_parity(program, 5, "CHA+MIC");
    assert_eq!(vm.failure, None, "CHA+MIC failed: {:?}", vm.failure);
    assert_eq!(
        vm.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(784))
    );
    assert_eq!(
        vm.thread_terminal_outcome(2),
        Some(SchedulerTerminalOutcome::Returned(784))
    );
    assert_eq!(vm.engine.call_site_ic[2].lookup(sub_a), Some(3));
}

#[test]
fn lazy_hot_method_compilation_and_fork_detached_preserve_parity() {
    let env = ClassEnvironment::test_environment();
    let cls = ClassId::User(0);
    let program = IntProgram {
        methods: vec![
            synthetic_method(
                cls,
                b"entry",
                b"()I",
                true,
                false,
                2,
                0,
                vec![Op::Call(1), Op::Push(10), Op::Add, Op::ReturnInt],
            ),
            synthetic_method(
                cls,
                b"calledHelper",
                b"()I",
                true,
                false,
                2,
                0,
                vec![Op::Push(32), Op::ReturnInt],
            ),
            synthetic_method(
                cls,
                b"neverCalled",
                b"()I",
                true,
                false,
                2,
                0,
                vec![Op::Push(99), Op::ReturnInt],
            ),
        ],
        entry: 0,
        entries: vec![0],
        fields: Vec::new(),
        call_sites: Vec::new(),
        class_environment: env,
        string_literals: Vec::new(),
    };

    let mut base = IntMachine::new(program.clone());
    let mut slow = IntMachine::new(program);
    assert!(
        base.hot_methods.iter().all(|slot| slot.get().is_none()),
        "hot_methods must start uncompiled at machine creation"
    );

    let mut fork = base.fork_detached();
    assert!(
        std::sync::Arc::ptr_eq(&base.hot_methods, &fork.hot_methods),
        "fork_detached must share lazy hot_methods table"
    );

    let handle = std::thread::spawn(move || {
        while fork.outcome == MachineOutcome::Running {
            let ran = if fork
                .frames
                .last()
                .is_some_and(|f| fork.can_enter_hot_burst(f))
            {
                fork.run_hot_burst(64, 0, None)
            } else {
                0
            };
            if ran == 0 {
                fork.step();
            }
        }
        fork
    });

    while base.outcome == MachineOutcome::Running {
        let ran = if base
            .frames
            .last()
            .is_some_and(|f| base.can_enter_hot_burst(f))
        {
            base.run_hot_burst(64, 0, None)
        } else {
            0
        };
        if ran == 0 {
            base.step();
        }
    }
    let fork = handle.join().expect("fork thread finished");
    assert_eq!(slow.run(100), Some(42));
    assert_eq!(base.outcome, MachineOutcome::Returned(42));
    assert_eq!(fork.outcome, MachineOutcome::Returned(42));
    assert_eq!(base, fork);
    assert_eq!(base, slow);

    assert!(base.hot_methods[0].get().is_some());
    assert!(base.hot_methods[1].get().is_some());
    assert!(
        base.hot_methods[2].get().is_none(),
        "uncalled method must remain uncompiled"
    );
}

#[test]
fn reusable_bitset_gc_scratch_handles_multiple_cycles_weak_refs_and_incomplete_objects() {
    let mut env = ClassEnvironment::test_environment();
    let ref_info = |id, name: &[u8], sup, is_abstract| ClassInfo {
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
    env.bootstrap.push(ref_info(
        ClassId::Reference,
        b"java/lang/ref/Reference",
        ClassId::Object,
        true,
    ));
    env.bootstrap.push(ref_info(
        ClassId::WeakReference,
        b"java/lang/ref/WeakReference",
        ClassId::Reference,
        false,
    ));
    let referent_field = FieldProgram {
        owner: ClassId::Reference,
        name: b"referent".to_vec(),
        descriptor: b"Ljava/lang/Object;".to_vec(),
        value_type: ValueType::Reference(ClassId::Object),
        constant_value: None,
        access_flags: 0x0002,
        is_static: false,
        slot: 0,
    };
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
        fields: vec![referent_field],
        call_sites: Vec::new(),
        class_environment: env,
        string_literals: Vec::new(),
    };
    let mut vm = IntMachine::new(program);
    vm.heap_limits.object_records = 256;

    // Cycle 1: allocate > 64 objects (spanning 2 u64 words in marked_bits).
    let strong_target = vm.allocate_array(ClassId::ByteArray, 4).unwrap();
    let dead_target = vm.allocate_array(ClassId::ByteArray, 4).unwrap();
    for _ in 0..70 {
        vm.allocate_array(ClassId::ByteArray, 2).unwrap();
    }
    let live_weak = vm.allocate_object(ClassId::WeakReference).unwrap();
    let dead_weak = vm.allocate_object(ClassId::WeakReference).unwrap();
    for (weak_id, referent) in [(live_weak, strong_target), (dead_weak, dead_target)] {
        let rec = heap_object_mut(&mut vm.objects, weak_id).unwrap();
        rec.construction_complete = true;
        rec.set_instance_ref(0, Some(referent));
    }
    let live_incomplete = vm.allocate_object(ClassId::User(0)).unwrap();
    let orphan_incomplete = vm.allocate_object(ClassId::User(0)).unwrap();

    for val in [
        Value::Object(strong_target),
        Value::Object(live_weak),
        Value::Object(dead_weak),
        Value::UninitializedObject(live_incomplete),
    ] {
        vm.thread_stack.push_value(&mut vm.frames[0], val).unwrap();
    }

    let plan1 = vm.plan_collection(&[], &[]).unwrap();
    assert!(plan1.reclaims_incomplete);
    // 70 garbage + dead_target + orphan_incomplete = 72 reclaimed.
    assert_eq!(plan1.reclaimed, 72);
    vm.apply_collection(plan1, &mut [], None);

    assert!(heap_object(&vm.objects, strong_target).is_some());
    assert!(heap_object(&vm.objects, dead_target).is_none());
    assert!(heap_object(&vm.objects, orphan_incomplete).is_none());
    assert!(heap_object(&vm.objects, live_incomplete).is_some());
    assert_eq!(
        heap_object(&vm.objects, live_weak).unwrap().instance_ref(0),
        Some(Some(strong_target))
    );
    assert_eq!(
        heap_object(&vm.objects, dead_weak).unwrap().instance_ref(0),
        Some(None)
    );
    let caps1 = vm.gc_scratch.capacities();
    assert!(caps1.0 >= 2 && caps1.1 >= 76 && caps1.2 >= 1);

    // 0-reclaim cycle with recycle_collection_plan must preserve scratch capacities.
    let noop_plan = vm.plan_collection(&[], &[]).unwrap();
    assert_eq!(noop_plan.reclaimed, 0);
    assert!(!noop_plan.reclaims_incomplete);
    vm.recycle_collection_plan(noop_plan);
    assert_eq!(vm.gc_scratch.capacities(), caps1);

    // Cycle 2: allocate a second wave and clear strong_target root so live_weak clears cleanly.
    for _ in 0..20 {
        vm.allocate_array(ClassId::IntArray, 1).unwrap();
    }
    let orphan2 = vm.allocate_object(ClassId::User(0)).unwrap();
    vm.frames[0].sp = vm.frames[0].stack_base;
    for val in [
        Value::Object(live_weak),
        Value::Object(dead_weak),
        Value::UninitializedObject(live_incomplete),
    ] {
        vm.thread_stack.push_value(&mut vm.frames[0], val).unwrap();
    }

    let plan2 = vm.plan_collection(&[], &[]).unwrap();
    assert!(plan2.reclaims_incomplete);
    // 20 int arrays + orphan2 + strong_target = 22 reclaimed.
    assert_eq!(plan2.reclaimed, 22);
    vm.apply_collection(plan2, &mut [], None);

    assert!(heap_object(&vm.objects, strong_target).is_none());
    assert!(heap_object(&vm.objects, orphan2).is_none());
    assert_eq!(
        heap_object(&vm.objects, live_weak).unwrap().instance_ref(0),
        Some(None)
    );
    assert_eq!(
        vm.gc_scratch.capacities(),
        caps1,
        "GcScratch must reuse existing allocations without reallocating on smaller cycles"
    );
    let fresh_fork = vm.fork_detached();
    assert_eq!(vm, fresh_fork);
}
