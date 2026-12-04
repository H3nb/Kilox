// SPDX-License-Identifier: GPL-3.0-only
use kilox::{
    archive::PackageArchive,
    execution::{SchedulerActivationError, SchedulerRunStop, SchedulerStep, Value},
    session::{
        HeadlessSession, MidletError, MidletFault, MidletOperation, MidletRuntime, MidletState,
    },
    surface::Surface,
};
use std::io::Write;

const JAR: &[u8] = include_bytes!("fixtures/midlet-launch.jar");
const FAULTS: &[u8] = include_bytes!("fixtures/midlet-faults.jar");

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
fn lifecycle_controls_preserve_hook_timing_pause_rate_and_restore() {
    for unconditional in [false, true] {
        let pending = || {
            let mut source = open();
            assert_eq!(source.state(), None);
            assert_eq!(source.pending_operation(), Some(MidletOperation::Construct));
            assert_eq!(source.request_start(), Err(MidletError::TransitionPending));
            #[cfg(feature = "legacy-checkpoint")]
            assert!(source.checkpoint().is_err());
            assert_eq!(source.run(100), Ok(SchedulerRunStop::Complete));
            assert_eq!(source.state(), Some(MidletState::Paused));
            #[cfg(feature = "legacy-checkpoint")]
            let paused = source.checkpoint().unwrap();
            assert_eq!(source.request_pause(), Err(MidletError::InvalidState));
            #[cfg(feature = "legacy-checkpoint")]
            assert_eq!(source.checkpoint().unwrap(), paused);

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
        #[cfg(feature = "legacy-checkpoint")]
        let mut target = {
            let image = source.checkpoint().unwrap();
            let mut target = open();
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
        assert_eq!(target.state(), Some(MidletState::Active));
        assert_eq!(target.pending_operation(), Some(MidletOperation::Start));
        assert_eq!(target.step(), Ok(SchedulerStep::Paused));
        assert_eq!(target.drive(500, 500), Ok(SchedulerRunStop::Paused));
        #[cfg(feature = "legacy-checkpoint")]
        assert_eq!(target.checkpoint().unwrap(), source.checkpoint().unwrap());
        assert_eq!(
            target.request_pause(),
            Err(MidletError::Activation(SchedulerActivationError::Paused))
        );
        target.resume();
        assert_eq!(source.drive(10, 100), Ok(SchedulerRunStop::Complete));
        assert_eq!(target.drive(5, 50), Ok(SchedulerRunStop::Complete));
        #[cfg(feature = "legacy-checkpoint")]
        assert_eq!(source.checkpoint().unwrap(), target.checkpoint().unwrap());
        assert_eq!(trace(&target), 1);
        assert_eq!(target.request_start(), Err(MidletError::InvalidState));

        target.request_pause().unwrap();
        assert_eq!(target.state(), Some(MidletState::Active));
        assert_eq!(target.run(3), Ok(SchedulerRunStop::BudgetExhausted));
        #[cfg(feature = "legacy-checkpoint")]
        source
            .restore_checkpoint(&target.checkpoint().unwrap())
            .unwrap();
        #[cfg(not(feature = "legacy-checkpoint"))]
        {
            source.request_pause().unwrap();
            assert_eq!(source.run(3), Ok(SchedulerRunStop::BudgetExhausted));
        }
        assert_eq!(source.pending_operation(), Some(MidletOperation::Pause));
        assert_eq!(source.run(100), Ok(SchedulerRunStop::Complete));
        assert_eq!(source.state(), Some(MidletState::Paused));
        assert_eq!(trace(&source), 12);
        source.request_start().unwrap();
        assert_eq!(source.run(100), Ok(SchedulerRunStop::Complete));
        source.request_destroy(unconditional).unwrap();
        assert_eq!(source.state(), Some(MidletState::Active));
        assert_eq!(source.run(3), Ok(SchedulerRunStop::BudgetExhausted));
        #[cfg(feature = "legacy-checkpoint")]
        target
            .restore_checkpoint(&source.checkpoint().unwrap())
            .unwrap();
        #[cfg(not(feature = "legacy-checkpoint"))]
        {
            assert_eq!(target.run(100), Ok(SchedulerRunStop::Complete));
            target.request_start().unwrap();
            assert_eq!(target.run(100), Ok(SchedulerRunStop::Complete));
            target.request_destroy(unconditional).unwrap();
            assert_eq!(target.run(3), Ok(SchedulerRunStop::BudgetExhausted));
        }
        assert_eq!(
            target.pending_operation(),
            Some(MidletOperation::Destroy { unconditional })
        );
        assert_eq!(target.run(100), Ok(SchedulerRunStop::Complete));
        assert_eq!(target.state(), Some(MidletState::Destroyed));
        assert_eq!(trace(&target), if unconditional { 1213 } else { 1214 });
        #[cfg(feature = "legacy-checkpoint")]
        let destroyed = target.checkpoint().unwrap();
        assert_eq!(target.drive(100, 100), Ok(SchedulerRunStop::Complete));
        assert_eq!(target.request_start(), Err(MidletError::InvalidState));
        assert_eq!(target.request_destroy(true), Err(MidletError::InvalidState));
        #[cfg(feature = "legacy-checkpoint")]
        assert_eq!(target.checkpoint().unwrap(), destroyed);
        #[cfg(feature = "legacy-checkpoint")]
        source.restore_checkpoint(&destroyed).unwrap();
        #[cfg(not(feature = "legacy-checkpoint"))]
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
            source
        };
        let mut source = pending();
        #[cfg(feature = "legacy-checkpoint")]
        let mut target = {
            let image = source.checkpoint().unwrap();
            let mut target = runtime(FAULTS, class);
            target.restore_checkpoint(&image).unwrap();
            target
        };
        #[cfg(not(feature = "legacy-checkpoint"))]
        let mut target = pending();
        for vm in [&mut source, &mut target] {
            assert_eq!(vm.run(100), Ok(SchedulerRunStop::Complete));
            assert_eq!(vm.pending_operation(), None);
            assert_eq!(vm.state(), Some(MidletState::Destroyed));
            assert_eq!(trace(vm), after);
        }
        #[cfg(feature = "legacy-checkpoint")]
        assert_eq!(source.checkpoint().unwrap(), target.checkpoint().unwrap());
    }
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
        #[cfg(feature = "legacy-checkpoint")]
        {
            let image = vm.checkpoint().unwrap();
            let mut target = runtime(FAULTS, b"MidletDestroyFaultProof");
            target.restore_checkpoint(&image).unwrap();
            assert_eq!(target.state(), Some(MidletState::Destroyed));
        }
    }
}

