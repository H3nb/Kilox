// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{SchedulerActivationError, SchedulerRunStop, Value},
    session::{MidletError, MidletRuntime, MidletState},
    surface::Surface,
};

#[cfg(feature = "legacy-checkpoint")]
use std::{
    fs,
    path::PathBuf,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_FORM_COMMAND_TRANSFER";

fn runtime() -> MidletRuntime {
    MidletRuntime::new_from_package(
        include_bytes!("fixtures/lcdui-form-command-48_0.jar"),
        None,
        1,
        Surface::new(96, 96, 0xff00_0000).unwrap(),
    )
    .unwrap()
}

fn int_field(vm: &MidletRuntime, name: &[u8]) -> i32 {
    let scheduler = vm.session().scheduler();
    let Some(Value::Int(value)) =
        scheduler.instance_field(scheduler.launch_receiver().unwrap(), name, b"I")
    else {
        panic!("missing diagnostic field {name:?}");
    };
    value
}

fn queue(vm: &mut MidletRuntime) {
    assert_eq!(int_field(vm, b"phase"), 1);
    assert_eq!(int_field(vm, b"deliveries"), 0);
    let (form, command) = {
        let scheduler = vm.session().scheduler();
        let form = scheduler.current_displayable().unwrap();
        assert_eq!(
            scheduler.object_class_name(form),
            Some(b"javax/microedition/lcdui/Form".as_slice())
        );
        let mut commands = scheduler.visible_commands();
        let command = commands.next().expect("registered command after GC");
        assert_eq!(String::from_utf16(command.short_label).unwrap(), "Apply");
        assert_eq!(command.command_type, 4);
        assert_eq!(command.priority, 1);
        assert!(commands.next().is_none());
        (form, command.handle)
    };
    vm.activate_command(form, command).unwrap();
    assert_eq!(
        vm.activate_command(form, command),
        Err(MidletError::Activation(
            SchedulerActivationError::ContextStillActive
        ))
    );
}

fn finish(vm: &mut MidletRuntime) {
    assert_eq!(vm.run(4_000), Ok(SchedulerRunStop::Complete));
    assert_eq!(int_field(vm, b"phase"), 42);
    assert_eq!(int_field(vm, b"deliveries"), 1);
    assert!(vm.session().scheduler().visible_commands().next().is_none());
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn form_command_restore_worker() {
    let Some(dir) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let expected = fs::read(dir.join("complete")).unwrap();
    for name in ["registered", "delivery"] {
        let mut vm = runtime();
        let checkpoint = fs::read(dir.join(name)).unwrap();
        vm.restore_checkpoint(&checkpoint).unwrap();
        assert_eq!(vm.checkpoint().unwrap(), checkpoint);
        if name == "registered" {
            queue(&mut vm);
        } else {
            assert_eq!(int_field(&vm, b"phase"), 2);
            assert!(vm.session().scheduler().visible_commands().next().is_none());
        }
        finish(&mut vm);
        assert_eq!(vm.checkpoint().unwrap(), expected);
    }
}

#[test]
fn form_registration_and_in_flight_delivery_complete_once() {
    let mut vm = runtime();
    assert_eq!(vm.run(4_000), Ok(SchedulerRunStop::Complete));
    vm.request_start().unwrap();
    assert_eq!(vm.run(4_000), Ok(SchedulerRunStop::Complete));
    assert_eq!(vm.state(), Some(MidletState::Active));
    #[cfg(feature = "legacy-checkpoint")]
    let registered = vm.checkpoint().unwrap();
    queue(&mut vm);
    for _ in 0..100 {
        if int_field(&vm, b"phase") == 2 {
            break;
        }
        vm.step().unwrap();
    }
    assert_eq!(int_field(&vm, b"phase"), 2);
    assert!(vm.session().scheduler().visible_commands().next().is_none());
    #[cfg(feature = "legacy-checkpoint")]
    let delivery = vm.checkpoint().unwrap();
    finish(&mut vm);

    #[cfg(feature = "legacy-checkpoint")]
    {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("kilox-form-command-{}-{nonce}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("registered"), registered).unwrap();
        fs::write(dir.join("delivery"), delivery).unwrap();
        fs::write(dir.join("complete"), vm.checkpoint().unwrap()).unwrap();
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "form_command_restore_worker", "--nocapture"])
            .env(TRANSFER, &dir)
            .output()
            .unwrap();
        for name in ["registered", "delivery", "complete"] {
            fs::remove_file(dir.join(name)).unwrap();
        }
        fs::remove_dir(dir).unwrap();
        assert!(
            child.status.success(),
            "{} {}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
    }
}
