// SPDX-License-Identifier: GPL-3.0-only
//! Focused parity regression tests for static leaf inlining (`StaticCurrentTimeMillis`,
//! `StaticGetField`, `StaticConstInt`), unboxed `HotReturnVal` frame returns,
//! `CallStatic`/`CallVirtual` compiled-method handoff, and clock-spin detection
//! through inlined static clock wrappers.

use super::vm::unit_test_prelude::*;
use super::vm::ThreadCall;

struct FixedSession {
    now_ns: u64,
    stop_on_spin: bool,
}

impl SessionServiceHandler for FixedSession {
    fn now_nanos(&self) -> u64 {
        self.now_ns
    }

    fn current_time_millis(&self) -> Option<i64> {
        Some((self.now_ns / 1_000_000) as i64)
    }

    fn stop_on_clock_spin(&self) -> bool {
        self.stop_on_spin
    }

    fn call(
        &mut self,
        _: SessionService,
        _: [i32; 3],
    ) -> Result<SessionCallOutcome, ExecutionError> {
        Err(ExecutionError::SessionServiceUnavailable)
    }
}

#[allow(clippy::too_many_arguments)]
fn synthetic_method(
    owner: ClassId,
    name: &[u8],
    descriptor: &[u8],
    is_static: bool,
    access_flags: u16,
    parameters: Vec<ValueType>,
    return_type: ReturnType,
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
        parameters,
        return_type,
        owner,
        access_flags: access_flags | if is_static { 0x0008 } else { 0 },
        is_static,
        constructor: false,
        name: name.to_vec(),
        descriptor: descriptor.to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    }
}

fn synthetic_static_field(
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
        is_static: true,
        access_flags: 0x0009,
        slot,
    }
}

fn assert_scheduler_lockstep(
    program: &IntProgram,
    budget: usize,
    now_ns: u64,
    expected_result: i32,
    label: &str,
) {
    let mut hot = SchedulerMachine::new(program.clone()).unwrap();
    let mut slow = SchedulerMachine::new(program.clone()).unwrap();
    let mut svc_hot = FixedSession {
        now_ns,
        stop_on_spin: false,
    };
    let mut svc_slow = FixedSession {
        now_ns,
        stop_on_spin: false,
    };
    for slice in 0..4_000 {
        let hot_stop = hot.run_with_session(budget, &mut svc_hot);
        let slow_stop = slow.run_with(budget, |vm| vm.step_with_session(Some(&mut svc_slow)));
        assert_eq!(
            hot_stop, slow_stop,
            "{label} (budget={budget}): stop diverged at slice {slice}"
        );
        assert!(
            hot == slow,
            "{label} (budget={budget}): state diverged at slice {slice}"
        );
        if matches!(
            hot_stop,
            SchedulerRunStop::Complete
                | SchedulerRunStop::Quiescent
                | SchedulerRunStop::ExecutionFailed(_)
        ) {
            assert_eq!(
                hot_stop,
                SchedulerRunStop::Complete,
                "{label} (budget={budget}) stop={hot_stop:?}"
            );
            assert_eq!(
                hot.thread_terminal_outcome(1),
                Some(SchedulerTerminalOutcome::Returned(expected_result)),
                "{label} (budget={budget})"
            );
            assert_eq!(
                slow.thread_terminal_outcome(1),
                Some(SchedulerTerminalOutcome::Returned(expected_result)),
                "{label} (budget={budget})"
            );
            return;
        }
        assert_eq!(hot_stop, SchedulerRunStop::BudgetExhausted, "{label}");
    }
    panic!("{label} (budget={budget}): did not complete");
}

