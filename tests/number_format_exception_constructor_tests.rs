// SPDX-License-Identifier: GPL-3.0-only

#[cfg(feature = "legacy-checkpoint")]
use std::{
    fs,
    path::PathBuf,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

use kilox::execution::{
    IntMachine, IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerStep,
    SchedulerTerminalOutcome, Step, Value,
};

const CLASS: &[u8] = include_bytes!("fixtures/compiled/NumberFormatConstructorProof.class");
const CLASS_NAME: &[u8] = b"NumberFormatConstructorProof";
const RETAINED: &[u8] = b"Ljava/lang/NumberFormatException;";
#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_NUMBER_FORMAT_CONSTRUCTOR_TRANSFER";

fn program() -> IntProgram {
    IntProgram::prepare_class_bundle_from_bytes(&[CLASS], CLASS_NAME, b"answer", b"()I")
        .expect("prepare original no-double constructor fixture")
}

fn retained(machine: &IntMachine) -> Option<kilox::execution::ObjectId> {
    match machine.static_field(b"retained", RETAINED) {
        Some(Value::Object(id)) => Some(id),
        _ => None,
    }
}

fn advance_to_retained(machine: &mut IntMachine) {
    for _ in 0..2_000 {
        if retained(machine).is_some() {
            return;
        }
        assert!(matches!(
            machine.step(),
            Step::Advanced { .. } | Step::GarbageCollected { .. }
        ));
    }
    panic!("fixture did not retain its NumberFormatException");
}

fn assert_retained_exception(machine: &IntMachine) {
    let object = retained(machine).expect("retained exception");
    assert_eq!(
        machine.exception_class_name(object),
        Some("java.lang.NumberFormatException")
    );
    assert!(!machine.throwable_trace(object).unwrap().is_empty());
    assert_eq!(
        machine.frame_method_signature(0),
        Some((b"answer".as_slice(), b"()I".as_slice()))
    );
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn restore_no_double_number_format_constructor_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let image = fs::read(path).unwrap();
    let mut machine = IntMachine::new(program());
    machine.restore_checkpoint(&image).unwrap();
    assert_retained_exception(&machine);
    assert_eq!(machine.checkpoint().unwrap(), image);
    assert_eq!(machine.run(2_000), Some(42));
}

#[test]
fn no_double_number_format_constructor_throw_catch_and_restore_in_a_fresh_process() {
    assert_eq!(&CLASS[6..8], &[0, 48]);
    assert!(!CLASS
        .windows(b"java/lang/Double".len())
        .any(|part| part == b"java/lang/Double"));

    let program = program();
    let mut source = IntMachine::new(program.clone());
    advance_to_retained(&mut source);
    assert_retained_exception(&source);
    assert_eq!(source.fork_detached().run(2_000), Some(42));
    #[cfg(feature = "legacy-checkpoint")]
    {
        let image = source
            .checkpoint()
            .expect("checkpoint retained NFE without Double");
        assert_eq!(u16::from_be_bytes([image[10], image[11]]), 29);

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "kilox-number-format-constructor-{}-{nonce}",
            std::process::id()
        ));
        fs::write(&path, image).unwrap();
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "restore_no_double_number_format_constructor_worker",
                "--nocapture",
            ])
            .env(TRANSFER, &path)
            .output()
            .unwrap();
        assert!(
            child.status.success(),
            "{} {}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
        fs::remove_file(path).unwrap();
        assert_eq!(source.run(2_000), Some(42));
    }
}

#[test]
fn no_double_number_format_constructor_preserves_scheduler_trace() {
    let roots = [
        (CLASS_NAME, b"answer".as_slice(), b"()I".as_slice()),
        (CLASS_NAME, b"observer".as_slice(), b"()I".as_slice()),
    ];
    let program = IntProgram::prepare_scheduler_bundle_from_bytes(&[CLASS], &roots).unwrap();
    let mut source = SchedulerMachine::new(program.clone()).unwrap();
    for _ in 0..2_000 {
        if source.static_object_field(b"retained", RETAINED).is_some() {
            break;
        }
        assert!(!matches!(source.step(), SchedulerStep::Complete));
    }
    let object = source
        .static_object_field(b"retained", RETAINED)
        .expect("scheduler retained exception");
    assert_eq!(
        source.exception_class_name(object),
        Some("java.lang.NumberFormatException")
    );
    let trace = source.throwable_trace(object).unwrap().to_vec();
    assert!(!trace.is_empty());
    #[cfg(feature = "legacy-checkpoint")]
    {
        let image = source.checkpoint().unwrap();
        assert_eq!(u16::from_be_bytes([image[10], image[11]]), 42);
        let mut restored = SchedulerMachine::new(program.clone()).unwrap();
        restored.restore_checkpoint(&image).unwrap();
    }
    let mut restored = source;
    let restored_object = restored
        .static_object_field(b"retained", RETAINED)
        .expect("restored scheduler exception");
    assert_eq!(
        restored.throwable_trace(restored_object),
        Some(trace.as_slice())
    );
    assert_eq!(restored.run(2_000), SchedulerRunStop::Complete);
    for (index, expected) in [(0, 42), (1, 17)] {
        let thread = restored.thread_id_at(index).unwrap();
        assert_eq!(
            restored.thread_terminal_outcome(thread),
            Some(SchedulerTerminalOutcome::Returned(expected))
        );
    }
}
