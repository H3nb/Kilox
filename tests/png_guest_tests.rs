// SPDX-License-Identifier: GPL-3.0-only
use kilox::execution::{
    ExecutionError, IntMachine, IntProgram, ObjectId, SchedulerRunStop, SchedulerStep, Step, Value,
};
use kilox::session::{CallbackEntry, HeadlessSession};
use kilox::surface::Surface;

const JAR: &[u8] = include_bytes!("fixtures/png-guest-45_3.jar");
const CLASS: &[u8] = b"PngImageProof";
const CALLBACK: &[u8] = b"PngCallbackProof";
const ALPHA: &[u8] = include_bytes!("fixtures/png/rgba16-alpha-categories.png");
const PIXELS: [u32; 5] = [0x00ff0000, 0x01ff0000, 0x80ff0000, 0xfeff0000, 0xffff0000];

fn machine(entry: &[u8]) -> IntMachine {
    IntMachine::new(IntProgram::prepare_class_bundle_from_jar(JAR, CLASS, entry, b"()I").unwrap())
}

fn object(vm: &IntMachine, name: &[u8], descriptor: &[u8]) -> ObjectId {
    let Some(Value::Object(id)) = vm.static_field(name, descriptor) else {
        panic!("missing object")
    };
    id
}

fn check_image(vm: &IntMachine) {
    let id = object(vm, b"image", b"Ljavax/microedition/lcdui/Image;");
    assert_eq!(
        id,
        object(vm, b"alias", b"Ljavax/microedition/lcdui/Image;")
    );
    let image = vm.image(id).unwrap();
    assert!(!image.is_mutable());
    assert_eq!(image.surface().dimensions(), (5, 1));
    assert_eq!(image.surface().pixels(), &PIXELS);
    assert_eq!(
        vm.int_array(object(vm, b"pixels", b"[I")).unwrap(),
        PIXELS.map(|p| p as i32)
    );
}

#[test]
fn whole_exact_end_padded_and_packed_ranges_own_immutable_pixels() {
    for entry in [b"whole".as_slice(), b"exactEnd", b"padded", b"packed"] {
        let mut vm = machine(entry);
        assert_eq!(vm.run(10_000), Some(5));
        check_image(&vm);
        let source = vm.byte_array(object(&vm, b"source", b"[B")).unwrap();
        if entry == b"whole" {
            assert_eq!(source[0], 0);
            assert_eq!(
                &source[1..],
                ALPHA[1..].iter().map(|b| *b as i8).collect::<Vec<_>>()
            );
        } else {
            assert_eq!(&source[..2], &[12, 34]);
            assert_eq!(
                &source[2..2 + ALPHA.len()],
                ALPHA.iter().map(|b| *b as i8).collect::<Vec<_>>()
            );
            assert!(source[2 + ALPHA.len()..].iter().all(|b| *b == 0));
        }
    }
    let mut vm = machine(b"composite");
    assert_eq!(vm.run(10_000), Some(4));
    assert_eq!(
        vm.int_array(object(&vm, b"pixels", b"[I")).unwrap(),
        [
            0xff0000ffu32,
            0xff0100fe,
            0xff80007f,
            0xfffe0001,
            0xffff0000
        ]
        .map(|p| p as i32)
    );
}

#[test]
fn null_range_and_decode_faults_preserve_the_previous_image_and_input() {
    let mut vm = machine(b"errors");
    assert_eq!(vm.run(20_000), Some(5));
    check_image(&vm);
    assert_eq!(
        vm.int_array(object(&vm, b"errors", b"[I")),
        Some([1, 2, 2, 2, 2, 2, 2, 2, 2, 3, 3, 3].as_slice())
    );
    let mut expected = ALPHA.iter().map(|b| *b as i8).collect::<Vec<_>>();
    expected[50] ^= 1;
    assert_eq!(
        vm.byte_array(object(&vm, b"source", b"[B")),
        Some(expected.as_slice())
    );
}

#[test]
fn pixel_pressure_collects_before_factory_without_losing_the_byte_source() {
    let mut vm = machine(b"pressure");
    let mut collections = 0;
    for _ in 0..20_000 {
        let frames = vm.frames().to_vec();
        let pc = vm.pc();
        match vm.step() {
            Step::GarbageCollected { objects } => {
                assert!(objects > 0);
                assert_eq!(vm.frames(), frames);
                assert_eq!(vm.pc(), pc);
                assert!(vm.object_count() < 64);
                #[cfg(feature = "legacy-checkpoint")]
                let mut restored = {
                    let checkpoint = vm.checkpoint().unwrap();
                    let mut restored = machine(b"pressure");
                    restored.restore_checkpoint(&checkpoint).unwrap();
                    restored
                };
                #[cfg(not(feature = "legacy-checkpoint"))]
                let mut restored = vm.fork_detached();
                assert_eq!(restored.run(20_000), Some(1536));
                collections += 1;
            }
            Step::Advanced { .. } => {}
            Step::Returned(value) => {
                assert_eq!(value, 1536);
                break;
            }
            other => panic!("factory failed: {other:?}"),
        }
    }
    assert!(collections > 0);
    assert_eq!(vm.run(1), Some(1536));
    let image = vm
        .image(object(&vm, b"image", b"Ljavax/microedition/lcdui/Image;"))
        .unwrap();
    assert_eq!(image.surface().dimensions(), (512, 1024));
    assert!(image.surface().pixels().iter().all(|p| *p == 0xff000000));
}

