// SPDX-License-Identifier: GPL-3.0-only

#[cfg(feature = "legacy-checkpoint")]
use std::{
    fs,
    path::PathBuf,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

use kilox::{
    execution::{SchedulerStep, Value},
    session::{KeyInput, MidletRuntime, MidletState, TimedInput},
    surface::Surface,
};

fn runtime() -> MidletRuntime {
    MidletRuntime::new(
        include_bytes!("fixtures/lcdui-form-48_0.jar"),
        b"FormLifecycleMidlet",
        Surface::new(120, 37, 0xff00_0000).unwrap(),
    )
    .unwrap()
}

fn field(vm: &MidletRuntime, name: &[u8]) -> Option<Value> {
    let scheduler = vm.session().scheduler();
    scheduler.instance_field(scheduler.launch_receiver().unwrap(), name, b"I")
}

fn start(vm: &mut MidletRuntime) {
    vm.request_start().unwrap();
    vm.run(4_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Active));
}

fn start_until_append_has_run(vm: &mut MidletRuntime) {
    vm.request_start().unwrap();
    for _ in 0..1_000 {
        let SchedulerStep::Advanced { thread_id, .. } = vm.step().unwrap() else {
            continue;
        };
        let scheduler = vm.session().scheduler();
        let Some(frames) = scheduler.thread_frames(thread_id) else {
            continue;
        };
        let Some(frame) = frames.last() else {
            continue;
        };
        if scheduler.thread_frame_method_signature(thread_id, frames.len() - 1)
            == Some((
                b"append".as_slice(),
                b"(Ljavax/microedition/lcdui/Item;)I".as_slice(),
            ))
            && frame.operand_stack() == [Value::Int(1)]
        {
            return;
        }
    }
    panic!("guest did not reach the completed append before returning");
}

fn scroll(vm: &mut MidletRuntime, key: i32) {
    let at_nanos = vm.session().timeline().now_nanos();
    for key in [KeyInput::Pressed(key), KeyInput::Released(key)] {
        vm.enqueue_input(TimedInput { at_nanos, key }).unwrap();
    }
    vm.run(4_000).unwrap();
}

fn continue_from_scroll(vm: &mut MidletRuntime) {
    let scheduler = vm.session().scheduler();
    let current = scheduler.current_displayable().expect("visible Form");
    assert_eq!(
        scheduler.object_class_name(current),
        Some(b"FormProbeScreen".as_slice())
    );
    assert_eq!(
        scheduler.instance_object_field(
            scheduler.launch_receiver().unwrap(),
            b"form",
            b"Ljavax/microedition/lcdui/Form;",
        ),
        Some(current)
    );
    assert!(scheduler.current_canvas().is_none());
    assert_eq!(field(vm, b"initialDiagnostic"), Some(Value::Int(42)));
    let scrolled = vm.session().surface().clone();
    scroll(vm, -1);
    let top = vm.session().surface().clone();
    assert_ne!(top, scrolled);
    scroll(vm, -2);
    assert_eq!(*vm.session().surface(), scrolled);
    scroll(vm, -1);
    assert_eq!(*vm.session().surface(), top);

    vm.request_pause().unwrap();
    vm.run(4_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Paused));
    assert_eq!(field(vm, b"pauseDiagnostic"), Some(Value::Int(42)));
    let paused = vm.session().surface().clone();
    assert_ne!(paused, top);
    start(vm);
    assert_eq!(field(vm, b"resumeDiagnostic"), Some(Value::Int(42)));
    assert_ne!(*vm.session().surface(), paused);
}

#[test]
fn form_pixels_and_item_ownership_follow_scroll_and_launch() {
    let mut vm = runtime();
    vm.run(4_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Paused));
    start_until_append_has_run(&mut vm);
    vm.run(4_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Active));
    let initial = vm.session().surface().clone();
    assert!(initial.pixels().contains(&0xffff_ffff));
    assert!(initial.pixels().iter().any(|pixel| *pixel != 0xffff_ffff));
    scroll(&mut vm, -2);
    assert_ne!(*vm.session().surface(), initial);
    assert_eq!(field(&vm, b"initialDiagnostic"), Some(Value::Int(42)));
    continue_from_scroll(&mut vm);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn form_process_worker() {
    let Ok(mode) = std::env::var("KILOX_FORM_CHECKPOINT_MODE") else {
        return;
    };
    let path = PathBuf::from(std::env::var_os("KILOX_FORM_CHECKPOINT_PATH").unwrap());
    let mut vm = runtime();
    match mode.as_str() {
        "produce" => {
            vm.run(4_000).unwrap();
            assert_eq!(vm.state(), Some(MidletState::Paused));
            start_until_append_has_run(&mut vm);
            fs::write(path.with_extension("active"), vm.checkpoint().unwrap()).unwrap();
            vm.run(4_000).unwrap();
            assert_eq!(vm.state(), Some(MidletState::Active));
            let initial = vm.session().surface().clone();
            assert!(initial.pixels().contains(&0xffff_ffff));
            assert!(initial.pixels().iter().any(|pixel| *pixel != 0xffff_ffff));
            scroll(&mut vm, -2);
            assert_ne!(*vm.session().surface(), initial);
            fs::write(&path, vm.checkpoint().unwrap()).unwrap();
            continue_from_scroll(&mut vm);
            fs::write(path.with_extension("expected"), vm.checkpoint().unwrap()).unwrap();
        }
        "restore" => {
            vm.restore_checkpoint(&fs::read(path.with_extension("active")).unwrap())
                .unwrap();
            vm.run(4_000).unwrap();
            assert_eq!(field(&vm, b"initialDiagnostic"), Some(Value::Int(42)));
            vm = runtime();
            let image = fs::read(&path).unwrap();
            vm.restore_checkpoint(&image).unwrap();
            assert_eq!(vm.checkpoint().unwrap(), image);
            continue_from_scroll(&mut vm);
            assert_eq!(
                vm.checkpoint().unwrap(),
                fs::read(path.with_extension("expected")).unwrap()
            );
        }
        _ => panic!("unknown Form worker mode"),
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn form_pixels_and_item_ownership_resume_in_a_separate_process() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path =
        std::env::temp_dir().join(format!("kilox-form-{}-{nonce}.image", std::process::id()));
    for mode in ["produce", "restore"] {
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "form_process_worker", "--nocapture"])
            .env("KILOX_FORM_CHECKPOINT_MODE", mode)
            .env("KILOX_FORM_CHECKPOINT_PATH", &path)
            .output()
            .unwrap();
        assert!(
            child.status.success(),
            "{mode}: {} {}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
    }
    fs::remove_file(path.with_extension("expected")).unwrap();
    fs::remove_file(path.with_extension("active")).unwrap();
    fs::remove_file(path).unwrap();
}
