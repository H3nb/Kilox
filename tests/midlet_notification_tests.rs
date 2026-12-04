// SPDX-License-Identifier: GPL-3.0-only
use kilox::{
    archive::PackageArchive,
    execution::{ExecutionError, SchedulerRunStop, SchedulerStep, Value},
    session::{
        HeadlessSession, MidletError, MidletFault, MidletOperation, MidletRuntime, MidletState,
    },
    surface::Surface,
};
#[cfg(feature = "legacy-checkpoint")]
use kilox::{execution::CheckpointError, session::SessionError};
use std::io::Write;

const JAR: &[u8] = include_bytes!("fixtures/midlet-notifications.jar");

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
fn guest_pause_and_resume_interest_restore_before_the_hook_returns() {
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
    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let image = source.checkpoint().unwrap();
        assert_eq!(&image[8..10], &3u16.to_be_bytes());
        assert_eq!(&image[83..85], &18u16.to_be_bytes());
        let mut target = open(class);
        target.pause();
        target.set_speed_percent(200).unwrap();
        target.restore_checkpoint(&image).unwrap();
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut target = {
        let mut vm = pending();
        vm.pause();
        vm.set_speed_percent(200).unwrap();
        vm
    };
    assert_eq!(target.drive(100, 100), Ok(SchedulerRunStop::Paused));
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(target.checkpoint().unwrap(), source.checkpoint().unwrap());
    assert!(!target.resume_requested());
    target.resume();
    assert_eq!(source.drive(10, 300), Ok(SchedulerRunStop::Complete));
    assert_eq!(target.drive(5, 150), Ok(SchedulerRunStop::Complete));
    assert_eq!(target.state(), Some(MidletState::Paused));
    assert_eq!(target.pending_operation(), None);
    assert!(target.resume_requested());
    assert_eq!(field(&target, b"trace"), 712);
    #[cfg(feature = "legacy-checkpoint")]
    {
        assert_eq!(source.checkpoint().unwrap(), target.checkpoint().unwrap());
        target
            .restore_checkpoint(&source.checkpoint().unwrap())
            .unwrap();
    }
    assert!(target.resume_requested());
    target.request_start().unwrap();
    assert!(!target.resume_requested());
    finish(&mut target);
    assert_eq!(target.state(), Some(MidletState::Destroyed));
    assert_eq!(field(&target, b"trace"), 71213);
    assert_eq!(field(&target, b"destroyCalls"), 0);
    assert!(!target.resume_requested());
    #[cfg(feature = "legacy-checkpoint")]
    source
        .restore_checkpoint(&target.checkpoint().unwrap())
        .unwrap();
    #[cfg(not(feature = "legacy-checkpoint"))]
    {
        source.request_start().unwrap();
        finish(&mut source);
    }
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
            #[cfg(feature = "legacy-checkpoint")]
            let pending = source.checkpoint().unwrap();
            #[cfg(feature = "legacy-checkpoint")]
            let mut target = {
                let mut vm = open(class);
                vm.restore_checkpoint(&pending).unwrap();
                vm
            };
            finish(&mut source);
            #[cfg(feature = "legacy-checkpoint")]
            {
                finish(&mut target);
                assert_eq!(source.checkpoint().unwrap(), target.checkpoint().unwrap());
            }
            assert_eq!(field(&source, b"destroyCalls"), 0);
        }
        assert_eq!(source.state(), Some(MidletState::Destroyed));
        assert_eq!(source.pending_operation(), None);
        assert_eq!(source.fault(), None);
        assert!(!source.resume_requested());
        assert_eq!(field(&source, b"trace"), expected);
        #[cfg(feature = "legacy-checkpoint")]
        let mut target = {
            let image = source.checkpoint().unwrap();
            let mut target = open(class);
            target.restore_checkpoint(&image).unwrap();
            target
        };
        #[cfg(not(feature = "legacy-checkpoint"))]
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
        #[cfg(feature = "legacy-checkpoint")]
        {
            let image = source.checkpoint().unwrap();
            let mut target = open(b"MidletDestroyNotifyProof");
            target.restore_checkpoint(&image).unwrap();
            assert_eq!(target.checkpoint().unwrap(), image);
        }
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
    #[cfg(feature = "legacy-checkpoint")]
    {
        let image = raw.checkpoint().unwrap();
        raw.restore_checkpoint(&image).unwrap();
        assert_eq!(raw.checkpoint().unwrap(), image);
        let mut vm = open(class);
        finish(&mut vm);
        let before = vm.checkpoint().unwrap();
        for (state, flags) in [(1, 1), (3, 6)] {
            let mut invalid = before.clone();
            invalid[10] = state;
            invalid[12] = flags;
            repair_checksum(&mut invalid);
            assert_eq!(
                vm.restore_checkpoint(&invalid),
                Err(MidletError::InvalidImage)
            );
            assert_eq!(vm.checkpoint().unwrap(), before);
        }
    }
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

