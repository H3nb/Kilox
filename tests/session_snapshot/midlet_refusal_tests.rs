// SPDX-License-Identifier: GPL-3.0-only
use kilox::{
    execution::{SchedulerRunStop, Value},
    session::{BootPhase, MidletOperation, MidletRuntime, MidletState},
    surface::Surface,
};

const JAR: &[u8] = include_bytes!("../fixtures/midlet-refusal.jar");
const CLASS: &[u8] = b"MidletRefusalProof";

fn open() -> MidletRuntime {
    MidletRuntime::new(JAR, CLASS, Surface::new(1, 1, 0).unwrap()).unwrap()
}

fn roundtrip(source: &mut MidletRuntime) -> MidletRuntime {
    let mut bytes = Vec::new();
    source
        .save_frontend_snapshot_into(BootPhase::Ready, &mut bytes)
        .unwrap();
    let mut target = open();
    target
        .restore_frontend_snapshot(&bytes, |phase| phase == BootPhase::Ready)
        .unwrap();
    assert_eq!(target.state(), source.state());
    assert_eq!(target.pending_operation(), source.pending_operation());
    assert_eq!(trace(&target), trace(source));
    target
}

fn trace(vm: &MidletRuntime) -> i32 {
    let scheduler = vm.session().scheduler();
    let receiver = scheduler.launch_receiver().unwrap();
    let Some(Value::Int(value)) = scheduler.instance_field(receiver, b"trace", b"I") else {
        panic!("missing trace");
    };
    value
}

fn run(vm: &mut MidletRuntime) {
    assert_eq!(vm.run(200), Ok(SchedulerRunStop::Complete));
}

#[test]
fn transient_start_refusal_retry_uses_the_existing_receiver() {
    let pending = || {
        let mut source = open();
        run(&mut source);
        source.request_start().unwrap();
        assert_eq!(source.run(3), Ok(SchedulerRunStop::BudgetExhausted));
        source
    };
    let mut source = pending();
    let mut target = pending();
    for vm in [&mut source, &mut target] {
        run(vm);
        assert_eq!(vm.state(), Some(MidletState::Paused));
        assert_eq!(vm.pending_operation(), None);
        assert_eq!(trace(vm), 1);
        assert!(vm.lifecycle_exception().is_none());
        let scheduler = vm.session().scheduler();
        let id = scheduler.thread_id_at(0).unwrap();
        let Some(exception) = scheduler.thread_uncaught_exception(id) else {
            panic!("expected transient refusal");
        };
        assert_eq!(
            scheduler.object_class_name(exception),
            Some(b"javax/microedition/midlet/MIDletStateChangeException".as_slice())
        );
        assert_eq!(vm.fault(), None);
    }
    target = roundtrip(&mut target);
    target.request_start().unwrap();
    run(&mut target);
    assert_eq!(target.state(), Some(MidletState::Active));
    assert_eq!(trace(&target), 11);
    assert_eq!(
        target
            .session()
            .scheduler()
            .launch_receiver()
            .map(|handle| handle.logical_id()),
        source
            .session()
            .scheduler()
            .launch_receiver()
            .map(|handle| handle.logical_id())
    );
}

#[test]
fn conditional_destroy_refusal_retains_each_prior_state_and_unconditional_ignores_it() {
    for pause in [false, true] {
        let prior = if pause {
            MidletState::Paused
        } else {
            MidletState::Active
        };
        let pending = || {
            let mut source = open();
            run(&mut source);
            source.request_start().unwrap();
            run(&mut source);
            source.request_start().unwrap();
            run(&mut source);
            if pause {
                source.request_pause().unwrap();
                run(&mut source);
            }
            source.request_destroy(false).unwrap();
            assert_eq!(source.run(3), Ok(SchedulerRunStop::BudgetExhausted));
            source
        };
        let mut source = pending();
        let mut target = pending();
        for vm in [&mut source, &mut target] {
            run(vm);
            assert_eq!(vm.state(), Some(prior));
            assert_eq!(vm.pending_operation(), None);
            assert_eq!(vm.fault(), None);
            assert_eq!(trace(vm), if pause { 1124 } else { 114 });
            let scheduler = vm.session().scheduler();
            assert_eq!(
                scheduler.instance_field(
                    scheduler.launch_receiver().unwrap(),
                    b"changedFlag",
                    b"I"
                ),
                Some(Value::Int(1))
            );
        }
        target = roundtrip(&mut target);
        target.pause();
        target.set_speed_percent(200).unwrap();
        assert!(target.session().is_paused());
        assert_eq!(target.session().speed_percent(), 200);
        assert_eq!(target.drive(100, 100), Ok(SchedulerRunStop::Paused));
        target.resume();
        target.request_destroy(true).unwrap();
        assert_eq!(target.run(3), Ok(SchedulerRunStop::BudgetExhausted));
        assert_eq!(
            target.pending_operation(),
            Some(MidletOperation::Destroy {
                unconditional: true
            })
        );
        source.request_destroy(true).unwrap();
        assert_eq!(source.run(3), Ok(SchedulerRunStop::BudgetExhausted));
        run(&mut source);
        run(&mut target);
        assert_eq!(source.state(), Some(MidletState::Destroyed));
        assert_eq!(trace(&source), if pause { 11243 } else { 1143 });
        let scheduler = source.session().scheduler();
        assert_eq!(
            scheduler.instance_field(scheduler.launch_receiver().unwrap(), b"changedFlag", b"I"),
            Some(Value::Int(0))
        );
        target = roundtrip(&mut target);
        assert_eq!(target.state(), Some(MidletState::Destroyed));
    }
}

#[test]
fn forced_cleanup_can_refuse_after_immediate_destruction_but_still_finishes_destroyed() {
    let class = b"MidletCleanupRefusalProof";
    let pending_cleanup = || {
        let mut source = MidletRuntime::new(JAR, class, Surface::new(1, 1, 0).unwrap()).unwrap();
        run(&mut source);
        source.request_start().unwrap();
        assert_eq!(source.run(200), Ok(SchedulerRunStop::BudgetExhausted));
        assert_eq!(source.state(), Some(MidletState::Destroyed));
        assert_eq!(
            source.pending_operation(),
            Some(MidletOperation::Destroy {
                unconditional: true
            })
        );
        source
    };
    let mut source = pending_cleanup();
    let mut target = pending_cleanup();
    for vm in [&mut source, &mut target] {
        run(vm);
        assert_eq!(vm.state(), Some(MidletState::Destroyed));
        assert_eq!(vm.pending_operation(), None);
        assert_eq!(vm.fault(), None);
        assert_eq!(trace(vm), 13);
        assert_eq!(
            vm.lifecycle_exception().unwrap().operation,
            MidletOperation::Start
        );
    }
    assert_eq!(target.state(), Some(MidletState::Destroyed));
}
