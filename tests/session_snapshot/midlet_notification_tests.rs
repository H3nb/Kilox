// SPDX-License-Identifier: GPL-3.0-only
use kilox::{
    archive::PackageArchive,
    execution::{ExecutionError, SchedulerRunStop, SchedulerStep, Value},
    session::{
        HeadlessSession, MidletError, MidletFault, MidletOperation, MidletRuntime, MidletState,
    },
    surface::Surface,
};
use std::io::Write;

const JAR: &[u8] = include_bytes!("../fixtures/midlet-notifications.jar");

fn open(class: &[u8]) -> MidletRuntime {
    MidletRuntime::new(JAR, class, Surface::new(1, 1, 0).unwrap()).unwrap()
}

fn field(vm: &MidletRuntime, name: &[u8]) -> i32 {
    let scheduler = vm.session().scheduler();
    let Some(Value::Int(value)) =
        scheduler.instance_field(scheduler.launch_receiver().unwrap(), name, b"I")
    else {
        panic!("missing field");
    };
    value
}

fn finish(vm: &mut MidletRuntime) {
    assert_eq!(vm.run(300), Ok(SchedulerRunStop::Complete));
}

#[test]
fn guest_pause_and_resume_interest_are_visible_before_the_hook_returns() {
    let class = b"MidletNotifyProof";
    let pending = || {
        let mut source = open(class);
        finish(&mut source);
        assert_eq!(source.state(), Some(MidletState::Paused));
        assert_eq!(field(&source, b"trace"), 7);
        assert!(source.resume_requested());
        source.request_start().unwrap();
        assert!(!source.resume_requested());
        for _ in 0..100 {
            source.step().unwrap();
            if source.state() == Some(MidletState::Paused) {
                break;
            }
        }
        assert_eq!(source.state(), Some(MidletState::Paused));
        assert_eq!(source.pending_operation(), Some(MidletOperation::Start));
        assert!(!source.resume_requested());
        assert_eq!(field(&source, b"trace"), 71);
        source
    };
    let mut source = pending();
    let mut target = {
        let mut vm = pending();
        vm.pause();
        vm.set_speed_percent(200).unwrap();
        vm
    };
    assert_eq!(target.drive(100, 100), Ok(SchedulerRunStop::Paused));
    assert!(!target.resume_requested());
    target.resume();
    assert_eq!(source.drive(10, 300), Ok(SchedulerRunStop::Complete));
    assert_eq!(target.drive(5, 150), Ok(SchedulerRunStop::Complete));
    assert_eq!(target.state(), Some(MidletState::Paused));
    assert_eq!(target.pending_operation(), None);
    assert!(target.resume_requested());
    assert_eq!(field(&target, b"trace"), 712);
    assert!(target.resume_requested());
    target.request_start().unwrap();
    assert!(!target.resume_requested());
    finish(&mut target);
    assert_eq!(target.state(), Some(MidletState::Destroyed));
    assert_eq!(field(&target, b"trace"), 71213);
    assert_eq!(field(&target, b"destroyCalls"), 0);
    assert!(!target.resume_requested());
    source.request_start().unwrap();
    finish(&mut source);
    assert_eq!(source.state(), Some(MidletState::Destroyed));
    assert_eq!(source.run(300), Ok(SchedulerRunStop::Complete));
    assert_eq!(field(&source, b"destroyCalls"), 0);
}

#[test]
fn self_destruction_is_sticky_through_constructor_pause_and_later_exception() {
    for (class, pause, expected) in [
        (b"MidletConstructorNotifyProof".as_slice(), false, 9),
        (b"MidletNotifyFailureProof".as_slice(), false, 1),
        (b"MidletPauseNotifyProof".as_slice(), true, 12),
    ] {
        let mut source = open(class);
        finish(&mut source);
        if source.state() != Some(MidletState::Destroyed) {
            source.request_start().unwrap();
            if pause {
                finish(&mut source);
                source.request_pause().unwrap();
            }
            for _ in 0..100 {
                source.step().unwrap();
                if source.state() == Some(MidletState::Destroyed) {
                    break;
                }
            }
            assert_eq!(source.state(), Some(MidletState::Destroyed));
            assert!(source.pending_operation().is_some());
            finish(&mut source);
            assert_eq!(field(&source, b"destroyCalls"), 0);
        }
        assert_eq!(source.state(), Some(MidletState::Destroyed));
        assert_eq!(source.pending_operation(), None);
        assert_eq!(source.fault(), None);
        assert!(!source.resume_requested());
        assert_eq!(field(&source, b"trace"), expected);
        let mut target = source;
        assert_eq!(target.state(), Some(MidletState::Destroyed));
        assert_eq!(target.request_start(), Err(MidletError::InvalidState));
    }
}

