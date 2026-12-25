// SPDX-License-Identifier: MPL-2.0
//! Focused regression tests for S6d: 8-byte `RegOp` register IR, single-pass
//! symbolic-stack lowering, local-store/`iinc` aliasing flushes, budget-1 and
//! partial-weight bailout parity, trapping ops with live deferred locals,
//! `> 255` slot slow-interpreter fallback, and zero `unreachable!` in `reg_loop`.

use super::vm::unit_test_prelude::*;

const PARITY_CLASS: &[u8] = b"InterpreterParityProof";
const PARITY_FIXTURE: &[u8] =
    include_bytes!("../../../../tests/fixtures/compiled/InterpreterParityProof.class");

#[allow(clippy::too_many_arguments)]
fn synthetic_method(
    owner: ClassId,
    name: &[u8],
    descriptor: &[u8],
    is_static: bool,
    parameters: Vec<ValueType>,
    return_type: ReturnType,
    max_stack: usize,
    max_locals: usize,
    ops: Vec<Op>,
    exception_handlers: Vec<ExceptionHandlerProgram>,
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
        access_flags: 0x0001 | if is_static { 0x0008 } else { 0 },
        is_static,
        constructor: false,
        name: name.to_vec(),
        descriptor: descriptor.to_vec(),
        exception_handlers,
        native_hook: None,
        switches: Vec::new(),
    }
}

fn synthetic_program(methods: Vec<MethodProgram>, entry: usize) -> IntProgram {
    let mut env = ClassEnvironment::test_environment();
    env.users[0].methods = vec![];
    IntProgram {
        methods,
        entry,
        entries: vec![entry],
        fields: Vec::new(),
        call_sites: Vec::new(),
        class_environment: env,
        string_literals: Vec::new(),
    }
}

fn run_lockstep_with_budget(
    program: &IntProgram,
    budget: usize,
    expected_result: i32,
    max_iters: usize,
) -> usize {
    let mut fast = IntMachine::new(program.clone());
    let mut slow = IntMachine::new(program.clone());
    let mut total_hot_steps = 0usize;
    for _ in 0..max_iters {
        if fast.outcome != MachineOutcome::Running {
            break;
        }
        let frame = fast.frames.last().unwrap();
        let ran = if fast.incomplete_clean
            && fast.objects.len() < fast.heap_limits.object_records
            && fast.can_enter_hot_burst(frame)
        {
            fast.run_hot_burst(budget, 0, None)
        } else {
            0
        };
        if ran > 0 {
            total_hot_steps += ran;
            for _ in 0..ran {
                let _ = slow.step();
            }
        } else {
            assert_eq!(fast.step(), slow.step(), "budget={budget} slow fallback");
        }
        assert_eq!(fast, slow, "hot/slow state diverged at budget={budget}");
    }
    assert_eq!(fast.result(), Some(expected_result), "budget={budget}");
    assert_eq!(slow.result(), Some(expected_result), "budget={budget}");
    total_hot_steps
}

#[test]
fn reg_op_fits_in_8_bytes_and_reg_loop_has_zero_unreachable() {
    assert!(
        std::mem::size_of::<reg_ir::RegOp>() <= 8,
        "RegOp grew beyond 8 bytes: {} bytes",
        std::mem::size_of::<reg_ir::RegOp>()
    );
    let reg_loop_src = include_str!("../../src/execution/vm/interp/reg_loop.rs");
    assert!(
        !reg_loop_src.contains("unreachable!"),
        "reg_loop.rs must contain zero unreachable!() panics"
    );
    for (name, src) in [
        (
            "reg_ir/helpers.rs",
            include_str!("../../src/execution/vm/interp/reg_ir/helpers.rs"),
        ),
        (
            "reg_ir/ops_extra.rs",
            include_str!("../../src/execution/vm/interp/reg_ir/ops_extra.rs"),
        ),
        (
            "reg_ir/ops_misc.rs",
            include_str!("../../src/execution/vm/interp/reg_ir/ops_misc.rs"),
        ),
    ] {
        assert!(
            !src.contains("unreachable!"),
            "{name} must contain zero unreachable!() panics"
        );
    }
}

