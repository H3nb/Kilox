// SPDX-License-Identifier: GPL-3.0-only
use kilox::execution::midp::*;
use kilox::{
    execution::{HostObjectHandle, SchedulerActivationError, Value},
    session::{MidletError, MidletRuntime, MidletState},
    surface::Surface,
};

#[test]
fn command_constructor_exposes_base_fields_after_super() {
    let mut vm = MidletRuntime::new(
        include_bytes!("../fixtures/command-init-48_0.jar"),
        b"CommandInitMidlet",
        Surface::new(2, 2, 0).unwrap(),
    )
    .unwrap();
    vm.run(2000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Paused));
    assert_eq!(field(&vm, b"checks"), 31);
}

fn runtime() -> MidletRuntime {
    MidletRuntime::new(
        include_bytes!("../fixtures/lcdui-command-callback-45_3.jar"),
        b"CommandCallbackMidlet",
        Surface::new(2, 2, 0xff00_0000).unwrap(),
    )
    .unwrap()
}

fn started() -> MidletRuntime {
    let mut vm = runtime();
    vm.run(1_000).unwrap();
    vm.request_start().unwrap();
    vm.run(1_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Active));
    vm
}

fn field(vm: &MidletRuntime, name: &[u8]) -> i32 {
    let scheduler = vm.session().scheduler();
    match scheduler.instance_field(scheduler.launch_receiver().unwrap(), name, b"I") {
        Some(Value::Int(value)) => value,
        _ => panic!("missing integer field {name:?}"),
    }
}

fn command_handles(vm: &MidletRuntime) -> (HostObjectHandle, HostObjectHandle) {
    let scheduler = vm.session().scheduler();
    let mut list = scheduler.visible_commands();
    let primary = list.next().unwrap();
    assert_eq!(String::from_utf16(primary.short_label).unwrap(), "Primary");
    assert_eq!(
        String::from_utf16(primary.long_label.unwrap()).unwrap(),
        "Run Primary"
    );
    assert_eq!((primary.command_type, primary.priority), (4, 1));
    assert!(list.next().is_none());
    (scheduler.current_canvas().unwrap(), primary.handle)
}

fn assert_delivered(vm: &MidletRuntime, count: i32) {
    assert_eq!(field(vm, b"callbackCount"), count);
    assert_eq!(field(vm, b"commandIdentityMatches"), count);
    assert_eq!(field(vm, b"commandMetadataMatches"), count);
    assert_eq!(field(vm, b"displayableIdentityMatches"), count);
    assert_eq!(field(vm, b"matchingCallbacks"), count);
}

#[test]
fn command_delivery_is_serial_and_rejects_removed_commands() {
    let mut vm = started();
    let (canvas, primary) = command_handles(&vm);
    let scheduler = vm.session().scheduler();
    let secondary = scheduler
        .instance_object_field(
            scheduler.launch_receiver().unwrap(),
            b"secondary",
            b"Ljavax/microedition/lcdui/Command;",
        )
        .unwrap();
    assert_eq!(
        vm.activate_command(canvas, secondary),
        Err(MidletError::Activation(
            SchedulerActivationError::InvalidArgument
        ))
    );
    vm.pause();
    assert_eq!(
        vm.activate_command(canvas, primary),
        Err(MidletError::Activation(SchedulerActivationError::Paused))
    );
    vm.resume();

    vm.activate_command(canvas, primary).unwrap();
    assert_eq!(
        vm.activate_command(canvas, primary),
        Err(MidletError::Activation(
            SchedulerActivationError::ContextStillActive
        ))
    );
    assert_delivered(&vm, 0);
    vm.run(1_000).unwrap();
    assert_delivered(&vm, 1);
    vm.activate_command(canvas, primary).unwrap();
    vm.run(1_000).unwrap();
    assert_delivered(&vm, 2);
    assert!(vm.session().scheduler().visible_commands().next().is_none());
    assert_eq!(
        vm.activate_command(canvas, primary),
        Err(MidletError::Activation(
            SchedulerActivationError::InvalidArgument
        ))
    );
}

#[test]
fn queued_command_delivery_completes_exactly_once() {
    let mut vm = started();
    let (canvas, command) = command_handles(&vm);
    vm.activate_command(canvas, command).unwrap();
    assert_delivered(&vm, 0);
    vm.run(1_000).unwrap();
    assert_delivered(&vm, 1);
    let (canvas, command) = command_handles(&vm);
    vm.activate_command(canvas, command).unwrap();
    vm.run(1_000).unwrap();
    assert_delivered(&vm, 2);
    assert!(vm.session().scheduler().visible_commands().next().is_none());
}
