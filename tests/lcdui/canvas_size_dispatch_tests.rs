// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{ExecutionError, SchedulerRunStop, Value},
    session::{KeyInput, MidletError, MidletFault, MidletRuntime, TimedInput},
    surface::Surface,
};

#[test]
fn fullscreen_size_events_are_serial_but_guest_virtual_calls_can_reenter() {
    let jar = include_bytes!("../fixtures/canvas-size-dispatch-48_0.jar");
    let mut vm =
        MidletRuntime::new_from_package(jar, None, 1, Surface::new(40, 40, 0).unwrap()).unwrap();
    assert_eq!(vm.run(2_000).unwrap(), SchedulerRunStop::Complete);
    vm.request_start().unwrap();
    assert_eq!(vm.run(2_000).unwrap(), SchedulerRunStop::Complete);
    let number = |vm: &MidletRuntime, field| vm.session().scheduler().static_field(field, b"I");
    assert_eq!(number(&vm, b"frameworkSizes"), Some(Value::Int(2)));
    assert_eq!(number(&vm, b"baseCalls"), Some(Value::Int(2)));
    assert_eq!(number(&vm, b"paintedHeight"), Some(Value::Int(40)));
    assert_eq!(number(&vm, b"overlap"), Some(Value::Int(0)));
    assert_eq!(
        vm.session().presented_surface().unwrap().pixels(),
        &[0xff3c7951; 1600]
    );

    let press = |vm: &mut MidletRuntime, key| {
        vm.enqueue_input(TimedInput {
            at_nanos: vm.session().timeline().now_nanos(),
            key: KeyInput::Pressed(key),
        })
        .unwrap();
        vm.run(30_000)
    };
    assert_eq!(
        press(&mut vm, i32::from(b'1')).unwrap(),
        SchedulerRunStop::Complete
    );
    assert_eq!(number(&vm, b"virtualCalls"), Some(Value::Int(3)));
    assert_eq!(number(&vm, b"baseCalls"), Some(Value::Int(2)));
    assert_eq!(number(&vm, b"frameworkSizes"), Some(Value::Int(2)));

    let Err(MidletError::Fault(MidletFault::Execution(failure))) = press(&mut vm, i32::from(b'2'))
    else {
        panic!("expected guest virtual recursion to exhaust the stack");
    };
    assert_eq!(failure.reason, ExecutionError::CallDepthExceeded);
}