#[test]
fn symbolic_lowering_flushes_on_local_store_iinc_and_wide_aliasing() {
    let cls = ClassId::User(0);
    // 1. Int store aliasing: local1 = 10; iload 1; push 99; istore 1; iload 1; iadd -> 10 + 99 = 109
    // 2. Iinc aliasing: local2 = 10; iload 2; iinc 2, +5; iload 2; iadd -> 10 + 15 = 25
    // 3. Wide store aliasing: local4 = 100L; lload 4; push 7L; lstore 4; lload 4; ladd; l2i -> 107
    // Total = 109 + 25 + 107 = 241.
    let method = synthetic_method(
        cls,
        b"aliasing",
        b"()I",
        true,
        vec![],
        ReturnType::Int,
        6,
        6,
        vec![
            Op::Push(10),
            Op::StoreInt(1),
            Op::LoadInt(1),
            Op::Push(99),
            Op::StoreInt(1),
            Op::LoadInt(1),
            Op::Add,
            Op::StoreInt(0), // local 0 = 109
            Op::Push(10),
            Op::StoreInt(2),
            Op::LoadInt(2),
            Op::Increment(2, 5),
            Op::LoadInt(2),
            Op::Add,
            Op::LoadInt(0),
            Op::Add,
            Op::StoreInt(0), // local 0 = 134
            Op::PushLong(100),
            Op::StoreLong(4),
            Op::LoadLong(4),
            Op::PushLong(7),
            Op::StoreLong(4),
            Op::LoadLong(4),
            Op::AddLong,
            Op::LongToInt,
            Op::LoadInt(0),
            Op::Add,
            Op::ReturnInt,
        ],
        vec![],
    );
    let program = synthetic_program(vec![method], 0);
    let compiled = reg_ir::compile_program(&program);
    assert!(compiled[0].reg.is_some());
    for budget in [1, 2, 3, 4, 64] {
        let hot = run_lockstep_with_budget(&program, budget, 241, 256);
        assert!(hot > 0, "expected hot execution at budget={budget}");
    }
}

