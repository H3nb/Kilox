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

const CLASS: &[u8] = include_bytes!("fixtures/compiled/DoubleTextProof.class");
const CLASS_NAME: &[u8] = b"DoubleTextProof";
const OBJECT: &[u8] = b"Ljava/lang/Object;";
const STRING: &[u8] = b"Ljava/lang/String;";
#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_DOUBLE_TEXT_TRANSFER";

#[test]
fn guest_float_and_double_bit_conversions_preserve_contract_bits() {
    let program = IntProgram::prepare_reference_program_from_bytes(CLASS, b"bitAnswer", b"()I")
        .expect("prepare original CLDC 1.1 floating bit conversion fixture");
    let mut machine = IntMachine::new(program);
    assert_eq!(machine.run(2_000), Some(42));
}

#[test]
fn singleton_double_text_binds_and_preserves_guest_faults() {
    let program = IntProgram::prepare_reference_program_from_bytes(CLASS, b"answer", b"()I")
        .expect("prepare original Double conversion fixture");
    let mut source = IntMachine::new(program);
    for _ in 0..2_000 {
        if matches!(
            source.static_field(b"parseFault", OBJECT),
            Some(Value::Object(_))
        ) {
            break;
        }
        assert!(matches!(
            source.step(),
            Step::Advanced { .. } | Step::GarbageCollected { .. }
        ));
    }
    let Some(Value::Object(fault)) = source.static_field(b"parseFault", OBJECT) else {
        panic!("missing caught parse failure");
    };
    assert_eq!(
        source.exception_class_name(fault),
        Some("java.lang.NumberFormatException")
    );
    let mut restored = source.fork_detached();
    assert_eq!(source.run(2_000), Some(42));
    assert_eq!(restored.run(2_000), Some(42));
}

fn scheduler() -> SchedulerMachine {
    let roots = [
        (CLASS_NAME, b"answer".as_slice(), b"()I".as_slice()),
        (CLASS_NAME, b"observer".as_slice(), b"()I".as_slice()),
    ];
    let program = IntProgram::prepare_scheduler_bundle_from_bytes(&[CLASS], &roots).unwrap();
    SchedulerMachine::new(program).unwrap()
}

fn assert_guest_objects(vm: &SchedulerMachine) {
    let formatted = vm.static_object_field(b"formatted", STRING).unwrap();
    assert_eq!(
        vm.object_class_name(formatted),
        Some(b"java/lang/String".as_slice())
    );
    let formatted_float = vm.static_object_field(b"formattedFloat", STRING).unwrap();
    assert_eq!(
        vm.object_class_name(formatted_float),
        Some(b"java/lang/String".as_slice())
    );
    let fault = vm.static_object_field(b"parseFault", OBJECT).unwrap();
    assert_eq!(
        vm.exception_class_name(fault),
        Some("java.lang.NumberFormatException")
    );
    assert_eq!(vm.throwable_trace(fault).unwrap().len(), 1);
}

fn finish(vm: &mut SchedulerMachine) {
    assert_eq!(vm.run(2_000), SchedulerRunStop::Complete);
    for (index, value) in [(0, 42), (1, 17)] {
        let thread = vm.thread_id_at(index).unwrap();
        assert_eq!(
            vm.thread_terminal_outcome(thread),
            Some(SchedulerTerminalOutcome::Returned(value))
        );
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn restore_double_text_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let mut vm = scheduler();
    let image = fs::read(path.join("caught")).unwrap();
    vm.restore_checkpoint(&image).unwrap();
    assert_guest_objects(&vm);
    assert_eq!(vm.checkpoint().unwrap(), image);
    finish(&mut vm);
    assert_eq!(
        vm.checkpoint().unwrap(),
        fs::read(path.join("completed")).unwrap()
    );
}

#[test]
fn formatted_double_and_caught_parse_fault_complete() {
    let mut source = scheduler();
    for _ in 0..2_000 {
        if source.static_object_field(b"parseFault", OBJECT).is_some() {
            break;
        }
        assert!(!matches!(source.step(), SchedulerStep::Complete));
    }
    assert_guest_objects(&source);
    #[cfg(feature = "legacy-checkpoint")]
    let caught = source.checkpoint().unwrap();
    finish(&mut source);
    #[cfg(feature = "legacy-checkpoint")]
    {
        let completed = source.checkpoint().unwrap();

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("kilox-double-text-{}-{nonce}", std::process::id()));
        fs::create_dir(&path).unwrap();
        fs::write(path.join("caught"), caught).unwrap();
        fs::write(path.join("completed"), completed).unwrap();
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "restore_double_text_worker", "--nocapture"])
            .env(TRANSFER, &path)
            .output()
            .unwrap();
        assert!(
            child.status.success(),
            "{} {}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
        for name in ["caught", "completed"] {
            fs::remove_file(path.join(name)).unwrap();
        }
        fs::remove_dir(path).unwrap();
    }
}
