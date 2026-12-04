// SPDX-License-Identifier: GPL-3.0-only
use kilox::{
    execution::{
        CallbackEntry, ExecutionError, IntMachine, IntProgram, ObjectId, SchedulerRunStop,
        SchedulerStep, Step, Value,
    },
    session::HeadlessSession,
    surface::Surface,
};

#[cfg(feature = "legacy-checkpoint")]
use std::{
    fs,
    path::PathBuf,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

const JAR: &[u8] = include_bytes!("fixtures/byte-array-output-45_3.jar");
const CLASS: &[u8] = b"ByteArrayOutputProof";
const BAOS: &[u8] = b"java/io/ByteArrayOutputStream";
const OUTPUT: &[u8] = b"LExposedByteArrayOutput;";
const COUNTING: &[u8] = b"LCountingOutput;";

fn machine(entry: &[u8]) -> IntMachine {
    IntMachine::new(IntProgram::prepare_class_bundle_from_jar(JAR, CLASS, entry, b"()I").unwrap())
}

fn object_field(vm: &IntMachine, name: &[u8], descriptor: &[u8]) -> ObjectId {
    let Some(Value::Object(id)) = vm.static_field(name, descriptor) else {
        panic!("missing object field {name:?}");
    };
    id
}

fn instance_int(vm: &IntMachine, id: ObjectId, name: &[u8]) -> i32 {
    let Some(Value::Int(value)) = vm.instance_field(id, name, b"I") else {
        panic!("missing int field {name:?}");
    };
    value
}

fn baos_int(vm: &IntMachine, id: ObjectId, name: &[u8]) -> i32 {
    let Some(Value::Int(value)) = vm.instance_field_for_class(id, BAOS, name, b"I") else {
        panic!("missing ByteArrayOutputStream.{name:?}");
    };
    value
}

fn baos_buffer(vm: &IntMachine, id: ObjectId) -> Value {
    vm.instance_field_for_class(id, BAOS, b"buf", b"[B")
        .expect("ByteArrayOutputStream.buf")
}

fn run_step(vm: &mut IntMachine) {
    assert!(matches!(
        vm.step(),
        Step::Advanced { .. } | Step::GarbageCollected { .. }
    ));
}

fn assert_output_arrays(vm: &IntMachine, output: ObjectId) {
    let Value::Object(buffer) = baos_buffer(vm, output) else {
        panic!("output backing buffer is not an array");
    };
    let old = object_field(vm, b"pressureOldBuffer", b"[B");
    let copy = object_field(vm, b"pressureCopy", b"[B");
    assert_ne!(buffer, old);
    assert_ne!(buffer, copy);
    assert_ne!(old, copy);
    assert_eq!(vm.byte_array(buffer), Some(&[7_i8, 8_i8][..]));
    assert_eq!(vm.byte_array(old), Some(&[7_i8][..]));
    assert_eq!(vm.byte_array(copy), Some(&[7_i8][..]));
}

#[test]
fn original_byte_array_output_entries_return_42() {
    for entry in [
        b"aliasesAndCopies".as_slice(),
        b"fieldsBetweenUpdates",
        b"rawCountAndReset",
        b"textUsesTheWrittenPrefixAndDefaultEncoding",
        b"inheritedAndOverriddenWrites",
        b"defaultWriteReadsEachCurrentSourceByte",
        b"partialGuestFailure",
        b"argumentFaultsAreAtomic",
        b"selfBufferRanges",
        b"pressureAndRetainedAliases",
    ] {
        let mut vm = machine(entry);
        assert_eq!(
            vm.run(10_000),
            Some(42),
            "{entry:?}: failure={:?}, exception={:?}",
            vm.failure(),
            vm.uncaught_exception()
        );
    }
}

#[test]
fn buffer_and_aggregate_limits_preserve_stream_state_and_backing_alias() {
    for (entry, capacity) in [
        (b"bufferLimit".as_slice(), 1_048_576),
        (b"aggregateLimit".as_slice(), 524_288),
    ] {
        let mut vm = machine(entry);
        assert_eq!(vm.run(2_000), None);
        assert_eq!(vm.failure(), Some(ExecutionError::ArrayLimitExceeded));
        let stream = object_field(&vm, b"retained", OUTPUT);
        let alias = object_field(&vm, b"oldBuffer", b"[B");
        assert_eq!(baos_int(&vm, stream, b"count"), capacity);
        assert_eq!(baos_buffer(&vm, stream), Value::Object(alias));

        let buffer = vm.byte_array(alias).unwrap();
        assert_eq!(buffer.len(), capacity as usize);
        assert_eq!(buffer[0], 7);
        assert!(buffer[1..buffer.len() - 1].iter().all(|&byte| byte == 0));
        assert_eq!(buffer[buffer.len() - 1], 8);
    }
}

#[test]
fn checkpoint_preserves_transient_buffer_count_mismatch() {
    let mut source = machine(b"fieldsBetweenUpdates");
    for _ in 0..2_000 {
        if let Some(Value::Object(output)) = source.static_field(b"retained", OUTPUT) {
            if baos_int(&source, output, b"count") == 3
                && matches!(baos_buffer(&source, output), Value::Object(buffer) if source.byte_array(buffer).is_some_and(|bytes| bytes.len() == 1))
            {
                #[cfg(feature = "legacy-checkpoint")]
                let mut restored = {
                    let image = source.checkpoint().unwrap();
                    let mut restored = machine(b"fieldsBetweenUpdates");
                    restored.restore_checkpoint(&image).unwrap();
                    assert_eq!(restored.checkpoint().unwrap(), image);
                    restored
                };
                #[cfg(not(feature = "legacy-checkpoint"))]
                let mut restored = source.fork_detached();
                let Value::Object(restored_output) =
                    restored.static_field(b"retained", OUTPUT).unwrap()
                else {
                    unreachable!();
                };
                assert_eq!(baos_int(&restored, restored_output, b"count"), 3);
                assert!(
                    matches!(baos_buffer(&restored, restored_output), Value::Object(buffer) if restored.byte_array(buffer).is_some_and(|bytes| bytes.len() == 1))
                );
                assert_eq!(source.run(1_000), Some(42));
                assert_eq!(restored.run(1_000), Some(42));
                return;
            }
        }
        run_step(&mut source);
    }
    panic!("did not observe new buf with the old count");
}

#[test]
fn checkpoint_preserves_null_buffer_and_negative_count_until_reset() {
    let mut source = machine(b"rawCountAndReset");
    for _ in 0..1_000 {
        if source.frame_method_signature(source.frames().len() - 1)
            == Some((b"checkpointGate".as_slice(), b"()I".as_slice()))
        {
            let output = object_field(&source, b"retained", OUTPUT);
            assert_eq!(baos_buffer(&source, output), Value::Null);
            assert_eq!(baos_int(&source, output, b"count"), -7);
            #[cfg(feature = "legacy-checkpoint")]
            let mut restored = {
                let image = source.checkpoint().unwrap();
                let mut restored = machine(b"rawCountAndReset");
                restored.restore_checkpoint(&image).unwrap();
                assert_eq!(restored.checkpoint().unwrap(), image);
                restored
            };
            #[cfg(not(feature = "legacy-checkpoint"))]
            let mut restored = source.fork_detached();
            let restored_output = object_field(&restored, b"retained", OUTPUT);
            assert_eq!(baos_buffer(&restored, restored_output), Value::Null);
            assert_eq!(baos_int(&restored, restored_output, b"count"), -7);
            assert_eq!(source.run(1_000), Some(42));
            assert_eq!(restored.run(1_000), Some(42));
            return;
        }
        run_step(&mut source);
    }
    panic!("raw ByteArrayOutputStream state did not reach its gate");
}

fn counting_output(vm: &IntMachine) -> ObjectId {
    object_field(vm, b"retainedSink", COUNTING)
}

fn is_counting_write(vm: &IntMachine) -> bool {
    let depth = vm.frames().len().saturating_sub(1);
    vm.frame_owner_name(depth) == Some(b"CountingOutput".as_slice())
        && vm.frame_method_signature(depth) == Some((b"write".as_slice(), b"(I)V".as_slice()))
}

fn is_output_stream_range_loop(vm: &IntMachine) -> bool {
    (0..vm.frames().len()).any(|depth| {
        vm.frame_owner_name(depth) == Some(b"java/io/OutputStream".as_slice())
            && vm.frame_method_signature(depth)
                == Some((b"write".as_slice(), b"([BII)V".as_slice()))
    })
}

fn assert_first_write_mutated_state(vm: &IntMachine) {
    assert!(is_counting_write(vm));
    assert!(is_output_stream_range_loop(vm));
    let output = counting_output(vm);
    let source_alias = match vm.instance_field(output, b"sourceAlias", b"[B") {
        Some(Value::Object(id)) => id,
        _ => unreachable!("source alias is rooted in CountingOutput"),
    };
    assert_eq!(instance_int(vm, output, b"count"), 1);
    assert_eq!(vm.byte_array(source_alias), Some([7, 8, 99].as_slice()));
    let bytes = match vm.instance_field(output, b"bytes", b"[B") {
        Some(Value::Object(id)) => id,
        _ => unreachable!(),
    };
    assert_eq!(vm.byte_array(bytes).unwrap()[0], 7);
}

fn suspended_after_first_mutated_write(mut source: IntMachine) -> IntMachine {
    for _ in 0..2_000 {
        if is_counting_write(&source) {
            let output = counting_output(&source);
            let source_alias = match source.instance_field(output, b"sourceAlias", b"[B") {
                Some(Value::Object(id)) => id,
                _ => unreachable!("source alias is rooted in CountingOutput"),
            };
            if instance_int(&source, output, b"count") == 1
                && source.byte_array(source_alias) == Some([7, 8, 99].as_slice())
            {
                assert_first_write_mutated_state(&source);
                return source;
            }
        }
        run_step(&mut source);
    }
    panic!("default OutputStream.write did not expose the mutated current source byte");
}

#[test]
fn checkpoints_resume_default_virtual_write_after_source_alias_mutation() {
    let mut source =
        suspended_after_first_mutated_write(machine(b"defaultWriteReadsEachCurrentSourceByte"));
    #[cfg(feature = "legacy-checkpoint")]
    let mut restored = {
        let image = source.checkpoint().unwrap();
        let mut restored = machine(b"defaultWriteReadsEachCurrentSourceByte");
        restored.restore_checkpoint(&image).unwrap();
        restored
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut restored = source.fork_detached();
    assert_eq!(source.run(1_000), Some(42));
    assert_eq!(restored.run(1_000), Some(42));
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn byte_array_output_default_loop_checkpoint_process_probe() {
    let Ok(mode) = std::env::var("J2ME_BAO_LOOP_MODE") else {
        return;
    };
    let path = PathBuf::from(std::env::var_os("J2ME_BAO_LOOP_IMAGE").unwrap());
    if mode == "produce" {
        let mut source =
            suspended_after_first_mutated_write(machine(b"defaultWriteReadsEachCurrentSourceByte"));
        let image = source.checkpoint().unwrap();
        fs::write(&path, &image).unwrap();
        fs::write(path.with_extension("pid"), std::process::id().to_string()).unwrap();
        assert_eq!(source.run(10_000), Some(42));
    } else {
        assert_eq!(mode, "restore");
        assert_ne!(
            fs::read_to_string(path.with_extension("pid")).unwrap(),
            std::process::id().to_string()
        );
        let image = fs::read(&path).unwrap();
        let mut restored = machine(b"defaultWriteReadsEachCurrentSourceByte");
        restored.restore_checkpoint(&image).unwrap();
        assert_eq!(restored.checkpoint().unwrap(), image);
        assert_first_write_mutated_state(&restored);
        assert_eq!(restored.run(10_000), Some(42));
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn byte_array_output_default_loop_restores_in_a_different_process() {
    let directory = std::env::temp_dir().join(format!(
        "j2me-bao-loop-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&directory).unwrap();
    let image = directory.join("default-loop");
    for mode in ["produce", "restore"] {
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "byte_array_output_default_loop_checkpoint_process_probe",
                "--nocapture",
            ])
            .env("J2ME_BAO_LOOP_MODE", mode)
            .env("J2ME_BAO_LOOP_IMAGE", &image)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "default loop {mode}: {} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    for path in [image.clone(), image.with_extension("pid")] {
        fs::remove_file(path).unwrap();
    }
    fs::remove_dir(directory).unwrap();
}

#[test]
fn checkpoint_resumes_guest_partial_write_before_the_third_byte_fails() {
    let mut source = machine(b"partialGuestFailure");
    for _ in 0..2_000 {
        if is_counting_write(&source) {
            let output = counting_output(&source);
            if instance_int(&source, output, b"count") == 2 {
                let bytes = match source.instance_field(output, b"bytes", b"[B") {
                    Some(Value::Object(id)) => id,
                    _ => unreachable!(),
                };
                assert_eq!(source.byte_array(bytes).unwrap()[..2], [1_i8, 2_i8]);
                #[cfg(feature = "legacy-checkpoint")]
                let mut restored = {
                    let image = source.checkpoint().unwrap();
                    let mut restored = machine(b"partialGuestFailure");
                    restored.restore_checkpoint(&image).unwrap();
                    restored
                };
                #[cfg(not(feature = "legacy-checkpoint"))]
                let mut restored = source.fork_detached();
                assert_eq!(source.run(1_000), Some(42));
                assert_eq!(restored.run(1_000), Some(42));
                return;
            }
        }
        run_step(&mut source);
    }
    panic!("did not suspend after the second output byte");
}

fn pressure_gate(vm: &IntMachine) -> bool {
    vm.frame_method_signature(vm.frames().len().saturating_sub(1))
        == Some((b"checkpointGate".as_slice(), b"()I".as_slice()))
}

#[test]
fn pressure_collection_keeps_buffer_old_alias_copy_and_core_checkpoint() {
    let mut source = machine(b"pressureAndRetainedAliases");
    let mut collections = 0;
    for _ in 0..20_000 {
        if collections > 0 && pressure_gate(&source) {
            let output = object_field(&source, b"pressureOutput", OUTPUT);
            assert_eq!(baos_int(&source, output, b"count"), 2);
            assert_output_arrays(&source, output);
            #[cfg(feature = "legacy-checkpoint")]
            let mut restored = {
                let image = source.checkpoint().unwrap();
                let mut restored = machine(b"pressureAndRetainedAliases");
                restored.restore_checkpoint(&image).unwrap();
                assert_eq!(restored.checkpoint().unwrap(), image);
                restored
            };
            #[cfg(not(feature = "legacy-checkpoint"))]
            let mut restored = source.fork_detached();
            let restored_output = object_field(&restored, b"pressureOutput", OUTPUT);
            assert_output_arrays(&restored, restored_output);
            assert_eq!(source.run(1_000), Some(42));
            assert_eq!(restored.run(1_000), Some(42));
            return;
        }
        let pc = source.pc();
        match source.step() {
            Step::GarbageCollected { objects } => {
                assert!(objects > 0);
                assert_eq!(source.pc(), pc);
                collections += 1;
            }
            Step::Advanced { .. } => {}
            step => panic!("unexpected pressure transition: {step:?}"),
        }
    }
    panic!("ByteArrayOutput pressure fixture did not reach its post-GC gate");
}

fn session() -> HeadlessSession {
    HeadlessSession::new_for_class(
        JAR,
        CLASS,
        &[CallbackEntry {
            receiver_class: CLASS,
            name: b"pressureCallback",
            descriptor: b"()V",
        }],
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap()
}

fn assert_session_pressure_state(vm: &HeadlessSession) {
    let scheduler = vm.scheduler();
    let output = scheduler
        .static_object_field(b"pressureOutput", OUTPUT)
        .expect("pressured output root");
    let buffer = scheduler
        .instance_object_field(output, b"buf", b"[B")
        .expect("current backing array");
    let old = scheduler
        .static_object_field(b"pressureOldBuffer", b"[B")
        .expect("old backing alias");
    let copy = scheduler
        .static_object_field(b"pressureCopy", b"[B")
        .expect("independent copy");
    assert_ne!(buffer, old);
    assert_ne!(buffer, copy);
    assert_ne!(old, copy);
    assert_eq!(scheduler.byte_array(buffer), Some(&[7_i8, 8_i8][..]));
    assert_eq!(scheduler.byte_array(old), Some(&[7_i8][..]));
    assert_eq!(scheduler.byte_array(copy), Some(&[7_i8][..]));
}

fn suspended_session_pressure() -> HeadlessSession {
    let mut vm = session();
    assert_eq!(vm.run(1_000), SchedulerRunStop::Complete);
    let receiver = vm.scheduler().launch_receiver().unwrap();
    assert_eq!(receiver.logical_id(), 1);
    assert_eq!(
        vm.scheduler()
            .instance_field(receiver, b"launchMarker", b"I"),
        Some(Value::Int(42))
    );
    let thread = vm
        .spawn_callback(receiver, b"pressureCallback", None)
        .unwrap();
    let mut collected = false;
    for _ in 0..20_000 {
        let scheduler = vm.scheduler();
        let frames = scheduler.thread_frames(thread).unwrap();
        if collected
            && scheduler.thread_frame_method_signature(thread, frames.len() - 1)
                == Some((b"checkpointGate".as_slice(), b"()I".as_slice()))
        {
            assert_session_pressure_state(&vm);
            return vm;
        }
        match vm.step() {
            SchedulerStep::GarbageCollected { objects } => {
                assert!(objects > 0);
                collected = true;
            }
            SchedulerStep::Advanced { .. } => {}
            step => panic!("unexpected session pressure transition: {step:?}"),
        }
    }
    panic!("ByteArrayOutput callback did not reach the post-GC gate");
}

fn finish_session(vm: &mut HeadlessSession) {
    assert_eq!(vm.run(10_000), SchedulerRunStop::Complete);
    let scheduler = vm.scheduler();
    let receiver = scheduler.launch_receiver().unwrap();
    assert_eq!(receiver.logical_id(), 1);
    assert_eq!(
        scheduler.instance_field(receiver, b"callbackResult", b"I"),
        Some(Value::Int(42))
    );
    assert_session_pressure_state(vm);
}

#[test]
fn byte_array_output_session_continues_after_collection() {
    finish_session(&mut suspended_session_pressure());
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn byte_array_output_session_checkpoint_process_probe() {
    let Ok(mode) = std::env::var("J2ME_BAO_SESSION_MODE") else {
        return;
    };
    let path = PathBuf::from(std::env::var_os("J2ME_BAO_SESSION_IMAGE").unwrap());
    if mode == "produce" {
        let mut source = suspended_session_pressure();
        let image = source.checkpoint().unwrap();
        fs::write(&path, &image).unwrap();
        fs::write(path.with_extension("pid"), std::process::id().to_string()).unwrap();
        finish_session(&mut source);
        fs::write(
            path.with_extension("expected"),
            source.checkpoint().unwrap(),
        )
        .unwrap();
    } else {
        assert_eq!(mode, "restore");
        assert_ne!(
            fs::read_to_string(path.with_extension("pid")).unwrap(),
            std::process::id().to_string()
        );
        let image = fs::read(&path).unwrap();
        let mut restored = session();
        restored.restore_checkpoint(&image).unwrap();
        assert_eq!(restored.checkpoint().unwrap(), image);
        finish_session(&mut restored);
        assert_eq!(
            restored.checkpoint().unwrap(),
            fs::read(path.with_extension("expected")).unwrap()
        );
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn byte_array_output_session_heap_restores_in_a_different_process() {
    let directory = std::env::temp_dir().join(format!(
        "j2me-bao-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&directory).unwrap();
    let image = directory.join("pressure");
    for mode in ["produce", "restore"] {
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "byte_array_output_session_checkpoint_process_probe",
                "--nocapture",
            ])
            .env("J2ME_BAO_SESSION_MODE", mode)
            .env("J2ME_BAO_SESSION_IMAGE", &image)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "session {mode}: {} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    for path in [
        image.clone(),
        image.with_extension("expected"),
        image.with_extension("pid"),
    ] {
        fs::remove_file(path).unwrap();
    }
    fs::remove_dir(directory).unwrap();
}
