// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{SchedulerStep, Value},
    session::{MidletRuntime, MidletState},
    surface::Surface,
};

const COMBINE: (&[u8], &[u8]) = (b"nestedCombine", b"(DD)D");

fn runtime() -> MidletRuntime {
    MidletRuntime::new_from_package(
        include_bytes!("../fixtures/lcdui-double-48_0.jar"),
        None,
        1,
        Surface::new(32, 32, 0xff00_0000).unwrap(),
    )
    .unwrap()
}

fn instance(vm: &MidletRuntime, name: &[u8], descriptor: &[u8]) -> Option<Value> {
    let scheduler = vm.session().scheduler();
    scheduler.instance_field(scheduler.launch_receiver().unwrap(), name, descriptor)
}

fn double(value: f64) -> Value {
    Value::Double(value.to_bits())
}

fn assert_phase_one(vm: &MidletRuntime) {
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(instance(vm, b"phase", b"I"), Some(Value::Int(1)));
    assert_eq!(instance(vm, b"diagnostic", b"I"), Some(Value::Int(0)));
    for (name, value) in [
        (b"instanceValue".as_slice(), 6.5),
        (b"checkpointValue", 7.25),
        (b"mixedResult", 14.75),
    ] {
        assert_eq!(instance(vm, name, b"D"), Some(double(value)));
    }
    assert_eq!(
        vm.session().scheduler().static_field(b"staticValue", b"D"),
        Some(double(2.25))
    );
}

fn combine_frame(vm: &MidletRuntime) -> Option<(u64, usize)> {
    let scheduler = vm.session().scheduler();
    let thread = scheduler.thread_id_at(0)?;
    let depth = scheduler.thread_frames(thread)?.len().checked_sub(1)?;
    let call = scheduler.thread_frame_method_signature(thread, depth);
    (call == Some(COMBINE)).then_some((thread, depth))
}

fn assert_combine_frame(vm: &MidletRuntime) {
    let (thread, depth) = combine_frame(vm).expect("nested double call");
    let scheduler = vm.session().scheduler();
    assert_eq!(
        &scheduler.thread_frame_locals(thread, depth).unwrap()[..4],
        &[Some(double(8.75)), None, Some(double(6.5)), None]
    );
    assert_eq!(
        scheduler.thread_frame_operand_stack(thread, depth).unwrap(),
        &[double(8.75), double(6.5)]
    );
    assert_phase_one(vm);
}

fn begin_second_start(vm: &mut MidletRuntime) {
    vm.request_pause().unwrap();
    vm.run(8_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Paused));
    vm.request_start().unwrap();
}

fn finish(vm: &mut MidletRuntime) {
    vm.run(8_000).unwrap();
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(vm.pending_operation(), None);
    assert_eq!(instance(vm, b"phase", b"I"), Some(Value::Int(2)));
    assert_eq!(instance(vm, b"diagnostic", b"I"), Some(Value::Int(42)));
}

#[test]
fn doubles_in_fields_and_live_frames_preserve_operands() {
    let mut vm = runtime();
    vm.run(8_000).unwrap();
    vm.request_start().unwrap();
    vm.run(8_000).unwrap();
    assert_phase_one(&vm);
    begin_second_start(&mut vm);
    for _ in 0..2_000 {
        if combine_frame(&vm).is_some_and(|(thread, depth)| {
            vm.session()
                .scheduler()
                .thread_frame_operand_stack(thread, depth)
                .is_some_and(|stack| stack.len() == 2)
        }) {
            break;
        }
        assert!(!matches!(vm.step().unwrap(), SchedulerStep::Complete));
    }
    assert_combine_frame(&vm);
    finish(&mut vm);
}
