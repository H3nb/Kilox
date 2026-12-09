// SPDX-License-Identifier: GPL-3.0-only
use kilox::{
    execution::{IntMachine, IntProgram, SchedulerRunStop, SchedulerStep, Step, Value},
    session::HeadlessSession,
    surface::Surface,
};

const JAR: &[u8] = include_bytes!("../fixtures/cldc-char-array-45_3.jar");
const CLASS: &[u8] = b"CharArrayProof";
const COPIED: &[u16] = &[0, 65535, 55296, 57343];
const RETAINED: &[u16] = &[0, 4660, 55296, 57343];

fn machine(entry: &[u8]) -> IntMachine {
    IntMachine::new(IntProgram::prepare_class_bundle_from_jar(JAR, CLASS, entry, b"()I").unwrap())
}

fn array<'a>(vm: &'a IntMachine, name: &[u8]) -> &'a [u16] {
    let Some(Value::Object(id)) = vm.static_field(name, b"[C") else {
        panic!("missing char array: {name:?}")
    };
    vm.char_array(id).unwrap()
}

fn entry(phase: &str) -> &'static [u8] {
    match phase {
        "copy" => b"aliasAndCopy",
        "collected" => b"payloadPressure",
        _ => panic!("unknown char phase"),
    }
}

fn expected(phase: &str) -> i32 {
    match phase {
        "copy" => 295473,
        "collected" => 1048579,
        _ => panic!("unknown char phase"),
    }
}

#[test]
fn original_char_helpers_preserve_unsigned_units_aliases_and_copy_rules() {
    let mut vm = machine(b"aliasAndCopy");
    assert_eq!(vm.run(3_000), Some(295473));
    assert_eq!(array(&vm, b"retained"), RETAINED);
    assert_eq!(array(&vm, b"copied"), COPIED);
    assert_ne!(
        vm.static_field(b"retained", b"[C"),
        vm.static_field(b"copied", b"[C")
    );
    for entry in [b"overlappingCopy".as_slice(), b"copyFailuresAreAtomic"] {
        assert_eq!(machine(entry).run(3_000), Some(42));
    }
    for (entry, exception) in [
        (b"nullCharLoad".as_slice(), "java.lang.NullPointerException"),
        (b"nullCharStore", "java.lang.NullPointerException"),
        (
            b"negativeCharLoad",
            "java.lang.ArrayIndexOutOfBoundsException",
        ),
        (
            b"upperCharStore",
            "java.lang.ArrayIndexOutOfBoundsException",
        ),
    ] {
        let mut vm = machine(entry);
        assert_eq!(vm.run(500), None);
        assert_eq!(vm.failure(), None);
        assert_eq!(
            vm.exception_class_name(vm.uncaught_exception().unwrap()),
            Some(exception)
        );
    }
}

fn suspended_core(phase: &str) -> IntMachine {
    let mut vm = machine(entry(phase));
    for _ in 0..3_000 {
        if phase == "copy"
            && vm.frames().len() == 2
            && vm.frame_method_signature(1) == Some((b"writeAt".as_slice(), b"([CII)V".as_slice()))
            && vm
                .static_field(b"copied", b"[C")
                .is_some_and(|value| matches!(value, Value::Object(_)))
        {
            assert_eq!(array(&vm, b"retained"), COPIED);
            assert_eq!(array(&vm, b"copied"), COPIED);
            return vm;
        }
        match vm.step() {
            Step::Advanced { .. } => {}
            Step::GarbageCollected { objects } if phase == "collected" => {
                assert_eq!(objects, 1);
                assert_eq!(vm.object_count(), 1);
                return vm;
            }
            step => panic!("unexpected char suspension: {step:?}"),
        }
    }
    panic!("char fixture did not reach its suspension");
}

fn finish_core(vm: &mut IntMachine, phase: &str, mut at_return: impl FnMut(&IntMachine)) {
    for _ in 0..3_000 {
        if vm.frames().len() == 1 && vm.operand_stack() == [Value::Int(expected(phase))] {
            at_return(vm);
            assert_eq!(vm.step(), Step::Returned(expected(phase)));
            if phase == "copy" {
                assert_eq!(array(vm, b"retained"), RETAINED);
                assert_eq!(array(vm, b"copied"), COPIED);
            } else {
                assert_eq!(array(vm, b"retained").len(), 1048576);
                assert_eq!(array(vm, b"retained")[0], 3);
                assert!(array(vm, b"retained")[1..].iter().all(|unit| *unit == 0));
                assert_eq!(
                    vm.static_field(b"retained", b"[C"),
                    vm.static_field(b"copied", b"[C")
                );
            }
            return;
        }
        assert!(matches!(
            vm.step(),
            Step::Advanced { .. } | Step::GarbageCollected { .. }
        ));
    }
    panic!("char continuation did not reach its return");
}

#[test]
fn char_arrays_continue_through_nested_calls_and_collection() {
    for phase in ["copy", "collected"] {
        let source = suspended_core(phase);
        finish_core(&mut source.fork_detached(), phase, |_| {});
    }
}

fn session(phase: &str) -> HeadlessSession {
    HeadlessSession::new(
        JAR,
        &[
            (CLASS, entry(phase), b"()I"),
            (CLASS, b"nullCharLoad", b"()I"),
        ],
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap()
}

fn suspended_session(phase: &str) -> HeadlessSession {
    let mut vm = session(phase);
    for _ in 0..3_000 {
        let scheduler = vm.scheduler();
        if phase == "copy"
            && scheduler.thread_frames(1).unwrap().len() == 2
            && scheduler.thread_frame_method_signature(1, 1)
                == Some((b"writeAt".as_slice(), b"([CII)V".as_slice()))
            && scheduler.static_object_field(b"copied", b"[C").is_some()
        {
            return vm;
        }
        match vm.step() {
            SchedulerStep::GarbageCollected { objects } if phase == "collected" => {
                assert_eq!(objects, 1);
                return vm;
            }
            SchedulerStep::Advanced { .. } | SchedulerStep::Uncaught { .. } => {}
            step => panic!("unexpected session suspension: {step:?}"),
        }
    }
    panic!("session did not reach its char suspension");
}

#[test]
fn scheduler_char_arrays_survive_pause_pacing_and_collection() {
    for phase in ["copy", "collected"] {
        let mut source = suspended_session(phase);
        let mut target = {
            let mut vm = suspended_session(phase);
            vm.pause();
            vm.set_speed_percent(200).unwrap();
            vm
        };
        assert_eq!(target.drive(100, 3_000), Ok(SchedulerRunStop::Paused));
        target.resume();
        assert_eq!(source.drive(10, 3_000), Ok(SchedulerRunStop::Complete));
        assert_eq!(target.drive(5, 3_000), Ok(SchedulerRunStop::Complete));
    }
}