#[test]
fn budget_one_and_partial_weight_bailout_preserve_zero_mutation_and_hot_ops() {
    // Part A: real javac fixture verifies Divide, Remainder, Switch, and Call keep
    // step_weight == 1 and execute hot at budget == 1, while multi-budget bursts match slow.
    let program = IntProgram::prepare_class_bundle_from_bytes(
        &[PARITY_FIXTURE],
        PARITY_CLASS,
        b"numeric",
        b"()I",
    )
    .unwrap();
    let compiled = reg_ir::compile_program(&program);
    for method in compiled.iter() {
        if let Some(reg) = method.reg.as_ref() {
            for (op, &w) in reg.ops.iter().zip(reg.step_weights.iter()) {
                if matches!(
                    op,
                    reg_ir::RegOp::DivI { .. }
                        | reg_ir::RegOp::RemI { .. }
                        | reg_ir::RegOp::Switch { .. }
                        | reg_ir::RegOp::CallStatic { .. }
                        | reg_ir::RegOp::CallVirtual { .. }
                ) {
                    assert_eq!(w, 1, "budget-1 mandatory op {op:?} fused with weight {w}");
                }
            }
        }
    }
    for budget in [1, 2, 3, 5, 64] {
        let hot = run_lockstep_with_budget(&program, budget, 42, 4_000);
        assert!(hot > 0, "numeric fixture must run hot at budget={budget}");
    }

    // Part B: synthetic fused block checks that `budget < step_weight` bails out
    // cleanly with 0 steps AND zero mutations to `(vals, tags)`, `position`, or `sp`.
    let cls = ClassId::User(0);
    let fused = synthetic_method(
        cls,
        b"fused",
        b"()I",
        true,
        vec![],
        ReturnType::Int,
        4,
        3,
        vec![
            Op::Push(11),
            Op::StoreInt(0),
            Op::Push(29),
            Op::StoreInt(1),
            // Fused 4-step op: LoadInt(0); LoadInt(1); Add; StoreInt(2)
            Op::LoadInt(0),
            Op::LoadInt(1),
            Op::Add,
            Op::StoreInt(2),
            // Fused 3-step immediate op: LoadInt(2); Push(2); Add; StoreInt(2)
            Op::LoadInt(2),
            Op::Push(2),
            Op::Add,
            Op::StoreInt(2),
            Op::LoadInt(2),
            Op::ReturnInt,
        ],
        vec![],
    );
    let fused_prog = synthetic_program(vec![fused], 0);
    let fused_compiled = reg_ir::compile_program(&fused_prog);
    let reg = fused_compiled[0].reg.as_ref().unwrap();
    let fused_reg_pc = reg.pc_to_reg[4] as usize;
    assert_ne!(fused_reg_pc, u16::MAX as usize);
    let fused_weight = usize::from(reg.step_weights[fused_reg_pc]);
    assert!(
        fused_weight >= 3,
        "expected fused weight >= 3, got {fused_weight}"
    );

    let mut machine = IntMachine::new(fused_prog.clone());
    // Step to PC 4 (local 0 = 11, local 1 = 29, local 2 = Empty).
    while machine.frames[0].position < 4 {
        let _ = machine.step();
    }
    assert_eq!(machine.frames[0].position, 4);
    let frame_before = machine.frames[0];
    let vals_before = machine.thread_stack.vals.clone();
    let tags_before = machine.thread_stack.tags.clone();

    // Calling run_hot_burst with budget < fused_weight must execute 0 steps and mutate nothing.
    assert_eq!(machine.run_hot_burst(fused_weight - 1, 0, None), 0);
    assert_eq!(machine.frames[0], frame_before);
    assert_eq!(machine.thread_stack.vals, vals_before);
    assert_eq!(machine.thread_stack.tags, tags_before);

    // Calling with exact fused_weight succeeds hot and writes local 2 = 40.
    assert_eq!(machine.run_hot_burst(fused_weight, 0, None), fused_weight);
    assert_eq!(
        machine.thread_stack.local(&machine.frames[0], 2),
        Some(Value::Int(40))
    );

    for budget in [1, 2, 3, 4, 64] {
        run_lockstep_with_budget(&fused_prog, budget, 42, 128);
    }
}