#[cfg(feature = "legacy-checkpoint")]
fn repair_checksum(image: &mut [u8]) {
    let (body, checksum) = image.split_last_chunk_mut::<4>().unwrap();
    *checksum = rawzip::crc32(body).to_be_bytes();
}

#[cfg(feature = "legacy-checkpoint")]
fn wrap_session(header: &[u8], inner: &[u8], state: u8, operation: u8) -> Vec<u8> {
    let mut image = header[..16].to_vec();
    image[10] = state;
    image[11] = operation;
    image[12..16].copy_from_slice(&(inner.len() as u32).to_be_bytes());
    image.extend_from_slice(inner);
    image.extend_from_slice(&rawzip::crc32(&image).to_be_bytes());
    image
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn invalid_lifecycle_images_preserve_target_state_and_host_controls() {
    let mut source = open();
    source.run(100).unwrap();
    source.request_start().unwrap();
    source.run(3).unwrap();
    let image = source.checkpoint().unwrap();
    let mut target = open();
    target.run(100).unwrap();
    target.pause();
    target.set_speed_percent(50).unwrap();
    let before = target.checkpoint().unwrap();
    for (offset, value) in [(10, 1), (11, 2), (12, 255), (9, 2)] {
        let mut invalid = image.clone();
        invalid[offset] = value;
        repair_checksum(&mut invalid);
        assert!(target.restore_checkpoint(&invalid).is_err());
        assert_eq!(target.state(), Some(MidletState::Paused));
        assert_eq!(target.pending_operation(), None);
        assert_eq!(target.checkpoint().unwrap(), before);
        assert!(target.session().is_paused());
        assert_eq!(target.session().speed_percent(), 50);
    }
    let mut wrong_checksum = image.clone();
    wrong_checksum[10] ^= 1;
    assert_eq!(
        target.restore_checkpoint(&wrong_checksum),
        Err(MidletError::ChecksumMismatch)
    );
    assert!(target
        .restore_checkpoint(&image[..image.len() - 1])
        .is_err());
    assert_eq!(target.checkpoint().unwrap(), before);
    target.restore_checkpoint(&image).unwrap();
    assert!(target.session().is_paused());
    assert_eq!(target.session().speed_percent(), 50);
    target.resume();
    assert_eq!(target.run(100), Ok(SchedulerRunStop::Complete));
    assert_eq!(trace(&target), 1);
}

#[test]
fn lifecycle_restore_rejects_an_overloaded_hook_but_raw_callback_traces_remain_valid() {
    let class = b"MidletOverloadProof";
    #[cfg(feature = "legacy-checkpoint")]
    let (mut target, before) = {
        let mut target = runtime(FAULTS, class);
        target.run(100).unwrap();
        let before = target.checkpoint().unwrap();
        (target, before)
    };
    let mut raw =
        HeadlessSession::new_for_midlet(FAULTS, class, Surface::new(1, 1, 0).unwrap()).unwrap();
    assert_eq!(raw.run(100), SchedulerRunStop::Complete);
    let receiver = raw.scheduler().launch_receiver().unwrap();
    raw.activate_callback(0, receiver, b"startApp", Some(-1))
        .unwrap();
    raw.run(1);
    #[cfg(feature = "legacy-checkpoint")]
    {
        let inner = raw.checkpoint().unwrap();
        let forged = wrap_session(&before, &inner, 2, 1);
        assert_eq!(
            target.restore_checkpoint(&forged),
            Err(MidletError::InvalidImage)
        );
        assert_eq!(target.checkpoint().unwrap(), before);
    }
    // A transitively prepared helper is a legal raw host callback, even though
    // it is not one of the three lifecycle entries. Its exception trace must
    // remain valid in that lower-level session API.
    assert_eq!(raw.run(100), SchedulerRunStop::Complete);
    #[cfg(feature = "legacy-checkpoint")]
    {
        #[cfg(feature = "legacy-checkpoint")]
        {
            let image = raw.checkpoint().unwrap();
            let mut restored =
                HeadlessSession::new_for_midlet(FAULTS, class, Surface::new(1, 1, 0).unwrap())
                    .unwrap();
            restored.restore_checkpoint(&image).unwrap();
            assert_eq!(restored.checkpoint().unwrap(), image);
        }

        raw.activate_callback(0, receiver, b"startApp", None)
            .unwrap();
        assert_eq!(raw.run(100), SchedulerRunStop::Complete);
        let other = raw
            .scheduler()
            .instance_object_field(receiver, b"other", b"LMidletOtherHooks;")
            .expect("missing unrelated callback receiver");
        raw.activate_callback(0, other, b"startApp", None).unwrap();
        assert_eq!(raw.run(100), SchedulerRunStop::Complete);
        let image = raw.checkpoint().unwrap();
        let forged = wrap_session(&before, &image, 2, 0);
        assert_eq!(
            target.restore_checkpoint(&forged),
            Err(MidletError::InvalidImage)
        );
        assert_eq!(target.checkpoint().unwrap(), before);
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn lifecycle_restore_rejects_a_second_midlet_instance_accepted_by_the_raw_graph_codec() {
    let mut vm = open();
    vm.run(100).unwrap();
    #[cfg(feature = "legacy-checkpoint")]
    let before = vm.checkpoint().unwrap();
    let mut invalid = before.clone();
    const SESSION: usize = 16;
    const CORE: usize = SESSION + 54;
    let core_len =
        u32::from_be_bytes(invalid[SESSION + 42..SESSION + 46].try_into().unwrap()) as usize;
    let end = CORE + core_len;
    // The 13-byte MIDlet record and 8-byte emergency record precede the
    // 18-byte monitor/context suffix. Append a second MIDlet after both.
    let count = end - (2 + 13 + 8 + 18);
    assert_eq!(&invalid[count..count + 4], &[0, 2, 0, 1]);
    assert_eq!(&invalid[count + 15..count + 17], &[0, 2]);
    let mut object = invalid[count + 2..count + 15].to_vec();
    object[..2].copy_from_slice(&3u16.to_be_bytes());
    invalid[count..count + 2].copy_from_slice(&3u16.to_be_bytes());
    invalid.splice(count + 23..count + 23, object);
    invalid[SESSION + 42..SESSION + 46].copy_from_slice(&((core_len + 13) as u32).to_be_bytes());
    let payload = u32::from_be_bytes(invalid[CORE + 12..CORE + 16].try_into().unwrap());
    invalid[CORE + 12..CORE + 16].copy_from_slice(&(payload + 13).to_be_bytes());
    let crc = rawzip::crc32(&[&invalid[CORE..CORE + 16], &invalid[CORE + 20..end + 13]].concat());
    invalid[CORE + 16..CORE + 20].copy_from_slice(&crc.to_be_bytes());
    let session_end = invalid.len() - 4;
    repair_checksum(&mut invalid[SESSION..session_end]);
    invalid[12..16].copy_from_slice(&((session_end - SESSION) as u32).to_be_bytes());
    repair_checksum(&mut invalid);
    let mut raw =
        HeadlessSession::new_for_midlet(JAR, b"MidletLaunchProof", Surface::new(1, 1, 0).unwrap())
            .unwrap();
    raw.restore_checkpoint(&invalid[SESSION..session_end])
        .unwrap();
    assert_eq!(raw.scheduler().object_count(), 3);
    assert_eq!(
        vm.restore_checkpoint(&invalid),
        Err(MidletError::InvalidImage)
    );
    assert_eq!(vm.checkpoint().unwrap(), before);
}

#[test]
fn unsupported_checked_exception_is_a_fault_and_can_recover_from_valid_checkpoint() {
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
    #[cfg(feature = "legacy-checkpoint")]
    let before = vm.checkpoint().unwrap();
    vm.request_start().unwrap();
    let error = vm.run(100).unwrap_err();
    assert!(matches!(
        error,
        MidletError::Fault(MidletFault::UnsupportedException(_))
    ));
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(vm.run(100), Err(error.clone()));
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(vm.checkpoint(), Err(error));
    #[cfg(feature = "legacy-checkpoint")]
    vm.restore_checkpoint(&before).unwrap();
    #[cfg(not(feature = "legacy-checkpoint"))]
    {
        vm = runtime(&jar, b"MidletStartFaultProof");
        assert_eq!(vm.run(100), Ok(SchedulerRunStop::Complete));
    }
    assert_eq!(vm.fault(), None);
    assert_eq!(vm.state(), Some(MidletState::Paused));
}

#[test]
fn checked_destroy_faults_even_when_unconditional_and_cannot_restore_as_success() {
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
        #[cfg(feature = "legacy-checkpoint")]
        let before = vm.checkpoint().unwrap();
        vm.request_destroy(unconditional).unwrap();
        assert!(matches!(
            vm.run(100),
            Err(MidletError::Fault(MidletFault::UnsupportedException(_)))
        ));
        assert_eq!(vm.state(), Some(MidletState::Paused));
        #[cfg(feature = "legacy-checkpoint")]
        {
            let raw = vm.session().checkpoint().unwrap();
            let forged = wrap_session(&before, &raw, 3, 0);
            assert_eq!(
                vm.restore_checkpoint(&forged),
                Err(MidletError::InvalidImage)
            );
        }
        assert!(vm.fault().is_some());
    }
}
