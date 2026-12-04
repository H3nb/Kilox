// SPDX-License-Identifier: GPL-3.0-only

#[cfg(feature = "legacy-checkpoint")]
use std::{
    fs,
    path::PathBuf,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

use kilox::{
    execution::{IntFrame, SchedulerStep, Value},
    session::{MidletRuntime, MidletState},
    surface::Surface,
};

const COMBINE: (&[u8], &[u8]) = (b"nestedCombine", b"(DD)D");

fn runtime() -> MidletRuntime {
    MidletRuntime::new_from_package(
        include_bytes!("fixtures/lcdui-double-48_0.jar"),
        None,
        1,
        Surface::new(32, 32, 0xff00_0000).unwrap(),
    )
    .unwrap()
}

fn instance(vm: &MidletRuntime, name: &[u8], descriptor: &[u8]) -> Option<Value> {
    let scheduler = vm.session().scheduler();
    scheduler.instance_field(scheduler.launch_receiver().unwrap(), name, descriptor)
}

fn double(value: f64) -> Value {
    Value::Double(value.to_bits())
}

fn assert_phase_one(vm: &MidletRuntime) {
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(instance(vm, b"phase", b"I"), Some(Value::Int(1)));
    assert_eq!(instance(vm, b"diagnostic", b"I"), Some(Value::Int(0)));
    for (name, value) in [
        (b"instanceValue".as_slice(), 6.5),
        (b"checkpointValue", 7.25),
        (b"mixedResult", 14.75),
    ] {
        assert_eq!(instance(vm, name, b"D"), Some(double(value)));
    }
    assert_eq!(
        vm.session().scheduler().static_field(b"staticValue", b"D"),
        Some(double(2.25))
    );
}

fn combine_frame(vm: &MidletRuntime) -> Option<&IntFrame> {
    let scheduler = vm.session().scheduler();
    let thread = scheduler.thread_id_at(0)?;
    let frames = scheduler.thread_frames(thread)?;
    let frame = frames.last()?;
    let call = scheduler.thread_frame_method_signature(thread, frames.len() - 1);
    (call == Some(COMBINE)).then_some(frame)
}

fn assert_combine_frame(vm: &MidletRuntime) {
    let frame = combine_frame(vm).expect("nested double call");
    assert_eq!(
        &frame.locals()[..4],
        &[Some(double(8.75)), None, Some(double(6.5)), None]
    );
    assert_eq!(frame.operand_stack(), &[double(8.75), double(6.5)]);
    assert_phase_one(vm);
}

fn begin_second_start(vm: &mut MidletRuntime) {
    vm.request_pause().unwrap();
    vm.run(8_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Paused));
    vm.request_start().unwrap();
}

fn finish(vm: &mut MidletRuntime) {
    vm.run(8_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(vm.pending_operation(), None);
    assert_eq!(instance(vm, b"phase", b"I"), Some(Value::Int(2)));
    assert_eq!(instance(vm, b"diagnostic", b"I"), Some(Value::Int(42)));
}

#[test]
fn doubles_in_fields_and_live_frames_preserve_operands() {
    let mut vm = runtime();
    vm.run(8_000).unwrap();
    vm.request_start().unwrap();
    vm.run(8_000).unwrap();
    assert_phase_one(&vm);
    begin_second_start(&mut vm);
    for _ in 0..2_000 {
        if combine_frame(&vm).is_some_and(|frame| frame.operand_stack().len() == 2) {
            break;
        }
        assert!(!matches!(vm.step().unwrap(), SchedulerStep::Complete));
    }
    assert_combine_frame(&vm);
    finish(&mut vm);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn double_process_worker() {
    let Ok(mode) = std::env::var("KILOX_DOUBLE_MODE") else {
        return;
    };
    let directory = PathBuf::from(std::env::var_os("KILOX_DOUBLE_PATH").unwrap());
    let mut vm = runtime();
    match mode.as_str() {
        "produce" => {
            vm.run(8_000).unwrap();
            vm.request_start().unwrap();
            vm.run(8_000).unwrap();
            assert_phase_one(&vm);
            fs::write(directory.join("fields"), vm.checkpoint().unwrap()).unwrap();
            begin_second_start(&mut vm);
            for _ in 0..2_000 {
                if combine_frame(&vm).is_some_and(|frame| frame.operand_stack().len() == 2) {
                    break;
                }
                assert!(!matches!(vm.step().unwrap(), SchedulerStep::Complete));
            }
            assert_combine_frame(&vm);
            fs::write(directory.join("frame"), vm.checkpoint().unwrap()).unwrap();
            finish(&mut vm);
            fs::write(directory.join("expected"), vm.checkpoint().unwrap()).unwrap();
        }
        "restore" => {
            let expected = fs::read(directory.join("expected")).unwrap();
            for state in ["fields", "frame"] {
                let checkpoint = fs::read(directory.join(state)).unwrap();
                vm.restore_checkpoint(&checkpoint).unwrap();
                assert_eq!(vm.checkpoint().unwrap(), checkpoint);
                if state == "fields" {
                    assert_phase_one(&vm);
                    begin_second_start(&mut vm);
                } else {
                    assert_combine_frame(&vm);
                }
                finish(&mut vm);
                assert_eq!(vm.checkpoint().unwrap(), expected);
            }
        }
        _ => panic!("unknown double worker mode"),
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn doubles_in_fields_and_live_frames_resume_in_a_separate_process() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("kilox-double-{}-{nonce}", std::process::id()));
    fs::create_dir(&path).unwrap();
    for mode in ["produce", "restore"] {
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "double_process_worker", "--nocapture"])
            .env("KILOX_DOUBLE_MODE", mode)
            .env("KILOX_DOUBLE_PATH", &path)
            .output()
            .unwrap();
        assert!(
            child.status.success(),
            "{mode}: {} {}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
    }
    for name in ["fields", "frame", "expected"] {
        fs::remove_file(path.join(name)).unwrap();
    }
    fs::remove_dir(path).unwrap();
}
