// SPDX-License-Identifier: GPL-3.0-only
#[cfg(feature = "legacy-checkpoint")]
use std::fs;
#[cfg(feature = "legacy-checkpoint")]
use std::path::{Path, PathBuf};
#[cfg(feature = "legacy-checkpoint")]
use std::process::{Command, Output};
#[cfg(feature = "legacy-checkpoint")]
use std::time::{SystemTime, UNIX_EPOCH};

use kilox::execution::{ExecutionError, IntMachine, IntProgram, SchedulerRunStop, Step, Value};
use kilox::session::{CallbackEntry, HeadlessSession, MidletRuntime, MidletState};
use kilox::surface::Surface;

const ARRAY_JAR: &[u8] = include_bytes!("fixtures/primitive-arrays-45_3.jar");
const MIDLET_JAR: &[u8] = include_bytes!("fixtures/array-midlet-45_3.jar");
const CALLBACK_JAR: &[u8] = include_bytes!("fixtures/array-callback-45_3.jar");
const ARRAY_CLASS: &[u8] = b"PrimitiveArrayProof";
const MIDLET_CLASS: &[u8] = b"ArrayMidletProof";
const CALLBACK_CLASS: &[u8] = b"ArrayCallbackProof";
#[cfg(feature = "legacy-checkpoint")]
const WORKER_ROLE: &str = "KILOX_ARRAY_CHECKPOINT_ROLE";
#[cfg(feature = "legacy-checkpoint")]
const WORKER_IMAGE: &str = "KILOX_ARRAY_CHECKPOINT_IMAGE";
#[cfg(feature = "legacy-checkpoint")]
const WORKER_REPORT: &str = "KILOX_ARRAY_CHECKPOINT_REPORT";

fn prepare(entry: &[u8]) -> IntMachine {
    let program = IntProgram::prepare_class_bundle_from_jar(ARRAY_JAR, ARRAY_CLASS, entry, b"()I")
        .expect("prepare original primitive-array fixture");
    IntMachine::new(program)
}

fn run_entry(entry: &[u8], expected: i32) -> IntMachine {
    let mut machine = prepare(entry);
    assert_eq!(machine.run(1_000), Some(expected), "{entry:?}");
    machine
}

fn saved_array(
    machine: &IntMachine,
    field: &[u8],
    descriptor: &[u8],
) -> kilox::execution::ObjectId {
    match machine.static_field(field, descriptor) {
        Some(Value::Object(id)) => id,
        value => panic!("expected saved array object, got {value:?}"),
    }
}

#[test]
fn primitive_array_aliases_fields_zero_defaults_bytes_and_wrapping() {
    let aliases = run_entry(b"aliasesAndFields", 82);
    let int_id = saved_array(&aliases, b"savedInts", b"[I");
    let Value::Object(holder) = aliases
        .static_field(b"savedHolder", b"LPrimitiveArrayProof;")
        .expect("saved instance")
    else {
        panic!("expected holder object");
    };
    let Value::Object(field_array) = aliases
        .instance_field(holder, b"instanceInts", b"[I")
        .expect("instance array field")
    else {
        panic!("expected instance array reference");
    };
    assert_eq!(
        field_array, int_id,
        "static, field, helper and local aliases"
    );
    assert_eq!(aliases.int_array(int_id), Some(&[41, 0][..]));

    let defaults = run_entry(b"zeroLengthAndDefaults", 0);
    let empty = saved_array(&defaults, b"savedInts", b"[I");
    let default_ints = saved_array(&defaults, b"savedDefaultInts", b"[I");
    let default_bytes = saved_array(&defaults, b"savedBytes", b"[B");
    assert_eq!(defaults.int_array(empty), Some(&[][..]));
    assert_eq!(defaults.int_array(default_ints), Some(&[0][..]));
    assert_eq!(defaults.byte_array(default_bytes), Some(&[0][..]));

    let byte_alias = run_entry(b"byteAlias", -1);
    let bytes = saved_array(&byte_alias, b"savedBytes", b"[B");
    assert_eq!(byte_alias.byte_array(bytes), Some(&[-1, 0][..]));

    let narrowing = run_entry(b"byteNarrowing", 0);
    let bytes = saved_array(&narrowing, b"savedBytes", b"[B");
    assert_eq!(narrowing.byte_array(bytes), Some(&[-128, 1, 127][..]));
    let _ = run_entry(b"intToSignedByte", 1);

    let wrapping = run_entry(b"intWrapping", i32::MIN);
    let values = saved_array(&wrapping, b"savedInts", b"[I");
    assert_eq!(wrapping.int_array(values), Some(&[i32::MAX][..]));
}

