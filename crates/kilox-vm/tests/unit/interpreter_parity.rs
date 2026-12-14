// SPDX-License-Identifier: GPL-3.0-only

use super::vm::unit_test_prelude::*;
use super::*;

const CLASS: &[u8] = b"InterpreterParityProof";
const FIXTURE: &[u8] =
    include_bytes!("../../../../tests/fixtures/compiled/InterpreterParityProof.class");

fn compare_until_return(entry: &[u8], expected: i32) -> (IntMachine, Vec<(usize, Op)>, usize) {
    let program =
        IntProgram::prepare_class_bundle_from_bytes(&[FIXTURE], CLASS, entry, b"()I").unwrap();
    let mut fast = IntMachine::new(program.clone());
    let mut slow = IntMachine::new(program);
    let mut executed_hot = Vec::new();
    let mut collections = 0;
    for _ in 0..10_000 {
        let frame = fast.frames.last().unwrap();
        let method = frame.method;
        let op = fast.program.methods[frame.method].instructions[frame.position].op;
        let hot = fast.incomplete_clean
            && fast.objects.len() < fast.heap_limits.object_records
            && fast.can_enter_hot_burst(frame)
            && fast.run_hot_burst(1, 0, None) == 1;
        let expected_step = slow.step();
        if hot {
            if !executed_hot.contains(&(method, op)) {
                executed_hot.push((method, op));
            }
        } else {
            assert_eq!(fast.step(), expected_step, "{op:?}");
        }
        assert_eq!(fast.frames, slow.frames, "{op:?}");
        assert_eq!(fast.static_fields, slow.static_fields, "{op:?}");
        assert_eq!(fast.objects, slow.objects, "{op:?}");
        assert_eq!(fast.next_object_id, slow.next_object_id, "{op:?}");
        assert_eq!(
            fast.class_initialization, slow.class_initialization,
            "{op:?}"
        );
        assert_eq!(fast.outcome, slow.outcome, "{op:?}");
        match expected_step {
            Step::GarbageCollected { .. } => collections += 1,
            Step::Returned(result) => {
                assert_eq!(result, expected);
                return (fast, executed_hot, collections);
            }
            Step::Advanced { .. } => {}
            other => panic!("unexpected stop in {op:?}: {other:?}"),
        }
    }
    panic!("parity fixture did not return");
}

#[test]
fn numeric_conversions_comparisons_and_switches_execute_in_both_interpreters() {
    let (fast, executed_hot, _) = compare_until_return(b"numeric", 42);
    for required in [
        Op::Divide,
        Op::Remainder,
        Op::DivideLong,
        Op::RemainderLong,
        Op::FloatToLong,
        Op::DoubleToInt,
        Op::DoubleToFloat,
        Op::FloatToDouble,
        Op::CompareFloat { nan_result: -1 },
        Op::CompareFloat { nan_result: 1 },
        Op::CompareDouble { nan_result: -1 },
        Op::CompareDouble { nan_result: 1 },
        Op::CompareLong,
    ] {
        assert!(
            executed_hot.iter().any(|&(_, op)| op == required),
            "{required:?} never ran hot"
        );
    }
    assert_eq!(
        executed_hot
            .iter()
            .filter(|(_, op)| matches!(op, Op::Switch(_)))
            .count(),
        2
    );
    assert!(executed_hot.iter().any(|(_, op)| matches!(op, Op::Call(_))));
    let Value::Object(id) = fast.static_field(b"results", b"[J").unwrap() else {
        panic!("missing numeric results");
    };
    let ObjectBody::LongArray(results) = &heap_object(&fast.objects, id).unwrap().body else {
        panic!("numeric results have the wrong type");
    };
    let expected = [
        i64::from(i32::MIN),
        0,
        -2,
        -(1 << 30),
        1 << 30,
        65_407,
        i64::from(i32::MAX),
        i64::MIN,
        0,
        -2,
        -(1 << 62),
        1 << 62,
        i64::MAX,
        0,
        0,
        0,
        i64::from(i32::MAX),
        i64::MIN,
        i64::MAX,
        i64::from(i32::MIN),
        i64::MAX,
        i64::from(i32::MIN),
        (-7.25_f64).to_bits() as i64,
        4,
        4,
        1,
        12,
        20,
        -1,
        i64::from(0x5f00_0000),
        0x43e0_0000_0000_0000,
        -7,
    ];
    assert_eq!(results.as_ref(), &expected);
}

