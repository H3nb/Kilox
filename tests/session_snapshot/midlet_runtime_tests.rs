// SPDX-License-Identifier: GPL-3.0-only
use kilox::{
    archive::PackageArchive,
    execution::{SchedulerActivationError, SchedulerRunStop, SchedulerStep, Value},
    session::{
        BootPhase, HeadlessSession, MidletError, MidletFault, MidletOperation, MidletRuntime,
        MidletState,
    },
    surface::Surface,
};
use std::io::Write;

const JAR: &[u8] = include_bytes!("../fixtures/midlet-launch.jar");
const FAULTS: &[u8] = include_bytes!("../fixtures/midlet-faults.jar");

fn open() -> MidletRuntime {
    runtime(JAR, b"MidletLaunchProof")
}

fn runtime(jar: &[u8], class: &[u8]) -> MidletRuntime {
    MidletRuntime::new(jar, class, Surface::new(1, 1, 0).unwrap()).unwrap()
}

fn trace(vm: &MidletRuntime) -> i32 {
    let scheduler = vm.session().scheduler();
    let receiver = scheduler.launch_receiver().unwrap();
    let Some(Value::Int(trace)) = scheduler.instance_field(receiver, b"trace", b"I") else {
        panic!("missing trace");
    };
    trace
}

#[test]
fn lifecycle_controls_preserve_hook_timing_pause_and_rate() {
    for unconditional in [false, true] {
        let pending = || {
            let mut source = open();
            assert_eq!(source.state(), None);
            assert_eq!(source.pending_operation(), Some(MidletOperation::Construct));
            assert_eq!(source.request_start(), Err(MidletError::TransitionPending));
            assert_eq!(source.run(100), Ok(SchedulerRunStop::Complete));
            assert_eq!(source.state(), Some(MidletState::Paused));
            assert_eq!(source.request_pause(), Err(MidletError::InvalidState));

            source.request_start().unwrap();
            assert_eq!(source.state(), Some(MidletState::Active));
            assert_eq!(
                source.request_destroy(true),
                Err(MidletError::TransitionPending)
            );
            assert_eq!(source.run(3), Ok(SchedulerRunStop::BudgetExhausted));
            source
        };
        let mut source = pending();
        let mut target = {
            let mut vm = pending();
            vm.pause();
            vm.set_speed_percent(200).unwrap();
            vm
        };
        assert_eq!(target.state(), Some(MidletState::Active));
        assert_eq!(target.pending_operation(), Some(MidletOperation::Start));
        assert_eq!(target.step(), Ok(SchedulerStep::Paused));
        assert_eq!(target.drive(500, 500), Ok(SchedulerRunStop::Paused));
        assert_eq!(
            target.request_pause(),
            Err(MidletError::Activation(SchedulerActivationError::Paused))
        );
        target.resume();
        assert_eq!(source.drive(10, 100), Ok(SchedulerRunStop::Complete));
        assert_eq!(target.drive(5, 50), Ok(SchedulerRunStop::Complete));
        assert_eq!(trace(&target), 1);
        assert_eq!(target.request_start(), Err(MidletError::InvalidState));

        target.request_pause().unwrap();
        assert_eq!(target.state(), Some(MidletState::Active));
        assert_eq!(target.run(3), Ok(SchedulerRunStop::BudgetExhausted));
        source.request_pause().unwrap();
        assert_eq!(source.run(3), Ok(SchedulerRunStop::BudgetExhausted));
        assert_eq!(source.pending_operation(), Some(MidletOperation::Pause));
        assert_eq!(source.run(100), Ok(SchedulerRunStop::Complete));
        assert_eq!(source.state(), Some(MidletState::Paused));
        assert_eq!(trace(&source), 12);
        source.request_start().unwrap();
        assert_eq!(source.run(100), Ok(SchedulerRunStop::Complete));
        source.request_destroy(unconditional).unwrap();
        assert_eq!(source.state(), Some(MidletState::Active));
        assert_eq!(source.run(3), Ok(SchedulerRunStop::BudgetExhausted));
        assert_eq!(target.run(100), Ok(SchedulerRunStop::Complete));
        target.request_start().unwrap();
        assert_eq!(target.run(100), Ok(SchedulerRunStop::Complete));
        target.request_destroy(unconditional).unwrap();
        assert_eq!(target.run(3), Ok(SchedulerRunStop::BudgetExhausted));
        assert_eq!(
            target.pending_operation(),
            Some(MidletOperation::Destroy { unconditional })
        );
        assert_eq!(target.run(100), Ok(SchedulerRunStop::Complete));
        assert_eq!(target.state(), Some(MidletState::Destroyed));
        assert_eq!(trace(&target), if unconditional { 1213 } else { 1214 });
        assert_eq!(target.drive(100, 100), Ok(SchedulerRunStop::Complete));
        assert_eq!(target.request_start(), Err(MidletError::InvalidState));
        assert_eq!(target.request_destroy(true), Err(MidletError::InvalidState));
        assert_eq!(source.run(100), Ok(SchedulerRunStop::Complete));
        assert_eq!(source.state(), Some(MidletState::Destroyed));
    }
}

