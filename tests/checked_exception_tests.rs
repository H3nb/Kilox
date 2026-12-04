// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{
    IntMachine, IntProgram, SchedulerMachine, SchedulerRunStop, SchedulerStep,
    SchedulerTerminalOutcome, Step, Value,
};
#[cfg(feature = "legacy-checkpoint")]
use std::{fs, path::PathBuf, process::Command, time::SystemTime};

const CLASS: &[u8] = include_bytes!("fixtures/compiled/IoExceptionProof.class");
const OVERRIDE: &[u8] = include_bytes!("fixtures/compiled/IOExceptionMessageOverride.class");
const REFLECTION: &[u8] = include_bytes!("fixtures/compiled/ReflectionExceptionProof.class");
const NAME: &[u8] = b"IoExceptionProof";
const RETAINED: &[u8] = b"Ljava/io/IOException;";
const ANSWER: (&[u8], &[u8], &[u8]) = (NAME, b"answer", b"()I");
const GETTER: Option<(&[u8], &[u8])> = Some((b"getMessage", b"()Ljava/lang/String;"));
const TO_STRING: Option<(&[u8], &[u8])> = Some((b"toString", b"()Ljava/lang/String;"));
const DESCRIBE: (&[u8], &[u8], &[u8]) = (NAME, b"describe", b"()I");
#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_IO_EXCEPTION_TRANSFER";

fn core() -> IntMachine {
    IntMachine::new(
        IntProgram::prepare_class_bundle_from_bytes(&[CLASS], ANSWER.0, ANSWER.1, ANSWER.2)
            .unwrap(),
    )
}

fn description_core() -> IntMachine {
    IntMachine::new(
        IntProgram::prepare_class_bundle_from_bytes(
            &[CLASS, OVERRIDE],
            DESCRIBE.0,
            DESCRIBE.1,
            DESCRIBE.2,
        )
        .unwrap(),
    )
}

fn assert_exception(machine: &IntMachine) {
    let Some(Value::Object(id)) = machine.static_field(b"retained", RETAINED) else {
        panic!("missing caught IOException");
    };
    assert_eq!(
        machine.exception_class_name(id),
        Some("java.io.EOFException")
    );
    assert!(!machine.throwable_trace(id).unwrap().is_empty());
    assert!(matches!(
        machine.throwable_message(id),
        Some(Value::Object(_))
    ));
    assert_eq!(machine.frame_method_signature(1), GETTER);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn io_exception_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let image = fs::read(path).unwrap();
    let mut vm = core();
    vm.restore_checkpoint(&image).unwrap();
    assert_exception(&vm);
    assert_eq!(vm.checkpoint().unwrap(), image);
    assert_eq!(vm.run(2_000), Some(42));
}

#[test]
fn io_exception_identity_and_message_survive_the_catch() {
    let mut vm = core();
    for _ in 0..2_000 {
        if vm.frame_method_signature(1) == GETTER {
            break;
        }
        assert!(matches!(
            vm.step(),
            Step::Advanced { .. } | Step::GarbageCollected { .. }
        ));
    }
    assert_exception(&vm);

    #[cfg(feature = "legacy-checkpoint")]
    resume_in_new_process(&vm, "io_exception_worker");
    assert_eq!(vm.run(2_000), Some(42));
}

#[cfg(feature = "legacy-checkpoint")]
fn resume_in_new_process(vm: &IntMachine, worker: &str) {
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("kilox-{worker}-{}-{nanos}", std::process::id()));
    fs::write(&path, vm.checkpoint().unwrap()).unwrap();
    let result = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", worker, "--nocapture"])
        .env(TRANSFER, &path)
        .output();
    fs::remove_file(path).unwrap();
    let child = result.unwrap();
    assert!(
        child.status.success(),
        "{} {}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
}

fn assert_description_call(vm: &IntMachine) {
    assert_eq!(
        vm.frame_owner_name(1),
        Some(b"java/lang/Throwable".as_slice())
    );
    assert_eq!(vm.frame_method_signature(1), TO_STRING);
    assert_eq!(
        vm.frame_owner_name(2),
        Some(b"IOExceptionMessageOverride".as_slice())
    );
    assert_eq!(vm.frame_method_signature(2), GETTER);
    assert_eq!(vm.static_field(b"overrideCalls", b"I"), Some(Value::Int(0)));
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn throwable_description_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let image = fs::read(path).unwrap();
    let mut vm = description_core();
    vm.restore_checkpoint(&image).unwrap();
    assert_description_call(&vm);
    assert_eq!(vm.checkpoint().unwrap(), image);
    assert_eq!(vm.run(4_000), Some(42));
    assert_eq!(vm.static_field(b"overrideCalls", b"I"), Some(Value::Int(1)));
}

