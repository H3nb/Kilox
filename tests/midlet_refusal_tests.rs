// SPDX-License-Identifier: GPL-3.0-only
use kilox::{
    execution::{SchedulerRunStop, Value},
    session::{MidletOperation, MidletRuntime, MidletState},
    surface::Surface,
};

#[cfg(feature = "legacy-checkpoint")]
use kilox::{
    execution::CheckpointError,
    session::{MidletError, SessionError},
};

const JAR: &[u8] = include_bytes!("fixtures/midlet-refusal.jar");
const CLASS: &[u8] = b"MidletRefusalProof";

fn open() -> MidletRuntime {
    MidletRuntime::new(JAR, CLASS, Surface::new(1, 1, 0).unwrap()).unwrap()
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
fn transient_start_refusal_restores_and_retry_uses_the_existing_receiver() {
    let pending = || {
        let mut source = open();
        run(&mut source);
        source.request_start().unwrap();
        assert_eq!(source.run(3), Ok(SchedulerRunStop::BudgetExhausted));
        source
    };
    let mut source = pending();
    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let image = source.checkpoint().unwrap();
        assert_eq!(&image[80..82], &17u16.to_be_bytes());
        let mut target = open();
        target.restore_checkpoint(&image).unwrap();
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut target = pending();
    for vm in [&mut source, &mut target] {
        run(vm);
        assert_eq!(vm.state(), Some(MidletState::Paused));
        assert_eq!(vm.pending_operation(), None);
        assert_eq!(trace(vm), 1);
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
    #[cfg(feature = "legacy-checkpoint")]
    {
        assert_eq!(source.checkpoint().unwrap(), target.checkpoint().unwrap());
        target
            .restore_checkpoint(&source.checkpoint().unwrap())
            .unwrap();
    }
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
        #[cfg(feature = "legacy-checkpoint")]
        let mut target = {
            let image = source.checkpoint().unwrap();
            let mut target = open();
            target.restore_checkpoint(&image).unwrap();
            target
        };
        #[cfg(not(feature = "legacy-checkpoint"))]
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
        #[cfg(feature = "legacy-checkpoint")]
        let refused = source.checkpoint().unwrap();
        #[cfg(feature = "legacy-checkpoint")]
        assert_eq!(refused, target.checkpoint().unwrap());
        target.pause();
        target.set_speed_percent(200).unwrap();
        #[cfg(feature = "legacy-checkpoint")]
        target.restore_checkpoint(&refused).unwrap();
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
        #[cfg(feature = "legacy-checkpoint")]
        source
            .restore_checkpoint(&target.checkpoint().unwrap())
            .unwrap();
        #[cfg(not(feature = "legacy-checkpoint"))]
        {
            source.request_destroy(true).unwrap();
            assert_eq!(source.run(3), Ok(SchedulerRunStop::BudgetExhausted));
        }
        run(&mut source);
        run(&mut target);
        assert_eq!(source.state(), Some(MidletState::Destroyed));
        assert_eq!(trace(&source), if pause { 11243 } else { 1143 });
        let scheduler = source.session().scheduler();
        assert_eq!(
            scheduler.instance_field(scheduler.launch_receiver().unwrap(), b"changedFlag", b"I"),
            Some(Value::Int(0))
        );
        #[cfg(feature = "legacy-checkpoint")]
        {
            assert_eq!(source.checkpoint().unwrap(), target.checkpoint().unwrap());
            target
                .restore_checkpoint(&source.checkpoint().unwrap())
                .unwrap();
        }
        assert_eq!(target.state(), Some(MidletState::Destroyed));
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn completed_destroy_intent_rejects_forged_refusal_outcomes_atomically() {
    let mut source = open();
    run(&mut source);
    for _ in 0..2 {
        source.request_start().unwrap();
        run(&mut source);
    }
    source.request_destroy(false).unwrap();
    run(&mut source);
    #[cfg(feature = "legacy-checkpoint")]
    let refused = source.checkpoint().unwrap();
    assert_eq!(&refused[8..14], &[0, 2, 2, 0, 2, 0]);
    let mut target = open();
    run(&mut target);
    target.pause();
    target.set_speed_percent(50).unwrap();
    let before = target.checkpoint().unwrap();
    for (offset, value) in [(10, 3), (10, 1), (13, 1), (12, 1)] {
        let mut invalid = refused.clone();
        invalid[offset] = value;
        let (body, checksum) = invalid.split_last_chunk_mut::<4>().unwrap();
        *checksum = rawzip::crc32(body).to_be_bytes();
        assert_eq!(
            target.restore_checkpoint(&invalid),
            Err(MidletError::InvalidImage)
        );
        assert_eq!(target.checkpoint().unwrap(), before);
        assert!(target.session().is_paused());
        assert_eq!(target.session().speed_percent(), 50);
    }
    source.request_destroy(true).unwrap();
    run(&mut source);
    let mut invalid = source.checkpoint().unwrap();
    assert_eq!(&invalid[10..14], &[3, 0, 2, 1]);
    invalid[13] = 0;
    let (body, checksum) = invalid.split_last_chunk_mut::<4>().unwrap();
    *checksum = rawzip::crc32(body).to_be_bytes();
    assert_eq!(
        target.restore_checkpoint(&invalid),
        Err(MidletError::InvalidImage)
    );
    assert_eq!(target.checkpoint().unwrap(), before);
    #[cfg(feature = "legacy-checkpoint")]
    target.restore_checkpoint(&refused).unwrap();
    assert_eq!(target.state(), Some(MidletState::Active));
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
    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let pending = source.checkpoint().unwrap();
        let mut target = MidletRuntime::new(JAR, class, Surface::new(1, 1, 0).unwrap()).unwrap();
        target.restore_checkpoint(&pending).unwrap();
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut target = pending_cleanup();
    for vm in [&mut source, &mut target] {
        run(vm);
        assert_eq!(vm.state(), Some(MidletState::Destroyed));
        assert_eq!(vm.pending_operation(), None);
        assert_eq!(vm.fault(), None);
        assert_eq!(trace(vm), 13);
    }
    #[cfg(feature = "legacy-checkpoint")]
    {
        let completed = source.checkpoint().unwrap();
        assert_eq!(&completed[8..14], &[0, 2, 3, 0, 3, 1]);
        assert_eq!(completed, target.checkpoint().unwrap());
        target.restore_checkpoint(&completed).unwrap();
    }
    assert_eq!(target.state(), Some(MidletState::Destroyed));
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn refusal_runtime_rejects_a_checksummed_downgrade_without_target_mutation() {
    let mut source = open();
    run(&mut source);
    let image = source.checkpoint().unwrap();
    let mut target = open();
    run(&mut target);
    target.request_start().unwrap();
    run(&mut target);
    let before = target.checkpoint().unwrap();
    const SESSION: usize = 16;
    const CORE: usize = SESSION + 54;
    for version in [15u16, 16] {
        let mut invalid = image.clone();
        invalid[CORE + 10..CORE + 12].copy_from_slice(&version.to_be_bytes());
        let length =
            u32::from_be_bytes(invalid[SESSION + 42..SESSION + 46].try_into().unwrap()) as usize;
        let end = CORE + length;
        let checksum =
            rawzip::crc32(&[&invalid[CORE..CORE + 16], &invalid[CORE + 20..end]].concat());
        invalid[CORE + 16..CORE + 20].copy_from_slice(&checksum.to_be_bytes());
        let session_end = invalid.len() - 4;
        let (body, checksum) = invalid[SESSION..session_end]
            .split_last_chunk_mut::<4>()
            .unwrap();
        *checksum = rawzip::crc32(body).to_be_bytes();
        let (body, checksum) = invalid.split_last_chunk_mut::<4>().unwrap();
        *checksum = rawzip::crc32(body).to_be_bytes();
        assert_eq!(
            target.restore_checkpoint(&invalid),
            Err(MidletError::Session(SessionError::CoreCheckpoint(
                CheckpointError::ProgramMismatch
            )))
        );
        assert_eq!(target.checkpoint().unwrap(), before);
    }
}
