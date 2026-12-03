// SPDX-License-Identifier: GPL-3.0-only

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
            && fast.run_hot_burst(1, 0) == 1;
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
        let slow_stop = slow.run(steps);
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
