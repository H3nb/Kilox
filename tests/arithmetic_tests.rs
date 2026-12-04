// SPDX-License-Identifier: GPL-3.0-only
use kilox::execution::{IntMachine, IntProgram, ObjectId, SchedulerRunStop, Step, Value};
use kilox::session::{CallbackEntry, HeadlessSession, MidletRuntime, MidletState};
use kilox::surface::Surface;

#[cfg(feature = "legacy-checkpoint")]
use kilox::{execution::CheckpointError, session::SessionError};

const JAR: &[u8] = include_bytes!("fixtures/arithmetic-45_3.jar");
const CLASS: &[u8] = include_bytes!("fixtures/compiled/ArithmeticProof.class");
const CALLBACK_JAR: &[u8] = include_bytes!("fixtures/arithmetic-callback-45_3.jar");
const MIDLET_JAR: &[u8] = include_bytes!("fixtures/arithmetic-midlet-45_3.jar");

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
                #[cfg(feature = "legacy-checkpoint")]
                {
                    let image = source.checkpoint().unwrap();
                    let mut restored = prepare(entry, bundle);
                    restored.restore_checkpoint(&image).unwrap();
                    assert_eq!(restored.checkpoint().unwrap(), image);
                }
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

#[cfg(feature = "legacy-checkpoint")]
fn rechecksum_core(image: &mut [u8]) {
    let body = [&image[..16], &image[20..]].concat();
    image[16..20].copy_from_slice(&rawzip::crc32(&body).to_be_bytes());
}

#[test]
fn caught_arithmetic_state_requires_its_runtime_before_target_mutation() {
    for bundle in [false, true] {
        let mut source = prepare(b"caughtRoot", bundle);
        stop_after_catch(&mut source);
        let fault = saved_fault(&source).unwrap();
        #[cfg(feature = "legacy-checkpoint")]
        let mut target = {
            let image = source.checkpoint().unwrap();
            assert_eq!(&image[8..12], &[0, 7, 0, 11]);
            let mut target = prepare(b"caughtRoot", bundle);
            let original = target.checkpoint().unwrap();
            let mut bad = image.clone();
            bad[10..12].copy_from_slice(&7u16.to_be_bytes());
            rechecksum_core(&mut bad);
            assert_eq!(
                target.restore_checkpoint(&bad),
                Err(CheckpointError::UnsupportedRuntimeVersion)
            );
            assert_eq!(target.checkpoint().unwrap(), original);
            target.restore_checkpoint(&image).unwrap();
            target
        };
        #[cfg(not(feature = "legacy-checkpoint"))]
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
fn array_free_independent_callbacks_keep_arithmetic_profile_during_restore() {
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
    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let image = source.checkpoint().unwrap();
        assert_eq!(&image[62..66], &[0, 7, 0, 22]);

        let mut target = callback_session();
        assert_eq!(target.run(1_000), SchedulerRunStop::Complete);
        let original = target.checkpoint().unwrap();
        for downgraded in [15u16, 21] {
            let mut bad = image.clone();
            let core_len = u32::from_be_bytes(bad[42..46].try_into().unwrap()) as usize;
            bad[64..66].copy_from_slice(&downgraded.to_be_bytes());
            rechecksum_core(&mut bad[54..54 + core_len]);
            let end = bad.len() - 4;
            let checksum = rawzip::crc32(&bad[..end]);
            bad[end..].copy_from_slice(&checksum.to_be_bytes());
            assert_eq!(
                target.restore_checkpoint(&bad),
                Err(SessionError::CoreCheckpoint(
                    CheckpointError::ProgramMismatch
                ))
            );
            assert_eq!(target.checkpoint().unwrap(), original);
        }
        target.pause();
        target.set_speed_percent(200).unwrap();
        target.restore_checkpoint(&image).unwrap();
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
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
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(target.checkpoint().unwrap(), source.checkpoint().unwrap());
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
fn midlet_restore_combines_arithmetic_images_arrays_copy_and_notifications() {
    let pending_start = || {
        let mut source = arithmetic_midlet();
        assert_eq!(source.run(1_000), Ok(SchedulerRunStop::Complete));
        source.request_start().unwrap();
        source
    };
    let mut source = pending_start();
    #[cfg(feature = "legacy-checkpoint")]
    let target = {
        let pending = source.checkpoint().unwrap();
        assert_eq!(&pending[8..10], &3u16.to_be_bytes());
        assert_eq!(&pending[81..85], &[0, 9, 0, 22]);
        let mut target = arithmetic_midlet();
        target.restore_checkpoint(&pending).unwrap();
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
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
    #[cfg(feature = "legacy-checkpoint")]
    let mut restored = {
        let image = target.checkpoint().unwrap();
        let mut restored = arithmetic_midlet();
        restored.restore_checkpoint(&image).unwrap();
        assert_eq!(restored.checkpoint().unwrap(), image);
        restored
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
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
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(restored.checkpoint().unwrap(), target.checkpoint().unwrap());
    #[cfg(feature = "legacy-checkpoint")]
    source
        .restore_checkpoint(&restored.checkpoint().unwrap())
        .unwrap();
    #[cfg(not(feature = "legacy-checkpoint"))]
    assert_eq!(source.run(1_000), Ok(SchedulerRunStop::Complete));
    assert_eq!(source.state(), Some(MidletState::Paused));
}