#[test]
fn image_resource_failures_do_not_commit_or_advance_the_factory() {
    for entry in [b"headerLimit".as_slice(), b"liveLimit"] {
        let mut vm = machine(entry);
        let mut failed = false;
        for _ in 0..20_000 {
            let frames = vm.frames().to_vec();
            let count = vm.object_count();
            match vm.step() {
                Step::Failed(reason) => {
                    assert_eq!(reason, ExecutionError::ImageLimitExceeded);
                    assert_eq!(vm.frames(), frames);
                    assert_eq!(vm.object_count(), count);
                    failed = true;
                    break;
                }
                Step::Advanced { .. } | Step::GarbageCollected { .. } => {}
                other => panic!("unexpected resource outcome: {other:?}"),
            }
        }
        assert!(failed);
        if entry == b"headerLimit" {
            assert_eq!(
                vm.static_field(b"image", b"Ljavax/microedition/lcdui/Image;"),
                Some(Value::Null)
            );
        } else {
            assert_eq!(
                vm.static_field(b"image", b"Ljavax/microedition/lcdui/Image;"),
                vm.static_field(b"alias", b"Ljavax/microedition/lcdui/Image;")
            );
            for name in [b"image".as_slice(), b"target"] {
                assert_eq!(
                    vm.image(object(&vm, name, b"Ljavax/microedition/lcdui/Image;"))
                        .unwrap()
                        .surface()
                        .dimensions(),
                    (512, 1024)
                );
            }
        }
    }
}

