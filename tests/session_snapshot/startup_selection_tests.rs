// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{SchedulerRunStop, Value},
    session::{MidletRuntime, MidletState},
    surface::Surface,
};

#[test]
fn a_runnable_start_app_can_observe_its_first_display_selection() {
    let jar = include_bytes!("../fixtures/startup-selection-48_0.jar");
    let mut vm =
        MidletRuntime::new_from_package(jar, None, 1, Surface::new(8, 8, 0).unwrap()).unwrap();
    assert_eq!(vm.run(2_000).unwrap(), SchedulerRunStop::Complete);
    vm.request_start().unwrap();
    assert_eq!(vm.run(2_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(
        vm.session().scheduler().static_field(b"selected", b"I"),
        Some(Value::Int(1))
    );
    assert_eq!(
        vm.session().presented_surface().unwrap().pixels(),
        &[0xff285b7d; 64]
    );
}
