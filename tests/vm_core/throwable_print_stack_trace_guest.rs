// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::{IntMachine, IntProgram, Step, ThrowableTraceFrame, Value};
use kilox::session::{MidletRuntime, MidletState};
use kilox::surface::Surface;
use std::io::Write;

const CLASS: &[u8] = include_bytes!("../fixtures/compiled/ThrowablePrintStackTraceProof.class");
const OWNER: &[u8] = b"ThrowablePrintStackTraceProof";
const ANSWER: (&[u8], &[u8]) = (b"answer", b"()I");
const RETAINED: &[u8] = b"Ljava/io/IOException;";
const HEADER: &[u8] = b"java.io.IOException: broken\n";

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

fn start_trace_midlet(name: &str, class: &[u8]) -> MidletRuntime {
    let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
    let (entry, config) = archive.new_file(format!("{name}.class")).start().unwrap();
    let mut content = config.wrap(entry);
    content.write_all(class).unwrap();
    let (entry, descriptor) = content.finish().unwrap();
    entry.finish(descriptor).unwrap();
    let jar = archive.finish().unwrap();
    let mut vm = MidletRuntime::new(&jar, name.as_bytes(), Surface::new(1, 1, 0).unwrap()).unwrap();
    vm.run(8_000).unwrap();
    vm.request_start().unwrap();
    vm.run(8_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Active));
    vm
}

macro_rules! trace_case {
    ($test:ident, $variant:literal, $pc:literal, $stdout:literal) => {
        #[test]
        fn $test() {
            let name = concat!("MidletTrace$", $variant);
            let vm = start_trace_midlet(name, include_bytes!(concat!(
                "../fixtures/compiled/MidletTrace$", $variant, ".class"
            )));
            let scheduler = vm.session().scheduler();
            assert_eq!(bytes(scheduler.standard_output()), $stdout);
            let stderr = String::from_utf8(bytes(scheduler.standard_error())).unwrap();
            assert_eq!(stderr, format!(
                "javax.microedition.midlet.MIDletStateChangeException\n\tat {name}.startApp(pc {})\n",
                $pc
            ));
        }
    };
}

trace_case!(print_stack_trace_direct, "Direct", 4, b"");
trace_case!(print_stack_trace_caught, "Caught", 4, b"");
trace_case!(print_stack_trace_base, "Base", 4, b"");
trace_case!(print_stack_trace_explicit, "Explicit", 12, b"42\n");

#[test]
fn print_stack_trace_on_non_throwable_leaves_streams_unlinked() {
    let vm = start_trace_midlet(
        "MidletTrace$Unrelated",
        include_bytes!("../fixtures/compiled/MidletTrace$Unrelated.class"),
    );
    assert_eq!(vm.session().scheduler().standard_error(), None);
    assert_eq!(vm.session().scheduler().standard_output(), None);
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
    let expected = expected_output(&vm);
    assert_eq!(vm.run(5_000), Some(42));
    assert_eq!(trace(&vm), saved_trace);
    assert_eq!(bytes(vm.standard_error()), expected);
    assert_eq!(vm.standard_output(), Some([].as_slice()));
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