#[test]
fn static_current_time_millis_leaf_preserves_parity_and_clock_spin_detection() {
    let cls = ClassId::User(0);
    // Method 0: static long now() { return System.currentTimeMillis(); }
    let now_method = synthetic_method(
        cls,
        b"now",
        b"()J",
        true,
        0x0001,
        vec![],
        ReturnType::Long,
        2,
        0,
        vec![Op::CurrentTimeMillis, Op::ReturnLong],
    );
    // Method 1: static int main() { return (int)(now() + now()); }
    let main_method = synthetic_method(
        cls,
        b"main",
        b"()I",
        true,
        0x0001,
        vec![],
        ReturnType::Int,
        4,
        0,
        vec![
            Op::Call(0),
            Op::Call(0),
            Op::AddLong,
            Op::LongToInt,
            Op::ReturnInt,
        ],
    );
    // Method 2: static int idle() { return 0; } (second entry required by SchedulerMachine)
    let idle_method = synthetic_method(
        cls,
        b"idle",
        b"()I",
        true,
        0x0001,
        vec![],
        ReturnType::Int,
        1,
        0,
        vec![Op::Push(0), Op::ReturnInt],
    );
    let program = IntProgram {
        methods: vec![now_method, main_method, idle_method.clone()],
        entry: 1,
        entries: vec![1, 2],
        fields: Vec::new(),
        call_sites: Vec::new(),
        class_environment: ClassEnvironment::test_environment(),
        string_literals: Vec::new(),
    };

    let compiled = reg_ir::compile_program(&program);
    assert_eq!(
        compiled[0].leaf,
        reg_ir::LeafPattern::StaticCurrentTimeMillis
    );

    // Budgets 1..=100 cover remaining < 3 push-frame fallback AND >= 3 inline execution.
    for budget in [1, 2, 3, 4, 5, 100] {
        assert_scheduler_lockstep(
            &program,
            budget,
            12_345_000_000,
            24_690,
            "static_current_time_millis",
        );
    }

    // Verify SchedulerMachine clock-spin detection triggers through static now() wrapper!
    let spin_main = synthetic_method(
        cls,
        b"spin",
        b"()I",
        true,
        0x0001,
        vec![],
        ReturnType::Int,
        4,
        0,
        vec![
            Op::Call(0),
            Op::PushLong(2_000),
            Op::CompareLong,
            Op::ZeroBranch(Comparison::GreaterOrEqual, 6),
            Op::JavaThread(ThreadCall::Yield),
            Op::Goto(0),
            Op::Push(1),
            Op::ReturnInt,
        ],
    );
    let spin_program = IntProgram {
        methods: vec![program.methods[0].clone(), spin_main, idle_method],
        entry: 1,
        entries: vec![1, 2],
        fields: Vec::new(),
        call_sites: Vec::new(),
        class_environment: ClassEnvironment::test_environment(),
        string_literals: Vec::new(),
    };
    let mut sched = SchedulerMachine::new(spin_program).unwrap();
    let mut services = FixedSession {
        now_ns: 1_000_000_000,
        stop_on_spin: true,
    };
    let stop = sched.run_with_session(10_000, &mut services);
    assert_eq!(stop, SchedulerRunStop::BudgetExhausted);
    assert!(
        sched.last_run_spin_yielded(),
        "clock-spin detector must trigger when clock is read via inlined static leaf"
    );
}