#[test]
fn runtime_failures_in_start_or_pause_schedule_budgeted_unconditional_cleanup() {
    for (class, pause, before, after) in [
        (b"MidletStartFaultProof".as_slice(), false, 1, 13),
        (b"MidletPauseFaultProof".as_slice(), true, 12, 123),
    ] {
        let pending = || {
            let mut source = runtime(FAULTS, class);
            assert_eq!(source.run(100), Ok(SchedulerRunStop::Complete));
            source.request_start().unwrap();
            if pause {
                assert_eq!(source.run(100), Ok(SchedulerRunStop::Complete));
                source.request_pause().unwrap();
            }
            assert_eq!(source.run(100), Ok(SchedulerRunStop::BudgetExhausted));
            assert_eq!(source.state(), Some(MidletState::Destroyed));
            assert_eq!(
                source.pending_operation(),
                Some(MidletOperation::Destroy {
                    unconditional: true
                })
            );
            assert_eq!(trace(&source), before);
            assert!(source.session().scheduler().failure().is_none());
            let cause = source.lifecycle_exception().unwrap();
            assert_eq!(
                cause.operation,
                if pause {
                    MidletOperation::Pause
                } else {
                    MidletOperation::Start
                }
            );
            assert!(!cause.frames.is_empty());
            source
        };
        let mut source = pending();
        let mut target = pending();
        let mut checkpoint = Vec::new();
        let phase = if pause {
            BootPhase::Ready
        } else {
            BootPhase::Start
        };
        source
            .save_frontend_snapshot_into(phase, &mut checkpoint)
            .unwrap();
        let mut resumed = runtime(FAULTS, class);
        resumed
            .restore_frontend_snapshot(&checkpoint, |p| p == phase)
            .unwrap();
        assert_eq!(resumed.pending_operation(), source.pending_operation());
        assert_eq!(resumed.run(100), Ok(SchedulerRunStop::Complete));
        assert_eq!(resumed.state(), Some(MidletState::Destroyed));
        assert_eq!(trace(&resumed), after);
        for vm in [&mut source, &mut target] {
            assert_eq!(vm.run(100), Ok(SchedulerRunStop::Complete));
            assert_eq!(vm.pending_operation(), None);
            assert_eq!(vm.state(), Some(MidletState::Destroyed));
            assert_eq!(trace(vm), after);
            assert_eq!(
                vm.lifecycle_exception().unwrap().operation,
                if pause {
                    MidletOperation::Pause
                } else {
                    MidletOperation::Start
                }
            );
            assert_eq!(vm.run(100), Ok(SchedulerRunStop::Complete));
            assert_eq!(trace(vm), after);
        }
    }
}

#[test]
fn restoring_before_a_fault_clears_diagnostic_evidence() {
    let mut vm = runtime(FAULTS, b"MidletStartFaultProof");
    vm.run(100).unwrap();
    vm.request_start().unwrap();
    let saved = vm.save_snapshot().unwrap();
    assert_eq!(vm.run(1), Ok(SchedulerRunStop::BudgetExhausted));
    assert!(vm.lifecycle_exception().is_none());
    vm.drive(16_666_667, 100).unwrap();
    assert_eq!(
        vm.lifecycle_exception().unwrap().operation,
        MidletOperation::Start
    );
    vm.restore_snapshot(&saved).unwrap();
    assert!(vm.lifecycle_exception().is_none());
    assert_eq!(vm.save_snapshot().unwrap(), saved);
}

