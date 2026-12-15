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
        assert_eq!(
            hot.priority_skips, slow.priority_skips,
            "{label}: priority_skips diverged at slice {slice}"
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

#[test]
fn narrow_field_stores_and_lzss_array_superinstructions_preserve_parity() {
    let mut env = ClassEnvironment::test_environment();
    let mk_field = |slot, name: &[u8], desc: &[u8], value_type| FieldProgram {
        owner: ClassId::User(0),
        name: name.to_vec(),
        descriptor: desc.to_vec(),
        value_type,
        constant_value: None,
        access_flags: 0x0009,
        is_static: true,
        slot,
    };
    let fields = vec![
        mk_field(0, b"flag", b"Z", ValueType::Int),
        mk_field(1, b"byteVal", b"B", ValueType::Int),
        mk_field(2, b"charVal", b"C", ValueType::Int),
        mk_field(3, b"shortVal", b"S", ValueType::Int),
        mk_field(4, b"buf", b"[B", ValueType::Reference(ClassId::ByteArray)),
        FieldProgram {
            owner: ClassId::User(0),
            name: b"instFlag".to_vec(),
            descriptor: b"Z".to_vec(),
            value_type: ValueType::Int,
            constant_value: None,
            access_flags: 0x0001,
            is_static: false,
            slot: 0,
        },
    ];
    let ops = vec![
        // Narrow static writes: Z(3->1), B(255->-1), C(-1->65535), S(40000->-25536).
        Op::Push(3),
        Op::PutStatic(0),
        Op::Push(255),
        Op::PutStatic(1),
        Op::Push(-1),
        Op::PutStatic(2),
        Op::Push(40_000),
        Op::PutStatic(3),
        // Allocate byte[2] = {-1, 42} into local 0 and static buf (slot 4).
        Op::Push(2),
        Op::NewArray(ArrayKind::Byte),
        Op::StoreReference(0),
        Op::LoadReference(0),
        Op::PutStatic(4),
        Op::LoadReference(0),
        Op::Push(0),
        Op::Push(-1),
        Op::ArrayStore(ArrayKind::Byte),
        Op::LoadReference(0),
        Op::Push(1),
        Op::Push(42),
        Op::ArrayStore(ArrayKind::Byte),
        Op::Push(0),
        Op::StoreInt(1),
        Op::Push(1),
        Op::StoreInt(2),
        // LoadRefLoadIntALoadUByte (local 0[local 1] & 0xff -> 255)
        Op::LoadReference(0),
        Op::LoadInt(1),
        Op::ArrayLoad(ArrayKind::Byte),
        Op::Push(0xff),
        Op::And,
        // LoadRefLoadIntALoadByte (local 0[local 2] -> 42)
        Op::LoadReference(0),
        Op::LoadInt(2),
        Op::ArrayLoad(ArrayKind::Byte),
        Op::Add,
        // GetStaticALoadUByte (buf[local 1] & 0xff -> 255)
        Op::GetStatic(4),
        Op::LoadInt(1),
        Op::ArrayLoad(ArrayKind::Byte),
        Op::Push(0xff),
        Op::And,
        Op::Add,
        // GetStaticALoadByte (buf[local 2] -> 42)
        Op::GetStatic(4),
        Op::LoadInt(2),
        Op::ArrayLoad(ArrayKind::Byte),
        Op::Add,
        // Add normalized statics: 1 + (-1) + 65535 + (-25536) = 39999; total = 40593.
        Op::GetStatic(0),
        Op::Add,
        Op::GetStatic(1),
        Op::Add,
        Op::GetStatic(2),
        Op::Add,
        Op::GetStatic(3),
        Op::Add,
        Op::ReturnInt,
    ];
    let method = MethodProgram {
        code_len: ops.len(),
        instructions: ops
            .into_iter()
            .enumerate()
            .map(|(pc, op)| Instruction { pc, op })
            .collect(),
        max_stack: 4,
        max_locals: 3,
        parameters: Vec::new(),
        return_type: ReturnType::Int,
        owner: ClassId::User(0),
        access_flags: 0x0009,
        is_static: true,
        constructor: false,
        name: b"entry".to_vec(),
        descriptor: b"()I".to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    };
    let inst_setter = MethodProgram {
        code_len: 4,
        instructions: [
            Op::LoadReference(0),
            Op::Push(5),
            Op::PutField(5, ClassId::User(0)),
            Op::ReturnVoid,
        ]
        .into_iter()
        .enumerate()
        .map(|(pc, op)| Instruction { pc, op })
        .collect(),
        max_stack: 2,
        max_locals: 1,
        parameters: Vec::new(),
        return_type: ReturnType::Void,
        owner: ClassId::User(0),
        access_flags: 0x0001,
        is_static: false,
        constructor: false,
        name: b"setFlag".to_vec(),
        descriptor: b"()V".to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    };
    env.users[0].declared_fields = (0..fields.len()).collect();
    env.users[0].instance_field_count = 1;
    env.users[0].instance_layout = vec![5];
    let program = IntProgram {
        methods: vec![method, inst_setter],
        entry: 0,
        entries: vec![0],
        fields,
        call_sites: Vec::new(),
        class_environment: env,
        string_literals: Vec::new(),
    };
    let hot_methods = reg_ir::compile_program(&program);
    assert!(hot_methods[1]
        .reg
        .as_ref()
        .unwrap()
        .ops
        .iter()
        .any(|op| matches!(
            op,
            reg_ir::RegOp::PutFieldPrim {
                narrow: reg_ir::StoreNarrow::Bool,
                ..
            }
        )));
    let compiled = hot_methods[0].reg.as_ref().unwrap().ops.as_ref();
    assert!(compiled
        .iter()
        .any(|op| matches!(op, reg_ir::RegOp::ALoadUByte { arr: 0, idx: 1, .. })));
    assert!(compiled
        .iter()
        .any(|op| matches!(op, reg_ir::RegOp::ALoadByte { arr: 0, idx: 2, .. })));
    assert!(compiled.windows(2).any(|w| matches!(
        w,
        [
            reg_ir::RegOp::GetStatic { dst, slot: 4, .. },
            reg_ir::RegOp::ALoadUByte { arr, idx: 1, .. }
        ] if arr == dst
    )));
    assert!(compiled.windows(2).any(|w| matches!(
        w,
        [
            reg_ir::RegOp::GetStatic { dst, slot: 4, .. },
            reg_ir::RegOp::ALoadByte { arr, idx: 2, .. }
        ] if arr == dst
    )));
    assert!(compiled.iter().any(|op| matches!(
        op,
        reg_ir::RegOp::PutStatic {
            narrow: reg_ir::StoreNarrow::Short,
            ..
        }
    )));

    for budget in [1usize, 2, 3, 5, 7, 100] {
        let mut fast = IntMachine::new(program.clone());
        let mut slow = IntMachine::new(program.clone());
        loop {
            let mut ran = 0;
            while ran < budget && fast.outcome == MachineOutcome::Running {
                let frame = fast.frames.last().unwrap();
                let burst = if fast.incomplete_clean
                    && fast.objects.len() < fast.heap_limits.object_records
                    && fast.can_enter_hot_burst(frame)
                {
                    fast.run_hot_burst(budget - ran, 0, None)
                } else {
                    0
                };
                if burst > 0 {
                    ran += burst;
                } else {
                    fast.step();
                    ran += 1;
                }
            }
            for _ in 0..ran {
                slow.step();
            }
            assert_eq!(fast.frames, slow.frames, "budget {budget}");
            assert_eq!(fast.static_fields, slow.static_fields, "budget {budget}");
            assert_eq!(fast.objects, slow.objects, "budget {budget}");
            assert_eq!(fast.outcome, slow.outcome, "budget {budget}");
            if fast.outcome != MachineOutcome::Running {
                assert_eq!(fast.outcome, MachineOutcome::Returned(40_593));
                break;
            }
        }
    }
}

#[test]
fn data_input_and_byte_array_input_stream_match_slow_interpreter_every_slice() {
    let proof = include_bytes!("../../../../tests/fixtures/compiled/BinaryInputProof.class");
    let program = IntProgram::prepare_scheduler_bundle_from_bytes(
        &[proof],
        &[
            (b"BinaryInputProof", b"answer", b"()I"),
            (b"BinaryInputProof", b"observer", b"()I"),
        ],
    )
    .unwrap();
    let compiled = reg_ir::compile_program(&program);
    assert!(
        compiled
            .iter()
            .any(|m| matches!(m.leaf, reg_ir::LeafPattern::SyncByteStreamRead { .. })),
        "ByteArrayInputStream.read() must match SyncByteStreamRead leaf pattern"
    );
    let vm = assert_slice_parity(program, 7, "BinaryInputProof");
    assert_eq!(
        vm.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(42))
    );
    assert_eq!(
        vm.thread_terminal_outcome(2),
        Some(SchedulerTerminalOutcome::Returned(17))
    );
}

