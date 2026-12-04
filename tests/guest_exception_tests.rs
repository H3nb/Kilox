// SPDX-License-Identifier: GPL-3.0-only
use kilox::classfile::{parse_class, Constant};
#[cfg(feature = "legacy-checkpoint")]
use kilox::execution::CheckpointError;
use kilox::execution::{
    IntMachine, IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerStep,
    SchedulerTerminalOutcome, Step, Value,
};

const GUEST_EXCEPTION: &[u8] = include_bytes!("fixtures/compiled/GuestExceptionProof.class");

fn prepare(entry: &[u8]) -> IntMachine {
    IntMachine::new(
        IntProgram::prepare_reference_program_from_bytes(GUEST_EXCEPTION, entry, b"()I")
            .expect("prepare the original W19 fixture"),
    )
}

fn run_entry(entry: &[u8], expected: i32) {
    let mut machine = prepare(entry);
    assert_eq!(
        machine.run(20_000),
        Some(expected),
        "{}",
        String::from_utf8_lossy(entry)
    );
}

#[test]
fn exception_classes_constructors_catches_and_ancestor_joins() {
    let mut machine = prepare(b"constructorTrace");
    let mut saved_before_rethrow = None;
    for _ in 0..2_000 {
        if let Some(Value::Object(saved)) = machine.static_field(b"saved", b"Ljava/lang/Throwable;")
        {
            saved_before_rethrow = machine.throwable_trace(saved).map(|trace| trace.to_vec());
            break;
        }
        assert!(matches!(machine.step(), Step::Advanced { .. }));
    }
    let saved_before_rethrow = saved_before_rethrow.expect("constructor stores a completed NPE");
    assert_eq!(machine.run(20_000), Some(48));
    let Value::Object(saved) = machine
        .static_field(b"saved", b"Ljava/lang/Throwable;")
        .expect("saved completed exception")
    else {
        panic!("expected saved exception object");
    };
    assert_eq!(
        machine.exception_class_name(saved),
        Some("java.lang.NullPointerException")
    );
    assert_eq!(machine.throwable_message(saved), Some(Value::Null));
    let trace = machine
        .throwable_trace(saved)
        .expect("immutable creation trace");
    assert_eq!(
        trace.len(),
        2,
        "Guest constructor appears between the root and NPE constructor"
    );
    assert_ne!(trace[0].method_id(), trace[1].method_id());
    assert_eq!(
        machine.throwable_trace(saved),
        Some(saved_before_rethrow.as_slice())
    );

    run_entry(b"orderedCatch", 47);
    run_entry(b"baseCatch", 46);
    run_entry(b"ancestorJoin", 42);
    run_entry(b"handlerPass", 47);
}

#[test]
fn null_throw_and_both_null_field_forms_dispatch_guest_npe() {
    run_entry(b"nullThrowCatch", 43);
    run_entry(b"nullGetField", 51);
    run_entry(b"nullPutLongField", 61);

    let mut catch_all_class = parse_class(GUEST_EXCEPTION).unwrap();
    let catch_all_index = catch_all_class
        .methods
        .iter()
        .position(|method| catch_all_class.utf8_bytes(method.name_index) == Some(b"nullThrowCatch"))
        .expect("nullThrowCatch method");
    catch_all_class.methods[catch_all_index]
        .code
        .as_mut()
        .unwrap()
        .exceptions[0]
        .catch_type = 0;
    let catch_all_program =
        IntProgram::prepare_reference_program(&catch_all_class, b"nullThrowCatch", b"()I")
            .expect("prepare catch-all handler");
    assert_eq!(IntMachine::new(catch_all_program).run(1_000), Some(43));

    let mut uncaught = prepare(b"nullThrowUncaught");
    assert_eq!(uncaught.run(100), None);
    let id = uncaught.uncaught_exception().expect("uncaught guest NPE");
    assert_eq!(
        uncaught.exception_class_name(id),
        Some("java.lang.NullPointerException")
    );
    let trace = uncaught.throwable_trace(id).expect("fault-site trace");
    assert_eq!(trace.len(), 1);
    assert_eq!(uncaught.failure(), None);
}