fn session() -> HeadlessSession {
    HeadlessSession::new_for_class(
        JAR,
        CALLBACK,
        &[
            CallbackEntry {
                receiver_class: CALLBACK,
                name: b"load",
                descriptor: b"()V",
            },
            CallbackEntry {
                receiver_class: CALLBACK,
                name: b"pressure",
                descriptor: b"()V",
            },
        ],
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap()
}

fn check_session(vm: &HeadlessSession) {
    let scheduler = vm.scheduler();
    let receiver = scheduler.launch_receiver().unwrap();
    let image = scheduler
        .instance_object_field(receiver, b"image", b"Ljavax/microedition/lcdui/Image;")
        .unwrap();
    assert_eq!(
        Some(image),
        scheduler.instance_object_field(receiver, b"alias", b"Ljavax/microedition/lcdui/Image;")
    );
    assert_eq!(scheduler.image(image).unwrap().surface().pixels(), &PIXELS);
    let pixels = scheduler
        .instance_object_field(receiver, b"pixels", b"[I")
        .unwrap();
    assert_eq!(
        scheduler.int_array(pixels).unwrap(),
        PIXELS.map(|p| p as i32)
    );
}

#[test]
fn callback_gc_preserves_quantum_frames_and_virtual_time() {
    let mut vm = session();
    assert_eq!(vm.run(1_000), SchedulerRunStop::Complete);
    let receiver = vm.scheduler().launch_receiver().unwrap();
    let thread = vm.spawn_callback(receiver, b"pressure", None).unwrap();
    let mut collections = 0;
    for _ in 0..20_000 {
        let frames = vm.scheduler().thread_frames(thread).unwrap().to_vec();
        let quantum = vm.scheduler().remaining_quantum();
        let time = vm.timeline().now_nanos();
        match vm.step() {
            SchedulerStep::GarbageCollected { objects } => {
                assert!(objects > 0);
                assert_eq!(vm.scheduler().thread_frames(thread).unwrap(), frames);
                assert_eq!(vm.scheduler().remaining_quantum(), quantum);
                assert_eq!(vm.timeline().now_nanos(), time);
                #[cfg(feature = "legacy-checkpoint")]
                {
                    let image = vm.checkpoint().unwrap();
                    let mut restored = session();
                    restored.restore_checkpoint(&image).unwrap();
                    assert_eq!(restored.run(20_000), SchedulerRunStop::Complete);
                }
                collections += 1;
            }
            SchedulerStep::Quiescent => break,
            SchedulerStep::ExecutionFailed(reason) => panic!("callback failed: {reason:?}"),
            _ => {}
        }
    }
    assert!(collections > 0);
    assert_eq!(vm.run(1), SchedulerRunStop::Complete);
    let receiver = vm.scheduler().launch_receiver().unwrap();
    let image = vm
        .scheduler()
        .instance_object_field(receiver, b"image", b"Ljavax/microedition/lcdui/Image;")
        .unwrap();
    assert!(vm
        .scheduler()
        .image(image)
        .unwrap()
        .surface()
        .pixels()
        .iter()
        .all(|p| *p == 0xff000000));
}

fn stop_core(vm: &mut IntMachine, name: &[u8], pc: Option<usize>) {
    for _ in 0..20_000 {
        if vm
            .frame_method_signature(vm.frames().len() - 1)
            .is_some_and(|(n, _)| n == name)
            && pc.is_none_or(|pc| vm.pc() == pc)
        {
            return;
        }
        assert!(matches!(vm.step(), Step::Advanced { .. }));
    }
    panic!("did not reach factory boundary");
}

#[test]
fn png_factory_continues_before_and_after_decode() {
    for (entry, method, pc) in [
        (b"whole".as_slice(), b"decode".as_slice(), Some(3)),
        (b"whole", b"finish", None),
        (b"errors", b"finish", None),
    ] {
        let mut vm = machine(entry);
        stop_core(&mut vm, method, pc);
        stop_core(&mut vm, b"end", None);
        assert_eq!(vm.run(20_000), Some(5));
        check_image(&vm);
    }
    for finish_before_probe in [false, true] {
        let mut vm = session();
        assert_eq!(vm.run(1_000), SchedulerRunStop::Complete);
        let receiver = vm.scheduler().launch_receiver().unwrap();
        vm.spawn_callback(receiver, b"load", None).unwrap();
        if finish_before_probe {
            assert_eq!(vm.run(10_000), SchedulerRunStop::Complete);
        }
        assert_eq!(vm.run(10_000), SchedulerRunStop::Complete);
        check_session(&vm);
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn png_process_probe() {
    let Ok(mode) = std::env::var("J2ME_PNG_MODE") else {
        return;
    };
    let scope = std::env::var("J2ME_PNG_SCOPE").unwrap();
    let path = std::path::PathBuf::from(std::env::var_os("J2ME_PNG_IMAGE").unwrap());
    if mode == "produce" {
        std::fs::write(path.with_extension("pid"), std::process::id().to_string()).unwrap();
    } else {
        assert_ne!(
            std::fs::read_to_string(path.with_extension("pid")).unwrap(),
            std::process::id().to_string()
        );
    }
    let final_image = if scope.starts_with("core") {
        let mut vm = machine(if scope == "core-fault" {
            b"errors"
        } else {
            b"whole"
        });
        if mode == "produce" {
            if scope == "core-before" {
                stop_core(&mut vm, b"decode", Some(3));
            } else {
                stop_core(&mut vm, b"finish", None);
            }
            std::fs::write(&path, vm.checkpoint().unwrap()).unwrap();
        } else {
            vm.restore_checkpoint(&std::fs::read(&path).unwrap())
                .unwrap();
        }
        stop_core(&mut vm, b"end", None);
        let final_image = vm.checkpoint().unwrap();
        assert_eq!(vm.run(20_000), Some(5));
        check_image(&vm);
        final_image
    } else {
        let mut vm = session();
        if mode == "produce" {
            assert_eq!(vm.run(1_000), SchedulerRunStop::Complete);
            let receiver = vm.scheduler().launch_receiver().unwrap();
            vm.spawn_callback(receiver, b"load", None).unwrap();
            if scope == "session-after" {
                assert_eq!(vm.run(10_000), SchedulerRunStop::Complete);
            }
            std::fs::write(&path, vm.checkpoint().unwrap()).unwrap();
        } else {
            vm.restore_checkpoint(&std::fs::read(&path).unwrap())
                .unwrap();
        }
        assert_eq!(vm.run(10_000), SchedulerRunStop::Complete);
        check_session(&vm);
        vm.checkpoint().unwrap()
    };
    if mode == "produce" {
        std::fs::write(path.with_extension("expected"), final_image).unwrap();
    } else {
        assert_eq!(
            final_image,
            std::fs::read(path.with_extension("expected")).unwrap()
        );
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn png_factory_and_native_faults_restore_in_separate_processes() {
    let directory = std::env::temp_dir().join(format!(
        "j2me-png-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&directory).unwrap();
    for scope in [
        "core-before",
        "core-after",
        "core-fault",
        "session-before",
        "session-after",
    ] {
        let image = directory.join(scope);
        for mode in ["produce", "restore"] {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "png_process_probe", "--nocapture"])
                .env("J2ME_PNG_MODE", mode)
                .env("J2ME_PNG_SCOPE", scope)
                .env("J2ME_PNG_IMAGE", &image)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{scope}/{mode}: {} {}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
        for path in [
            image.with_extension("expected"),
            image.with_extension("pid"),
            image,
        ] {
            std::fs::remove_file(path).unwrap();
        }
    }
    std::fs::remove_dir(directory).unwrap();
}
