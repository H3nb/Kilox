// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{IntMachine, IntProgram, Step, ThrowableTraceFrame, Value};
#[cfg(feature = "legacy-checkpoint")]
use std::{fs, path::PathBuf, process::Command, time::SystemTime};

const CLASS: &[u8] = include_bytes!("fixtures/compiled/ThrowablePrintStackTraceProof.class");
const OWNER: &[u8] = b"ThrowablePrintStackTraceProof";
const ANSWER: (&[u8], &[u8]) = (b"answer", b"()I");
const RETAINED: &[u8] = b"Ljava/io/IOException;";
const HEADER: &[u8] = b"java.io.IOException: broken\n";
#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_THROWABLE_TRACE_TRANSFER";

fn machine() -> IntMachine {
    let program =
        IntProgram::prepare_class_bundle_from_bytes(&[CLASS], OWNER, ANSWER.0, ANSWER.1).unwrap();
    IntMachine::new(program)
}

fn trace(vm: &IntMachine) -> &[ThrowableTraceFrame] {
    let Some(Value::Object(id)) = vm.static_field(b"retained", RETAINED) else {
        panic!("missing caught IOException");
    };
    vm.throwable_trace(id)
        .expect("completed Throwable has a trace")
}

fn expected_output(vm: &IntMachine) -> Vec<u8> {
    let trace = trace(vm);
    assert_eq!(trace.len(), 2);
    format!(
        "java.io.IOException: broken\n\tat {OWNER}.raise(pc {})\n\tat {OWNER}.answer(pc {})\n",
        trace[1].pc(),
        trace[0].pc(),
        OWNER = String::from_utf8_lossy(OWNER),
    )
    .into_bytes()
}

fn bytes(stream: Option<&[i8]>) -> Vec<u8> {
    stream
        .expect("Throwable.printStackTrace enables CLDC standard streams")
        .iter()
        .map(|byte| *byte as u8)
        .collect()
}

#[cfg(feature = "legacy-checkpoint")]
fn run_restored_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let image = fs::read(path).unwrap();
    let mut vm = machine();
    vm.restore_checkpoint(&image).unwrap();
    assert_eq!(vm.checkpoint().unwrap(), image);
    assert_eq!(vm.standard_output(), Some([].as_slice()));
    assert_eq!(bytes(vm.standard_error()), HEADER);
    assert_eq!(
        vm.frame_method_signature(1),
        Some((&b"printStackTrace"[..], &b"()V"[..]))
    );

    let expected = expected_output(&vm);
    assert_eq!(vm.run(5_000), Some(42));
    assert_eq!(bytes(vm.standard_error()), expected);
    assert_eq!(vm.standard_output(), Some([].as_slice()));
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn throwable_print_stack_trace_restore_worker() {
    run_restored_worker();
}

#[test]
fn print_stack_trace_uses_stored_trace_and_system_err() {
    let mut vm = machine();
    for _ in 0..5_000 {
        if bytes(vm.standard_error()) == HEADER
            && vm.frame_method_signature(1) == Some((&b"printStackTrace"[..], &b"()V"[..]))
        {
            break;
        }
        assert!(matches!(
            vm.step(),
            Step::Advanced { .. } | Step::GarbageCollected { .. }
        ));
    }

    assert_eq!(vm.standard_output(), Some([].as_slice()));
    assert_eq!(bytes(vm.standard_error()), HEADER);
    assert_eq!(
        vm.frame_method_signature(1),
        Some((&b"printStackTrace"[..], &b"()V"[..]))
    );
    let saved_trace = trace(&vm).to_vec();
    assert_eq!(saved_trace.len(), 2);
    #[cfg(feature = "legacy-checkpoint")]
    let image = vm.checkpoint().unwrap();
    let expected = expected_output(&vm);
    assert_eq!(vm.run(5_000), Some(42));
    assert_eq!(trace(&vm), saved_trace);
    assert_eq!(bytes(vm.standard_error()), expected);
    assert_eq!(vm.standard_output(), Some([].as_slice()));

    #[cfg(feature = "legacy-checkpoint")]
    {
        let nanos = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "kilox-throwable-trace-{}-{nanos}.image",
            std::process::id()
        ));
        fs::write(&path, image).unwrap();
        let result = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "throwable_print_stack_trace_restore_worker",
                "--nocapture",
            ])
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
}

#[test]
fn active_print_stream_calls_keep_their_guest_receiver() {
    for target_pc in [3, 14] {
        let mut vm = machine();
        for _ in 0..5_000 {
            if vm.frame_method_signature(1) == Some((&b"printStackTrace"[..], &b"()V"[..]))
                && vm.frame_pc(1) == Some(target_pc)
            {
                break;
            }
            assert!(matches!(
                vm.step(),
                Step::Advanced { .. } | Step::GarbageCollected { .. }
            ));
        }
        assert_eq!(vm.frame_pc(1), Some(target_pc));
        let expected = expected_output(&vm);
        let mut restored = vm.fork_detached();
        assert_eq!(restored.run(5_000), Some(42));
        assert_eq!(bytes(restored.standard_error()), expected);
        assert_eq!(restored.standard_output(), Some([].as_slice()));
    }
}
