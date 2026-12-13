// SPDX-License-Identifier: GPL-3.0-only
//! Focused regression tests for S6c: unified SoA `ThreadStack`, 2-slot wide
//! alignment, zero-copy calls, category-2 stack op parity, GC dead-slot
//! exclusion, active-prefix `PartialEq`, and lossless wide snapshot round-trip.

use super::vm::unit_test_prelude::*;
use crate::execution::vm::MAX_FRAMES;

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
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    }
}

fn step_dual_parity(program: IntProgram, expected_result: i32, max_steps: usize) -> usize {
    let mut fast = IntMachine::new(program.clone());
    let mut slow = IntMachine::new(program);
    let mut hot_steps = 0usize;
    for _ in 0..max_steps {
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
        assert_eq!(fast, slow, "hot/slow state diverged");
    }
    assert_eq!(fast.result(), Some(expected_result));
    assert_eq!(slow.result(), Some(expected_result));

    // Also verify full-burst execution arrives at the exact same final state.
    let mut burst = IntMachine::new(fast.program.clone());
    for _ in 0..max_steps {
        if burst.outcome != MachineOutcome::Running {
            break;
        }
        let frame = burst.frames.last().unwrap();
        if burst.can_enter_hot_burst(frame) && burst.run_hot_burst(64, 0, None) > 0 {
            continue;
        }
        let _ = burst.step();
    }
    assert_eq!(burst.result(), Some(expected_result));
    assert_eq!(burst, slow);
    hot_steps
}

#[test]
fn thread_stack_soa_round_trips_every_slot_tag_and_enforces_bounds() {
    let mut stack = ThreadStack::new();
    let mut frame = IntFrame {
        method: 0,
        position: 0,
        call_site_pc: None,
        invocation_receiver: None,
        constructor_super_initialized: false,
        base_slot: 0,
        stack_base: 10,
        sp: 10,
    };
    stack.ensure_len(30).unwrap();

    // Every SlotTag variant including edge bit patterns (-0.0, custom NaNs, MIN/MAX).
    let samples = [
        Value::Int(i32::MIN),
        Value::Int(-1),
        Value::Long(i64::MIN),
        Value::Long(0x0123_4567_89ab_cdef),
        Value::Float(0x8000_0000),            // -0.0f
        Value::Float(0x7fc0_1234),            // NaN payload
        Value::Double(0x8000_0000_0000_0000), // -0.0d
        Value::Double(0x7ff8_0000_dead_beef), // NaN payload
        Value::Null,
        Value::Object(ObjectId(42)),
        Value::UninitializedObject(ObjectId(99)),
    ];

    // Push all samples onto operand stack and verify 2-slot wide layout.
    let mut expected_sp = frame.stack_base;
    for &val in &samples {
        stack.push_value(&mut frame, val).unwrap();
        expected_sp += 1 + usize::from(val.is_wide());
        assert_eq!(frame.sp, expected_sp);
        assert_eq!(stack.peek_top(&frame), Some(val));
        if val.is_wide() {
            assert_eq!(stack.tags[frame.sp - 1], SlotTag::WideTail as u8);
            assert!(SlotTag::is_wide_head(stack.tags[frame.sp - 2]));
        }
    }

    // decode_frame_stack produces exact logical Value sequence.
    assert_eq!(stack.decode_frame_stack(&frame).unwrap(), samples);

    // peek_logical_args decodes all 11 mixed-width values and computes exact start.
    let mut decoded = [Value::Null; 11];
    let start = stack
        .peek_logical_args(&frame, samples.len(), &mut decoded)
        .unwrap();
    assert_eq!(start, frame.stack_base);
    assert_eq!(decoded, samples);

    // Popping in LIFO order recovers every exact bit pattern.
    for &expected in samples.iter().rev() {
        assert_eq!(stack.pop_value(&mut frame).unwrap(), expected);
    }
    assert_eq!(frame.sp, frame.stack_base);
    assert_eq!(stack.peek_top(&frame), None);

    // Locals round-trip & JVMS §2.6.1 wide-partner invalidation.
    assert_eq!(stack.local(&frame, 0), None);
    assert_eq!(stack.tags[0], SlotTag::Empty as u8);
    stack.store_local(&frame, 2, Value::Long(-999)).unwrap();
    assert_eq!(stack.local(&frame, 2), Some(Value::Long(-999)));
    assert_eq!(stack.local(&frame, 3), None);
    assert_eq!(stack.tags[3], SlotTag::WideTail as u8);

    // Writing a narrow int into the WideTail slot invalidates the wide head at slot 2.
    stack.store_local(&frame, 3, Value::Int(7)).unwrap();
    assert_eq!(stack.local(&frame, 2), None);
    assert_eq!(stack.tags[2], SlotTag::Empty as u8);
    assert_eq!(stack.local(&frame, 3), Some(Value::Int(7)));

    // Writing a wide double at [1..3] invalidates an overlapping wide at [2..4].
    stack
        .store_local(&frame, 2, Value::Double(0x3ff0_0000_0000_0000))
        .unwrap();
    stack.store_local(&frame, 1, Value::Long(55)).unwrap();
    assert_eq!(stack.local(&frame, 1), Some(Value::Long(55)));
    assert_eq!(stack.local(&frame, 2), None);
    assert_eq!(stack.local(&frame, 3), None);

    // Bound check: requesting > MAX_THREAD_STACK_SLOTS fails cleanly without mutating stack.
    let len_before = stack.len();
    assert_eq!(
        stack.ensure_len(MAX_THREAD_STACK_SLOTS + 1),
        Err(ExecutionError::AllocationFailed)
    );
    assert_eq!(stack.len(), len_before);
}