#[cfg(feature = "legacy-checkpoint")]
fn repair_checksum(image: &mut [u8]) {
    let (body, checksum) = image.split_last_chunk_mut::<4>().unwrap();
    *checksum = rawzip::crc32(body).to_be_bytes();
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn notification_images_reject_contradictory_flags_and_format_loss_without_mutation() {
    let mut source = open(b"MidletNotifyProof");
    finish(&mut source);
    let constructor = source.checkpoint().unwrap();
    source.request_start().unwrap();
    for _ in 0..100 {
        source.step().unwrap();
        if source.state() == Some(MidletState::Paused) {
            break;
        }
    }
    let image = source.checkpoint().unwrap();
    let mut target = open(b"MidletNotifyProof");
    finish(&mut target);
    target.pause();
    target.set_speed_percent(50).unwrap();
    let before = target.checkpoint().unwrap();
    for (offset, value) in [(10, 2), (12, 4), (12, 128), (13, 1), (14, 1), (15, 255)] {
        let mut invalid = image.clone();
        invalid[offset] = value;
        repair_checksum(&mut invalid);
        assert!(target.restore_checkpoint(&invalid).is_err());
        assert_eq!(target.checkpoint().unwrap(), before);
        assert!(target.session().is_paused());
        assert_eq!(target.session().speed_percent(), 50);
    }
    // A well-formed v1 wrapper would drop the constructor's resume interest.
    let inner = &constructor[19..constructor.len() - 4];
    let mut legacy = constructor[..12].to_vec();
    legacy[8..10].copy_from_slice(&1u16.to_be_bytes());
    legacy.extend_from_slice(&(inner.len() as u32).to_be_bytes());
    legacy.extend_from_slice(inner);
    legacy.extend_from_slice(&rawzip::crc32(&legacy).to_be_bytes());
    assert_eq!(
        target.restore_checkpoint(&legacy),
        Err(MidletError::InvalidImage)
    );
    assert_eq!(target.checkpoint().unwrap(), before);
    const SESSION: usize = 19;
    const CORE: usize = SESSION + 54;
    for runtime in [16u16, 17] {
        let mut invalid = image.clone();
        invalid[CORE + 10..CORE + 12].copy_from_slice(&runtime.to_be_bytes());
        let length =
            u32::from_be_bytes(invalid[SESSION + 42..SESSION + 46].try_into().unwrap()) as usize;
        let end = CORE + length;
        let crc = rawzip::crc32(&[&invalid[CORE..CORE + 16], &invalid[CORE + 20..end]].concat());
        invalid[CORE + 16..CORE + 20].copy_from_slice(&crc.to_be_bytes());
        let session_end = invalid.len() - 4;
        repair_checksum(&mut invalid[SESSION..session_end]);
        repair_checksum(&mut invalid);
        assert_eq!(
            target.restore_checkpoint(&invalid),
            Err(MidletError::Session(SessionError::CoreCheckpoint(
                CheckpointError::ProgramMismatch
            )))
        );
        assert_eq!(target.checkpoint().unwrap(), before);
    }
    target.restore_checkpoint(&image).unwrap();
    target.resume();
    finish(&mut target);
    assert!(target.resume_requested());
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
    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let image = source.checkpoint().unwrap();
        let mut target = open(class);
        target.restore_checkpoint(&image).unwrap();
        assert_eq!(target.checkpoint().unwrap(), image);
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut target = source;
    target.request_start().unwrap();
    assert!(!target.resume_requested());
    finish(&mut target);
    target.request_destroy(true).unwrap();
    finish(&mut target);
    assert_eq!(target.state(), Some(MidletState::Destroyed));
    assert!(!target.resume_requested());
    assert_eq!(field(&target, b"trace"), 1413);
    #[cfg(feature = "legacy-checkpoint")]
    {
        source
            .restore_checkpoint(&target.checkpoint().unwrap())
            .unwrap();
        assert_eq!(source.state(), Some(MidletState::Destroyed));
    }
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
    #[cfg(feature = "legacy-checkpoint")]
    let initial = vm.checkpoint().unwrap();
    vm.request_start().unwrap();
    assert!(matches!(
        vm.run(300),
        Err(MidletError::Fault(MidletFault::UnsupportedException(_)))
    ));
    assert_eq!(vm.state(), Some(MidletState::Destroyed));
    assert_eq!(field(&vm, b"destroyCalls"), 0);
    #[cfg(feature = "legacy-checkpoint")]
    {
        assert!(vm.checkpoint().is_err());
        let inner = vm.session().checkpoint().unwrap();
        let mut forged = initial[..19].to_vec();
        forged[10] = 3;
        forged[11] = 0;
        forged[12] = 6;
        forged[15..19].copy_from_slice(&(inner.len() as u32).to_be_bytes());
        forged.extend_from_slice(&inner);
        forged.extend_from_slice(&rawzip::crc32(&forged).to_be_bytes());
        assert_eq!(
            vm.restore_checkpoint(&forged),
            Err(MidletError::InvalidImage)
        );
    }
    assert!(vm.fault().is_some());
}