#[test]
fn constructor_and_destroy_runtime_exceptions_end_destroyed_without_extra_cleanup() {
    let mut constructor = runtime(FAULTS, b"MidletConstructorFaultProof");
    assert_eq!(constructor.run(100), Ok(SchedulerRunStop::Complete));
    assert_eq!(constructor.state(), Some(MidletState::Destroyed));
    assert_eq!(constructor.pending_operation(), None);
    assert_eq!(constructor.session().scheduler().thread_id_at(0), Some(1));
    assert_eq!(constructor.session().scheduler().launch_receiver(), None);
    for unconditional in [false, true] {
        let mut vm = runtime(FAULTS, b"MidletDestroyFaultProof");
        vm.run(100).unwrap();
        vm.request_start().unwrap();
        vm.run(100).unwrap();
        vm.request_destroy(unconditional).unwrap();
        assert_eq!(vm.run(100), Ok(SchedulerRunStop::Complete));
        assert_eq!(vm.state(), Some(MidletState::Destroyed));
        assert_eq!(vm.pending_operation(), None);
        assert_eq!(trace(&vm), if unconditional { 13 } else { 14 });
    }
}

#[test]
fn raw_callbacks_can_invoke_overloaded_hooks() {
    let class = b"MidletOverloadProof";
    let mut raw =
        HeadlessSession::new_for_midlet(FAULTS, class, Surface::new(1, 1, 0).unwrap()).unwrap();
    assert_eq!(raw.run(100), SchedulerRunStop::Complete);
    let receiver = raw.scheduler().launch_receiver().unwrap();
    raw.activate_callback(0, receiver, b"startApp", Some(-1))
        .unwrap();
    // A transitively prepared helper is a legal raw host callback, even though
    // it is not one of the three lifecycle entries. Its exception trace must
    // remain valid in that lower-level session API.
    raw.run(1);
    assert_eq!(raw.run(100), SchedulerRunStop::Complete);
    raw.activate_callback(0, receiver, b"startApp", None)
        .unwrap();
    assert_eq!(raw.run(100), SchedulerRunStop::Complete);
    let other = raw
        .scheduler()
        .instance_object_field(receiver, b"other", b"LMidletOtherHooks;")
        .expect("missing unrelated callback receiver");
    raw.activate_callback(0, other, b"startApp", None).unwrap();
    assert_eq!(raw.run(100), SchedulerRunStop::Complete);
}

#[test]
fn unsupported_checked_exception_faults_only_the_running_midlet() {
    let archive = PackageArchive::open(FAULTS).unwrap();
    let mut class = archive
        .read("MidletLifecycleFault.class")
        .unwrap()
        .unwrap()
        .into_owned();
    // Change the fault's superclass without changing the compile-only MIDlet
    // contract. The resulting guest exception is outside the runtime subset.
    let old = b"java/lang/RuntimeException";
    let new = b"java/lang/Exception";
    let offset = class
        .windows(old.len())
        .position(|part| part == old)
        .unwrap();
    let mut replacement = (new.len() as u16).to_be_bytes().to_vec();
    replacement.extend_from_slice(new);
    class.splice(offset - 2..offset + old.len(), replacement);
    let mut jar = rawzip::ZipArchiveWriter::new(Vec::new());
    let start = archive
        .read("MidletStartFaultProof.class")
        .unwrap()
        .unwrap();
    for (name, bytes) in [
        ("MidletLifecycleFault.class", class.as_slice()),
        ("MidletStartFaultProof.class", start.as_ref()),
    ] {
        let (entry, config) = jar.new_file(name).start().unwrap();
        let mut content = config.wrap(entry);
        content.write_all(bytes).unwrap();
        let (entry, descriptor) = content.finish().unwrap();
        entry.finish(descriptor).unwrap();
    }
    let jar = jar.finish().unwrap();
    let mut vm = runtime(&jar, b"MidletStartFaultProof");
    vm.run(100).unwrap();
    vm.request_start().unwrap();
    let error = vm.run(100).unwrap_err();
    assert!(matches!(
        error,
        MidletError::Fault(MidletFault::UnsupportedException(_))
    ));
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(vm.run(100), Err(error.clone()));
    vm = runtime(&jar, b"MidletStartFaultProof");
    assert_eq!(vm.run(100), Ok(SchedulerRunStop::Complete));
    assert_eq!(vm.fault(), None);
    assert_eq!(vm.state(), Some(MidletState::Paused));
}