#[test]
fn trapping_ops_with_live_deferred_locals_preserve_exact_pc_and_stack_depth() {
    let cls = ClassId::User(0);
    // Method exercises all 3 traps inside basic blocks while a deferred local (`LoadInt(0)`)
    // is live beneath the trapping operands, catching each exception via handler ranges
    // and asserting exact parity across budgets 1, 2, 3, and 64.
    let ops = vec![
        Op::Push(100),                // 0
        Op::StoreInt(0),              // 1: local 0 = 100 (live deferred local before every trap)
        Op::Push(2),                  // 2
        Op::NewArray(ArrayKind::Int), // 3
        Op::StoreReference(1),        // 4: local 1 = int[2]
        Op::Push(-1),                 // 5
        Op::StoreInt(2),              // 6: local 2 = -1 (OOB index)
        // Block 1: ArrayIndexOutOfBoundsException with live deferred local 0 on stack.
        Op::LoadInt(0),                // 7
        Op::LoadReference(1),          // 8
        Op::LoadInt(2),                // 9
        Op::ArrayLoad(ArrayKind::Int), // 10 -> traps AIOOBE at PC 10 with depth 3!
        Op::Add,                       // 11
        Op::ReturnInt,                 // 12
        // Handler 1 (PC 13): catches AIOOBE, adds 1000 to local 0.
        Op::Pop,               // 13
        Op::LoadInt(0),        // 14
        Op::Push(1000),        // 15
        Op::Add,               // 16
        Op::StoreInt(0),       // 17
        Op::PushNull,          // 18
        Op::StoreReference(1), // 19: local 1 = null
        // Block 2: NullPointerException on ArrayLoad with live deferred local 0 on stack.
        Op::LoadInt(0),                // 20
        Op::LoadReference(1),          // 21
        Op::LoadInt(2),                // 22
        Op::ArrayLoad(ArrayKind::Int), // 23 -> traps NPE at PC 23 with depth 3!
        Op::Add,                       // 24
        Op::ReturnInt,                 // 25
        // Handler 2 (PC 26): catches NPE, adds 200 to local 0.
        Op::Pop,         // 26
        Op::LoadInt(0),  // 27
        Op::Push(200),   // 28
        Op::Add,         // 29
        Op::StoreInt(0), // 30
        Op::Push(0),     // 31
        Op::StoreInt(2), // 32: local 2 = 0 (divisor)
        // Block 3: ArithmeticException on Divide with live deferred local 0 on stack.
        Op::LoadInt(0), // 33
        Op::LoadInt(0), // 34
        Op::LoadInt(2), // 35
        Op::Divide,     // 36 -> traps ArithmeticException at PC 36 with depth 3!
        Op::Add,        // 37
        Op::ReturnInt,  // 38
        // Handler 3 (PC 39): catches ArithmeticException, returns local 0 + 30 = 1330.
        Op::Pop,        // 39
        Op::LoadInt(0), // 40
        Op::Push(30),   // 41
        Op::Add,        // 42
        Op::ReturnInt,  // 43
    ];
    let handlers = vec![
        ExceptionHandlerProgram {
            start_pc: 7,
            end_pc: 13,
            handler_index: 13,
            catch_class: Some(ClassId::ArrayIndexOutOfBoundsException),
        },
        ExceptionHandlerProgram {
            start_pc: 20,
            end_pc: 26,
            handler_index: 26,
            catch_class: Some(ClassId::NullPointerException),
        },
        ExceptionHandlerProgram {
            start_pc: 33,
            end_pc: 39,
            handler_index: 39,
            catch_class: Some(ClassId::ArithmeticException),
        },
    ];
    let method = synthetic_method(
        cls,
        b"traps",
        b"()I",
        true,
        vec![],
        ReturnType::Int,
        4,
        3,
        ops,
        handlers,
    );
    let program = synthetic_program(vec![method], 0);
    for budget in [1, 2, 3, 64] {
        let hot = run_lockstep_with_budget(&program, budget, 1330, 512);
        assert!(
            hot > 0,
            "expected hot steps in trap test at budget={budget}"
        );
    }

    // Also verify uncaught ArithmeticException bails at exact PC 7 with all 3 live operands
    // materialized (including deferred local 0 beneath div) and records pc == 7 in its trace.
    let uncaught_method = synthetic_method(
        cls,
        b"uncaughtDiv",
        b"()I",
        true,
        vec![],
        ReturnType::Int,
        4,
        2,
        vec![
            Op::Push(77),    // 0
            Op::StoreInt(0), // 1
            Op::Push(0),     // 2
            Op::StoreInt(1), // 3
            Op::LoadInt(0),  // 4 (live deferred local beneath div)
            Op::LoadInt(0),  // 5
            Op::LoadInt(1),  // 6
            Op::Divide,      // 7 -> uncaught ArithmeticException
            Op::Add,         // 8
            Op::ReturnInt,   // 9
        ],
        vec![],
    );
    let uncaught_prog = synthetic_program(vec![uncaught_method], 0);
    // Single burst from PC 0 must stop right at trapping PC 7 with canonical depth 3.
    let mut probe = IntMachine::new(uncaught_prog.clone());
    let ran = probe.run_hot_burst(64, 0, None);
    assert_eq!(ran, 7);
    assert_eq!(probe.frames[0].position, 7, "exact trapping PC mismatch");
    assert_eq!(
        probe.frames[0].sp - probe.frames[0].stack_base,
        3,
        "exact stack depth mismatch at trapping PC"
    );
    assert_eq!(
        probe
            .thread_stack
            .decode_frame_stack(&probe.frames[0])
            .unwrap(),
        vec![Value::Int(77), Value::Int(77), Value::Int(0)]
    );

    for budget in [1, 2, 3, 64] {
        let mut fast = IntMachine::new(uncaught_prog.clone());
        let mut slow = IntMachine::new(uncaught_prog.clone());
        for _ in 0..64 {
            if fast.outcome != MachineOutcome::Running {
                break;
            }
            let frame = fast.frames.last().unwrap();
            let ran = if fast.can_enter_hot_burst(frame) {
                fast.run_hot_burst(budget, 0, None)
            } else {
                0
            };
            if ran > 0 {
                for _ in 0..ran {
                    let _ = slow.step();
                }
            } else {
                assert_eq!(fast.step(), slow.step());
            }
            assert_eq!(fast, slow, "uncaught trap diverged at budget={budget}");
        }
        let MachineOutcome::Uncaught(exc_id) = fast.outcome else {
            panic!("expected Uncaught, got {:?}", fast.outcome);
        };
        let trace = fast.throwable_trace(exc_id).unwrap();
        assert_eq!(trace.len(), 1);
        assert_eq!(trace[0].pc(), 7, "exact uncaught exception PC mismatch");
    }
}

