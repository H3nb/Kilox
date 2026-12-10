// SPDX-License-Identifier: GPL-3.0-only
use kilox::execution::midp::*;
use kilox::execution::{IntMachine, IntProgram, ObjectId, SchedulerRunStop, Step, Value};
use kilox::session::{CallbackEntry, HeadlessSession, MidletRuntime, MidletState};
use kilox::surface::Surface;

const JAR: &[u8] = include_bytes!("../fixtures/arithmetic-45_3.jar");
const CLASS: &[u8] = include_bytes!("../fixtures/compiled/ArithmeticProof.class");
const CALLBACK_JAR: &[u8] = include_bytes!("../fixtures/arithmetic-callback-45_3.jar");
const MIDLET_JAR: &[u8] = include_bytes!("../fixtures/arithmetic-midlet-45_3.jar");

fn prepare(entry: &[u8], bundle: bool) -> IntMachine {
    let program = if bundle {
        IntProgram::prepare_class_bundle_from_jar(JAR, b"ArithmeticProof", entry, b"()I").unwrap()
    } else {
        IntProgram::prepare_reference_program_from_bytes(CLASS, entry, b"()I").unwrap()
    };
    IntMachine::new(program)
}

fn saved_fault(vm: &IntMachine) -> Option<ObjectId> {
    match vm.static_field(b"caughtFault", b"Ljava/lang/ArithmeticException;") {
        Some(Value::Object(id)) => Some(id),
        Some(Value::Null) => None,
        value => panic!("invalid arithmetic fault field: {value:?}"),
    }
}