#[test]
fn checked_destroy_faults_even_when_unconditional() {
    let archive = PackageArchive::open(FAULTS).unwrap();
    let mut class = archive
        .read("MidletDestroyFaultProof.class")
        .unwrap()
        .unwrap()
        .into_owned();
    let old = b"java/lang/RuntimeException";
    let new = b"java/lang/Exception";
    let offset = class
        .windows(old.len())
        .position(|bytes| bytes == old)
        .unwrap();
    let mut replacement = (new.len() as u16).to_be_bytes().to_vec();
    replacement.extend_from_slice(new);
    class.splice(offset - 2..offset + old.len(), replacement);
    let mut writer = rawzip::ZipArchiveWriter::new(Vec::new());
    let (entry, config) = writer
        .new_file("MidletDestroyFaultProof.class")
        .start()
        .unwrap();
    let mut content = config.wrap(entry);
    content.write_all(&class).unwrap();
    let (entry, descriptor) = content.finish().unwrap();
    entry.finish(descriptor).unwrap();
    let jar = writer.finish().unwrap();
    for unconditional in [false, true] {
        let mut vm = runtime(&jar, b"MidletDestroyFaultProof");
        vm.run(100).unwrap();
        vm.request_destroy(unconditional).unwrap();
        assert!(matches!(
            vm.run(100),
            Err(MidletError::Fault(MidletFault::UnsupportedException(_)))
        ));
        assert_eq!(vm.state(), Some(MidletState::Paused));
        assert!(vm.fault().is_some());
        let mut saved = Vec::new();
        vm.save_frontend_snapshot_into(BootPhase::Ready, &mut saved)
            .unwrap();
        let mut target = runtime(&jar, b"MidletDestroyFaultProof");
        target.restore_frontend_snapshot(&saved, |_| true).unwrap();
        assert_eq!(target.fault(), vm.fault());
        assert_eq!(target.run(100), vm.run(100));
        // A checked exception outside the lifecycle subset cannot complete
        // destroy, even if the tail reports a plausible final state.
        let end = saved.len() - 4;
        assert_eq!(saved[end - 3], 2);
        saved.splice(end - 7..end, [3, 0, 0, 0, 0, 2]);
        let end = saved.len() - 4;
        let crc = kilox::snapshot::crc32_ieee(&saved[..end]);
        saved[end..].copy_from_slice(&crc.to_le_bytes());
        assert!(target.restore_frontend_snapshot(&saved, |_| true).is_err());
        assert_eq!(target.fault(), vm.fault());
    }
}

#[test]
fn raw_midlet_and_custom_tags_preserve_the_gap_between_construction_and_start() {
    let mut source = open();
    assert_eq!(source.run(100), Ok(SchedulerRunStop::Complete));
    let mut target = open();
    let raw = source.save_snapshot().unwrap();
    target.restore_snapshot(&raw).unwrap();
    assert_eq!(target.state(), Some(MidletState::Paused));
    assert!(target.restore_frontend_snapshot(&raw, |_| true).is_err());
    let mut tagged = Vec::new();
    source.save_engine_snapshot_into(42, &mut tagged).unwrap();
    assert_eq!(target.restore_engine_snapshot(&tagged, |v| v == 42), Ok(42));
    for mut bad in [raw, tagged] {
        let end = bad.len() - 4;
        let custom = bad[end - 1] == 42;
        bad[end - 1 - usize::from(custom)] = 4;
        let crc = kilox::snapshot::crc32_ieee(&bad[..end]);
        bad[end..].copy_from_slice(&crc.to_le_bytes());
        if custom {
            assert!(target.restore_engine_snapshot(&bad, |_| true).is_err());
        } else {
            assert!(target.restore_snapshot(&bad).is_err());
        }
        assert_eq!(target.fault(), None);
    }
    target.request_start().unwrap();
    assert_eq!(target.run(100), Ok(SchedulerRunStop::Complete));
    assert_eq!(trace(&target), 1);
}