#[test]
fn catch_type_controls_handler_verification() {
    let mut class = parse_class(GUEST_EXCEPTION).unwrap();
    let throwable_class = class
        .constant_pool
        .iter()
        .position(|constant| match constant {
            Constant::Class { name_index } => {
                class.utf8_bytes(*name_index) == Some(b"java/lang/Throwable")
            }
            _ => false,
        })
        .expect("Throwable class constant") as u16;
    let handler_index = class
        .methods
        .iter()
        .position(|method| class.utf8_bytes(method.name_index) == Some(b"handlerPass"))
        .expect("handlerPass method");
    let handler_method = &mut class.methods[handler_index];
    handler_method
        .code
        .as_mut()
        .expect("method Code")
        .exceptions[0]
        .catch_type = throwable_class;

    let error = IntProgram::prepare_reference_program(&class, b"handlerPass", b"()I")
        .expect_err("Throwable handler stack type must not pass as RuntimeException");
    assert_eq!(error.kind, kilox::execution::PrepareErrorKind::TypeMismatch);
}

#[test]
fn implicit_npe_keeps_its_class_and_trace() {
    let mut source = prepare(b"checkpointCaughtNpe");
    for _ in 0..2_000 {
        if source.static_field(b"ready", b"I") == Some(Value::Int(41)) {
            break;
        }
        assert!(matches!(source.step(), Step::Advanced { .. }));
    }
    assert_eq!(source.static_field(b"ready", b"I"), Some(Value::Int(41)));
    let Value::Object(saved) = source
        .static_field(b"saved", b"Ljava/lang/Throwable;")
        .expect("saved caught NPE")
    else {
        panic!("expected saved exception object");
    };
    let trace = source.throwable_trace(saved).unwrap().to_vec();
    let before = source.frames().to_vec();
    #[cfg(feature = "legacy-checkpoint")]
    {
        let image = source.checkpoint().expect("v7 singleton image");
        assert_eq!(u16::from_be_bytes([image[8], image[9]]), 7);

        let mut target = prepare(b"checkpointCaughtNpe");
        assert!(matches!(target.step(), Step::Advanced { .. }));
        let unchanged_frames = target.frames().to_vec();
        let unchanged_count = target.object_count();

        let (class_tag, trace_method) = object_metadata_offsets(&image);
        let mut wrong_class = image.clone();
        wrong_class[class_tag..class_tag + 2].copy_from_slice(&0x0100u16.to_be_bytes());
        rechecksum(&mut wrong_class);
        assert_eq!(
            target.restore_checkpoint(&wrong_class),
            Err(CheckpointError::InvalidObjectGraph)
        );
        assert_eq!(target.frames(), unchanged_frames);
        assert_eq!(target.object_count(), unchanged_count);

        let mut bad_trace = image.clone();
        bad_trace[trace_method..trace_method + 2].copy_from_slice(&u16::MAX.to_be_bytes());
        rechecksum(&mut bad_trace);
        assert_eq!(
            target.restore_checkpoint(&bad_trace),
            Err(CheckpointError::InvalidObjectGraph)
        );
        assert_eq!(target.frames(), unchanged_frames);
        assert_eq!(target.object_count(), unchanged_count);
        assert_eq!(target.run(20_000), Some(41));

        let mut old_format = image.clone();
        old_format[8..10].copy_from_slice(&5u16.to_be_bytes());
        let mut unchanged_target = prepare(b"checkpointCaughtNpe");
        assert_eq!(
            unchanged_target.restore_checkpoint(&old_format),
            Err(CheckpointError::UnsupportedFormatVersion)
        );
    }
    let mut restored = source.fork_detached();
    assert_eq!(restored.frames(), before);
    let Value::Object(restored_id) = restored
        .static_field(b"saved", b"Ljava/lang/Throwable;")
        .unwrap()
    else {
        panic!("restored static does not contain exception");
    };
    assert_eq!(
        restored.exception_class_name(restored_id),
        Some("java.lang.NullPointerException")
    );
    assert_eq!(
        restored.throwable_trace(restored_id),
        Some(trace.as_slice())
    );
    assert_eq!(source.run(20_000), Some(41));
    assert_eq!(restored.run(20_000), Some(41));
}

