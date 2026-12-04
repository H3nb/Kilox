// SPDX-License-Identifier: GPL-3.0-only
use kilox::{
    execution::{
        ExecutionError, IntProgram, SchedulerRunStop, SchedulerStep, SchedulerTerminalOutcome,
    },
    session::{HeadlessSession, KeyInput, TimedInput},
    surface::Surface,
};

const JAR: &[u8] = include_bytes!("fixtures/service-archive.jar");
const CLASS: &[u8] = b"SessionServiceProof";
const ROOTS: &[(&[u8], &[u8], &[u8])] = &[(CLASS, b"boot", b"()I"), (CLASS, b"peer", b"()I")];

#[test]
fn guest_service_effects_continue_with_callback() {
    assert!(IntProgram::prepare_scheduler_bundle_from_jar(JAR, ROOTS).is_err());
    let mut source = HeadlessSession::new(JAR, ROOTS, Surface::new(2, 1, 0).unwrap()).unwrap();
    assert_eq!(source.run(2_000), SchedulerRunStop::Complete);
    assert_eq!(
        source.scheduler().thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(7))
    );
    assert_eq!(source.surface().pixels(), &[0, 7]);
    let receiver = source
        .scheduler()
        .static_object_field_for_class(CLASS, b"saved", b"LSessionServiceProof;")
        .expect("boot did not publish its callback receiver");
    let input = TimedInput {
        at_nanos: 0,
        key: KeyInput::Pressed(41),
    };
    source.enqueue_input(input).unwrap();
    assert_eq!(
        source.dispatch_ready_input_to_callback(0, receiver, b"key", b"key"),
        Ok(Some((input, 3)))
    );
    for _ in 0..20 {
        assert!(matches!(source.step(), SchedulerStep::Advanced { .. }));
        if source.records().get("guest-int", 1) == Some(41i32.to_be_bytes().as_slice()) {
            break;
        }
    }
    assert_eq!(
        source.records().get("guest-int", 1),
        Some(41i32.to_be_bytes().as_slice())
    );
    assert_eq!(source.surface().pixels(), &[0, 7]);
    #[cfg(feature = "legacy-checkpoint")]
    {
        let image = source.checkpoint().unwrap();

        let mut restored =
            HeadlessSession::new(JAR, ROOTS, Surface::new(1, 1, 99).unwrap()).unwrap();
        restored.restore_checkpoint(&image).unwrap();
        assert_eq!(restored.checkpoint().unwrap(), image);
    }
    let mut restored = source;
    assert_eq!(restored.run(2_000), SchedulerRunStop::Complete);
    assert_eq!(
        restored.scheduler().thread_terminal_outcome(3),
        Some(SchedulerTerminalOutcome::ReturnedVoid)
    );
    assert_eq!(restored.surface().pixels(), &[0, 41]);
    assert_eq!(
        restored.records().get("guest-int", 1),
        Some(41i32.to_be_bytes().as_slice())
    );
}

#[test]
fn invalid_guest_service_preserves_operands_and_session_data() {
    let roots = [(CLASS, b"badPixel".as_slice(), b"()I".as_slice()), ROOTS[1]];
    let mut session = HeadlessSession::new(JAR, &roots, Surface::new(2, 1, 17).unwrap()).unwrap();
    session
        .records_mut()
        .put("guest-int", 1, b"before")
        .unwrap();
    for _ in 0..20 {
        let frames = session.scheduler().thread_frames(1).unwrap().to_vec();
        let pc = session.scheduler().thread_frame_pc(1, 0);
        match session.step() {
            SchedulerStep::GarbageCollected { .. } => continue,
            SchedulerStep::Advanced { .. } => {}
            SchedulerStep::ExecutionFailed(failure) => {
                assert_eq!(failure.reason, ExecutionError::SessionServiceRejected);
                assert_eq!(Some(failure.pc), pc);
                assert_eq!(
                    session.scheduler().thread_frames(1),
                    Some(frames.as_slice())
                );
                assert_eq!(session.surface().pixels(), &[17, 17]);
                assert_eq!(
                    session.records().get("guest-int", 1),
                    Some(b"before".as_slice())
                );
                return;
            }
            step => panic!("unexpected result {step:?}"),
        }
    }
    panic!("service failure was not reached");
}
