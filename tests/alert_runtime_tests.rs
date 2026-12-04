// SPDX-License-Identifier: GPL-3.0-only

#[cfg(feature = "legacy-checkpoint")]
use std::{
    fs,
    path::PathBuf,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

use kilox::{
    execution::{HostObjectHandle, SchedulerActivationError, SchedulerRunStop, Value},
    session::{MidletError, MidletRuntime, MidletState},
    surface::Surface,
};

const TIMEOUT_NANOS: u64 = 100_000_000;
const FIRST_ADVANCE: u64 = 40_000_000;

fn runtime() -> MidletRuntime {
    MidletRuntime::new_from_package(
        include_bytes!("fixtures/lcdui-alert-48_0.jar"),
        None,
        1,
        Surface::new(144, 128, 0xff00_0000).unwrap(),
    )
    .unwrap()
}

fn object_field(vm: &MidletRuntime, name: &[u8], descriptor: &[u8]) -> Option<HostObjectHandle> {
    let scheduler = vm.session().scheduler();
    scheduler.instance_object_field(scheduler.launch_receiver().unwrap(), name, descriptor)
}

fn int_field(vm: &MidletRuntime, name: &[u8]) -> Option<Value> {
    let scheduler = vm.session().scheduler();
    scheduler.instance_field(scheduler.launch_receiver().unwrap(), name, b"I")
}

fn current(vm: &MidletRuntime) -> Option<HostObjectHandle> {
    vm.session().scheduler().current_displayable()
}

fn assert_capture(vm: &MidletRuntime, displayed: u32, source: u32) {
    assert!(vm.session().surface().pixels().contains(&displayed));
    let image = object_field(vm, b"alertImage", b"Ljavax/microedition/lcdui/Image;").unwrap();
    assert_eq!(
        vm.session()
            .scheduler()
            .image(image)
            .unwrap()
            .surface()
            .pixels()[0],
        source
    );
}

fn start(vm: &mut MidletRuntime) {
    vm.run(8_000).unwrap();
    vm.request_start().unwrap();
    vm.run(8_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(vm.pending_operation(), None);
    assert_eq!(int_field(vm, b"timedDiagnostic"), Some(Value::Int(42)));
    assert_eq!(int_field(vm, b"timedImageDiagnostic"), Some(Value::Int(42)));
    let error_output = vm.session().scheduler().standard_error().unwrap();
    assert!(error_output
        .iter()
        .map(|&byte| byte as u8)
        .eq(*b"Timed Alert\n"));
    assert_eq!(
        vm.session().scheduler().standard_output(),
        Some([].as_slice())
    );
    assert_eq!(
        current(vm),
        object_field(vm, b"timed", b"Ljavax/microedition/lcdui/Alert;")
    );
    assert_eq!(
        vm.session().scheduler().next_timer_deadline(),
        Some(TIMEOUT_NANOS)
    );
    assert_capture(vm, 0xffff_00ff, 0xffff_0000);
}

fn assert_return_form(vm: &MidletRuntime) {
    let expected = object_field(vm, b"returnForm", b"Ljavax/microedition/lcdui/Form;").unwrap();
    assert_eq!(current(vm), Some(expected));
    assert_eq!(vm.session().scheduler().next_timer_deadline(), None);
}

fn show_modal(vm: &mut MidletRuntime) -> (HostObjectHandle, HostObjectHandle) {
    assert_return_form(vm);
    vm.request_pause().unwrap();
    vm.run(8_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Paused));
    vm.request_start().unwrap();
    vm.run(8_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(vm.pending_operation(), None);
    assert_eq!(int_field(vm, b"modalDiagnostic"), Some(Value::Int(42)));
    assert_eq!(int_field(vm, b"modalImageDiagnostic"), Some(Value::Int(42)));
    let alert = object_field(vm, b"modal", b"Ljavax/microedition/lcdui/Alert;").unwrap();
    let command = object_field(vm, b"modalCommand", b"Ljavax/microedition/lcdui/Command;").unwrap();
    assert_eq!(current(vm), Some(alert));
    let commands = vm
        .session()
        .scheduler()
        .visible_commands()
        .map(|cmd| cmd.handle)
        .collect::<Vec<_>>();
    assert_eq!(commands, [command]);
    assert_eq!(vm.session().scheduler().next_timer_deadline(), None);
    assert_capture(vm, 0xffff_0000, 0xff00_00ff);
    (alert, command)
}

fn reach_active_command(vm: &mut MidletRuntime) {
    for _ in 0..100 {
        vm.step().unwrap();
        if int_field(vm, b"stage") == Some(Value::Int(1)) {
            return;
        }
    }
    panic!("alert command never reached its active stage");
}

fn finish_command(vm: &mut MidletRuntime) {
    vm.run(8_000).unwrap();
    assert_eq!(int_field(vm, b"callbackDiagnostic"), Some(Value::Int(42)));
    assert_eq!(int_field(vm, b"stage"), Some(Value::Int(2)));
    assert_eq!(
        current(vm),
        object_field(vm, b"home", b"Ljavax/microedition/lcdui/Form;")
    );
    assert_eq!(
        object_field(vm, b"lastCommand", b"Ljavax/microedition/lcdui/Command;"),
        object_field(vm, b"modalCommand", b"Ljavax/microedition/lcdui/Command;")
    );
    assert_eq!(
        object_field(
            vm,
            b"lastDisplayable",
            b"Ljavax/microedition/lcdui/Displayable;"
        ),
        object_field(vm, b"modal", b"Ljavax/microedition/lcdui/Alert;")
    );
}

#[test]
fn virtual_timeout_dismissal_and_alert_command_use_the_visible_displayable() {
    let mut vm = runtime();
    start(&mut vm);
    let alert = current(&vm).unwrap();
    let dismiss = object_field(
        &vm,
        b"dismissCommand",
        b"Ljavax/microedition/lcdui/Command;",
    )
    .unwrap();
    let available = vm
        .session()
        .scheduler()
        .visible_commands()
        .collect::<Vec<_>>();
    assert_eq!(available.len(), 1);
    assert_eq!(available[0].handle, dismiss);
    assert_eq!(available[0].short_label, &[] as &[u16]);
    assert_eq!(available[0].command_type, 4);

    #[cfg(feature = "legacy-checkpoint")]
    let timed = vm.checkpoint().unwrap();
    vm.activate_command(alert, dismiss).unwrap();
    vm.run(8_000).unwrap();
    assert_return_form(&vm);
    #[cfg(feature = "legacy-checkpoint")]
    vm.restore_checkpoint(&timed).unwrap();
    #[cfg(not(feature = "legacy-checkpoint"))]
    {
        vm = runtime();
        start(&mut vm);
    }
    let alert = current(&vm).unwrap();
    let dismiss = object_field(
        &vm,
        b"dismissCommand",
        b"Ljavax/microedition/lcdui/Command;",
    )
    .unwrap();

    vm.drive(FIRST_ADVANCE, 8_000).unwrap();
    vm.pause();
    assert_eq!(
        vm.drive(TIMEOUT_NANOS, 8_000).unwrap(),
        SchedulerRunStop::Paused
    );
    assert_eq!(vm.session().timeline().now_nanos(), FIRST_ADVANCE);
    vm.resume();
    vm.drive(TIMEOUT_NANOS - FIRST_ADVANCE - 1, 8_000).unwrap();
    assert_eq!(current(&vm), Some(alert));
    vm.drive(1, 8_000).unwrap();
    assert_return_form(&vm);

    let (modal, command) = show_modal(&mut vm);
    vm.drive(TIMEOUT_NANOS * 10, 8_000).unwrap();
    assert_eq!(current(&vm), Some(modal));
    assert_eq!(
        vm.activate_command(modal, dismiss),
        Err(MidletError::Activation(
            SchedulerActivationError::InvalidArgument
        ))
    );
    vm.activate_command(modal, command).unwrap();
    assert_eq!(
        vm.activate_command(modal, command),
        Err(MidletError::Activation(
            SchedulerActivationError::ContextStillActive
        ))
    );
    reach_active_command(&mut vm);
    finish_command(&mut vm);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn alert_process_worker() {
    let Ok(mode) = std::env::var("KILOX_ALERT_MODE") else {
        return;
    };
    let path = PathBuf::from(std::env::var_os("KILOX_ALERT_PATH").unwrap());
    let mut vm = runtime();
    match mode.as_str() {
        "produce" => {
            start(&mut vm);
            vm.drive(FIRST_ADVANCE, 8_000).unwrap();
            fs::write(path.join("timed"), vm.checkpoint().unwrap()).unwrap();
            vm.drive(TIMEOUT_NANOS - FIRST_ADVANCE, 8_000).unwrap();
            let (alert, command) = show_modal(&mut vm);
            vm.activate_command(alert, command).unwrap();
            reach_active_command(&mut vm);
            fs::write(path.join("command"), vm.checkpoint().unwrap()).unwrap();
            finish_command(&mut vm);
            fs::write(path.join("expected"), vm.checkpoint().unwrap()).unwrap();
        }
        "restore" => {
            let expected = fs::read(path.join("expected")).unwrap();
            let timed = fs::read(path.join("timed")).unwrap();
            #[cfg(feature = "legacy-checkpoint")]
            vm.restore_checkpoint(&timed).unwrap();
            assert_eq!(vm.checkpoint().unwrap(), timed);
            assert_capture(&vm, 0xffff_00ff, 0xffff_0000);
            assert_eq!(
                vm.session().scheduler().next_timer_deadline(),
                Some(TIMEOUT_NANOS)
            );
            vm.drive(TIMEOUT_NANOS - FIRST_ADVANCE, 8_000).unwrap();
            let (alert, command) = show_modal(&mut vm);
            vm.activate_command(alert, command).unwrap();
            finish_command(&mut vm);
            assert_eq!(vm.checkpoint().unwrap(), expected);

            let command = fs::read(path.join("command")).unwrap();
            vm.restore_checkpoint(&command).unwrap();
            assert_eq!(vm.checkpoint().unwrap(), command);
            finish_command(&mut vm);
            assert_eq!(vm.checkpoint().unwrap(), expected);
        }
        _ => panic!("unknown Alert worker mode"),
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn alert_deadline_and_in_flight_listener_resume_in_a_separate_process() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("kilox-alert-{}-{nonce}", std::process::id()));
    fs::create_dir(&path).unwrap();
    for mode in ["produce", "restore"] {
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "alert_process_worker", "--nocapture"])
            .env("KILOX_ALERT_MODE", mode)
            .env("KILOX_ALERT_PATH", &path)
            .output()
            .unwrap();
        assert!(
            child.status.success(),
            "{mode}: {} {}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
    }
    for name in ["timed", "command", "expected"] {
        fs::remove_file(path.join(name)).unwrap();
    }
    fs::remove_dir(path).unwrap();
}
