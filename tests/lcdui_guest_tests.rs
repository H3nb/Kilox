// SPDX-License-Identifier: GPL-3.0-only
use kilox::execution::{
    ExecutionError, IntMachine, IntProgram, ObjectId, SchedulerRunStop, Step, Value,
};
use kilox::session::{CallbackEntry, HeadlessSession, MidletRuntime, MidletState};
use kilox::surface::{Point, Surface};

#[cfg(feature = "legacy-checkpoint")]
use kilox::execution::CheckpointError;

const JAR: &[u8] = include_bytes!("fixtures/lcdui-images-45_3.jar");
const CALLBACK_JAR: &[u8] = include_bytes!("fixtures/lcdui-callback-45_3.jar");
const MIDLET_JAR: &[u8] = include_bytes!("fixtures/lcdui-midlet-45_3.jar");

fn prepare(entry: &[u8]) -> IntMachine {
    IntMachine::new(
        IntProgram::prepare_class_bundle_from_jar(JAR, b"LcduiImageProof", entry, b"()I").unwrap(),
    )
}
fn saved(vm: &IntMachine, name: &[u8], descriptor: &[u8]) -> ObjectId {
    let Some(Value::Object(id)) = vm.static_field(name, descriptor) else {
        panic!("missing object field")
    };
    id
}
fn stop_in(vm: &mut IntMachine, name: &[u8]) {
    for _ in 0..1_000 {
        if vm
            .frame_method_signature(vm.frames().len() - 1)
            .is_some_and(|(method, _)| method == name)
        {
            return;
        }
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    panic!("fixture did not reach its continuation");
}
fn image_id(vm: &IntMachine, name: &[u8]) -> ObjectId {
    saved(vm, name, b"Ljavax/microedition/lcdui/Image;")
}
fn graphics_id(vm: &IntMachine, name: &[u8]) -> ObjectId {
    saved(vm, name, b"Ljavax/microedition/lcdui/Graphics;")
}

#[test]
fn immutable_rgb_owns_pixels_and_signed_stride_readback_preserves_argb() {
    let mut vm = prepare(b"immutableRgb");
    assert_eq!(vm.run(1_000), Some(4));
    assert_eq!(
        vm.int_array(saved(&vm, b"readback", b"[I")),
        Some(
            [
                0xff123456u32 as i32,
                0x00abcdef,
                0x00112233,
                0x80123456u32 as i32
            ]
            .as_slice()
        )
    );
    assert_eq!(vm.int_array(saved(&vm, b"source", b"[I")).unwrap()[0], 0);
    let image = vm.image(image_id(&vm, b"immutable")).unwrap();
    assert!(!image.is_mutable());
    assert_eq!(image.surface().pixels()[0], 0x00112233);
    let mut opaque = prepare(b"opaqueRgb");
    assert_eq!(opaque.run(1_000), Some(2));
    assert_eq!(
        opaque.int_array(saved(&opaque, b"readback", b"[I")),
        Some([0xff112233u32 as i32, 0xff123456u32 as i32].as_slice())
    );
}

fn expected_pixels() -> [u32; 12] {
    let mut pixels = [0xffffffff; 12];
    pixels[5] = 0xffff0000;
    pixels[6] = 0xffff0000;
    pixels[11] = 0xff000000;
    pixels
}

#[test]
fn separate_graphics_share_one_image_and_retain_independent_state_across_restore() {
    let mut source = prepare(b"mutableTarget");
    stop_in(&mut source, b"draw");
    let image = image_id(&source, b"mutable");
    let first = graphics_id(&source, b"first");
    let second = graphics_id(&source, b"second");
    assert_ne!(first, second);
    assert_eq!(source.graphics_target(first), Some(image));
    assert_eq!(source.graphics_target(second), Some(image));
    assert_eq!(image_id(&source, b"alias"), image);
    assert_eq!(source.graphics_state(first).unwrap().color(), 0xff0000);
    assert_eq!(
        source.graphics_state(first).unwrap().translation(),
        Point { x: 1, y: 1 }
    );
    assert_eq!(source.graphics_state(second).unwrap().color(), 0);
    assert_eq!(
        source.graphics_state(second).unwrap().translation(),
        Point { x: 0, y: 0 }
    );
    assert!(source
        .image(image)
        .unwrap()
        .surface()
        .pixels()
        .iter()
        .all(|pixel| *pixel == 0xffffffff));
    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let bytes = source.checkpoint().unwrap();
        assert_eq!(&bytes[8..12], &[0, 9, 0, 10]);
        let mut target = prepare(b"mutableTarget");
        let before = target.checkpoint().unwrap();
        let mut downgraded = bytes.clone();
        downgraded[8..10].copy_from_slice(&8u16.to_be_bytes());
        assert_eq!(
            target.restore_checkpoint(&downgraded),
            Err(CheckpointError::UnsupportedFormatVersion)
        );
        assert_eq!(target.checkpoint().unwrap(), before);
        target.restore_checkpoint(&bytes).unwrap();
        assert_eq!(target.checkpoint().unwrap(), bytes);
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut target = source.fork_detached();
    assert_eq!(target.run(1_000), Some(12));
    assert_eq!(
        target.image(image).unwrap().surface().pixels(),
        expected_pixels()
    );
    assert!(source
        .image(image)
        .unwrap()
        .surface()
        .pixels()
        .iter()
        .all(|pixel| *pixel == 0xffffffff));
    let mut fork = source.fork_detached();
    assert_eq!(fork.run(1_000), Some(12));
    assert_eq!(
        fork.image(image).unwrap().surface().pixels(),
        expected_pixels()
    );
    assert!(source
        .image(image)
        .unwrap()
        .surface()
        .pixels()
        .iter()
        .all(|pixel| *pixel == 0xffffffff));
}

#[test]
fn empty_reads_and_rejected_reads_preserve_output_and_caught_native_fault_restores() {
    let mut vm = prepare(b"failures");
    assert_eq!(vm.run(2_000), Some(13));
    assert_eq!(
        vm.int_array(saved(&vm, b"errors", b"[I")),
        Some([1, 1, 3, 3, 2, 2, 0, 0, 0, 1, 3, 2, 3].as_slice())
    );
    assert_eq!(
        vm.int_array(saved(&vm, b"readback", b"[I")),
        Some([9, 8].as_slice())
    );
    let mut source = prepare(b"immutableGraphics");
    stop_in(&mut source, b"caughtState");
    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let bytes = source.checkpoint().unwrap();
        let mut target = prepare(b"immutableGraphics");
        target.restore_checkpoint(&bytes).unwrap();
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut target = source.fork_detached();
    assert_eq!(target.run(1_000), Some(4));
    assert!(!target
        .image(image_id(&target, b"immutable"))
        .unwrap()
        .is_mutable());
}

#[test]
fn image_and_translation_resource_failures_preserve_the_failed_instruction() {
    for entry in [b"imageLimit".as_slice(), b"translationLimit"] {
        let mut vm = prepare(entry);
        for _ in 0..1_000 {
            let frames = vm.frames().to_vec();
            let count = vm.object_count();
            let first = vm.static_field(b"first", b"Ljavax/microedition/lcdui/Graphics;");
            let state = match first {
                Some(Value::Object(id)) => vm.graphics_state(id).cloned(),
                _ => None,
            };
            if let Step::Failed(error) = vm.step() {
                assert_eq!(
                    error,
                    if entry == b"imageLimit" {
                        ExecutionError::ImageLimitExceeded
                    } else {
                        ExecutionError::GraphicsStateLimitExceeded
                    }
                );
                assert_eq!(vm.frames(), frames);
                assert_eq!(vm.object_count(), count);
                if let Some(Value::Object(id)) = first {
                    assert_eq!(vm.graphics_state(id), state.as_ref());
                }
                assert!(vm
                    .image(image_id(&vm, b"mutable"))
                    .unwrap()
                    .surface()
                    .pixels()
                    .iter()
                    .all(|pixel| *pixel == 0xffffffff));
                break;
            }
        }
        assert!(vm.failure().is_some());
    }
}

#[test]
fn combined_maximum_array_and_image_payload_exceeds_eight_mib_and_restores() {
    let mut source = prepare(b"maximumState");
    stop_in(&mut source, b"finishBig");
    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let image = source.checkpoint().unwrap();
        assert!(image.len() > 8 * 1024 * 1024);
        assert!(image.len() < 12 * 1024 * 1024);
        let mut target = prepare(b"maximumState");
        target.restore_checkpoint(&image).unwrap();
        assert_eq!(target.checkpoint().unwrap(), image);
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut target = source.fork_detached();
    assert_eq!(target.run(1_000), Some(0xff123456u32 as i32));
    assert_eq!(
        *target
            .int_array(saved(&target, b"source", b"[I"))
            .unwrap()
            .last()
            .unwrap(),
        0xff000000u32 as i32
    );
}

fn session() -> HeadlessSession {
    HeadlessSession::new_for_class(
        CALLBACK_JAR,
        b"LcduiCallbackProof",
        &[CallbackEntry {
            receiver_class: b"LcduiCallbackProof",
            name: b"paintImage",
            descriptor: b"()V",
        }],
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap()
}
#[test]
fn image_only_independent_callback_retains_lcdui_profile_without_array_bytecode() {
    let mut source = session();
    assert_eq!(source.run(1_000), SchedulerRunStop::Complete);
    let receiver = source.scheduler().launch_receiver().unwrap();
    let context = source
        .spawn_callback(receiver, b"paintImage", None)
        .unwrap();
    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let bytes = source.checkpoint().unwrap();
        assert_eq!(&bytes[62..66], &[0, 9, 0, 21]);
        let mut target = session();
        target.pause();
        target.set_speed_percent(200).unwrap();
        target.restore_checkpoint(&bytes).unwrap();
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut target = {
        let mut vm = source;
        vm.pause();
        vm.set_speed_percent(200).unwrap();
        vm
    };
    assert!(target.scheduler().thread_frames(context).is_some());
    assert_eq!(target.drive(10, 1_000), Ok(SchedulerRunStop::Paused));
    target.resume();
    assert_eq!(target.run(1_000), SchedulerRunStop::Complete);
    let target_receiver = target.scheduler().launch_receiver().unwrap();
    let image = target
        .scheduler()
        .instance_object_field(
            target_receiver,
            b"image",
            b"Ljavax/microedition/lcdui/Image;",
        )
        .expect("missing image");
    assert_eq!(
        target.scheduler().image(image).unwrap().surface().pixels(),
        [0xff123456; 4]
    );
}
#[test]
fn midlet_hook_and_notification_restore_with_image_and_graphics_identities() {
    let open = || {
        MidletRuntime::new(
            MIDLET_JAR,
            b"LcduiMidletProof",
            Surface::new(1, 1, 0).unwrap(),
        )
        .unwrap()
    };
    let mut source = open();
    assert_eq!(source.run(1_000), Ok(SchedulerRunStop::Complete));
    source.request_start().unwrap();
    #[cfg(feature = "legacy-checkpoint")]
    let mut target = {
        let bytes = source.checkpoint().unwrap();
        let mut target = open();
        target.restore_checkpoint(&bytes).unwrap();
        target
    };
    #[cfg(not(feature = "legacy-checkpoint"))]
    let mut target = source;
    assert_eq!(target.run(1_000), Ok(SchedulerRunStop::Complete));
    assert_eq!(target.state(), Some(MidletState::Paused));
    let scheduler = target.session().scheduler();
    let receiver = scheduler.launch_receiver().unwrap();
    let image = scheduler
        .instance_object_field(receiver, b"image", b"Ljavax/microedition/lcdui/Image;")
        .expect("missing image");
    assert_eq!(
        scheduler.image(image).unwrap().surface().pixels(),
        [0xff123456; 4]
    );
    #[cfg(feature = "legacy-checkpoint")]
    {
        source
            .restore_checkpoint(&target.checkpoint().unwrap())
            .unwrap();
        assert_eq!(source.state(), Some(MidletState::Paused));
    }
}
