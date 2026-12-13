// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::midp::*;
use kilox::{
    execution::{HostObjectHandle, SchedulerActivationError, SchedulerRunStop, Value},
    session::{MidletError, MidletRuntime, MidletState},
    surface::Surface,
};

const TIMEOUT_NANOS: u64 = 100_000_000;
const FIRST_ADVANCE: u64 = 40_000_000;

fn runtime() -> MidletRuntime {
    MidletRuntime::new_from_package(
        include_bytes!("../fixtures/lcdui-alert-48_0.jar"),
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

    vm.activate_command(alert, dismiss).unwrap();
    vm.run(8_000).unwrap();
    assert_return_form(&vm);
    vm = runtime();
    start(&mut vm);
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

#[test]
fn alert_indicator_and_widget_overrides_follow_midp2_contract() {
    use std::io::Write;
    let manifest = b"Manifest-Version: 1.0\n\
MIDlet-Name: AlertGaugeContract\n\
MIDlet-Version: 1.0\n\
MIDlet-Vendor: Kilox Tests\n\
MicroEdition-Configuration: CLDC-1.1\n\
MicroEdition-Profile: MIDP-2.1\n\
MIDlet-1: AlertGaugeContract, , AlertGaugeContractMidlet\n\n";
    let mut zip = rawzip::ZipArchiveWriter::new(Vec::new());
    for (name, bytes) in [
        ("META-INF/MANIFEST.MF", manifest.as_slice()),
        (
            "AlertGaugeContractMidlet.class",
            include_bytes!("../fixtures/compiled/AlertGaugeContractMidlet.class").as_slice(),
        ),
    ] {
        let (entry, config) = zip.new_file(name).start().unwrap();
        let mut writer = config.wrap(entry);
        writer.write_all(bytes).unwrap();
        let (entry, descriptor) = writer.finish().unwrap();
        entry.finish(descriptor).unwrap();
    }
    let jar = zip.finish().unwrap();
    let mut vm = MidletRuntime::new_from_package(
        &jar,
        None,
        1,
        Surface::new(120, 160, 0xff00_0000).unwrap(),
    )
    .expect("prepare AlertGaugeContractMidlet");
    vm.run(10_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Paused));
    vm.request_start().unwrap();
    vm.run(30_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(
        vm.session().scheduler().static_field(b"results", b"I"),
        Some(Value::Int(0x1FF))
    );
}