#[test]
fn zero_copy_mixed_wide_calls_recursion_unwind_and_failed_setup() {
    let mut env = ClassEnvironment::test_environment();
    let cls = ClassId::User(0);

    // Method 0: entry()I -> calls recursive(depth=12, acc=100L, factor=2.5d, obj=null)J, returns (int)res
    // Method 1: recursive(IJDLUser0;)J -> base case returns acc + (long)factor; else recurses depth-1
    let entry = synthetic_method(
        cls,
        b"entry",
        b"()I",
        true,
        vec![],
        ReturnType::Int,
        8,
        2,
        vec![
            Op::Push(12),
            Op::PushLong(100),
            Op::PushDouble(2.5f64.to_bits()),
            Op::PushNull,
            Op::Call(1),
            Op::LongToInt,
            Op::ReturnInt,
        ],
    );
    // Build recursive with exact PC targets (1 instruction = 1 PC here).
    let recursive = synthetic_method(
        cls,
        b"recursive",
        b"(IJDLTest;)J",
        true,
        vec![
            ValueType::Int,
            ValueType::Long,
            ValueType::Double,
            ValueType::Reference(cls),
        ],
        ReturnType::Long,
        10,
        7,
        vec![
            Op::LoadInt(0),                        // 0
            Op::ZeroBranch(Comparison::Equal, 13), // 1 -> base case at 13
            Op::LoadInt(0),                        // 2
            Op::Push(1),                           // 3
            Op::Subtract,                          // 4: depth - 1
            Op::LoadLong(1),                       // 5
            Op::LoadInt(0),                        // 6
            Op::IntToLong,                         // 7
            Op::AddLong,                           // 8: acc + depth
            Op::LoadDouble(3),                     // 9
            Op::LoadReference(5),                  // 10: obj
            Op::Call(1),                           // 11: recurse
            Op::ReturnLong,                        // 12
            // base case (pc 13): acc + (long)factor
            Op::LoadLong(1),   // 13
            Op::LoadDouble(3), // 14
            Op::DoubleToLong,  // 15
            Op::AddLong,       // 16
            Op::ReturnLong,    // 17
        ],
    );
    // Expected: 100 + (12 + 11 + ... + 1) + 2 = 100 + 78 + 2 = 180.
    env.users[0].methods = vec![];
    let program = IntProgram {
        methods: vec![entry, recursive],
        entry: 0,
        entries: vec![0],
        fields: Vec::new(),
        call_sites: Vec::new(),
        class_environment: env.clone(),
        string_literals: Vec::new(),
    };

    // Verify true zero-copy overlap on entry -> recursive call!
    let mut vm = IntMachine::new(program.clone());
    // Step 4 pushes: int (1) + long (2) + double (2) + null (1) = 6 slots!
    for _ in 0..4 {
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    let caller_sp_before = vm.frames[0].sp;
    assert_eq!(caller_sp_before - vm.frames[0].stack_base, 6);
    assert!(matches!(vm.step(), Step::Advanced { .. })); // Op::Call(1)
    assert_eq!(vm.frames.len(), 2);
    // Zero-copy invariant: callee.base_slot overlaps caller's argument start!
    assert_eq!(vm.frames[1].base_slot, caller_sp_before - 6);
    assert_eq!(vm.frames[0].sp, vm.frames[1].base_slot);
    assert_eq!(vm.frame_local(1, 0), Some(Value::Int(12)));
    assert_eq!(vm.frame_local(1, 1), Some(Value::Long(100)));
    assert_eq!(vm.frame_local(1, 2), None); // WideTail
    assert_eq!(vm.frame_local(1, 3), Some(Value::Double(2.5f64.to_bits())));
    assert_eq!(vm.frame_local(1, 4), None); // WideTail
    assert_eq!(vm.frame_local(1, 5), Some(Value::Null));
    assert_eq!(vm.frame_local(1, 6), None); // cleared extra local

    let hot_steps = step_dual_parity(program.clone(), 180, 10_000);
    assert!(
        hot_steps > 50,
        "expected recursive mixed-wide calls in hot loop"
    );

    // Failed call setup #1: AllocationFailed in push_zero_copy_frame leaves caller intact.
    let mut oom_prog = program.clone();
    oom_prog.methods[1].max_locals = MAX_THREAD_STACK_SLOTS + 1;
    let mut oom_vm = IntMachine::new(oom_prog);
    for _ in 0..4 {
        assert!(matches!(oom_vm.step(), Step::Advanced { .. }));
    }
    let sp_before = oom_vm.frames[0].sp;
    let pos_before = oom_vm.frames[0].position;
    let stack_before = oom_vm.operand_stack();
    assert_eq!(
        oom_vm.step(),
        Step::Failed(ExecutionError::AllocationFailed)
    );
    assert_eq!(oom_vm.frames.len(), 1);
    assert_eq!(oom_vm.frames[0].sp, sp_before);
    assert_eq!(oom_vm.frames[0].position, pos_before);
    assert_eq!(oom_vm.operand_stack(), stack_before);

    // Failed call setup #1b: CallDepthExceeded at MAX_FRAMES leaves caller stack intact.
    let mut depth_vm = IntMachine::new(program.clone());
    for _ in 0..4 {
        assert!(matches!(depth_vm.step(), Step::Advanced { .. }));
    }
    let sp_before = depth_vm.frames[0].sp;
    let pos_before = depth_vm.frames[0].position;
    let stack_before = depth_vm.operand_stack();
    assert_eq!(
        depth_vm.step_with_scheduler_context_inner(MAX_FRAMES - 1, None),
        Step::Failed(ExecutionError::CallDepthExceeded)
    );
    assert_eq!(depth_vm.frames.len(), 1);
    assert_eq!(depth_vm.frames[0].sp, sp_before);
    assert_eq!(depth_vm.frames[0].position, pos_before);
    assert_eq!(depth_vm.operand_stack(), stack_before);

    // Failed call setup #2: NPE on virtual call with wide args + exception unwind.
    let call_site = CallSiteProgram {
        kind: CallKind::Virtual,
        owner: cls,
        name: b"sink".to_vec(),
        descriptor: b"(JD)I".to_vec(),
        parameters: vec![ValueType::Long, ValueType::Double],
        return_type: ReturnType::Int,
        targets: vec![(cls, 1)],
        monomorphic_target: Some(1),
    };
    let mut caller = synthetic_method(
        cls,
        b"entry",
        b"()I",
        true,
        vec![],
        ReturnType::Int,
        8,
        2,
        vec![
            Op::Push(77),                     // 0: local 0 = 77
            Op::StoreInt(0),                  // 1
            Op::Push(99),                     // 2: preserved prefix on stack
            Op::PushNull,                     // 3: null receiver
            Op::PushLong(12345),              // 4: wide arg 1
            Op::PushDouble(3.5f64.to_bits()), // 5: wide arg 2
            Op::CallInstance(0),              // 6: throws NPE -> handler at 9
            Op::Add,                          // 7
            Op::ReturnInt,                    // 8
            Op::Pop,                          // 9: drop caught NPE
            Op::LoadInt(0),                   // 10: return 77
            Op::ReturnInt,                    // 11
        ],
    );
    caller.exception_handlers.push(ExceptionHandlerProgram {
        start_pc: 2,
        end_pc: 8,
        handler_index: 9,
        catch_class: Some(ClassId::NullPointerException),
    });
    let callee = synthetic_method(
        cls,
        b"sink",
        b"(JD)I",
        false,
        vec![ValueType::Long, ValueType::Double],
        ReturnType::Int,
        4,
        5,
        vec![Op::Push(1), Op::ReturnInt],
    );
    let npe_program = IntProgram {
        methods: vec![caller, callee],
        entry: 0,
        entries: vec![0],
        fields: Vec::new(),
        call_sites: vec![call_site],
        class_environment: env,
        string_literals: Vec::new(),
    };
    step_dual_parity(npe_program, 77, 200);
}

#[test]
fn jvms_category2_stack_ops_preserve_hot_and_slow_parity() {
    let env = ClassEnvironment::test_environment();
    let cls = ClassId::User(0);
    // Exercise Pop2 (cat-1 pair & cat-2), Dup2 (cat-1 pair & cat-2), DupX1,
    // DupX2 (form 1 & form 2), Dup2X1 (form 1 & form 2), Dup2X2 (forms 1-4).
    let ops = vec![
        // Pop2 Form 1 (two ints) & Form 2 (one long)
        Op::Push(10),
        Op::Push(20),
        Op::Pop2,
        Op::PushLong(999),
        Op::Pop2,
        // Dup2 Form 2 (one long): [5L] -> [5L, 5L] -> add -> [10L]
        Op::PushLong(5),
        Op::Duplicate2,
        Op::AddLong,
        Op::LongToInt, // [10]
        // Dup2 Form 1 (two ints): [10, 3] -> [10, 3, 10, 3] -> sub -> [10, 3, 7] -> pop2 -> [10] -> swap/dup
        Op::Push(3),
        Op::Duplicate2,
        Op::Subtract,    // 10 - 3 = 7 => [10, 3, 7]
        Op::StoreInt(0), // local0 = 7 => [10, 3]
        Op::Pop2,        // []
        // DupX2 Form 2 (1 cat-1 under 1 cat-2): [100L, 4] -> [4, 100L, 4]
        Op::PushLong(100),
        Op::Push(4),
        Op::DuplicateUnder {
            words: 1,
            beneath: 2,
        },
        Op::StoreInt(1), // local1 = 4 => [4, 100L]
        Op::LongToInt,
        Op::Add, // 104 => [104]
        // Dup2X1 Form 2 (1 cat-2 under 1 cat-1): [104, 20L] -> [20L, 104, 20L]
        Op::PushLong(20),
        Op::DuplicateUnder {
            words: 2,
            beneath: 1,
        },
        Op::LongToInt,
        Op::Add,         // 124 => [20L, 124]
        Op::StoreInt(2), // local2 = 124 => [20L]
        // Dup2X2 Form 4 (1 cat-2 under 1 cat-2): [20L, 30L] -> [30L, 20L, 30L]
        Op::PushLong(30),
        Op::DuplicateUnder {
            words: 2,
            beneath: 2,
        },
        Op::AddLong, // 50L => [30L, 50L]
        Op::AddLong, // 80L => [80L]
        // Dup2X2 Form 2 (1 cat-2 under 2 cat-1): [80L] -> pop -> [1, 2, 50L] -> [50L, 1, 2, 50L]
        Op::LongToInt,
        Op::StoreInt(3), // local3 = 80
        Op::Push(1),
        Op::Push(2),
        Op::PushLong(50),
        Op::DuplicateUnder {
            words: 2,
            beneath: 2,
        },
        Op::LongToInt,   // [50L, 1, 2, 50]
        Op::Add,         // [50L, 1, 52]
        Op::Add,         // [50L, 53]
        Op::StoreInt(4), // local4 = 53 => [50L]
        // Dup2X2 Form 3 (2 cat-1 under 1 cat-2): [50L, 6, 7] -> [6, 7, 50L, 6, 7]
        Op::Push(6),
        Op::Push(7),
        Op::DuplicateUnder {
            words: 2,
            beneath: 2,
        },
        Op::Add,         // [6, 7, 50L, 13]
        Op::StoreInt(5), // local5 = 13 => [6, 7, 50L]
        Op::LongToInt,   // [6, 7, 50]
        Op::Add,         // [6, 57]
        Op::Add,         // [63]
        // Sum everything: 63 + local0(7) + local1(4) + local2(124) + local3(80) + local4(53) + local5(13) = 344
        Op::LoadInt(0),
        Op::Add,
        Op::LoadInt(1),
        Op::Add,
        Op::LoadInt(2),
        Op::Add,
        Op::LoadInt(3),
        Op::Add,
        Op::LoadInt(4),
        Op::Add,
        Op::LoadInt(5),
        Op::Add,
        Op::ReturnInt,
    ];
    let method = synthetic_method(
        cls,
        b"stackOps",
        b"()I",
        true,
        vec![],
        ReturnType::Int,
        12,
        6,
        ops,
    );
    let program = IntProgram {
        methods: vec![method],
        entry: 0,
        entries: vec![0],
        fields: Vec::new(),
        call_sites: Vec::new(),
        class_environment: env,
        string_literals: Vec::new(),
    };
    let hot_steps = step_dual_parity(program, 344, 500);
    assert!(hot_steps >= 20, "expected hot loop to execute cat-2 ops");
}

#[test]
fn gc_marks_only_live_thread_stack_slots_and_preserves_suspended_threads() {
    let env = ClassEnvironment::test_environment();
    let cls = ClassId::User(0);
    let m0 = synthetic_method(
        cls,
        b"t0",
        b"()I",
        true,
        vec![],
        ReturnType::Int,
        8,
        4,
        vec![Op::Push(0), Op::ReturnInt],
    );
    let m1 = synthetic_method(
        cls,
        b"t1",
        b"()I",
        true,
        vec![],
        ReturnType::Int,
        8,
        4,
        vec![Op::Push(0), Op::ReturnInt],
    );
    let program = IntProgram {
        methods: vec![m0, m1],
        entry: 0,
        entries: vec![0, 1],
        fields: Vec::new(),
        call_sites: Vec::new(),
        class_environment: env,
        string_literals: Vec::new(),
    };
    let mut sched = SchedulerMachine::new(program).unwrap();

    let live_t0 = sched.engine.allocate_array(ClassId::IntArray, 1).unwrap();
    let popped_t0 = sched.engine.allocate_array(ClassId::IntArray, 1).unwrap();
    let prim_aliased = sched.engine.allocate_array(ClassId::IntArray, 1).unwrap();
    let live_t1 = sched.engine.allocate_array(ClassId::IntArray, 1).unwrap();
    let popped_t1 = sched.engine.allocate_array(ClassId::IntArray, 1).unwrap();

    // Thread 0: push live_t0, a Long whose bits equal prim_aliased.0, and popped_t0, then pop popped_t0.
    {
        let ctx0 = &mut sched.contexts[0];
        ctx0.thread_stack
            .push_value(&mut ctx0.frames[0], Value::Object(live_t0))
            .unwrap();
        ctx0.thread_stack
            .push_value(&mut ctx0.frames[0], Value::Long(prim_aliased.0 as i64))
            .unwrap();
        ctx0.thread_stack
            .push_value(&mut ctx0.frames[0], Value::Object(popped_t0))
            .unwrap();
        assert_eq!(
            ctx0.thread_stack.pop_value(&mut ctx0.frames[0]).unwrap(),
            Value::Object(popped_t0)
        );
        // popped_t0 is STILL physically sitting in dead tail slot above sp!
        assert_eq!(ctx0.thread_stack.vals[ctx0.frames[0].sp], popped_t0.0);
        assert_eq!(
            ctx0.thread_stack.tags[ctx0.frames[0].sp],
            SlotTag::Object as u8
        );
    }

    // Thread 1 (suspended): store live_t1 in local 0, push & pop popped_t1.
    {
        let ctx1 = &mut sched.contexts[1];
        ctx1.thread_stack
            .store_local(&ctx1.frames[0], 0, Value::Object(live_t1))
            .unwrap();
        ctx1.thread_stack
            .push_value(&mut ctx1.frames[0], Value::Object(popped_t1))
            .unwrap();
        assert_eq!(
            ctx1.thread_stack.pop_value(&mut ctx1.frames[0]).unwrap(),
            Value::Object(popped_t1)
        );
    }

    let plan = sched
        .engine
        .plan_collection(&sched.contexts, &sched.monitors)
        .unwrap();
    // popped_t0, prim_aliased, and popped_t1 must all be reclaimed!
    assert_eq!(plan.reclaimed, 3);
    sched
        .engine
        .apply_collection(plan, &mut sched.monitors, Some(&mut sched.active_monitors));

    assert!(heap_object(&sched.engine.objects, live_t0).is_some());
    assert!(heap_object(&sched.engine.objects, live_t1).is_some());
    assert!(heap_object(&sched.engine.objects, popped_t0).is_none());
    assert!(heap_object(&sched.engine.objects, prim_aliased).is_none());
    assert!(heap_object(&sched.engine.objects, popped_t1).is_none());
}

#[test]
fn partial_eq_ignores_dead_tail_and_snapshot_round_trips_wide_stack_and_locals() {
    let env = ClassEnvironment::test_environment();
    let cls = ClassId::User(0);
    // Method 0: computes with Long & Double on both locals and operand stack, calls method 1.
    let m0 = synthetic_method(
        cls,
        b"entry",
        b"()I",
        true,
        vec![],
        ReturnType::Int,
        10,
        6,
        vec![
            Op::PushLong(i64::MIN + 13),           // 0
            Op::StoreLong(0),                      // 1: locals[0..2] = Long
            Op::PushDouble(0x8000_0000_0000_0000), // 2: -0.0d
            Op::StoreDouble(2),                    // 3: locals[2..4] = Double
            Op::PushLong(40),                      // 4: stack prefix = [40L]
            Op::PushDouble(0x7ff8_0000_1234_5678), // 5: stack = [40L, NaN]
            Op::Push(2),                           // 6: arg for callee
            Op::Call(1),                           // 7
            Op::StoreInt(4),                       // 8: save callee result (2)
            Op::Pop2,                              // 9: drop NaN double
            Op::LongToInt,                         // 10: 40
            Op::LoadInt(4),                        // 11: 2
            Op::Add,                               // 12: 42
            Op::ReturnInt,                         // 13
        ],
    );
    let m1 = synthetic_method(
        cls,
        b"id",
        b"(I)I",
        true,
        vec![ValueType::Int],
        ReturnType::Int,
        6,
        4,
        vec![
            Op::PushLong(999), // 0
            Op::StoreLong(1),  // 1: callee locals[1..3] = 999L
            Op::LoadInt(0),    // 2: stack = [2]
            Op::PushLong(7),   // 3: stack = [2, 7L]
            Op::Pop2,          // 4: stack = [2] (dead tail above sp!)
            Op::ReturnInt,     // 5
        ],
    );
    let m2 = synthetic_method(
        cls,
        b"peer",
        b"()I",
        true,
        vec![],
        ReturnType::Int,
        4,
        2,
        vec![Op::Push(9), Op::ReturnInt],
    );
    let single_program = IntProgram {
        methods: vec![m0, m1, m2],
        entry: 0,
        entries: vec![0],
        fields: Vec::new(),
        call_sites: Vec::new(),
        class_environment: env,
        string_literals: Vec::new(),
    };
    let mut sched_program = single_program.clone();
    sched_program.entries = vec![0, 2];

    // 1. PartialEq ignores slack capacity, dead tail slots above sp, and unused
    //    payload bits in Empty / WideTail / Null slots.
    let mut a = IntMachine::new(single_program.clone());
    let mut b = IntMachine::new(single_program);
    // Step into callee right after PushLong(7) + Pop2 so dead tail exists.
    for _ in 0..13 {
        let step_a = a.step();
        let step_b = b.step();
        assert_eq!(step_a, step_b);
        assert!(matches!(step_a, Step::Advanced { .. }));
    }
    assert_eq!(a.frames.len(), 2);
    let live_len = live_stack_len(&a.frames);
    // Pollute `a`'s dead tail, grow slack capacity, and dirty WideTail payload.
    a.thread_stack.ensure_len(live_len + 64).unwrap();
    for i in live_len..a.thread_stack.len() {
        a.thread_stack.vals[i] = 0xdead_beef_cafe_babe;
        a.thread_stack.tags[i] = SlotTag::Object as u8;
    }
    // Dirty a WideTail slot's unused val bits inside the live range.
    let tail_slot = a.frames[0].base_slot + 1;
    assert_eq!(a.thread_stack.tags[tail_slot], SlotTag::WideTail as u8);
    a.thread_stack.vals[tail_slot] = 0x1234_5678_9abc_def0;
    assert_eq!(
        a, b,
        "PartialEq must ignore dead tail, slack, and WideTail payload"
    );

    // 2. Lossless snapshot round-trip with active Long & Double on BOTH operand
    //    stack and locals across nested frames!
    let mut sched = SchedulerMachine::new(sched_program.clone()).unwrap();
    // Advance until inside callee with active Long on callee stack AND active
    // Long + Double on caller stack AND Long + Double in both frames' locals.
    for _ in 0..12 {
        assert!(matches!(sched.step(), SchedulerStep::Advanced { .. }));
    }
    assert_eq!(sched.thread_frames(1).unwrap().len(), 2);
    assert_eq!(
        sched.thread_frame_operand_stack(1, 0).unwrap(),
        vec![Value::Long(40), Value::Double(0x7ff8_0000_1234_5678)]
    );
    assert_eq!(
        sched.thread_frame_operand_stack(1, 1).unwrap(),
        vec![Value::Int(2), Value::Long(7)]
    );
    assert_eq!(
        sched.thread_frame_locals(1, 0).unwrap()[..4],
        [
            Some(Value::Long(i64::MIN + 13)),
            None,
            Some(Value::Double(0x8000_0000_0000_0000)),
            None
        ]
    );
    assert_eq!(
        sched.thread_frame_locals(1, 1).unwrap()[..3],
        [Some(Value::Int(2)), Some(Value::Long(999)), None]
    );

    let wire = sched.save_snapshot().unwrap();
    let mut restored = SchedulerMachine::new(sched_program).unwrap();
    restored.restore_snapshot(&wire).unwrap();

    assert_eq!(restored.engine, sched.engine);
    assert_eq!(restored.contexts, sched.contexts);
    assert_eq!(
        restored.thread_frame_operand_stack(1, 0).unwrap(),
        vec![Value::Long(40), Value::Double(0x7ff8_0000_1234_5678)]
    );
    assert_eq!(
        restored.thread_frame_operand_stack(1, 1).unwrap(),
        vec![Value::Int(2), Value::Long(7)]
    );

    assert_eq!(sched.run(100), SchedulerRunStop::Complete);
    assert_eq!(restored.run(100), SchedulerRunStop::Complete);
    assert_eq!(
        sched.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(42))
    );
    assert_eq!(
        restored.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(42))
    );
}