#[test]
fn static_get_field_and_const_int_leaves_handle_wide_ref_clinit_and_budgets() {
    let cls0 = ClassId::User(0);
    let mut env = ClassEnvironment::test_environment();
    let cls1 = ClassId::User(1);
    let mut lazy_cls = env.users[0].clone();
    lazy_cls.id = cls1;
    lazy_cls.name = b"LazyHolder".to_vec();
    lazy_cls.methods.clear();
    env.users.push(lazy_cls);
    // Method 0: LazyHolder.<clinit>()V -> sets static slot 3 (int) = 77
    env.initializers.insert(cls1, 0);

    let fields = vec![
        synthetic_static_field(cls0, b"iVal", b"I", ValueType::Int, 0),
        synthetic_static_field(cls0, b"lVal", b"J", ValueType::Long, 1),
        synthetic_static_field(
            cls0,
            b"rVal",
            b"Ljava/lang/Object;",
            ValueType::Reference(ClassId::Object),
            2,
        ),
        synthetic_static_field(cls1, b"lazyVal", b"I", ValueType::Int, 3),
    ];

    let methods = vec![
        // 0: LazyHolder.<clinit>()V
        synthetic_method(
            cls1,
            b"<clinit>",
            b"()V",
            true,
            0x0008,
            vec![],
            ReturnType::Void,
            1,
            0,
            vec![Op::Push(77), Op::PutStatic(3), Op::ReturnVoid],
        ),
        // 1: getInt()I -> StaticGetField(slot=0, NO_INIT_CLASS)
        synthetic_method(
            cls0,
            b"getInt",
            b"()I",
            true,
            0x0001,
            vec![],
            ReturnType::Int,
            1,
            0,
            vec![Op::GetStatic(0), Op::ReturnInt],
        ),
        // 2: getLong()J -> StaticGetField(slot=1, NO_INIT_CLASS)
        synthetic_method(
            cls0,
            b"getLong",
            b"()J",
            true,
            0x0001,
            vec![],
            ReturnType::Long,
            2,
            0,
            vec![Op::GetStatic(1), Op::ReturnLong],
        ),
        // 3: getRef()Ljava/lang/Object; -> StaticGetField(slot=2, NO_INIT_CLASS)
        synthetic_method(
            cls0,
            b"getRef",
            b"()Ljava/lang/Object;",
            true,
            0x0001,
            vec![],
            ReturnType::Reference(ClassId::Object),
            1,
            0,
            vec![Op::GetStatic(2), Op::ReturnReference],
        ),
        // 4: getLazy()I -> StaticGetField(slot=3, owner_class=1) (cross-class <clinit>)
        synthetic_method(
            cls0,
            b"getLazy",
            b"()I",
            true,
            0x0001,
            vec![],
            ReturnType::Int,
            1,
            0,
            vec![Op::GetStatic(3), Op::ReturnInt],
        ),
        // 5: getConst()I -> StaticConstInt(13)
        synthetic_method(
            cls0,
            b"getConst",
            b"()I",
            true,
            0x0001,
            vec![],
            ReturnType::Int,
            1,
            0,
            vec![Op::Push(13), Op::ReturnInt],
        ),
        // 6: main()I -> initializes slots 0..2, calls all static leaves including lazy <clinit>
        synthetic_method(
            cls0,
            b"main",
            b"()I",
            true,
            0x0001,
            vec![],
            ReturnType::Int,
            4,
            1,
            vec![
                Op::Push(10),
                Op::PutStatic(0),
                Op::PushLong(100),
                Op::PutStatic(1),
                Op::PushNull,
                Op::PutStatic(2),
                // getInt() + (int)getLong() + (getRef() == null ? 5 : 0) + getLazy() + getLazy() + getConst()
                // = 10 + 100 + 5 + 77 + 77 + 13 = 282
                Op::Call(1),
                Op::Call(2),
                Op::LongToInt,
                Op::Add,
                Op::Call(3),
                Op::NullBranch(true, 14),
                Op::Push(0),
                Op::Goto(15),
                Op::Push(5),
                Op::Add,
                Op::Call(4),
                Op::Add,
                Op::Call(4),
                Op::Add,
                Op::Call(5),
                Op::Add,
                Op::ReturnInt,
            ],
        ),
        // 7: idle()I (second entry required by SchedulerMachine)
        synthetic_method(
            cls0,
            b"idle",
            b"()I",
            true,
            0x0001,
            vec![],
            ReturnType::Int,
            1,
            0,
            vec![Op::Push(0), Op::ReturnInt],
        ),
    ];

    let program = IntProgram {
        methods,
        entry: 6,
        entries: vec![6, 7],
        fields,
        call_sites: Vec::new(),
        class_environment: env,
        string_literals: Vec::new(),
    };

    let compiled = reg_ir::compile_program(&program);
    assert!(matches!(
        compiled[1].leaf,
        reg_ir::LeafPattern::StaticGetField { slot: 0, .. }
    ));
    assert!(matches!(
        compiled[2].leaf,
        reg_ir::LeafPattern::StaticGetField { slot: 1, .. }
    ));
    assert!(matches!(
        compiled[3].leaf,
        reg_ir::LeafPattern::StaticGetField { slot: 2, .. }
    ));
    assert_eq!(
        compiled[4].leaf,
        reg_ir::LeafPattern::StaticGetField {
            slot: 3,
            owner_class: 1
        }
    );
    assert_eq!(compiled[5].leaf, reg_ir::LeafPattern::StaticConstInt(13));

    for budget in [1, 2, 3, 4, 5, 7, 100] {
        assert_scheduler_lockstep(&program, budget, 0, 282, "static_get_field_and_const");
    }
}