#[test]
fn null_exception_allocation_reclaims_unreachable_objects_before_throwing() {
    let mut machine = prepare(b"objectLimitNull");
    let mut collected = false;
    for _ in 0..20_000 {
        let before = machine.frames().to_vec();
        match machine.step() {
            Step::GarbageCollected { objects } => {
                assert!(objects > 0);
                assert_eq!(machine.frames(), before);
                collected = true;
            }
            Step::Advanced { .. } => {}
            Step::Uncaught(id) => {
                assert!(collected);
                assert_eq!(
                    machine.exception_class_name(id),
                    Some("java.lang.NullPointerException")
                );
                assert!(machine.object_count() < 64);
                return;
            }
            step => panic!("unexpected null-throw stop: {step:?}"),
        }
    }
    panic!("null throw did not finish");
}

#[test]
fn scheduler_uncaught_npe_does_not_stop_peers_and_v7_keeps_shared_graph() {
    let roots: &[(&[u8], &[u8])] = &[
        (b"schedulerReader", b"()I"),
        (b"schedulerThrower", b"()I"),
        (b"schedulerPublisher", b"()I"),
        (b"schedulerBusy", b"()I"),
    ];
    let program = IntProgram::prepare_scheduler_program_from_bytes(GUEST_EXCEPTION, roots)
        .expect("prepare original scheduler roots");
    let pending = || {
        let mut source = SchedulerMachine::new(program.clone()).unwrap();
        for _ in 0..20_000 {
            let thrower_done = matches!(
                source.thread_terminal_outcome(2),
                Some(SchedulerTerminalOutcome::Uncaught(_))
            );
            let published = source.static_field(b"ready", b"I") == Some(Value::Int(41));
            if thrower_done && published {
                break;
            }
            assert!(!matches!(source.step(), SchedulerStep::ExecutionFailed(_)));
        }
        source
    };
    let mut source = pending();
    let SchedulerTerminalOutcome::Uncaught(uncaught) = source
        .thread_terminal_outcome(2)
        .expect("thrower terminated")
    else {
        panic!("thrower should have uncaught guest exception");
    };
    let published = source
        .static_object_field(b"published", b"Ljava/lang/Throwable;")
        .expect("publisher did not store exception object");
    let uncaught_handle = source.thread_uncaught_exception(2).unwrap();
    assert_eq!(
        source.exception_class_name(uncaught_handle),
        Some("java.lang.NullPointerException")
    );
    assert_eq!(
        source.exception_class_name(published),
        Some("java.lang.NullPointerException")
    );
    assert_ne!(uncaught.logical_id(), published.logical_id());

    #[cfg(feature = "legacy-checkpoint")]
    let mut restored = {
        let image = source
            .checkpoint()
            .expect("scheduler v7 image with both NPEs");
        assert_eq!(u16::from_be_bytes([image[8], image[9]]), 7);
        let program =
            IntProgram::prepare_scheduler_program_from_bytes(GUEST_EXCEPTION, roots).unwrap();
        let mut restored = SchedulerMachine::new(program).unwrap();
        restored.restore_checkpoint(&image).unwrap();
        restored
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut restored = pending();
    let restored_uncaught = restored.thread_uncaught_exception(2).unwrap();
    let restored_published = restored
        .static_object_field(b"published", b"Ljava/lang/Throwable;")
        .unwrap();
    assert_eq!(
        restored.exception_class_name(restored_uncaught),
        Some("java.lang.NullPointerException")
    );
    assert_eq!(
        restored.exception_class_name(restored_published),
        Some("java.lang.NullPointerException")
    );
    assert_eq!(
        restored.throwable_trace(restored_published),
        source.throwable_trace(published)
    );

    assert_eq!(source.run(50_000), SchedulerRunStop::Complete);
    assert_eq!(restored.run(50_000), SchedulerRunStop::Complete);
    assert_eq!(
        source.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(41))
    );
    assert_eq!(
        source.thread_terminal_outcome(2),
        Some(SchedulerTerminalOutcome::Uncaught(uncaught))
    );
    assert_eq!(
        source.thread_terminal_outcome(3),
        Some(SchedulerTerminalOutcome::Returned(41))
    );
    assert_eq!(
        source.thread_terminal_outcome(4),
        Some(SchedulerTerminalOutcome::Returned(1))
    );
    for id in 1..=4 {
        assert_eq!(
            restored.thread_terminal_outcome(id),
            source.thread_terminal_outcome(id)
        );
    }
}

