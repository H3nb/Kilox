// SPDX-License-Identifier: GPL-3.0-only

use kilox::classfile::{parse_class, Constant};
use kilox::execution::{
    IntMachine, IntProgram, PrepareErrorKind, SchedulerMachine, SchedulerStep,
    SchedulerTerminalOutcome, Step, Value,
};

const LONG_PROOF: &[u8] = include_bytes!("../fixtures/compiled/LongValueProof.class");
const LONG_SCHEDULER_PROOF: &[u8] = include_bytes!("../fixtures/compiled/LongSchedulerProof.class");
const LONG_ROOTS: &[(&[u8], &[u8])] = &[
    (b"reader", b"()I"),
    (b"publisher", b"()I"),
    (b"busy", b"()I"),
];

fn single(entry: &[u8]) -> IntMachine {
    let program = IntProgram::prepare_reference_program_from_bytes(LONG_PROOF, entry, b"()I")
        .expect("prepare original long fixture entry");
    IntMachine::new(program)
}

fn reach_suspended_long_call(vm: &mut IntMachine) {
    for _ in 0..256 {
        if vm.frames().len() == 2
            && vm
                .frame_operand_stack(0)
                .unwrap()
                .contains(&Value::Long(0x1122_3344_5566_7788))
            && vm.frame_local(1, 2) == Some(Value::Long(7))
        {
            return;
        }
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    panic!("checkpoint root did not reach a suspended long-return call");
}

fn int_continuation(vm: &mut IntMachine) -> Vec<(usize, usize, Step)> {
    let mut trace = Vec::new();
    for _ in 0..10_000 {
        let frame = vm.frames().last().expect("live method frame");
        let method = frame.method_id();
        let pc = vm.pc();
        let step = vm.step();
        match step {
            Step::GarbageCollected { .. } => continue,
            Step::Advanced { .. } => trace.push((method, pc, step)),
            Step::Returned(_) => {
                trace.push((method, pc, step));
                return trace;
            }
            other => panic!("long continuation stopped unexpectedly: {other:?}"),
        }
    }
    panic!("long continuation exceeded its bounded instruction window");
}

#[test]
fn signed_long_arithmetic_mixed_calls_and_narrowing_execute() {
    let mut vm = single(b"arithmetic");
    assert_eq!(vm.run(10_000), Some(42));

    let class = kilox::classfile::parse_class(LONG_PROOF).unwrap();
    let drop_long = class.methods[method_index(&class, b"dropLong")]
        .code
        .as_ref()
        .unwrap();
    let assigned = class.methods[method_index(&class, b"assigned")]
        .code
        .as_ref()
        .unwrap();
    assert!(drop_long.instructions.contains(&0x58), "fixture emits pop2");
    assert!(assigned.instructions.contains(&0x5c), "fixture emits dup2");
    assert!(matches!(
        IntProgram::prepare(&class, b"arithmetic"),
        Err(error) if error.kind == kilox::execution::PrepareErrorKind::UnsupportedOpcode(0x14)
            || error.kind == kilox::execution::PrepareErrorKind::UnsupportedOpcode(0x09)
    ));
    assert!(matches!(
        IntProgram::prepare_with_calls(&class, b"arithmetic", b"()I"),
        Err(error) if error.kind == kilox::execution::PrepareErrorKind::UnsupportedOpcode(0x14)
            || error.kind == kilox::execution::PrepareErrorKind::UnsupportedOpcode(0x09)
    ));
}

#[test]
fn long_constant_kind_index_and_word_stack_limit_are_checked() {
    let mut wrong_kind = parse_class(LONG_PROOF).unwrap();
    let arithmetic = method_index(&wrong_kind, b"arithmetic");
    let code = wrong_kind.methods[arithmetic].code.as_ref().unwrap();
    assert_eq!(
        code.instructions[0], 0x14,
        "first arithmetic instruction is ldc2_w"
    );
    let constant_index = u16::from_be_bytes([code.instructions[1], code.instructions[2]]);
    wrong_kind.constant_pool[constant_index as usize] = Constant::Integer(7);
    assert_eq!(
        IntProgram::prepare_reference_program(&wrong_kind, b"arithmetic", b"()I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidConstantReference
    );

    let mut wrong_index = parse_class(LONG_PROOF).unwrap();
    let arithmetic = method_index(&wrong_index, b"arithmetic");
    let mut instructions = wrong_index.methods[arithmetic]
        .code
        .as_ref()
        .unwrap()
        .instructions
        .to_vec();
    assert_eq!(instructions[0], 0x14);
    instructions[1..3].copy_from_slice(&u16::MAX.to_be_bytes());
    wrong_index.methods[arithmetic]
        .code
        .as_mut()
        .unwrap()
        .instructions = &instructions;
    assert_eq!(
        IntProgram::prepare_reference_program(&wrong_index, b"arithmetic", b"()I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::InvalidConstantReference
    );

    let mut short_stack = parse_class(LONG_PROOF).unwrap();
    let arithmetic = method_index(&short_stack, b"arithmetic");
    let code = short_stack.methods[arithmetic].code.as_mut().unwrap();
    code.max_stack -= 1;
    assert_eq!(
        IntProgram::prepare_reference_program(&short_stack, b"arithmetic", b"()I")
            .unwrap_err()
            .kind,
        PrepareErrorKind::StackOverflow,
        "a long pair consumes two max_stack words"
    );
}

fn method_index(class: &kilox::classfile::ClassFile<'_>, name: &[u8]) -> usize {
    class
        .methods
        .iter()
        .position(|method| class.utf8_bytes(method.name_index) == Some(name))
        .expect("fixture method")
}

#[test]
fn long_locals_fields_and_suspended_caller_prefix_survive_a_detached_fork() {
    let mut source = single(b"checkpointRoot");
    reach_suspended_long_call(&mut source);
    assert_eq!(
        source.frame_operand_stack(0).unwrap(),
        &[Value::Long(0x1122_3344_5566_7788)]
    );
    assert!(source
        .frame_locals(1)
        .unwrap()
        .contains(&Some(Value::Long(7))));
    assert_eq!(
        source.static_field(b"staticValue", b"J"),
        Some(Value::Long(7))
    );
    let Value::Object(shared) = source
        .static_field(b"shared", b"LLongValueProof;")
        .expect("saved shared object")
    else {
        panic!("shared field did not retain an object")
    };
    assert_eq!(
        source.instance_field(shared, b"payload", b"J"),
        Some(Value::Long(0x1122_3344_5566_7788))
    );

    let mut restored = source.fork_detached();
    let source_trace = int_continuation(&mut source);
    let restored_trace = int_continuation(&mut restored);
    assert_eq!(restored_trace, source_trace);
    assert_eq!(source.result(), Some(0x5566_778f));
    assert_eq!(restored.result(), source.result());
}

#[test]
fn scheduler_long_values_continue_with_saved_high_bits() {
    let mut vm = new_long_scheduler();
    wait_for_long_scheduler_witness(&mut vm);
    let report = finish_scheduler(&mut vm);
    assert!(report.contains("thread1=returned:"));
    assert!(report.contains("publicationValue=1234605616436508552\n"));
}

fn wait_for_long_scheduler_witness(vm: &mut SchedulerMachine) {
    for _ in 0..1_000 {
        if vm.selected_thread_id() == Some(2)
            && (1..32).contains(&vm.remaining_quantum())
            && vm.thread_terminal_outcome(1).is_none()
            && vm.static_field(b"publicationReady", b"I") == Some(Value::Int(1))
            && vm.static_field(b"publicationValue", b"J")
                == Some(Value::Long(0x1122_3344_5566_7788))
            && (0..vm.thread_frames(2).unwrap().len())
                .flat_map(|depth| vm.thread_frame_locals(2, depth).unwrap())
                .any(|value| value == Some(Value::Long(0x1122_3344_5566_7788)))
        {
            return;
        }
        assert!(matches!(vm.step(), SchedulerStep::Advanced { .. }));
    }
    panic!("scheduler did not reach the selected long-publisher witness");
}

fn finish_scheduler(vm: &mut SchedulerMachine) -> String {
    use std::fmt::Write as _;
    let mut report = String::new();
    for _ in 0..10_000 {
        match vm.step() {
            SchedulerStep::GarbageCollected { .. } => continue,
            SchedulerStep::Advanced {
                thread_id,
                method_id,
                pc,
            } => writeln!(report, "step={thread_id},{method_id},{pc},advanced").unwrap(),
            SchedulerStep::Returned {
                thread_id,
                method_id,
                pc,
                value,
            } => writeln!(report, "step={thread_id},{method_id},{pc},returned:{value}").unwrap(),
            SchedulerStep::ReturnedVoid { .. } => panic!("long-value root returned void"),
            SchedulerStep::Uncaught {
                thread_id,
                method_id,
                pc,
                object,
            } => writeln!(
                report,
                "step={thread_id},{method_id},{pc},uncaught:{}",
                object.logical_id()
            )
            .unwrap(),
            SchedulerStep::MonitorBlocked { .. }
            | SchedulerStep::ClassInitializationBlocked { .. }
            | SchedulerStep::TimerBlocked { .. }
            | SchedulerStep::HostRequested { .. }
            | SchedulerStep::HostPrecondition(_)
            | SchedulerStep::Paused
            | SchedulerStep::Quiescent => {
                panic!("long scheduler fixture blocked unexpectedly")
            }
            SchedulerStep::Complete => break,
            SchedulerStep::ExecutionFailed(failure) | SchedulerStep::AlreadyFailed(failure) => {
                panic!("long scheduler continuation failed: {failure:?}")
            }
        }
    }
    for thread_id in 1..=3 {
        match vm.thread_terminal_outcome(thread_id).unwrap() {
            SchedulerTerminalOutcome::Returned(value) => {
                writeln!(report, "thread{thread_id}=returned:{value}").unwrap()
            }
            SchedulerTerminalOutcome::Uncaught(object) => {
                writeln!(report, "thread{thread_id}=uncaught:{}", object.logical_id()).unwrap()
            }
            SchedulerTerminalOutcome::ReturnedVoid => panic!("long-value root returned void"),
            SchedulerTerminalOutcome::HostTerminated(_) => {
                panic!("raw scheduler root received a host outcome")
            }
        }
    }
    writeln!(
        report,
        "publicationValue={}",
        match vm.static_field(b"publicationValue", b"J").unwrap() {
            Value::Long(value) => value,
            other => panic!("publication long field has wrong type: {other:?}"),
        }
    )
    .unwrap();
    report
}

fn new_long_scheduler() -> SchedulerMachine {
    let program =
        IntProgram::prepare_scheduler_program_from_bytes(LONG_SCHEDULER_PROOF, LONG_ROOTS)
            .expect("prepare original long scheduler roots");
    SchedulerMachine::new(program).unwrap()
}