fn stop_after_catch(vm: &mut IntMachine) {
    for _ in 0..1_000 {
        if saved_fault(vm).is_some()
            && vm.static_field(b"caughtAfter", b"I") == Some(Value::Int(42))
        {
            return;
        }
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    panic!("fixture did not retain its caught exception");
}

#[test]
fn original_integer_arithmetic_and_zero_divisor_exceptions_execute() {
    for bundle in [false, true] {
        let mut arithmetic = prepare(b"arithmetic", bundle);
        assert_eq!(arithmetic.run(2_000), Some(42));
        let mut caught = prepare(b"caughtRoot", bundle);
        assert_eq!(caught.run(1_000), Some(42));
        let fault = saved_fault(&caught).unwrap();
        assert_eq!(
            caught.exception_class_name(fault),
            Some("java.lang.ArithmeticException")
        );
        assert_eq!(
            caught.static_field(b"caughtBefore", b"I"),
            Some(Value::Int(41))
        );
        assert_eq!(
            caught.static_field(b"caughtAfter", b"I"),
            Some(Value::Int(49))
        );
        assert_eq!(
            caught.static_field(b"caughtLoop", b"I"),
            Some(Value::Int(3))
        );
        assert_eq!(
            caught.throwable_trace(fault).unwrap().last().unwrap().pc(),
            2
        );

        let mut uncaught = prepare(b"uncaughtRoot", bundle);
        assert_eq!(uncaught.run(1_000), None);
        let fault = uncaught.uncaught_exception().unwrap();
        assert_eq!(
            uncaught.exception_class_name(fault),
            Some("java.lang.ArithmeticException")
        );
        assert_eq!(
            uncaught.static_field(b"uncaughtBefore", b"I"),
            Some(Value::Int(73))
        );
        assert_eq!(uncaught.failure(), None);
    }
}

#[test]
fn arithmetic_and_caught_fault_frames_resume_at_each_instruction() {
    for bundle in [false, true] {
        for entry in [b"arithmetic".as_slice(), b"caughtRoot"] {
            let mut source = prepare(entry, bundle);
            let mut reference = source.fork_detached();
            assert_eq!(reference.run(2_000), Some(42));
            for _ in 0..2_000 {
                let mut restored = source.fork_detached();
                assert_eq!(restored.run(2_000), Some(42));
                assert_eq!(restored, reference);
                match source.step() {
                    Step::GarbageCollected { .. } => continue,
                    Step::Advanced { .. } => {}
                    Step::Returned(42) => break,
                    step => panic!("unexpected arithmetic execution stop: {step:?}"),
                }
            }
            assert_eq!(source, reference, "fixture exceeded step bound");
        }
    }
}

#[test]
fn caught_arithmetic_state_requires_its_runtime_before_target_mutation() {
    for bundle in [false, true] {
        let mut source = prepare(b"caughtRoot", bundle);
        stop_after_catch(&mut source);
        let fault = saved_fault(&source).unwrap();
        let mut target = source.fork_detached();
        assert_eq!(target, source);
        assert_eq!(saved_fault(&target), Some(fault));
        assert_eq!(target.run(1_000), Some(42));
        assert_eq!(
            target.static_field(b"caughtBefore", b"I"),
            Some(Value::Int(41))
        );
        assert_eq!(
            target.static_field(b"caughtAfter", b"I"),
            Some(Value::Int(49))
        );
    }
}

fn callback_session() -> HeadlessSession {
    HeadlessSession::new_for_class(
        CALLBACK_JAR,
        b"ArithmeticCallbackProof",
        &[CallbackEntry {
            receiver_class: b"ArithmeticCallbackProof",
            name: b"tick",
            descriptor: b"(I)V",
        }],
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap()
}

#[test]
fn array_free_independent_callbacks_preserve_arithmetic_results() {
    let pending = || {
        let mut source = callback_session();
        assert_eq!(source.run(1_000), SchedulerRunStop::Complete);
        let receiver = source.scheduler().launch_receiver().unwrap();
        source.spawn_callback(receiver, b"tick", Some(7)).unwrap();
        assert_eq!(source.run(1_000), SchedulerRunStop::Complete);
        let context = source.spawn_callback(receiver, b"tick", Some(0)).unwrap();
        (source, context)
    };
    let (mut source, context) = pending();
    let mut target = {
        let (mut vm, _) = pending();
        vm.pause();
        vm.set_speed_percent(200).unwrap();
        vm
    };
    let receiver = target.scheduler().launch_receiver().unwrap();
    assert!(target.scheduler().thread_frames(context).is_some());
    assert_eq!(target.drive(10, 1_000), Ok(SchedulerRunStop::Paused));
    target.resume();
    assert_eq!(source.run(1_000), SchedulerRunStop::Complete);
    assert_eq!(target.run(1_000), SchedulerRunStop::Complete);
    for (name, expected) in [
        (b"tickCount".as_slice(), 2),
        (b"quotient", 12),
        (b"arithmeticFaults", 1),
        (b"unexpectedFaults", 0),
    ] {
        assert_eq!(
            target.scheduler().instance_field(receiver, name, b"I"),
            Some(Value::Int(expected))
        );
    }
    let fault = target
        .scheduler()
        .instance_object_field(receiver, b"savedFault", b"Ljava/lang/ArithmeticException;")
        .expect("missing callback fault");
    assert_eq!(
        target.scheduler().exception_class_name(fault),
        Some("java.lang.ArithmeticException")
    );
}

fn arithmetic_midlet() -> MidletRuntime {
    MidletRuntime::new(
        MIDLET_JAR,
        b"ArithmeticMidletProof",
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap()
}

#[test]
fn midlet_combines_arithmetic_images_arrays_copy_and_notifications() {
    let pending_start = || {
        let mut source = arithmetic_midlet();
        assert_eq!(source.run(1_000), Ok(SchedulerRunStop::Complete));
        source.request_start().unwrap();
        source
    };
    let mut source = pending_start();
    let target = pending_start();
    let catch_fault = |mut target: MidletRuntime| {
        let receiver = target.session().scheduler().launch_receiver().unwrap();
        let mut caught = false;
        for _ in 0..1_000 {
            if target
                .session()
                .scheduler()
                .instance_object_field(receiver, b"fault", b"Ljava/lang/ArithmeticException;")
                .is_some()
            {
                caught = true;
                break;
            }
            target.run(1).unwrap();
        }
        assert!(caught, "start hook retained the arithmetic fault");
        target
    };
    let mut target = catch_fault(target);
    let mut restored = catch_fault(pending_start());
    assert_eq!(restored.run(1_000), Ok(SchedulerRunStop::Complete));
    assert_eq!(restored.state(), Some(MidletState::Paused));
    let scheduler = restored.session().scheduler();
    let receiver = scheduler.launch_receiver().unwrap();
    let fault = scheduler
        .instance_object_field(receiver, b"fault", b"Ljava/lang/ArithmeticException;")
        .expect("restored start hook retained the arithmetic fault");
    assert_eq!(
        scheduler.exception_class_name(fault),
        Some("java.lang.ArithmeticException")
    );
    assert_eq!(
        scheduler.instance_field(receiver, b"marker", b"I"),
        Some(Value::Int(42))
    );
    let object = |name, descriptor| {
        scheduler
            .instance_object_field(receiver, name, descriptor)
            .expect("missing mixed-profile object")
    };
    let image = object(b"image", b"Ljavax/microedition/lcdui/Image;");
    let graphics = object(b"graphics", b"Ljavax/microedition/lcdui/Graphics;");
    assert_eq!(scheduler.graphics_target(graphics), Some(image));
    assert_eq!(
        scheduler.image(image).unwrap().surface().pixels(),
        [0xff123456; 4]
    );
    assert_eq!(
        scheduler.int_array(object(b"pixels", b"[I")),
        Some([0xff123456u32 as i32; 4].as_slice())
    );
    assert_eq!(
        scheduler.int_array(object(b"copied", b"[I")),
        Some(
            [
                0,
                0xff123456u32 as i32,
                0xff123456u32 as i32,
                0xff123456u32 as i32
            ]
            .as_slice()
        )
    );
    assert_eq!(target.run(1_000), Ok(SchedulerRunStop::Complete));
    assert_eq!(source.run(1_000), Ok(SchedulerRunStop::Complete));
    assert_eq!(source.state(), Some(MidletState::Paused));
}