#[test]
fn trapping_operations_fall_back_without_losing_exception_or_gc_state() {
    let (fast, executed_hot, collections) = compare_until_return(b"faults", 19_900);
    assert_eq!(fast.static_field(b"exceptions", b"I"), Some(Value::Int(63)));
    assert!(collections > 0);
    assert!(executed_hot
        .iter()
        .any(|(_, op)| matches!(op, Op::ArrayLoad(_))));
    assert!(executed_hot.iter().any(|(_, op)| matches!(op, Op::Call(_))));
}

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

#[test]
fn hot_scheduler_preserves_quantum_and_state_at_slice_boundaries() {
    let program = IntProgram::prepare_scheduler_bundle_from_bytes(
        &[FIXTURE],
        &[(CLASS, b"slices", b"()I"), (CLASS, b"faults", b"()I")],
    )
    .unwrap();
    let mut hot = SchedulerMachine::new(program.clone()).unwrap();
    let mut slow = SchedulerMachine::new(program).unwrap();
    hot.set_quantum(7);
    slow.set_quantum(7);
    let mut hit_global_budget = false;
    for (slice, steps) in [1, 7, 31, 127, MAX_RUN_STEPS + 333]
        .into_iter()
        .cycle()
        .take(40)
        .enumerate()
    {
        let hot_stop = hot.run_with_session(steps, &mut FixedTime);
        let slow_stop = slow.run_with(steps, |vm| vm.step_with_session(Some(&mut FixedTime)));
        assert_eq!(hot_stop, slow_stop, "slice {slice}");
        assert!(
            hot == slow,
            "scheduler VM, heap, or ready queue diverged at slice {slice}"
        );
        assert_eq!(hot.priority_skips, slow.priority_skips, "slice {slice}");
        if steps > MAX_RUN_STEPS && hot_stop == SchedulerRunStop::BudgetExhausted {
            hit_global_budget = true;
        }
        if hot_stop == SchedulerRunStop::Complete {
            assert!(hit_global_budget);
            assert_eq!(
                hot.thread_terminal_outcome(2),
                Some(SchedulerTerminalOutcome::Returned(19_900))
            );
            return;
        }
        assert_eq!(hot_stop, SchedulerRunStop::BudgetExhausted);
    }
    panic!("scheduler parity fixture did not finish");
}

fn assert_scheduler_slice_parity(
    program: IntProgram,
    quantum: u8,
    label: &str,
) -> SchedulerMachine {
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
            "{label}: scheduler VM, heap, monitor, or ready-queue state diverged at slice {slice}"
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
fn synchronized_methods_and_contention_match_slow_interpreter_every_slice() {
    let jar = include_bytes!("../../../../tests/fixtures/synchronized-methods-45_3.jar");
    let program = IntProgram::prepare_scheduler_bundle_from_jar(
        jar,
        &[
            (b"SynchronizedMethodProof", b"owner", b"()I"),
            (b"SynchronizedMethodProof", b"contender", b"()I"),
        ],
    )
    .unwrap();
    let vm = assert_scheduler_slice_parity(program, 5, "SynchronizedMethodProof");
    assert_eq!(
        vm.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(41))
    );
    assert_eq!(
        vm.thread_terminal_outcome(2),
        Some(SchedulerTerminalOutcome::Returned(17))
    );
}

#[test]
fn string_buffer_and_contention_match_slow_interpreter_every_slice() {
    let jar = include_bytes!("../../../../tests/fixtures/string-buffer-48_0.jar");
    for (label, roots) in [
        (
            "StringBufferProof::answer",
            &[
                (
                    b"StringBufferProof".as_slice(),
                    b"answer".as_slice(),
                    b"()I".as_slice(),
                ),
                (b"StringBufferProof", b"observer", b"()I"),
            ][..],
        ),
        (
            "StringBufferProof::contention",
            &[
                (
                    b"StringBufferProof".as_slice(),
                    b"startContention".as_slice(),
                    b"()I".as_slice(),
                ),
                (b"StringBufferProof", b"contentionObserver", b"()I"),
            ][..],
        ),
    ] {
        let program = IntProgram::prepare_scheduler_bundle_from_jar(jar, roots).unwrap();
        assert_scheduler_slice_parity(program, 7, label);
    }
}