#[cfg(feature = "legacy-checkpoint")]
fn read_u16(bytes: &[u8], offset: usize) -> usize {
    usize::from(u16::from_be_bytes([bytes[offset], bytes[offset + 1]]))
}

#[cfg(feature = "legacy-checkpoint")]
fn read_u32(bytes: &[u8], offset: usize) -> usize {
    u32::from_be_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize
}

#[cfg(feature = "legacy-checkpoint")]
fn skip_value(bytes: &[u8], offset: &mut usize) {
    let length = match bytes[*offset] {
        1 => 5,
        2 => 1,
        3 => 3,
        4 => 9,
        tag => panic!("unexpected encoded value tag {tag}"),
    };
    *offset += length;
}

#[cfg(feature = "legacy-checkpoint")]
fn object_metadata_offsets(image: &[u8]) -> (usize, usize) {
    let mut offset = 20;
    skip_program_identity(image, &mut offset);
    assert_eq!(image[offset], 0); // Running, no pending host request.
    offset += 1 + 8;
    let static_count = read_u16(image, offset);
    offset += 2;
    for _ in 0..static_count {
        skip_value(image, &mut offset);
    }
    assert_eq!(read_u16(image, offset), 1);
    offset += 2;
    assert_eq!(read_u16(image, offset), 1);
    let class_tag = offset + 2;
    offset += 2 + 2 + 1;
    let fields = read_u16(image, offset);
    offset += 2;
    for _ in 0..fields {
        skip_value(image, &mut offset);
    }
    assert_eq!(image[offset], 1); // Trace present.
    offset += 1;
    assert!(read_u16(image, offset) > 0);
    offset += 2;
    (class_tag, offset)
}

#[cfg(feature = "legacy-checkpoint")]
fn skip_program_identity(image: &[u8], offset: &mut usize) {
    *offset += 1;
    let root_count = read_u16(image, *offset);
    *offset += 2;
    for _ in 0..root_count {
        for _ in 0..3 {
            let length = read_u16(image, *offset);
            *offset += 2 + length;
        }
    }
    let class_count = read_u16(image, *offset);
    *offset += 2;
    for _ in 0..class_count {
        let length = read_u32(image, *offset);
        *offset += 4 + length;
    }
}

#[cfg(feature = "legacy-checkpoint")]
fn rechecksum(image: &mut [u8]) {
    let checksum = crc32_parts(&image[..16], &image[20..]);
    image[16..20].copy_from_slice(&checksum.to_be_bytes());
}

#[cfg(feature = "legacy-checkpoint")]
fn crc32_parts(first: &[u8], second: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in first.iter().chain(second) {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            let mask = 0u32.wrapping_sub(crc & 1);
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}