#[test]
fn method_exceeding_255_slots_falls_back_to_slow_interpreter_with_full_parity() {
    let cls = ClassId::User(0);
    // Callee has max_locals(250) + max_stack(10) = 260 > 255 -> must compile to reg: None.
    let wide_callee = synthetic_method(
        cls,
        b"wideCallee",
        b"(I)I",
        true,
        vec![ValueType::Int],
        ReturnType::Int,
        10,
        250,
        vec![
            Op::LoadInt(0),
            Op::Push(100),
            Op::Add,
            Op::StoreInt(240),
            Op::LoadInt(240),
            Op::Push(5),
            Op::Add,
            Op::StoreInt(249),
            Op::LoadInt(0),
            Op::LoadInt(240),
            Op::Add,
            Op::LoadInt(249),
            Op::Add,
            Op::ReturnInt, // x + (x+100) + (x+105) = 3x + 205
        ],
        vec![],
    );
    // Hot caller fits comfortably in <= 255 slots and calls wide_callee via CallStatic.
    let caller = synthetic_method(
        cls,
        b"caller",
        b"()I",
        true,
        vec![],
        ReturnType::Int,
        4,
        3,
        vec![
            Op::Push(10),
            Op::StoreInt(0),
            Op::LoadInt(0),
            Op::Call(1), // wideCallee(10) -> 235
            Op::StoreInt(1),
            Op::LoadInt(1),
            Op::LoadInt(0),
            Op::Add, // 245
            Op::ReturnInt,
        ],
        vec![],
    );
    let program = synthetic_program(vec![caller, wide_callee], 0);
    let compiled = reg_ir::compile_program(&program);
    assert!(
        compiled[0].reg.is_some(),
        "hot caller must compile to RegMethod"
    );
    assert!(
        compiled[1].reg.is_none(),
        "method with > 255 slots must decline RegMethod and stay on interpreter.rs"
    );
    for budget in [1, 2, 3, 64] {
        let hot = run_lockstep_with_budget(&program, budget, 245, 256);
        assert!(hot > 0, "hot caller should execute hot at budget={budget}");
    }
}