#[test]
fn vector_and_subclass_protected_fields_match_slow_interpreter_every_slice() {
    let proof = include_bytes!("../../../../tests/fixtures/compiled/VectorProof.class");
    let subclass = include_bytes!("../../../../tests/fixtures/compiled/InspectableVector.class");
    let program = IntProgram::prepare_scheduler_bundle_from_bytes(
        &[proof, subclass],
        &[
            (b"VectorProof", b"answer", b"()I"),
            (b"VectorProof", b"idle", b"()I"),
        ],
    )
    .unwrap();
    let vm = assert_scheduler_slice_parity(program, 5, "VectorProof");
    assert_eq!(
        vm.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(42))
    );
}

#[test]
fn baos_and_arraycopy_fast_paths_match_slow_interpreter_every_slice() {
    let baos_jar = include_bytes!("../../../../tests/fixtures/byte-array-output-45_3.jar");
    for (entry_a, entry_b) in [
        (
            b"aliasesAndCopies".as_slice(),
            b"selfBufferRanges".as_slice(),
        ),
        (b"fieldsBetweenUpdates", b"rawCountAndReset"),
        (b"inheritedAndOverriddenWrites", b"argumentFaultsAreAtomic"),
    ] {
        let program = IntProgram::prepare_scheduler_bundle_from_jar(
            baos_jar,
            &[
                (b"ByteArrayOutputProof", entry_a, b"()I"),
                (b"ByteArrayOutputProof", entry_b, b"()I"),
            ],
        )
        .unwrap();
        let vm = assert_scheduler_slice_parity(
            program,
            7,
            &format!(
                "ByteArrayOutputProof::{}+{}",
                String::from_utf8_lossy(entry_a),
                String::from_utf8_lossy(entry_b)
            ),
        );
        assert_eq!(
            vm.thread_terminal_outcome(1),
            Some(SchedulerTerminalOutcome::Returned(42))
        );
        assert_eq!(
            vm.thread_terminal_outcome(2),
            Some(SchedulerTerminalOutcome::Returned(42))
        );
    }

    let arraycopy_jar = include_bytes!("../../../../tests/fixtures/arraycopy-45_3.jar");
    for (entry_a, entry_b) in [
        (b"shiftRight".as_slice(), b"distinctBytes".as_slice()),
        (b"shiftLeft", b"overlapBytes"),
        (b"distinctInts", b"failures"),
        (b"wideDispatch", b"failures"),
    ] {
        let program = IntProgram::prepare_scheduler_bundle_from_jar(
            arraycopy_jar,
            &[
                (b"ArrayCopyProof", entry_a, b"()I"),
                (b"ArrayCopyProof", entry_b, b"()I"),
            ],
        )
        .unwrap();
        assert_scheduler_slice_parity(
            program,
            7,
            &format!(
                "ArrayCopyProof::{}+{}",
                String::from_utf8_lossy(entry_a),
                String::from_utf8_lossy(entry_b)
            ),
        );
    }
}

