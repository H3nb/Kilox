// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::midp::*;
use kilox::{
    execution::{SchedulerActivationError, SchedulerRunStop, Value},
    session::{MidletError, MidletRuntime, MidletState},
    surface::Surface,
};

fn runtime() -> MidletRuntime {
    MidletRuntime::new_from_package(
        include_bytes!("../fixtures/lcdui-form-command-48_0.jar"),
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

#[test]
fn form_registration_and_in_flight_delivery_complete_once() {
    let mut vm = runtime();
    assert_eq!(vm.run(4_000), Ok(SchedulerRunStop::Complete));
    vm.request_start().unwrap();
    assert_eq!(vm.run(4_000), Ok(SchedulerRunStop::Complete));
    assert_eq!(vm.state(), Some(MidletState::Active));
    queue(&mut vm);
    for _ in 0..100 {
        if int_field(&vm, b"phase") == 2 {
            break;
        }
        vm.step().unwrap();
    }
    assert_eq!(int_field(&vm, b"phase"), 2);
    assert!(vm.session().scheduler().visible_commands().next().is_none());
    finish(&mut vm);
}
