// SPDX-License-Identifier: GPL-3.0-only
use kilox::{
    execution::{SchedulerActivationError, Value},
    session::{MidletRuntime, MidletState},
    surface::Surface,
};

#[test]
fn call_serially_dispatches_thread_targets_once_in_order_across_gc() {
    let mut vm = MidletRuntime::new(
        include_bytes!("../fixtures/serial-thread-48_0.jar"),
        b"SerialThreadMidlet",
        Surface::new(2, 2, 0).unwrap(),
    )
    .unwrap();
    vm.run(2000).unwrap();
    vm.request_start().unwrap();
    for _ in 0..8 {
        vm.drive(16_666_667, 10_000).unwrap();
    }
    assert_eq!(vm.state(), Some(MidletState::Active));
    let scheduler = vm.session().scheduler();
    assert!(scheduler.gc_collections() > 0);
    assert_eq!(
        scheduler.instance_field(scheduler.launch_receiver().unwrap(), b"order", b"I"),
        Some(Value::Int(123))
    );
    assert_eq!(
        scheduler.callback_method(scheduler.launch_receiver_id().unwrap(), b"run", b"()V"),
        Err(SchedulerActivationError::UnpreparedCallback)
    );
}