#[test]
fn f32_fast_path_load_bin_unary_lockstep_parity() {
    let cls = ClassId::User(0);
    let method = synthetic_method(
        cls,
        b"floatFastPath",
        b"()I",
        true,
        vec![],
        ReturnType::Int,
        6,
        4,
        vec![
            // a = 1.5f + 2.5f = 4.0f; b = (4.0f * 3.0f - 2.0f) / 2.0f = 5.0f; c = 5.0f % 3.0f = 2.0f
            Op::PushFloat(1.5f32.to_bits()),
            Op::PushFloat(2.5f32.to_bits()),
            Op::AddFloat,
            Op::PushFloat(3.0f32.to_bits()),
            Op::MultiplyFloat,
            Op::PushFloat(2.0f32.to_bits()),
            Op::SubtractFloat,
            Op::PushFloat(2.0f32.to_bits()),
            Op::DivideFloat,
            Op::PushFloat(3.0f32.to_bits()),
            Op::RemainderFloat,
            Op::NegateFloat,   // -2.0f
            Op::FloatToDouble, // -2.0d
            Op::DoubleToFloat, // -2.0f
            Op::FloatToLong,   // -2L
            Op::LongToFloat,   // -2.0f
            Op::Push(10),      // 10
            Op::IntToFloat,    // 10.0f
            Op::AddFloat,      // 8.0f
            Op::StoreFloat(0), // local 0 = 8.0f
            Op::LoadFloat(0),
            Op::FloatToInt, // 8
            // fcmpl(8.0f, NaN) == -1, fcmpg(8.0f, NaN) == +1, fcmpl(8.0f, 3.0f) == +1
            Op::LoadFloat(0),
            Op::PushFloat(f32::NAN.to_bits()),
            Op::CompareFloat { nan_result: -1 }, // -1
            Op::Add,                             // 7
            Op::LoadFloat(0),
            Op::PushFloat(f32::NAN.to_bits()),
            Op::CompareFloat { nan_result: 1 }, // +1
            Op::Add,                            // 8
            Op::LoadFloat(0),
            Op::PushFloat(3.0f32.to_bits()),
            Op::CompareFloat { nan_result: -1 }, // +1
            Op::Add,                             // 9
            Op::ReturnInt,
        ],
        vec![],
    );
    let program = synthetic_program(vec![method], 0);
    let compiled = reg_ir::compile_program(&program);
    let reg = compiled[0]
        .reg
        .as_ref()
        .expect("method must compile to RegMethod");
    assert!(reg
        .ops
        .iter()
        .any(|o| matches!(o, reg_ir::RegOp::LoadConstF32 { .. })));
    assert!(reg
        .ops
        .iter()
        .any(|o| matches!(o, reg_ir::RegOp::FloatBin { .. })));
    assert!(reg
        .ops
        .iter()
        .any(|o| matches!(o, reg_ir::RegOp::FloatUnary { .. })));

    for budget in [1, 2, 3, 64] {
        let hot = run_lockstep_with_budget(&program, budget, 9, 256);
        assert!(
            hot >= 30,
            "expected f32 ops to run in hot loop at budget={budget}, got {hot}"
        );
    }
}

