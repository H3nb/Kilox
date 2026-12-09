// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::Value,
    session::{MidletRuntime, MidletState},
    surface::Surface,
};

const JAR: &[u8] = include_bytes!("../fixtures/device-lights-45_3.jar");
const CLASS: &[u8] = b"DeviceLightsMidlet";

fn runtime() -> MidletRuntime {
    MidletRuntime::new_from_package(JAR, None, 1, Surface::new(2, 2, 0xff01_0203).unwrap()).unwrap()
}

fn pause(vm: &mut MidletRuntime) {
    vm.request_pause().unwrap();
    vm.run(1_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Paused));
    assert_eq!(vm.session().backlight_level(), Some(0));
    assert_eq!(vm.session().surface().pixels(), &[0xff01_0203; 4]);
}

fn with_backlight_enabled() -> MidletRuntime {
    let mut vm = runtime();
    assert_eq!(vm.session().backlight_level(), None);
    vm.run(1_000).unwrap();
    vm.request_start().unwrap();
    vm.run(1_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(vm.pending_operation(), None);
    assert_eq!(vm.session().backlight_level(), Some(75));
    let scheduler = vm.session().scheduler();
    assert_eq!(
        scheduler.static_field_for_class(CLASS, b"rejected", b"I"),
        Some(Value::Int(3))
    );
    assert!(matches!(
        scheduler.static_field_for_class(
            CLASS,
            b"lastFault",
            b"Ljava/lang/IllegalArgumentException;"
        ),
        Some(Value::Object(_))
    ));
    vm
}

#[test]
fn guest_backlight_request_is_checked_and_cleared_on_pause() {
    let mut vm = with_backlight_enabled();
    pause(&mut vm);
}