#[test]
fn non_leaf_static_chain_and_unboxed_returns_including_sync_instance_preserve_parity() {
    let cls = ClassId::User(0);
    let mut env = ClassEnvironment::test_environment();
    env.users[0].instance_field_count = 1;

    let call_sites = vec![CallSiteProgram {
        kind: CallKind::Virtual,
        owner: cls,
        name: b"syncBump".to_vec(),
        descriptor: b"(J)J".to_vec(),
        parameters: vec![ValueType::Long],
        return_type: ReturnType::Long,
        targets: vec![(cls, 4)],
        monomorphic_target: Some(4),
    }];

    let methods = vec![
        // 0: static void noop(int a) { if (a == 0) return; return; } (non-leaf ReturnVoid)
        synthetic_method(
            cls,
            b"noop",
            b"(I)V",
            true,
            0x0001,
            vec![ValueType::Int],
            ReturnType::Void,
            1,
            1,
            vec![
                Op::LoadInt(0),
                Op::ZeroBranch(Comparison::Equal, 3),
                Op::ReturnVoid,
                Op::ReturnVoid,
            ],
        ),
        // 1: static long addWide(long a, int b) { noop(b); return a + (long)b; } (non-leaf ReturnWide)
        synthetic_method(
            cls,
            b"addWide",
            b"(JI)J",
            true,
            0x0001,
            vec![ValueType::Long, ValueType::Int],
            ReturnType::Long,
            4,
            3,
            vec![
                Op::LoadInt(2),
                Op::Call(0),
                Op::LoadLong(0),
                Op::LoadInt(2),
                Op::IntToLong,
                Op::AddLong,
                Op::ReturnLong,
            ],
        ),
        // 2: static int fibStep(int n) { return (int)addWide((long)n, n + 1); } (non-leaf ReturnWord)
        synthetic_method(
            cls,
            b"fibStep",
            b"(I)I",
            true,
            0x0001,
            vec![ValueType::Int],
            ReturnType::Int,
            4,
            1,
            vec![
                Op::LoadInt(0),
                Op::IntToLong,
                Op::LoadInt(0),
                Op::Push(1),
                Op::Add,
                Op::Call(1),
                Op::LongToInt,
                Op::ReturnInt,
            ],
        ),
        // 3: static Object echoRef(Object o) { if (o == null) return null; return o; } (ReturnWord ref/null)
        synthetic_method(
            cls,
            b"echoRef",
            b"(Ljava/lang/Object;)Ljava/lang/Object;",
            true,
            0x0001,
            vec![ValueType::Reference(ClassId::Object)],
            ReturnType::Reference(ClassId::Object),
            1,
            1,
            vec![
                Op::LoadReference(0),
                Op::NullBranch(true, 4),
                Op::LoadReference(0),
                Op::ReturnReference,
                Op::PushNull,
                Op::ReturnReference,
            ],
        ),
        // 4: synchronized long syncBump(long x) { return addWide(x, 7); } (SyncInstance ReturnWide)
        synthetic_method(
            cls,
            b"syncBump",
            b"(J)J",
            false,
            0x0021, // ACC_PUBLIC | ACC_SYNCHRONIZED
            vec![ValueType::Long],
            ReturnType::Long,
            4,
            3,
            vec![Op::LoadLong(1), Op::Push(7), Op::Call(1), Op::ReturnLong],
        ),
        // 5: main()I
        synthetic_method(
            cls,
            b"main",
            b"()I",
            true,
            0x0001,
            vec![],
            ReturnType::Int,
            4,
            2,
            vec![
                Op::AllocateObject(cls),
                Op::Duplicate,
                Op::Call(7), // cls.<init>()V -> completes construction
                Op::StoreReference(0),
                // fibStep(20) = 20 + 21 = 41
                Op::Push(20),
                Op::Call(2),
                Op::StoreInt(1),
                // echoRef(null) == null ? +1 : 0
                Op::PushNull,
                Op::Call(3),
                Op::NullBranch(true, 12),
                Op::Push(0),
                Op::Goto(13),
                Op::Push(1),
                Op::LoadInt(1),
                Op::Add,
                Op::StoreInt(1),
                // echoRef(obj).syncBump(100L) = 107 -> total = 41 + 1 + 107 = 149
                Op::LoadReference(0),
                Op::Call(3),
                Op::PushLong(100),
                Op::CallInstance(0),
                Op::LongToInt,
                Op::LoadInt(1),
                Op::Add,
                Op::ReturnInt,
            ],
        ),
        // 6: idle()I (second entry required by SchedulerMachine)
        synthetic_method(
            cls,
            b"idle",
            b"()I",
            true,
            0x0001,
            vec![],
            ReturnType::Int,
            1,
            0,
            vec![Op::Push(0), Op::ReturnInt],
        ),
        // 7: cls.<init>()V -> calls super Object.<init>()V
        MethodProgram {
            constructor: true,
            ..synthetic_method(
                cls,
                b"<init>",
                b"()V",
                false,
                0x0001,
                vec![],
                ReturnType::Void,
                1,
                1,
                vec![Op::LoadReference(0), Op::Call(8), Op::ReturnVoid],
            )
        },
        // 8: Object.<init>()V
        MethodProgram {
            constructor: true,
            ..synthetic_method(
                ClassId::Object,
                b"<init>",
                b"()V",
                false,
                0x0001,
                vec![],
                ReturnType::Void,
                0,
                1,
                vec![Op::ReturnVoid],
            )
        },
    ];

    let program = IntProgram {
        methods,
        entry: 5,
        entries: vec![5, 6],
        fields: Vec::new(),
        call_sites,
        class_environment: env,
        string_literals: Vec::new(),
    };

    let compiled = reg_ir::compile_program(&program);
    assert_eq!(compiled[0].leaf, reg_ir::LeafPattern::None);
    assert_eq!(compiled[1].leaf, reg_ir::LeafPattern::None);
    assert_eq!(compiled[2].leaf, reg_ir::LeafPattern::None);
    assert_eq!(compiled[3].leaf, reg_ir::LeafPattern::None);
    assert_eq!(
        compiled[4].return_kind,
        reg_ir::FastReturnKind::SyncInstance
    );

    for budget in [1, 2, 3, 5, 11, 100] {
        assert_scheduler_lockstep(&program, budget, 0, 149, "non_leaf_static_and_sync");
    }
}