#[test]
fn interface_assignability_parity_on_return_putstatic_and_invokestatic() {
    let (foo, iface) = (ClassId::User(0), ClassId::User(1));
    let make_env = || {
        let mut env = ClassEnvironment::test_environment();
        env.users[0].methods = vec![];
        env.users.push(ClassInfo {
            id: iface,
            name: b"TestIface".to_vec(),
            access_flags: 0x0601,
            superclass: Some(ClassId::Object),
            interfaces: Vec::new(),
            is_interface: true,
            is_abstract: true,
            profile_backed_fields: false,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            ref_slots: Box::default(),
            declared_fields: Vec::new(),
            methods: Vec::new(),
        });
        env.by_name.insert(b"TestIface".to_vec(), iface);
        env
    };
    let m = |name, desc, params, ret, ops| {
        synthetic_method(foo, name, desc, true, params, ret, 2, 1, ops, vec![])
    };
    let cases = vec![
        (
            vec![
                m(
                    b"callRet",
                    b"()I",
                    vec![],
                    ReturnType::Int,
                    vec![Op::Call(1), Op::Pop, Op::Push(1), Op::ReturnInt],
                ),
                m(
                    b"retI",
                    b"()LTestIface;",
                    vec![],
                    ReturnType::Reference(iface),
                    vec![Op::LoadReference(0), Op::ReturnReference],
                ),
            ],
            vec![],
        ),
        (
            vec![m(
                b"putI",
                b"()I",
                vec![],
                ReturnType::Int,
                vec![
                    Op::LoadReference(0),
                    Op::PutStatic(0),
                    Op::Push(1),
                    Op::ReturnInt,
                ],
            )],
            vec![FieldProgram {
                owner: foo,
                name: b"s".to_vec(),
                descriptor: b"LTestIface;".to_vec(),
                value_type: ValueType::Reference(iface),
                constant_value: None,
                access_flags: 0x0009,
                is_static: true,
                slot: 0,
            }],
        ),
        (
            vec![
                m(
                    b"callTake",
                    b"()I",
                    vec![],
                    ReturnType::Int,
                    vec![Op::LoadReference(0), Op::Call(1), Op::ReturnInt],
                ),
                m(
                    b"takeI",
                    b"(LTestIface;)I",
                    vec![ValueType::Reference(iface)],
                    ReturnType::Int,
                    vec![Op::Push(7), Op::ReturnInt],
                ),
            ],
            vec![],
        ),
    ];

    for (idx, (methods, fields)) in cases.into_iter().enumerate() {
        let program = IntProgram {
            methods,
            entry: 0,
            entries: vec![0],
            fields,
            call_sites: Vec::new(),
            class_environment: make_env(),
            string_literals: Vec::new(),
        };
        let (mut fast, mut slow) = (IntMachine::new(program.clone()), IntMachine::new(program));
        for vm in [&mut fast, &mut slow] {
            let obj = vm.allocate_object(foo).unwrap();
            heap_object_mut(&mut vm.objects, obj)
                .unwrap()
                .construction_complete = true;
            vm.incomplete_clean = true;
            vm.incomplete_scan_from = vm.next_object_id;
            vm.thread_stack
                .store_local(&vm.frames[0], 0, Value::Object(obj))
                .unwrap();
            if idx == 0 {
                let base = vm.frames[0].sp;
                vm.frames.push(IntFrame {
                    method: 1,
                    position: 0,
                    call_site_pc: Some(0),
                    invocation_receiver: None,
                    constructor_super_initialized: false,
                    base_slot: base,
                    stack_base: base + 1,
                    sp: base + 1,
                });
                vm.thread_stack.ensure_len(base + 3).unwrap();
                vm.thread_stack
                    .write_slot(base, Value::Object(obj))
                    .unwrap();
            }
        }
        let run = |vm: &mut IntMachine, hot: bool| {
            for _ in 0..16 {
                let frame = vm.frames.last().unwrap();
                if hot && vm.can_enter_hot_burst(frame) && vm.run_hot_burst(8, 0, None) > 0 {
                    continue;
                }
                match vm.step() {
                    Step::Failed(e) => return Some(e),
                    _ if vm.outcome == MachineOutcome::Running => {}
                    _ => return None,
                }
            }
            None
        };
        assert_eq!(
            run(&mut fast, true),
            Some(ExecutionError::UnsupportedClassOperation),
            "fast case {idx}"
        );
        assert_eq!(
            run(&mut slow, false),
            Some(ExecutionError::UnsupportedClassOperation),
            "slow case {idx}"
        );
    }
}