#[test]
fn medium_argb_buffer_and_array_exception_hierarchy() {
    let machine = run_entry(b"pixelBuffer", 76_842);
    let pixels = saved_array(&machine, b"savedInts", b"[I");
    let values = machine.int_array(pixels).expect("saved int array");
    assert_eq!(values.len(), 76_800);
    assert_eq!(values[76_799], 42);
    assert_eq!(values[76_798], 0);

    for (entry, expected) in [
        (b"caughtNullLoad".as_slice(), 71),
        (b"caughtNullLength", 72),
        (b"caughtArrayBounds", 81),
        (b"caughtBoundsSuperclass", 84),
        (b"caughtNegativeSize", 91),
    ] {
        let _ = run_entry(entry, expected);
    }
}

#[test]
fn array_fault_checkpoint_restores_before_fault_and_after_catch() {
    let mut before_fault = prepare(b"checkpointBeforeArrayFault");
    let array = (0..1_000).find_map(|_| {
        let depth = before_fault.frames().len() - 1;
        let at_array_load = before_fault.frame_method_signature(depth)
            == Some((b"readOutOfBounds".as_slice(), b"([I)I".as_slice()))
            && matches!(
                before_fault.frames()[depth].operand_stack(),
                [Value::Object(id), Value::Int(2)] if *id == saved_array(&before_fault, b"savedInts", b"[I")
            );
        if at_array_load {
            return Some(saved_array(&before_fault, b"savedInts", b"[I"));
        }
        assert!(matches!(before_fault.step(), Step::Advanced { .. }));
        None
    }).expect("reach before_fault snapshot point within the instruction bound");
    #[cfg(feature = "legacy-checkpoint")]
    let mut before_target = {
        let before_image = before_fault
            .checkpoint()
            .expect("snapshot with array load pending");
        assert_eq!(u16::from_be_bytes([before_image[8], before_image[9]]), 8);
        let mut before_target = prepare(b"checkpointBeforeArrayFault");
        before_target
            .restore_checkpoint(&before_image)
            .expect("restore immediately before bounds fault");
        before_target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut before_target = before_fault.fork_detached();
    assert_eq!(before_target.run(65_536), Some(42));
    assert_eq!(before_target.int_array(array), Some(&[41, 1][..]));

    let mut after_catch = prepare(b"checkpointBeforeArrayFault");
    let array = (0..1_000)
        .find_map(|_| {
            let depth = after_catch.frames().len() - 1;
            let in_caught_continuation = after_catch.frame_method_signature(depth)
                == Some((b"afterCaughtFault".as_slice(), b"([I)I".as_slice()))
                && after_catch.frames()[depth].operand_stack().is_empty();
            if in_caught_continuation {
                assert_eq!(
                    after_catch.object_count(),
                    2,
                    "array plus caught guest exception"
                );
                return Some(saved_array(&after_catch, b"savedInts", b"[I"));
            }
            assert!(matches!(after_catch.step(), Step::Advanced { .. }));
            None
        })
        .expect("reach after_catch snapshot point within the instruction bound");
    #[cfg(feature = "legacy-checkpoint")]
    let mut after_target = {
        let after_image = after_catch
            .checkpoint()
            .expect("snapshot with implicit AIOOBE caught");
        let mut after_target = prepare(b"checkpointBeforeArrayFault");
        after_target
            .restore_checkpoint(&after_image)
            .expect("restore array and caught exception graph");
        after_target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut after_target = after_catch.fork_detached();
    assert_eq!(after_target.run(65_536), Some(42));
    assert_eq!(after_target.int_array(array), Some(&[41, 1][..]));
}

#[test]
fn array_size_and_aggregate_caps_fail_before_heap_or_frame_commit() {
    assert_array_limit_is_atomic(b"perArrayLimit", 0, 1_048_577);
    assert_array_limit_is_atomic(b"aggregateLimit", 1, 1);

    let mut maximum = prepare(b"maximumArray");
    let id = (0..1_000)
        .find_map(|_| {
            if let Some(Value::Object(id)) = maximum.static_field(b"savedInts", b"[I") {
                return Some(id);
            }
            assert!(matches!(maximum.step(), Step::Advanced { .. }));
            None
        })
        .expect("publish the maximum array within the instruction bound");
    let values = maximum.int_array(id).expect("maximum accepted int array");
    assert_eq!(values.len(), 1_048_576);
    assert_eq!(values.first(), Some(&0));
    assert_eq!(values.last(), Some(&0));
    assert!(values.iter().all(|value| *value == 0));
    assert_eq!(maximum.run(100), Some(1_048_576));
}

fn assert_array_limit_is_atomic(entry: &[u8], expected_objects: usize, requested: i32) {
    let mut machine = prepare(entry);
    for _ in 0..1_000 {
        let depth = machine.frames().len().checked_sub(1).expect("live frame");
        let at_requested_allocation = machine.frame_method_signature(depth)
            == Some((b"newInts".as_slice(), b"(I)[I".as_slice()))
            && machine.frames()[depth].operand_stack() == [Value::Int(requested)]
            && machine.object_count() == expected_objects;
        if at_requested_allocation {
            let pcs: Vec<_> = (0..machine.frames().len())
                .map(|frame| machine.frame_pc(frame))
                .collect();
            let stacks: Vec<_> = machine
                .frames()
                .iter()
                .map(|frame| frame.operand_stack().to_vec())
                .collect();
            let saved = machine.static_field(b"savedInts", b"[I");
            let saved_contents = match saved {
                Some(Value::Object(id)) => {
                    let values = machine.int_array(id).expect("saved array before limit");
                    assert_eq!(values.len(), 1_048_576);
                    (
                        Some(id),
                        Some((values.first().copied(), values.last().copied())),
                    )
                }
                _ => (None, None),
            };
            assert_eq!(
                machine.step(),
                Step::Failed(ExecutionError::ArrayLimitExceeded)
            );
            assert_eq!(machine.object_count(), expected_objects);
            assert_eq!(machine.frames().len(), pcs.len());
            assert_eq!(
                (0..machine.frames().len())
                    .map(|frame| machine.frame_pc(frame))
                    .collect::<Vec<_>>(),
                pcs
            );
            assert_eq!(
                machine
                    .frames()
                    .iter()
                    .map(|frame| frame.operand_stack().to_vec())
                    .collect::<Vec<_>>(),
                stacks
            );
            assert_eq!(machine.failure(), Some(ExecutionError::ArrayLimitExceeded));
            assert_eq!(machine.static_field(b"savedInts", b"[I"), saved);
            if let (Some(id), Some(contents)) = saved_contents {
                let values = machine.int_array(id).expect("saved array after limit");
                assert_eq!(values.len(), 1_048_576);
                assert_eq!((values.first().copied(), values.last().copied()), contents);
            }
            return;
        }
        assert!(
            matches!(machine.step(), Step::Advanced { .. }),
            "{entry:?} failed before the selected array allocation"
        );
    }
    panic!("{entry:?} did not reach the selected array allocation");
}

fn midlet() -> MidletRuntime {
    MidletRuntime::new(
        MIDLET_JAR,
        MIDLET_CLASS,
        Surface::new(1, 1, 0).expect("one-pixel fixture surface"),
    )
    .expect("prepare array MIDlet fixture")
}

#[test]
fn byte_array_survives_independent_callback_contexts_and_timer_restore() {
    let callbacks = [b"enter".as_slice(), b"follow"].map(|name| CallbackEntry {
        receiver_class: CALLBACK_CLASS,
        name,
        descriptor: b"()V",
    });
    let pending = || {
        let mut source = HeadlessSession::new_for_class(
            CALLBACK_JAR,
            CALLBACK_CLASS,
            &callbacks,
            Surface::new(1, 1, 0).expect("one-pixel fixture surface"),
        )
        .expect("prepare independent array callbacks");
        assert_eq!(source.run(100), SchedulerRunStop::Complete);
        let receiver = source
            .scheduler()
            .launch_receiver()
            .expect("constructed receiver");
        let array = source
            .scheduler()
            .instance_object_field(receiver, b"state", b"[B")
            .expect("constructor byte array field");
        assert_eq!(source.scheduler().byte_array(array), Some(&[127, 0, 0][..]));
        assert_eq!(source.spawn_callback(receiver, b"enter", None), Ok(2));
        assert_eq!(source.run(100), SchedulerRunStop::Quiescent);
        assert_eq!(source.spawn_callback(receiver, b"follow", None), Ok(3));
        assert_eq!(source.run(100), SchedulerRunStop::Quiescent);
        assert_eq!(source.scheduler().thread_count(), 3);
        assert_eq!(source.scheduler().byte_array(array), Some(&[127, 1, 1][..]));

        source.pause();
        (source, receiver, array)
    };
    let (_source, receiver, array) = pending();
    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let image = _source
            .checkpoint()
            .expect("capture dynamic callback arrays");
        let core = image.get(54..).expect("embedded scheduler image");
        assert_eq!(u16::from_be_bytes([core[8], core[9]]), 8);
        assert_eq!(u16::from_be_bytes([core[10], core[11]]), 19);

        let mut target = HeadlessSession::new_for_class(
            CALLBACK_JAR,
            CALLBACK_CLASS,
            &callbacks,
            Surface::new(1, 1, 0).expect("one-pixel fixture surface"),
        )
        .expect("prepare matching callback restore target");
        target.pause();
        target
            .restore_checkpoint(&image)
            .expect("restore two expanded callback contexts and timer state");
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut target = pending().0;
    assert_ne!(target.scheduler().launch_receiver(), Some(receiver));
    let target_receiver = target.scheduler().launch_receiver().unwrap();
    let target_array = target
        .scheduler()
        .instance_object_field(target_receiver, b"state", b"[B")
        .expect("restored callback byte array");
    assert_eq!(target.scheduler().thread_count(), 3);
    assert_eq!(target.scheduler().byte_array(array), None);
    assert_eq!(
        target.scheduler().byte_array(target_array),
        Some(&[127, 1, 1][..])
    );
    target.resume();
    assert_eq!(target.drive(100, 1_000), Ok(SchedulerRunStop::Complete));
    assert_eq!(
        target.scheduler().byte_array(target_array),
        Some(&[127, 2, 2][..])
    );
}

#[test]
fn midlet_array_survives_mode_three_start_callback_restore() {
    let pending = || {
        let mut source = midlet();
        assert_eq!(source.run(100), Ok(SchedulerRunStop::Complete));
        assert_eq!(source.state(), Some(MidletState::Paused));
        let receiver = source
            .session()
            .scheduler()
            .launch_receiver()
            .expect("constructed receiver");
        let array = source
            .session()
            .scheduler()
            .instance_object_field(receiver, b"state", b"[I")
            .expect("constructor int array field");
        assert_eq!(
            source.session().scheduler().int_array(array),
            Some(&[41, 0][..])
        );
        source
            .request_start()
            .expect("request MIDlet start callback");
        assert_eq!(source.run(16), Ok(SchedulerRunStop::BudgetExhausted));
        assert_eq!(
            source.session().scheduler().int_array(array),
            Some(&[41, 1][..])
        );
        (source, receiver, array)
    };
    let (_source, receiver, array) = pending();
    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let session_image = _source
            .session()
            .checkpoint()
            .expect("capture embedded array scheduler");
        let core = session_image.get(54..).expect("embedded scheduler image");
        assert_eq!(u16::from_be_bytes([core[8], core[9]]), 8);
        assert_eq!(u16::from_be_bytes([core[10], core[11]]), 19);
        let image = _source.checkpoint().expect("capture MIDlet callback state");

        let mut target = midlet();
        target
            .restore_checkpoint(&image)
            .expect("restore MIDlet callback and typed array");
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut target = pending().0;
    assert_eq!(target.state(), Some(MidletState::Active));
    assert_ne!(
        target.session().scheduler().launch_receiver(),
        Some(receiver)
    );
    let target_receiver = target.session().scheduler().launch_receiver().unwrap();
    let target_array = target
        .session()
        .scheduler()
        .instance_object_field(target_receiver, b"state", b"[I")
        .expect("restored MIDlet int array");
    assert_eq!(target.session().scheduler().int_array(array), None);
    assert_eq!(
        target.session().scheduler().int_array(target_array),
        Some(&[41, 1][..])
    );
    assert_eq!(target.run(1_000), Ok(SchedulerRunStop::Complete));
    assert_eq!(
        target.session().scheduler().int_array(target_array),
        Some(&[41, 42][..])
    );
}

#[cfg(feature = "legacy-checkpoint")]
struct TempDir(PathBuf);

#[cfg(feature = "legacy-checkpoint")]
impl TempDir {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "kilox-array-process-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir(&path).expect("create isolated process-checkpoint directory");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

#[cfg(feature = "legacy-checkpoint")]
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(feature = "legacy-checkpoint")]
fn run_checkpoint_worker(role: &str, image: &Path, report: &Path) -> Output {
    Command::new(std::env::current_exe().expect("test executable path"))
        .arg("--exact")
        .arg("array_checkpoint_process_worker")
        .arg("--nocapture")
        .env(WORKER_ROLE, role)
        .env(WORKER_IMAGE, image)
        .env(WORKER_REPORT, report)
        .output()
        .expect("launch isolated checkpoint worker")
}

#[cfg(feature = "legacy-checkpoint")]
fn assert_worker_success(output: &Output, role: &str) {
    assert!(
        output.status.success(),
        "array checkpoint worker {role} failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn primitive_array_mutation_continues_after_publication() {
    let mut machine = prepare(b"checkpointArray");
    for _ in 0..10_000 {
        if let Some(Value::Object(id)) = machine.static_field(b"savedInts", b"[I") {
            assert_eq!(machine.int_array(id), Some(&[41, 0][..]));
            assert_eq!(machine.run(100_000), Some(42));
            assert_eq!(machine.int_array(id), Some(&[41, 1][..]));
            return;
        }
        assert!(matches!(machine.step(), Step::Advanced { .. }));
    }
    panic!("primitive array was never published");
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn array_checkpoint_survives_a_fresh_process() {
    let directory = TempDir::new();
    let image = directory.path().join("state.bin");
    let report_a = directory.path().join("a.txt");
    let report_b = directory.path().join("b.txt");

    let producer = run_checkpoint_worker("producer", &image, &report_a);
    assert_worker_success(&producer, "producer");
    assert!(
        report_a.is_file(),
        "producer reports after writing the image"
    );
    let encoded = fs::read(&image).expect("read closed producer image");
    assert_eq!(u16::from_be_bytes([encoded[8], encoded[9]]), 8);

    let restorer = run_checkpoint_worker("restorer", &image, &report_b);
    assert_worker_success(&restorer, "restorer");
    assert_eq!(
        fs::read_to_string(report_b).unwrap(),
        "result=42;array=41,1\n"
    );
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn array_checkpoint_process_worker() {
    match std::env::var(WORKER_ROLE).as_deref() {
        Ok("producer") => {
            let image_path = std::env::var_os(WORKER_IMAGE).expect("worker image path");
            let report_path = std::env::var_os(WORKER_REPORT).expect("worker report path");
            let mut machine = prepare(b"checkpointArray");
            for _ in 0..10_000 {
                if let Some(Value::Object(id)) = machine.static_field(b"savedInts", b"[I") {
                    assert_eq!(machine.int_array(id), Some(&[41, 0][..]));
                    let image = machine
                        .checkpoint()
                        .expect("write array-bearing checkpoint");
                    assert_eq!(u16::from_be_bytes([image[8], image[9]]), 8);
                    assert_eq!(u16::from_be_bytes([image[10], image[11]]), 8);
                    fs::write(image_path, image).expect("write checkpoint for next process");
                    fs::write(report_path, b"saved\n").expect("write producer completion");
                    return;
                }
                assert!(matches!(machine.step(), Step::Advanced { .. }));
            }
            panic!("producer did not publish the primitive array before returning");
        }
        Ok("restorer") => {
            let image_path = std::env::var_os(WORKER_IMAGE).expect("worker image path");
            let report_path = std::env::var_os(WORKER_REPORT).expect("worker report path");
            let mut machine = prepare(b"checkpointArray");
            let image = fs::read(image_path).expect("read checkpoint from exited process");
            machine
                .restore_checkpoint(&image)
                .expect("restore exact array fixture in a fresh process");
            assert_eq!(machine.run(100_000), Some(42));
            let id = saved_array(&machine, b"savedInts", b"[I");
            assert_eq!(machine.int_array(id), Some(&[41, 1][..]));
            fs::write(report_path, b"result=42;array=41,1\n").expect("write restored observation");
        }
        Ok(_) | Err(_) => {}
    }
}