#[test]
fn notify_destroyed_wins_over_a_conditional_destroy_refusal_without_repeating_cleanup() {
    for unconditional in [false, true] {
        let mut source = open(b"MidletDestroyNotifyProof");
        finish(&mut source);
        source.request_start().unwrap();
        finish(&mut source);
        source.request_destroy(unconditional).unwrap();
        finish(&mut source);
        assert_eq!(source.state(), Some(MidletState::Destroyed));
        assert_eq!(source.pending_operation(), None);
        assert_eq!(source.fault(), None);
        assert_eq!(field(&source, b"destroyCalls"), 1);
        assert_eq!(
            field(&source, b"trace"),
            if unconditional { 13 } else { 14 }
        );
    }
}

#[test]
fn null_notification_faults_in_guest_before_requiring_an_ams_context() {
    let class = b"MidletNullNotifyProof";
    let mut raw =
        HeadlessSession::new_for_midlet(JAR, class, Surface::new(1, 1, 0).unwrap()).unwrap();
    assert_eq!(raw.run(300), SchedulerRunStop::Complete);
    let receiver = raw.scheduler().launch_receiver().unwrap();
    raw.activate_callback(0, receiver, b"startApp", None)
        .unwrap();
    assert_eq!(raw.run(300), SchedulerRunStop::Complete);
    assert_eq!(
        raw.scheduler().instance_field(receiver, b"trace", b"I"),
        Some(Value::Int(1))
    );
}

