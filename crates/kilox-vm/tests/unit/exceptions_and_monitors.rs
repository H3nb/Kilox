// SPDX-License-Identifier: GPL-3.0-only

use super::*;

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
        vm.frame_operand_stack(0).unwrap(),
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
fn arithmetic_fault_trace_points_to_the_division_or_remainder_instruction() {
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
        let trace = vm.objects[0].throwable_trace.as_ref().unwrap();
        assert_eq!(trace.last().unwrap().pc, 2);
    }
}

#[test]
fn class_cast_fault_points_to_cast_and_preserves_state_on_allocation_failure() {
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
        body: ObjectBody::Instance(Box::default()),
    }));
    exhausted.objects = heap::ObjectHeap::from_vec(objects);
    exhausted.next_object_id = MAX_OBJECTS as u64 + 1;
    // Local slots root IDs 2..64 while the cast array remains on the operand stack.
    for index in 0..exhausted.frames[0].local_slots() {
        exhausted
            .thread_stack
            .store_local(
                &exhausted.frames[0],
                index,
                Value::Object(ObjectId(index as u64 + 2)),
            )
            .unwrap();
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
    let trace = heap_object(&vm.objects, fault)
        .unwrap()
        .throwable_trace
        .as_ref()
        .unwrap();
    assert_eq!(trace.last().unwrap().pc, 3);
}

fn owned_monitor_machine(roots: &[(&[u8], &[u8])], reentry_count: u32) -> SchedulerMachine {
    let program = IntProgram::prepare_scheduler_program_from_bytes(MONITOR_PROOF, roots).unwrap();
    let mut machine = SchedulerMachine::new(program).unwrap();
    let field_count = machine
        .engine
        .program
        .fields
        .iter()
        .filter(|field| !field.is_static)
        .count();
    let fields = vec![0u64; field_count].into_boxed_slice();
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
    let ctx = &mut machine.contexts[0];
    ctx.frames[0].position = position;
    ctx.frames[0].sp = ctx.frames[0].stack_base;
    for value in stack {
        ctx.thread_stack
            .push_value(&mut ctx.frames[0], value)
            .unwrap();
    }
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
    let jar = include_bytes!("../../../../tests/fixtures/synchronized-methods-45_3.jar");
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
