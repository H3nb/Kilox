// SPDX-License-Identifier: GPL-3.0-only
use kilox::execution::{IntMachine, IntProgram, Step, Value};
#[cfg(feature = "legacy-checkpoint")]
use std::{fs, path::PathBuf, process::Command, time::SystemTime};

const JAR: &[u8] = include_bytes!("fixtures/image-region-factory-45_3.jar");
#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_IMAGE_REGION_CHECKPOINT";

fn prepare(entry: &[u8]) -> IntMachine {
    IntMachine::new(
        IntProgram::prepare_class_bundle_from_jar(JAR, b"ImageRegionFactoryProof", entry, b"()I")
            .unwrap(),
    )
}

fn image(vm: &IntMachine, field: &[u8]) -> kilox::execution::ObjectId {
    let Some(Value::Object(id)) = vm.static_field(field, b"Ljavax/microedition/lcdui/Image;")
    else {
        panic!("missing image field {field:?}");
    };
    id
}

#[test]
fn factory_crops_and_applies_each_transform_to_exact_argb_pixels() {
    let mut vm = prepare(b"transforms");
    assert_eq!(vm.run(10_000), Some(42));
    let Some(Value::Object(results)) = vm.static_field(b"results", b"[I") else {
        panic!("results");
    };
    let actual = vm.int_array(results).unwrap();
    let expected_pixels: [[u32; 6]; 8] = [
        [
            0x00112233, 0x40123456, 0x8013579b, 0xff2468ac, 0xc03579bd, 0x7fabcdef,
        ],
        [
            0xff2468ac, 0xc03579bd, 0x7fabcdef, 0x00112233, 0x40123456, 0x8013579b,
        ],
        [
            0x8013579b, 0x40123456, 0x00112233, 0x7fabcdef, 0xc03579bd, 0xff2468ac,
        ],
        [
            0x7fabcdef, 0xc03579bd, 0xff2468ac, 0x8013579b, 0x40123456, 0x00112233,
        ],
        [
            0x00112233, 0xff2468ac, 0x40123456, 0xc03579bd, 0x8013579b, 0x7fabcdef,
        ],
        [
            0xff2468ac, 0x00112233, 0xc03579bd, 0x40123456, 0x7fabcdef, 0x8013579b,
        ],
        [
            0x8013579b, 0x7fabcdef, 0x40123456, 0xc03579bd, 0x00112233, 0xff2468ac,
        ],
        [
            0x7fabcdef, 0x8013579b, 0xc03579bd, 0x40123456, 0xff2468ac, 0x00112233,
        ],
    ];
    for (transform, expected) in expected_pixels.iter().enumerate() {
        let offset = transform * 8;
        let dimensions = if matches!(transform, 4..=7) {
            [2, 3]
        } else {
            [3, 2]
        };
        assert_eq!(&actual[offset..offset + 2], &dimensions);
        let expected = expected.map(|pixel| pixel as i32);
        assert_eq!(&actual[offset + 2..offset + 8], &expected);
    }
}

#[test]
fn mutable_source_is_copied_into_a_distinct_immutable_snapshot() {
    let mut vm = prepare(b"snapshotMutableSource");
    assert_eq!(vm.run(10_000), Some(42));
    let source = image(&vm, b"mutableSource");
    let copy = image(&vm, b"copy");
    assert_ne!(source, copy);
    assert!(vm.image(source).unwrap().is_mutable());
    assert!(!vm.image(copy).unwrap().is_mutable());
    assert_eq!(
        vm.image(source).unwrap().surface().pixels(),
        &[0xff445566; 4]
    );
    assert_eq!(vm.image(copy).unwrap().surface().pixels(), &[0xff112233; 4]);
}

#[test]
fn invalid_arguments_raise_the_declared_guest_exceptions_without_replacing_target() {
    let mut vm = prepare(b"invalidArguments");
    assert_eq!(vm.run(10_000), Some(6));
    assert_eq!(image(&vm, b"copy"), image(&vm, b"source"));
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn image_region_restore_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let checkpoint = fs::read(path).unwrap();
    let mut restored = prepare(b"allocationPressure");
    restored.restore_checkpoint(&checkpoint).unwrap();
    assert_eq!(restored.checkpoint().unwrap(), checkpoint);
    assert_flipped_copy(restored);
}

fn assert_flipped_copy(mut restored: IntMachine) {
    assert_eq!(restored.run(100), Some(512));
    let source = image(&restored, b"source");
    let copy = image(&restored, b"copy");
    assert_ne!(source, copy);
    let source = restored.image(source).unwrap();
    let copy = restored.image(copy).unwrap();
    assert!(!copy.is_mutable());
    let source_pixels = source.surface().pixels();
    let copy_pixels = copy.surface().pixels();
    assert_eq!(source_pixels.first(), Some(&0x80445566));
    assert_eq!(source_pixels.last(), Some(&0xff112233));
    assert_eq!(source.surface().dimensions(), (512, 512));
    assert_eq!(copy.surface().dimensions(), (512, 512));
    assert!(source_pixels
        .as_chunks::<512>()
        .0
        .iter()
        .zip(copy_pixels.as_chunks::<512>().0)
        .all(|(source_row, copy_row)| source_row.iter().rev().eq(copy_row)));
}

#[test]
fn pending_factory_arguments_survive_collection() {
    let mut source = prepare(b"allocationPressure");
    let mut checked_completion = false;
    for _ in 0..10_000 {
        let before = source.frames().to_vec();
        match source.step() {
            Step::Advanced { .. } => {}
            Step::GarbageCollected { objects } => {
                assert!(objects > 0);
                assert_eq!(source.frames(), before);
                #[cfg(feature = "legacy-checkpoint")]
                {
                    let checkpoint = source.checkpoint().unwrap();
                    let nanos = SystemTime::now()
                        .duration_since(SystemTime::UNIX_EPOCH)
                        .unwrap()
                        .as_nanos();
                    let path = std::env::temp_dir()
                        .join(format!("kilox-image-region-{}-{nanos}", std::process::id()));
                    fs::write(&path, checkpoint).unwrap();
                    let worker = Command::new(std::env::current_exe().unwrap())
                        .args(["--exact", "image_region_restore_worker", "--nocapture"])
                        .env(TRANSFER, &path)
                        .output();
                    fs::remove_file(&path).unwrap();
                    let worker = worker.unwrap();
                    assert!(
                        worker.status.success(),
                        "{} {}",
                        String::from_utf8_lossy(&worker.stdout),
                        String::from_utf8_lossy(&worker.stderr)
                    );
                }
                assert_flipped_copy(source.fork_detached());
                checked_completion = true;
            }
            Step::Returned(value) => {
                assert_eq!(value, 512);
                assert!(checked_completion);
                return;
            }
            Step::Failed(error) => panic!("image allocation failed: {error:?}"),
            step => panic!("image allocation stopped unexpectedly: {step:?}"),
        }
    }
    assert!(checked_completion);
    panic!("image allocation did not finish");
}