#[test]
fn unavailable_ams_context_preserves_the_call_instruction() {
    let mut raw = HeadlessSession::new_for_midlet(
        JAR,
        b"MidletNotifyFailureProof",
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap();
    assert_eq!(raw.run(300), SchedulerRunStop::Complete);
    raw.activate_callback(
        0,
        raw.scheduler().launch_receiver().unwrap(),
        b"startApp",
        None,
    )
    .unwrap();
    let id = raw.scheduler().thread_id_at(0).unwrap();
    for _ in 0..100 {
        let before = raw.scheduler().thread_frames(id).unwrap().to_vec();
        if let SchedulerStep::ExecutionFailed(failure) = raw.step() {
            assert_eq!(failure.reason, ExecutionError::SessionServiceUnavailable);
            assert_eq!(raw.scheduler().thread_frames(id).unwrap(), before);
            return;
        }
    }
    panic!("notification never reached AMS boundary");
}

#[test]
fn guest_cannot_override_a_final_midlet_notification() {
    let archive = PackageArchive::open(JAR).unwrap();
    let mut class = archive
        .read("MidletNotifyProof.class")
        .unwrap()
        .unwrap()
        .into_owned();
    let old = b"probePausedX";
    let offset = class
        .windows(old.len())
        .position(|part| part == old)
        .unwrap();
    class[offset..offset + old.len()].copy_from_slice(b"notifyPaused");
    let mut writer = rawzip::ZipArchiveWriter::new(Vec::new());
    let (entry, config) = writer.new_file("MidletNotifyProof.class").start().unwrap();
    let mut content = config.wrap(entry);
    content.write_all(&class).unwrap();
    let (entry, descriptor) = content.finish().unwrap();
    entry.finish(descriptor).unwrap();
    let jar = writer.finish().unwrap();
    assert!(
        MidletRuntime::new(&jar, b"MidletNotifyProof", Surface::new(1, 1, 0).unwrap()).is_err()
    );
}

#[test]
fn self_pause_during_conditional_destroy_survives_refusal_and_retry() {
    let class = b"MidletPauseRefusalNotifyProof";
    let mut source = open(class);
    finish(&mut source);
    source.request_start().unwrap();
    finish(&mut source);
    source.request_destroy(false).unwrap();
    finish(&mut source);
    assert_eq!(source.state(), Some(MidletState::Paused));
    assert!(source.resume_requested());
    assert_eq!(field(&source, b"trace"), 14);
    let mut bytes = Vec::new();
    source
        .save_frontend_snapshot_into(kilox::session::BootPhase::Ready, &mut bytes)
        .unwrap();
    let mut target = open(class);
    target.restore_frontend_snapshot(&bytes, |_| true).unwrap();
    assert_eq!(target.state(), Some(MidletState::Paused));
    assert!(target.resume_requested());
    target.request_start().unwrap();
    assert!(!target.resume_requested());
    finish(&mut target);
    target.request_destroy(true).unwrap();
    finish(&mut target);
    assert_eq!(target.state(), Some(MidletState::Destroyed));
    assert!(!target.resume_requested());
    assert_eq!(field(&target, b"trace"), 1413);
}

#[test]
fn unsupported_checked_throw_after_self_destruction_remains_an_explicit_fault() {
    let archive = PackageArchive::open(JAR).unwrap();
    let mut class = archive
        .read("MidletNotifyFailureProof.class")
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
        .new_file("MidletNotifyFailureProof.class")
        .start()
        .unwrap();
    let mut content = config.wrap(entry);
    content.write_all(&class).unwrap();
    let (entry, descriptor) = content.finish().unwrap();
    entry.finish(descriptor).unwrap();
    let jar = writer.finish().unwrap();
    let mut vm = MidletRuntime::new(
        &jar,
        b"MidletNotifyFailureProof",
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap();
    finish(&mut vm);
    vm.request_start().unwrap();
    assert!(matches!(
        vm.run(300),
        Err(MidletError::Fault(MidletFault::UnsupportedException(_)))
    ));
    assert_eq!(vm.state(), Some(MidletState::Destroyed));
    assert_eq!(field(&vm, b"destroyCalls"), 0);
    assert!(vm.fault().is_some());
    let mut bytes = Vec::new();
    vm.save_frontend_snapshot_into(kilox::session::BootPhase::Start, &mut bytes)
        .unwrap();
    let mut restored = MidletRuntime::new(
        &jar,
        b"MidletNotifyFailureProof",
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap();
    let mut bad = bytes.clone();
    let end = bad.len() - 4;
    assert_eq!(bad[end - 3], 2);
    bad[end - 2] = 1; // launch receiver, not the uncaught exception
    let crc = kilox::snapshot::crc32_ieee(&bad[..end]);
    bad[end..].copy_from_slice(&crc.to_le_bytes());
    assert!(restored.restore_frontend_snapshot(&bad, |_| true).is_err());
    assert_eq!(restored.fault(), None);
    restored
        .restore_frontend_snapshot(&bytes, |_| true)
        .unwrap();
    assert_eq!(restored.fault(), vm.fault());
    assert_eq!(restored.run(300), vm.run(300));
}

#[test]
fn frontend_resumes_guest_notifications_and_ams_restart() {
    use kilox::session::BootPhase;
    let class = b"MidletNotifyProof";
    let mut source = open(class);
    finish(&mut source);
    for (phase, state, trace) in [
        (BootPhase::Start, MidletState::Paused, 712),
        (BootPhase::Ready, MidletState::Destroyed, 71213),
    ] {
        source.request_start().unwrap();
        for _ in 0..100 {
            source.step().unwrap();
            if source.state() == Some(state) {
                break;
            }
        }
        assert_eq!(source.state(), Some(state));
        assert_eq!(source.pending_operation(), Some(MidletOperation::Start));
        let mut bytes = Vec::new();
        source
            .save_frontend_snapshot_into(phase, &mut bytes)
            .unwrap();
        let mut restored = open(class);
        restored
            .restore_frontend_snapshot(&bytes, |p| p == phase)
            .unwrap();
        finish(&mut source);
        finish(&mut restored);
        assert_eq!(field(&restored, b"trace"), trace);
        assert_eq!(
            restored.save_snapshot().unwrap(),
            source.save_snapshot().unwrap()
        );
    }
}