#[test]
fn classlib_hot_ops_lower_synchronized_fields_arrays_and_monitors() {
    let baos_jar = include_bytes!("../../../../tests/fixtures/byte-array-output-45_3.jar");
    let baos_prog = IntProgram::prepare_class_bundle_from_jar(
        baos_jar,
        b"ByteArrayOutputProof",
        b"aliasesAndCopies",
        b"()I",
    )
    .unwrap();
    let baos_hot = reg_ir::compile_program(&baos_prog);
    assert!(
        baos_hot
            .iter()
            .any(|m| m.return_kind == reg_ir::FastReturnKind::SyncInstance),
        "synchronized BAOS methods must lower to SyncInstance fast returns"
    );
    assert!(
        baos_hot
            .iter()
            .filter_map(|m| m.reg.as_ref())
            .flat_map(|r| r.ops.iter())
            .any(|op| matches!(op, reg_ir::RegOp::ArrayCopyFast { .. })),
        "System.arraycopy must lower to RegOp::ArrayCopyFast"
    );
    assert!(
        baos_hot
            .iter()
            .filter_map(|m| m.reg.as_ref())
            .flat_map(|r| r.ops.iter())
            .any(|op| matches!(op, reg_ir::RegOp::PutFieldRef { .. })),
        "ByteArrayOutputStream.buf store must lower to RegOp::PutFieldRef"
    );
    assert!(
        baos_hot
            .iter()
            .any(|m| matches!(m.leaf, reg_ir::LeafPattern::SyncByteBufWrite { .. })),
        "ByteArrayOutputStream.write(I) must match SyncByteBufWrite leaf pattern"
    );
    let baos_size_prog = IntProgram::prepare_class_bundle_from_jar(
        baos_jar,
        b"ByteArrayOutputProof",
        b"rawCountAndReset",
        b"()I",
    )
    .unwrap();
    assert!(
        reg_ir::compile_program(&baos_size_prog)
            .iter()
            .any(|m| matches!(m.leaf, reg_ir::LeafPattern::GetField { sync: true, .. })),
        "ByteArrayOutputStream.size() must match synchronized GetField leaf pattern"
    );
    assert!(
        baos_hot.iter().filter_map(|m| m.reg.as_ref()).any(|r| {
            r.ops
                .iter()
                .zip(r.step_weights.iter())
                .any(|(op, &w)| matches!(op, reg_ir::RegOp::GetField { obj: 0, .. }) && w >= 2)
        }),
        "aload_0 + getfield must fuse into RegOp::GetField with obj == 0 and step_weight >= 2"
    );

    let sb_jar = include_bytes!("../../../../tests/fixtures/string-buffer-48_0.jar");
    let sb_prog = IntProgram::prepare_scheduler_bundle_from_jar(
        sb_jar,
        &[
            (b"StringBufferProof", b"answer", b"()I"),
            (b"StringBufferProof", b"observer", b"()I"),
        ],
    )
    .unwrap();
    let sb_hot = reg_ir::compile_program(&sb_prog);
    assert!(
        sb_hot
            .iter()
            .any(|m| matches!(m.leaf, reg_ir::LeafPattern::SyncCharBufAppend { .. })),
        "StringBuffer.append(C) must match SyncCharBufAppend leaf pattern"
    );
    assert!(
        sb_hot
            .iter()
            .filter_map(|m| m.reg.as_ref())
            .flat_map(|r| r.ops.iter())
            .any(|op| matches!(op, reg_ir::RegOp::StringGetChars { .. })),
        "String.getChars must lower to RegOp::StringGetChars"
    );
    assert!(
        sb_hot
            .iter()
            .filter_map(|m| m.reg.as_ref())
            .flat_map(|r| r.ops.iter())
            .any(|op| matches!(op, reg_ir::RegOp::MonitorEnter { .. }))
            && sb_hot
                .iter()
                .filter_map(|m| m.reg.as_ref())
                .flat_map(|r| r.ops.iter())
                .any(|op| matches!(op, reg_ir::RegOp::MonitorExit { .. })),
        "synchronized blocks must lower to RegOp::MonitorEnter/MonitorExit"
    );

    let proof = include_bytes!("../../../../tests/fixtures/compiled/VectorProof.class");
    let subclass = include_bytes!("../../../../tests/fixtures/compiled/InspectableVector.class");
    let vec_prog = IntProgram::prepare_scheduler_bundle_from_bytes(
        &[proof, subclass],
        &[
            (b"VectorProof", b"answer", b"()I"),
            (b"VectorProof", b"idle", b"()I"),
        ],
    )
    .unwrap();
    let vec_hot = reg_ir::compile_program(&vec_prog);
    assert!(
        vec_hot
            .iter()
            .any(|m| matches!(m.leaf, reg_ir::LeafPattern::GetField { sync: false, .. })),
        "Vector.size() must match unsynchronized GetField leaf pattern"
    );
    assert!(
        vec_hot
            .iter()
            .any(|m| matches!(m.leaf, reg_ir::LeafPattern::SyncRefArrayAt { .. })),
        "Vector.elementAt(I) must match SyncRefArrayAt leaf pattern"
    );
    assert!(
        vec_hot
            .iter()
            .filter_map(|m| m.reg.as_ref())
            .flat_map(|r| r.ops.iter())
            .any(|op| matches!(op, reg_ir::RegOp::AStoreRef { .. })),
        "Vector reference array store must lower to RegOp::AStoreRef"
    );
}