#[test]
fn package_input_skip_fast_clamps_negative_and_past_eof() {
    let mut state = crate::execution::cldc::package_input::State::from_restored(
        "skip.bin".to_owned(),
        4,
        0,
        0,
        std::sync::Arc::new(vec![1, 2, 3, 4]),
    )
    .expect("valid state");
    assert_eq!(state.skip_fast(-5), Some(0));
    assert_eq!(state.skip_fast(2), Some(2));
    assert_eq!(state.read_byte_fast(), Some(3));
    assert_eq!(state.skip_fast(99), Some(1));
    assert_eq!(state.read_byte_fast(), Some(-1));
    assert_eq!(state.skip_fast(10), Some(0));
}

struct NonZeroTime;

impl SessionServiceHandler for NonZeroTime {
    fn now_nanos(&self) -> u64 {
        1_234_567_000_000
    }

    fn current_time_millis(&self) -> Option<i64> {
        Some(1_234_567)
    }

    fn call(
        &mut self,
        _: SessionService,
        _: [i32; 3],
    ) -> Result<SessionCallOutcome, ExecutionError> {
        Err(ExecutionError::SessionServiceUnavailable)
    }
}

#[test]
fn promoted_hot_ops_static_clinit_long_short_char_and_time_preserve_parity() {
    let mut env = ClassEnvironment::test_environment();
    let mut holder = env.users[0].clone();
    holder.id = ClassId::User(1);
    holder.name = b"LazyHolder".to_vec();
    env.users[0].declared_fields = vec![2];
    holder.declared_fields = vec![0, 1];
    env.users.push(holder);
    env.by_name.insert(b"LazyHolder".to_vec(), ClassId::User(1));
    env.guest_class_count = 2;
    env.initializers.insert(ClassId::User(1), 1);

    let fields = vec![
        FieldProgram {
            owner: ClassId::User(1),
            name: b"seed".to_vec(),
            descriptor: b"J".to_vec(),
            value_type: ValueType::Long,
            constant_value: None,
            access_flags: 0x0009,
            is_static: true,
            slot: 0,
        },
        FieldProgram {
            owner: ClassId::User(1),
            name: b"acc".to_vec(),
            descriptor: b"J".to_vec(),
            value_type: ValueType::Long,
            constant_value: None,
            access_flags: 0x0009,
            is_static: true,
            slot: 1,
        },
        FieldProgram {
            owner: ClassId::User(0),
            name: b"narrowShort".to_vec(),
            descriptor: b"S".to_vec(),
            value_type: ValueType::Int,
            constant_value: None,
            access_flags: 0x0009,
            is_static: true,
            slot: 2,
        },
    ];

    let mk_method = |owner, name: &[u8], desc: &[u8], ret, max_stack, max_locals, ops: Vec<Op>| {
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
            return_type: ret,
            owner,
            access_flags: 0x0009,
            is_static: true,
            constructor: false,
            name: name.to_vec(),
            descriptor: desc.to_vec(),
            exception_handlers: Vec::new(),
            native_hook: None,
            switches: Vec::new(),
        }
    };

    let clinit = mk_method(
        ClassId::User(1),
        b"<clinit>",
        b"()V",
        ReturnType::Void,
        2,
        0,
        vec![
            Op::PushLong(0x0000_0010_0000_0123),
            Op::PutStatic(0),
            Op::ReturnVoid,
        ],
    );

    // Locals: 0=short[], 1=char[], 2..3=long tmp, 4=shift amt (int), 5..6=long acc2.
    let main_ops = vec![
        // Allocate short[2] and char[2] before <clinit> bailout.
        Op::Push(2),
        Op::NewArray(ArrayKind::Short),
        Op::StoreReference(0),
        Op::Push(2),
        Op::NewArray(ArrayKind::Char),
        Op::StoreReference(1),
        Op::Push(4),
        Op::StoreInt(4),
        // First GetStatic on LazyHolder triggers <clinit> bailout.
        Op::GetStatic(0),
        Op::StoreLong(2),
        // Post-<clinit> hot burst: GetStatic, CurrentTimeMillis, PutStatic (wide + narrow),
        // LoadConstL, MoveWide, Long ALU/shift/cmp, I2L/L2I, short[] and char[].
        Op::GetStatic(0),
        Op::CurrentTimeMillis,
        Op::AddLong,
        Op::PutStatic(1),
        Op::GetStatic(1),
        Op::PushLong(0x0000_0005_5AA1_2345),
        Op::XorLong,
        Op::LoadLong(2),
        Op::SubtractLong,
        Op::NegateLong,
        Op::Push(5),
        Op::ShiftLeftLong,
        Op::LoadInt(4),
        Op::ShiftRightLong,
        Op::Push(3),
        Op::UnsignedShiftRightLong,
        Op::PushLong(97),
        Op::DivideLong,
        Op::PushLong(13),
        Op::RemainderLong,
        Op::StoreLong(5),
        Op::LoadLong(5),
        Op::LoadLong(2),
        Op::CompareLong,
        Op::IntToLong,
        Op::LoadLong(5),
        Op::AddLong,
        Op::LongToInt,
        // Narrow PutStatic / GetStatic (40000 as i16 == -25536).
        Op::Push(40_000),
        Op::PutStatic(2),
        Op::GetStatic(2),
        Op::Add,
        // short[] store/load (sign extension) & char[] store/load (zero extension).
        Op::LoadReference(0),
        Op::Push(0),
        Op::Push(-12_345),
        Op::ArrayStore(ArrayKind::Short),
        Op::LoadReference(0),
        Op::Push(1),
        Op::Push(40_000),
        Op::ArrayStore(ArrayKind::Short),
        Op::LoadReference(1),
        Op::Push(0),
        Op::Push(0xFFFF),
        Op::ArrayStore(ArrayKind::Char),
        Op::LoadReference(1),
        Op::Push(1),
        Op::Push(0x1234),
        Op::ArrayStore(ArrayKind::Char),
        Op::LoadReference(0),
        Op::Push(0),
        Op::ArrayLoad(ArrayKind::Short),
        Op::Add,
        Op::LoadReference(0),
        Op::Push(1),
        Op::ArrayLoad(ArrayKind::Short),
        Op::Add,
        Op::LoadReference(1),
        Op::Push(0),
        Op::ArrayLoad(ArrayKind::Char),
        Op::Add,
        Op::LoadReference(1),
        Op::Push(1),
        Op::ArrayLoad(ArrayKind::Char),
        Op::Add,
        Op::ReturnInt,
    ];
    let main = mk_method(
        ClassId::User(0),
        b"entry",
        b"()I",
        ReturnType::Int,
        6,
        7,
        main_ops,
    );

    let idle = mk_method(
        ClassId::User(0),
        b"idle",
        b"()I",
        ReturnType::Int,
        1,
        0,
        vec![Op::Push(99), Op::ReturnInt],
    );

    let program = IntProgram {
        methods: vec![main, clinit, idle],
        entry: 0,
        entries: vec![0, 2],
        fields,
        call_sites: Vec::new(),
        class_environment: env,
        string_literals: Vec::new(),
    };

    let compiled = reg_ir::compile_program(&program);
    let reg = compiled[0]
        .reg
        .as_ref()
        .expect("main must compile to RegIR");
    let ops = reg.ops.as_ref();
    assert!(ops
        .iter()
        .any(|o| matches!(o, reg_ir::RegOp::GetStatic { .. })));
    assert!(ops
        .iter()
        .any(|o| matches!(o, reg_ir::RegOp::PutStatic { .. })));
    assert!(ops
        .iter()
        .any(|o| matches!(o, reg_ir::RegOp::CurrentTimeMillis { .. })));
    assert!(ops
        .iter()
        .any(|o| matches!(o, reg_ir::RegOp::LoadConstL { .. })));
    assert!(ops
        .iter()
        .any(|o| matches!(o, reg_ir::RegOp::MoveWide { .. })));
    assert!(ops
        .iter()
        .any(|o| matches!(o, reg_ir::RegOp::LongBin { .. })));
    assert!(ops
        .iter()
        .any(|o| matches!(o, reg_ir::RegOp::ShiftL { .. })));
    assert!(ops
        .iter()
        .any(|o| matches!(o, reg_ir::RegOp::ShiftLImm { .. })));
    assert!(ops.iter().any(|o| matches!(o, reg_ir::RegOp::I2L { .. })));
    assert!(ops.iter().any(|o| matches!(o, reg_ir::RegOp::L2I { .. })));
    assert!(ops.iter().any(|o| matches!(
        o,
        reg_ir::RegOp::ALoadOther {
            kind: reg_ir::ALoadKind::Short,
            ..
        }
    )));
    assert!(ops.iter().any(|o| matches!(
        o,
        reg_ir::RegOp::ALoadOther {
            kind: reg_ir::ALoadKind::Char,
            ..
        }
    )));
    assert!(ops.iter().any(|o| matches!(
        o,
        reg_ir::RegOp::AStoreOther {
            kind: reg_ir::AStoreKind::Short,
            ..
        }
    )));
    assert!(ops.iter().any(|o| matches!(
        o,
        reg_ir::RegOp::AStoreOther {
            kind: reg_ir::AStoreKind::Char,
            ..
        }
    )));

    // Compute expected result in Rust to verify observable value as well as hot/slow parity.
    let seed: i64 = 0x0000_0010_0000_0123;
    let acc = seed.wrapping_add(1_234_567);
    let x = ((acc ^ 0x0000_0005_5AA1_2345).wrapping_sub(seed)).wrapping_neg();
    let shifted = ((((x << 5) >> 4) as u64) >> 3) as i64;
    let rem = (shifted / 97) % 13;
    let cmp = match rem.cmp(&seed) {
        std::cmp::Ordering::Less => -1i64,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    };
    let expected = (cmp.wrapping_add(rem) as i32)
        .wrapping_add(40_000i32 as i16 as i32)
        .wrapping_add(-12_345)
        .wrapping_add(40_000i32 as i16 as i32)
        .wrapping_add(0xFFFF)
        .wrapping_add(0x1234);

    let mut hot = SchedulerMachine::new(program.clone()).unwrap();
    let mut slow = SchedulerMachine::new(program).unwrap();
    let mut last_stop = SchedulerRunStop::BudgetExhausted;
    for (slice, steps) in [1, 2, 3, 5, 7, 13, 31, 127, 1_009]
        .into_iter()
        .cycle()
        .take(512)
        .enumerate()
    {
        let hot_stop = hot.run_with_session(steps, &mut NonZeroTime);
        let slow_stop = slow.run_with(steps, |vm| vm.step_with_session(Some(&mut NonZeroTime)));
        assert_eq!(
            hot_stop, slow_stop,
            "promoted hot ops stop diverged at {slice}"
        );
        assert!(hot == slow, "promoted hot ops state diverged at {slice}");
        last_stop = hot_stop;
        if !matches!(hot_stop, SchedulerRunStop::BudgetExhausted) {
            break;
        }
    }
    assert_eq!(last_stop, SchedulerRunStop::Complete);
    assert_eq!(
        hot.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(expected))
    );
    assert_eq!(
        hot.thread_terminal_outcome(2),
        Some(SchedulerTerminalOutcome::Returned(99))
    );
}
