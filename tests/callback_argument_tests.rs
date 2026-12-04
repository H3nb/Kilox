// SPDX-License-Identifier: GPL-3.0-only
use kilox::execution::{
    HostObjectHandle, PackageProgramError, PrepareErrorKind, ReferenceProgramError,
    SchedulerActivationError, SchedulerRunStop, Value,
};
use kilox::session::{CallbackArgument, CallbackEntry, HeadlessSession, SessionError};
use kilox::surface::{Point, Surface};

const DRAWING: &[u8] = include_bytes!("fixtures/lcdui-callback-arguments-45_3.jar");
const PAIR: &[u8] = include_bytes!("fixtures/pair-callback-45_3.jar");
const GRAPHICS_DESCRIPTOR: &[u8] = b"(Ljavax/microedition/lcdui/Graphics;)V";

fn drawing() -> HeadlessSession {
    let callbacks = [
        (b"sizeChanged".as_slice(), b"(II)V".as_slice()),
        (b"paint", GRAPHICS_DESCRIPTOR),
        (b"paint", b"(I)V"),
    ]
    .map(|(name, descriptor)| CallbackEntry {
        receiver_class: b"DrawingCallbackProof",
        name,
        descriptor,
    });
    HeadlessSession::new_for_class(
        DRAWING,
        b"DrawingCallbackProof",
        &callbacks,
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap()
}

fn pair() -> HeadlessSession {
    HeadlessSession::new_for_class(
        PAIR,
        b"PairCallbackProof",
        &[CallbackEntry {
            receiver_class: b"PairCallbackProof",
            name: b"sizeChanged",
            descriptor: b"(II)V",
        }],
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap()
}

fn field(session: &HeadlessSession, name: &[u8], descriptor: &[u8]) -> Value {
    let receiver = session.scheduler().launch_receiver().unwrap();
    session
        .scheduler()
        .instance_field(receiver, name, descriptor)
        .unwrap()
}

fn object(session: &HeadlessSession, name: &[u8], descriptor: &[u8]) -> HostObjectHandle {
    let receiver = session.scheduler().launch_receiver().unwrap();
    session
        .scheduler()
        .instance_object_field(receiver, name, descriptor)
        .expect("missing object")
}

fn activate(
    session: &mut HeadlessSession,
    name: &[u8],
    argument: CallbackArgument,
    independent: bool,
) -> u64 {
    let receiver = session.scheduler().launch_receiver().unwrap();
    if independent {
        session
            .spawn_typed_callback(receiver, name, argument)
            .unwrap()
    } else {
        session
            .activate_typed_callback(0, receiver, name, argument)
            .unwrap()
    }
}

#[test]
fn two_integer_callback_arguments_survive_timer_and_restore_in_both_slot_modes() {
    for independent in [false, true] {
        let pending = || {
            let mut source = pair();
            assert_eq!(source.run(1_000), SchedulerRunStop::Complete);
            let context = activate(
                &mut source,
                b"sizeChanged",
                CallbackArgument::IntPair(37, -9),
                independent,
            );
            assert_eq!(source.run(1_000), SchedulerRunStop::Quiescent);
            assert_eq!(field(&source, b"first", b"I"), Value::Int(37));
            assert_eq!(field(&source, b"second", b"I"), Value::Int(-9));
            assert_eq!(field(&source, b"total", b"I"), Value::Int(0));
            let frames = source.scheduler().thread_frames(context).unwrap();
            assert_eq!(
                &frames[0].locals()[1..3],
                &[Some(Value::Int(37)), Some(Value::Int(-9))]
            );
            source
        };
        let mut source = pending();
        #[cfg(feature = "legacy-checkpoint")]
        let mut target = {
            let image = source.checkpoint().unwrap();
            assert_eq!(
                &image[62..66],
                &[0, 7, 0, if independent { 15 } else { 12 }]
            );
            let mut target = pair();
            target.pause();
            target.set_speed_percent(200).unwrap();
            target.restore_checkpoint(&image).unwrap();
            assert_eq!(target.checkpoint().unwrap(), image);
            target
        };
        #[cfg(not(feature = "legacy-checkpoint"))]
        let mut target = {
            let mut vm = pending();
            vm.pause();
            vm.set_speed_percent(200).unwrap();
            vm
        };
        assert_eq!(target.drive(100, 1_000), Ok(SchedulerRunStop::Paused));
        target.resume();
        assert_eq!(target.drive(5, 1_000), Ok(SchedulerRunStop::Complete));
        assert_eq!(source.drive(10, 1_000), Ok(SchedulerRunStop::Complete));
        assert_eq!(field(&target, b"total", b"I"), Value::Int(28));
        #[cfg(feature = "legacy-checkpoint")]
        assert_eq!(target.checkpoint().unwrap(), source.checkpoint().unwrap());
    }
}

#[test]
fn inherited_graphics_callbacks_keep_reference_and_drawing_state_through_restore() {
    for independent in [false, true] {
        let pending = || {
            let mut source = drawing();
            assert_eq!(source.run(1_000), SchedulerRunStop::Complete);
            let image_id = object(&source, b"image", b"Ljavax/microedition/lcdui/Image;");
            let graphics = object(&source, b"graphics", b"Ljavax/microedition/lcdui/Graphics;");
            let context = activate(
                &mut source,
                b"paint",
                CallbackArgument::Graphics(graphics),
                independent,
            );
            assert_eq!(source.run(1_000), SchedulerRunStop::Quiescent);
            assert_eq!(field(&source, b"paintCount", b"I"), Value::Int(1));
            let Value::Object(received) =
                field(&source, b"received", b"Ljavax/microedition/lcdui/Graphics;")
            else {
                panic!("callback did not retain Graphics");
            };
            assert_eq!(received.logical_id(), graphics.logical_id());
            let Some(Value::Object(frame_graphics)) =
                source.scheduler().thread_frames(context).unwrap()[0].locals()[1]
            else {
                panic!("callback frame lost Graphics");
            };
            assert_eq!(frame_graphics.logical_id(), graphics.logical_id());
            assert_eq!(
                source
                    .scheduler()
                    .graphics_state(graphics)
                    .unwrap()
                    .translation(),
                Point { x: 1, y: 0 }
            );
            assert_eq!(
                source
                    .scheduler()
                    .image(image_id)
                    .unwrap()
                    .surface()
                    .pixels(),
                [0xffffffff; 6]
            );
            source
        };
        let mut source = pending();
        #[cfg(feature = "legacy-checkpoint")]
        let mut target = {
            let bytes = source.checkpoint().unwrap();
            assert_eq!(&bytes[62..66], &[0, 9, 0, 21]);
            let mut target = drawing();
            target.pause();
            target.set_speed_percent(200).unwrap();
            target.restore_checkpoint(&bytes).unwrap();
            assert_eq!(target.checkpoint().unwrap(), bytes);
            target
        };
        #[cfg(not(feature = "legacy-checkpoint"))]
        let mut target = {
            let mut vm = pending();
            vm.pause();
            vm.set_speed_percent(200).unwrap();
            vm
        };
        assert_eq!(target.drive(100, 1_000), Ok(SchedulerRunStop::Paused));
        target.resume();
        assert_eq!(target.drive(5, 1_000), Ok(SchedulerRunStop::Complete));
        assert_eq!(source.drive(10, 1_000), Ok(SchedulerRunStop::Complete));
        let target_graphics = object(&target, b"graphics", b"Ljavax/microedition/lcdui/Graphics;");
        let target_image = object(&target, b"image", b"Ljavax/microedition/lcdui/Image;");
        assert_eq!(
            target.scheduler().graphics_target(target_graphics),
            Some(target_image)
        );
        assert_eq!(
            target
                .scheduler()
                .image(target_image)
                .unwrap()
                .surface()
                .pixels(),
            [0xffffffff, 0xff123456, 0xff123456, 0xffffffff, 0xff123456, 0xff123456]
        );
        assert_eq!(field(&target, b"paintCount", b"I"), Value::Int(1));
        assert_eq!(field(&target, b"marker", b"I"), Value::Int(42));
        #[cfg(feature = "legacy-checkpoint")]
        assert_eq!(target.checkpoint().unwrap(), source.checkpoint().unwrap());
        activate(
            &mut target,
            b"paint",
            CallbackArgument::Int(99),
            independent,
        );
        assert_eq!(target.run(1_000), SchedulerRunStop::Complete);
        assert_eq!(field(&target, b"marker", b"I"), Value::Int(-7));
        assert_eq!(field(&target, b"paintCount", b"I"), Value::Int(1));
        activate(
            &mut target,
            b"sizeChanged",
            CallbackArgument::IntPair(37, -9),
            independent,
        );
        assert_eq!(target.run(1_000), SchedulerRunStop::Quiescent);
        assert_eq!(field(&target, b"resizeCount", b"I"), Value::Int(1));
        assert_eq!(field(&target, b"width", b"I"), Value::Int(37));
        assert_eq!(field(&target, b"height", b"I"), Value::Int(-9));
        assert_eq!(target.drive(5, 1_000), Ok(SchedulerRunStop::Complete));
        assert_eq!(field(&target, b"marker", b"I"), Value::Int(28));
    }
}

#[test]
fn invalid_graphics_arguments_and_paused_activation_preserve_scheduler_state() {
    let mut session = drawing();
    assert_eq!(session.run(1_000), SchedulerRunStop::Complete);
    let receiver = session.scheduler().launch_receiver().unwrap();
    let image = object(&session, b"image", b"Ljavax/microedition/lcdui/Image;");
    let graphics = object(
        &session,
        b"graphics",
        b"Ljavax/microedition/lcdui/Graphics;",
    );
    #[cfg(feature = "legacy-checkpoint")]
    let before = session.checkpoint().unwrap();
    for wrong in [receiver, image] {
        assert_eq!(
            session.activate_typed_callback(
                0,
                receiver,
                b"paint",
                CallbackArgument::Graphics(wrong)
            ),
            Err(SchedulerActivationError::InvalidArgument)
        );
        #[cfg(feature = "legacy-checkpoint")]
        assert_eq!(session.checkpoint().unwrap(), before);
        assert_eq!(
            session.spawn_typed_callback(receiver, b"paint", CallbackArgument::Graphics(wrong)),
            Err(SchedulerActivationError::InvalidArgument)
        );
        #[cfg(feature = "legacy-checkpoint")]
        assert_eq!(session.checkpoint().unwrap(), before);
    }
    session.pause();
    assert_eq!(
        session.activate_typed_callback(
            0,
            receiver,
            b"paint",
            CallbackArgument::Graphics(graphics)
        ),
        Err(SchedulerActivationError::Paused)
    );
    assert_eq!(
        session.spawn_typed_callback(receiver, b"sizeChanged", CallbackArgument::IntPair(37, -9)),
        Err(SchedulerActivationError::Paused)
    );
    #[cfg(feature = "legacy-checkpoint")]
    assert_eq!(session.checkpoint().unwrap(), before);
    session.resume();
    activate(
        &mut session,
        b"paint",
        CallbackArgument::Graphics(graphics),
        true,
    );
    assert_eq!(session.run(1_000), SchedulerRunStop::Quiescent);
}

#[test]
fn graphics_handles_cannot_cross_vms_even_when_the_guest_ids_match() {
    let mut source = drawing();
    let mut target = drawing();
    assert_eq!(source.run(1_000), SchedulerRunStop::Complete);
    assert_eq!(target.run(1_000), SchedulerRunStop::Complete);
    let source_graphics = object(&source, b"graphics", b"Ljavax/microedition/lcdui/Graphics;");
    let target_receiver = target.scheduler().launch_receiver().unwrap();
    let target_graphics = object(&target, b"graphics", b"Ljavax/microedition/lcdui/Graphics;");
    assert_eq!(source_graphics.logical_id(), target_graphics.logical_id());
    assert_ne!(source_graphics, target_graphics);
    #[cfg(feature = "legacy-checkpoint")]
    let before = target.checkpoint().unwrap();

    for result in [
        target.activate_typed_callback(
            0,
            target_receiver,
            b"paint",
            CallbackArgument::Graphics(source_graphics),
        ),
        target.spawn_typed_callback(
            target_receiver,
            b"paint",
            CallbackArgument::Graphics(source_graphics),
        ),
    ] {
        assert_eq!(result, Err(SchedulerActivationError::InvalidArgument));
        #[cfg(feature = "legacy-checkpoint")]
        assert_eq!(target.checkpoint().unwrap(), before);
    }
}

#[test]
fn arbitrary_reference_callback_descriptor_stays_outside_the_admitted_subset() {
    let result = HeadlessSession::new_for_class(
        DRAWING,
        b"DrawingCallbackProof",
        &[CallbackEntry {
            receiver_class: b"DrawingCallbackProof",
            name: b"rejectObject",
            descriptor: b"(Ljava/lang/Object;)V",
        }],
        Surface::new(1, 1, 0).unwrap(),
    );
    let error = result
        .err()
        .expect("arbitrary reference callback must fail preparation");
    match error {
        SessionError::Program(PackageProgramError::Program(ReferenceProgramError::Prepare(
            error,
        ))) => {
            assert!(matches!(error.kind, PrepareErrorKind::UnsupportedMethod(_)));
        }
        other => panic!("wrong admission failure: {other:?}"),
    }
}