#[test]
fn deferred_trap_falls_back_cleanly_and_preserves_dual_interpreter_parity() {
    let mut env = ClassEnvironment::test_environment();
    assert!(super::vm::checked_exception::register_with_security(&mut env, &[], true).is_ok());
    for (trap, expected_class, caught_val) in [
        (DeferredTrap::LinkageOrVerify, ClassId::Error, 71),
        (
            DeferredTrap::GuestMidletCreation,
            ClassId::SecurityException,
            82,
        ),
    ] {
        // Method 0: calls Method 1 (hot CallStaticFast -> callee Fallback trap), catches expected_class -> returns caught_val.
        let caller = MethodProgram {
            instructions: vec![
                Instruction {
                    pc: 0,
                    op: Op::Push(1),
                },
                Instruction { pc: 1, op: Op::Pop },
                Instruction {
                    pc: 2,
                    op: Op::Call(1),
                },
                Instruction {
                    pc: 5,
                    op: Op::Push(0),
                },
                Instruction {
                    pc: 6,
                    op: Op::ReturnInt,
                },
                Instruction { pc: 7, op: Op::Pop },
                Instruction {
                    pc: 8,
                    op: Op::Push(caught_val),
                },
                Instruction {
                    pc: 9,
                    op: Op::ReturnInt,
                },
            ],
            code_len: 10,
            max_stack: 2,
            max_locals: 0,
            parameters: Vec::new(),
            return_type: ReturnType::Int,
            owner: ClassId::User(0),
            access_flags: 0x0009,
            is_static: true,
            constructor: false,
            name: b"entry".to_vec(),
            descriptor: b"()I".to_vec(),
            exception_handlers: vec![ExceptionHandlerProgram {
                start_pc: 2,
                end_pc: 5,
                handler_index: 5,
                catch_class: Some(expected_class),
            }],
            native_hook: None,
            switches: Vec::new(),
        };
        let callee = MethodProgram {
            instructions: vec![Instruction {
                pc: 0,
                op: Op::DeferredTrap(trap),
            }],
            code_len: 1,
            max_stack: 0,
            max_locals: 0,
            parameters: Vec::new(),
            return_type: ReturnType::Void,
            owner: ClassId::User(0),
            access_flags: 0x0009,
            is_static: true,
            constructor: false,
            name: b"trap".to_vec(),
            descriptor: b"()V".to_vec(),
            exception_handlers: Vec::new(),
            native_hook: None,
            switches: Vec::new(),
        };
        let program = IntProgram {
            methods: vec![caller, callee],
            entry: 0,
            entries: vec![0],
            fields: Vec::new(),
            call_sites: Vec::new(),
            class_environment: env.clone(),
            string_literals: Vec::new(),
        };
        let hot_methods = reg_ir::compile_program(&program);
        assert_eq!(
            hot_methods[1].reg.as_ref().unwrap().ops.as_ref(),
            &[reg_ir::RegOp::Fallback]
        );

        let mut fast = IntMachine::new(program.clone());
        let mut slow = IntMachine::new(program);
        for _ in 0..64 {
            let frame = fast.frames.last().unwrap();
            let hot = fast.incomplete_clean
                && fast.objects.len() < fast.heap_limits.object_records
                && fast.can_enter_hot_burst(frame)
                && fast.run_hot_burst(1, 0, None) == 1;
            let expected_step = slow.step();
            if !hot {
                assert_eq!(fast.step(), expected_step);
            }
            assert_eq!(fast.frames, slow.frames);
            assert_eq!(fast.objects, slow.objects);
            assert_eq!(fast.outcome, slow.outcome);
            if let Step::Returned(val) = expected_step {
                assert_eq!(val, caught_val);
                break;
            }
        }
        assert_eq!(fast.outcome, MachineOutcome::Returned(caught_val));
    }
}