#[test]
fn throwable_to_string_uses_runtime_class_and_virtual_message() {
    let mut vm = description_core();
    for _ in 0..4_000 {
        if vm.frame_owner_name(1) == Some(b"java/lang/Throwable".as_slice())
            && vm.frame_method_signature(1) == TO_STRING
            && vm.frame_owner_name(2) == Some(b"IOExceptionMessageOverride".as_slice())
            && vm.frame_method_signature(2) == GETTER
        {
            break;
        }
        assert!(matches!(
            vm.step(),
            Step::Advanced { .. } | Step::GarbageCollected { .. }
        ));
    }
    assert_description_call(&vm);
    #[cfg(feature = "legacy-checkpoint")]
    resume_in_new_process(&vm, "throwable_description_worker");
    assert_eq!(vm.run(4_000), Some(42));
    assert_eq!(vm.static_field(b"overrideCalls", b"I"), Some(Value::Int(1)));
}

fn reflection_machine() -> IntMachine {
    IntMachine::new(
        IntProgram::prepare_class_bundle_from_bytes(
            &[REFLECTION],
            b"ReflectionExceptionProof",
            b"answer",
            b"()I",
        )
        .unwrap(),
    )
}

fn assert_reflection_exceptions(vm: &IntMachine) {
    for (field, descriptor, class_name, has_detail) in [
        (
            b"unavailable".as_slice(),
            b"Ljava/lang/InstantiationException;".as_slice(),
            "java.lang.InstantiationException",
            false,
        ),
        (
            b"denied".as_slice(),
            b"Ljava/lang/IllegalAccessException;".as_slice(),
            "java.lang.IllegalAccessException",
            true,
        ),
        (
            b"missing".as_slice(),
            b"Ljava/lang/NoClassDefFoundError;".as_slice(),
            "java.lang.NoClassDefFoundError",
            true,
        ),
    ] {
        let Some(Value::Object(id)) = vm.static_field(field, descriptor) else {
            panic!("missing caught {class_name}");
        };
        let message = if has_detail {
            let message = vm.static_field(b"detail", b"Ljava/lang/String;");
            assert!(matches!(message, Some(Value::Object(_))));
            message
        } else {
            Some(Value::Null)
        };
        assert_eq!(vm.exception_class_name(id), Some(class_name));
        assert_eq!(vm.throwable_message(id), message);
        assert!(!vm.throwable_trace(id).unwrap().is_empty());
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn reflection_exception_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let image = fs::read(path).unwrap();
    let mut vm = reflection_machine();
    vm.restore_checkpoint(&image).unwrap();
    assert_reflection_exceptions(&vm);
    assert_eq!(vm.checkpoint().unwrap(), image);
    assert_eq!(vm.run(2_000), Some(42));
}

#[test]
fn reflection_exceptions_preserve_checked_types_and_messages() {
    let mut vm = reflection_machine();
    let verify = Some((b"verify".as_slice(), b"()I".as_slice()));
    for _ in 0..2_000 {
        if vm.frame_method_signature(1) == verify {
            break;
        }
        assert!(matches!(
            vm.step(),
            Step::Advanced { .. } | Step::GarbageCollected { .. }
        ));
    }
    assert_eq!(vm.frame_method_signature(1), verify);
    assert_reflection_exceptions(&vm);
    #[cfg(feature = "legacy-checkpoint")]
    resume_in_new_process(&vm, "reflection_exception_worker");
    assert_eq!(vm.run(2_000), Some(42));
}

#[test]
fn scheduler_resumes_the_shared_detail_message_accessor() {
    let program = IntProgram::prepare_scheduler_bundle_from_bytes(
        &[CLASS],
        &[ANSWER, (NAME, b"observer", b"()I")],
    )
    .unwrap();
    let mut vm = SchedulerMachine::new(program.clone()).unwrap();
    for _ in 0..2_000 {
        if vm.thread_frame_method_signature(1, 1) == GETTER {
            break;
        }
        assert!(!matches!(vm.step(), SchedulerStep::Complete));
    }
    assert_eq!(vm.thread_frame_method_signature(1, 1), GETTER);
    #[cfg(feature = "legacy-checkpoint")]
    let mut recovered = {
        let image = vm.checkpoint().unwrap();
        let mut recovered = SchedulerMachine::new(program).unwrap();
        recovered.restore_checkpoint(&image).unwrap();
        recovered
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut recovered = vm;
    assert_eq!(recovered.run(2_000), SchedulerRunStop::Complete);
    assert_eq!(
        recovered.thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(42))
    );
}
