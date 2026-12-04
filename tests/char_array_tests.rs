// SPDX-License-Identifier: GPL-3.0-only
#[cfg(feature = "legacy-checkpoint")]
use kilox::execution::CheckpointError;
use kilox::{
    execution::{IntMachine, IntProgram, SchedulerRunStop, SchedulerStep, Step, Value},
    session::HeadlessSession,
    surface::Surface,
};

const JAR: &[u8] = include_bytes!("fixtures/cldc-char-array-45_3.jar");
const CLASS: &[u8] = b"CharArrayProof";
const COPIED: &[u16] = &[0, 65535, 55296, 57343];
const RETAINED: &[u16] = &[0, 4660, 55296, 57343];

fn machine(entry: &[u8]) -> IntMachine {
    IntMachine::new(IntProgram::prepare_class_bundle_from_jar(JAR, CLASS, entry, b"()I").unwrap())
}

fn array<'a>(vm: &'a IntMachine, name: &[u8]) -> &'a [u16] {
    let Some(Value::Object(id)) = vm.static_field(name, b"[C") else {
        panic!("missing char array: {name:?}")
    };
    vm.char_array(id).unwrap()
}

fn entry(phase: &str) -> &'static [u8] {
    match phase {
        "copy" => b"aliasAndCopy",
        "collected" => b"payloadPressure",
        _ => panic!("unknown char phase"),
    }
}

fn expected(phase: &str) -> i32 {
    match phase {
        "copy" => 295473,
        "collected" => 1048579,
        _ => panic!("unknown char phase"),
    }
}

#[test]
fn original_char_helpers_preserve_unsigned_units_aliases_and_copy_rules() {
    let mut vm = machine(b"aliasAndCopy");
    assert_eq!(vm.run(3_000), Some(295473));
    assert_eq!(array(&vm, b"retained"), RETAINED);
    assert_eq!(array(&vm, b"copied"), COPIED);
    assert_ne!(
        vm.static_field(b"retained", b"[C"),
        vm.static_field(b"copied", b"[C")
    );
    for entry in [b"overlappingCopy".as_slice(), b"copyFailuresAreAtomic"] {
        assert_eq!(machine(entry).run(3_000), Some(42));
    }
    for (entry, exception) in [
        (b"nullCharLoad".as_slice(), "java.lang.NullPointerException"),
        (b"nullCharStore", "java.lang.NullPointerException"),
        (
            b"negativeCharLoad",
            "java.lang.ArrayIndexOutOfBoundsException",
        ),
        (
            b"upperCharStore",
            "java.lang.ArrayIndexOutOfBoundsException",
        ),
    ] {
        let mut vm = machine(entry);
        assert_eq!(vm.run(500), None);
        assert_eq!(vm.failure(), None);
        assert_eq!(
            vm.exception_class_name(vm.uncaught_exception().unwrap()),
            Some(exception)
        );
    }
}

fn suspended_core(phase: &str) -> IntMachine {
    let mut vm = machine(entry(phase));
    for _ in 0..3_000 {
        if phase == "copy"
            && vm.frames().len() == 2
            && vm.frame_method_signature(1) == Some((b"writeAt".as_slice(), b"([CII)V".as_slice()))
            && vm
                .static_field(b"copied", b"[C")
                .is_some_and(|value| matches!(value, Value::Object(_)))
        {
            assert_eq!(array(&vm, b"retained"), COPIED);
            assert_eq!(array(&vm, b"copied"), COPIED);
            return vm;
        }
        match vm.step() {
            Step::Advanced { .. } => {}
            Step::GarbageCollected { objects } if phase == "collected" => {
                assert_eq!(objects, 1);
                assert_eq!(vm.object_count(), 1);
                return vm;
            }
            step => panic!("unexpected char suspension: {step:?}"),
        }
    }
    panic!("char fixture did not reach its suspension");
}

fn finish_core(vm: &mut IntMachine, phase: &str, mut at_return: impl FnMut(&IntMachine)) {
    for _ in 0..3_000 {
        if vm.frames().len() == 1 && vm.operand_stack() == [Value::Int(expected(phase))] {
            at_return(vm);
            assert_eq!(vm.step(), Step::Returned(expected(phase)));
            if phase == "copy" {
                assert_eq!(array(vm, b"retained"), RETAINED);
                assert_eq!(array(vm, b"copied"), COPIED);
            } else {
                assert_eq!(array(vm, b"retained").len(), 1048576);
                assert_eq!(array(vm, b"retained")[0], 3);
                assert!(array(vm, b"retained")[1..].iter().all(|unit| *unit == 0));
                assert_eq!(
                    vm.static_field(b"retained", b"[C"),
                    vm.static_field(b"copied", b"[C")
                );
            }
            return;
        }
        assert!(matches!(
            vm.step(),
            Step::Advanced { .. } | Step::GarbageCollected { .. }
        ));
    }
    panic!("char continuation did not reach its return");
}

#[test]
fn char_arrays_continue_through_nested_calls_and_collection() {
    for phase in ["copy", "collected"] {
        let source = suspended_core(phase);
        finish_core(&mut source.fork_detached(), phase, |_| {});
    }
}

#[cfg(feature = "legacy-checkpoint")]
fn finish_core_image(vm: &mut IntMachine, phase: &str) -> Vec<u8> {
    let mut image = Vec::new();
    finish_core(vm, phase, |vm| image = vm.checkpoint().unwrap());
    image
}

#[cfg(feature = "legacy-checkpoint")]
fn rechecksum_core(image: &mut [u8]) {
    let mut crc = !0u32;
    for byte in image[..16].iter().chain(&image[20..]) {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    image[16..20].copy_from_slice(&(!crc).to_be_bytes());
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn char_checkpoint_profiles_preserve_frames_and_reject_downgrades_atomically() {
    for phase in ["copy", "collected"] {
        let mut source = suspended_core(phase);
        let image = source.checkpoint().unwrap();
        assert_eq!(
            &image[8..12],
            if phase == "copy" {
                &[0, 8, 0, 15]
            } else {
                &[0, 11, 0, 15]
            }
        );
        let mut target = machine(entry(phase));
        let before = target.checkpoint().unwrap();
        let mut downgrade = image.clone();
        downgrade[10..12].copy_from_slice(&14u16.to_be_bytes());
        assert_eq!(
            target.restore_checkpoint(&downgrade),
            Err(CheckpointError::UnsupportedRuntimeVersion)
        );
        assert_eq!(target.checkpoint().unwrap(), before);
        if phase == "copy" {
            let mut record = vec![0, 1, 0, 24, 1, 0, 0, 0, 4];
            for unit in COPIED {
                record.extend_from_slice(&unit.to_be_bytes());
            }
            record.push(0);
            let positions: Vec<_> = image
                .windows(record.len())
                .enumerate()
                .filter_map(|(at, bytes)| (bytes == record).then_some(at))
                .collect();
            assert_eq!(positions.len(), 1, "known big-endian first char record");
            let mut oversized = image.clone();
            oversized[positions[0] + 5..positions[0] + 9]
                .copy_from_slice(&(2_097_152u32 + 1).to_be_bytes());
            rechecksum_core(&mut oversized);
            assert_eq!(
                target.restore_checkpoint(&oversized),
                Err(CheckpointError::InputTooLarge)
            );
            assert_eq!(target.checkpoint().unwrap(), before);
        }
        target.restore_checkpoint(&image).unwrap();
        #[cfg(feature = "legacy-checkpoint")]
        assert_eq!(target.checkpoint().unwrap(), image);
        assert_eq!(
            finish_core_image(&mut source, phase),
            finish_core_image(&mut target, phase)
        );
    }
}

fn session(phase: &str) -> HeadlessSession {
    HeadlessSession::new(
        JAR,
        &[
            (CLASS, entry(phase), b"()I"),
            (CLASS, b"nullCharLoad", b"()I"),
        ],
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap()
}

fn suspended_session(phase: &str) -> HeadlessSession {
    let mut vm = session(phase);
    for _ in 0..3_000 {
        let scheduler = vm.scheduler();
        if phase == "copy"
            && scheduler.thread_frames(1).unwrap().len() == 2
            && scheduler.thread_frame_method_signature(1, 1)
                == Some((b"writeAt".as_slice(), b"([CII)V".as_slice()))
            && scheduler.static_object_field(b"copied", b"[C").is_some()
        {
            return vm;
        }
        match vm.step() {
            SchedulerStep::GarbageCollected { objects } if phase == "collected" => {
                assert_eq!(objects, 1);
                return vm;
            }
            SchedulerStep::Advanced { .. } | SchedulerStep::Uncaught { .. } => {}
            step => panic!("unexpected session suspension: {step:?}"),
        }
    }
    panic!("session did not reach its char suspension");
}

#[test]
fn scheduler_char_arrays_survive_pause_pacing_and_post_collection_restore() {
    for phase in ["copy", "collected"] {
        let mut source = suspended_session(phase);
        #[cfg(feature = "legacy-checkpoint")]
        let mut target = {
            let image = source.checkpoint().unwrap();
            assert_eq!(
                &image[62..66],
                if phase == "copy" {
                    &[0, 8, 0, 26]
                } else {
                    &[0, 11, 0, 26]
                }
            );
            let mut target = session(phase);
            target.pause();
            target.set_speed_percent(200).unwrap();
            target.restore_checkpoint(&image).unwrap();
            target
        };
        #[cfg(not(feature = "legacy-checkpoint"))]
        let mut target = {
            let mut vm = suspended_session(phase);
            vm.pause();
            vm.set_speed_percent(200).unwrap();
            vm
        };
        assert_eq!(target.drive(100, 3_000), Ok(SchedulerRunStop::Paused));
        #[cfg(feature = "legacy-checkpoint")]
        assert_eq!(target.checkpoint().unwrap(), source.checkpoint().unwrap());
        target.resume();
        assert_eq!(source.drive(10, 3_000), Ok(SchedulerRunStop::Complete));
        assert_eq!(target.drive(5, 3_000), Ok(SchedulerRunStop::Complete));
        #[cfg(feature = "legacy-checkpoint")]
        assert_eq!(target.checkpoint().unwrap(), source.checkpoint().unwrap());
    }
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn char_checkpoint_process_probe() {
    let Ok(mode) = std::env::var("J2ME_CHAR_PROCESS_MODE") else {
        return;
    };
    let phase = std::env::var("J2ME_CHAR_PROCESS_PHASE").unwrap();
    let engine = std::env::var("J2ME_CHAR_PROCESS_ENGINE").unwrap();
    let path = std::path::PathBuf::from(std::env::var_os("J2ME_CHAR_PROCESS_IMAGE").unwrap());
    let mut core = None;
    let mut headless = None;
    let image = if mode == "produce" {
        let image = if engine == "core" {
            core = Some(suspended_core(&phase));
            core.as_ref().unwrap().checkpoint().unwrap()
        } else {
            headless = Some(suspended_session(&phase));
            headless.as_ref().unwrap().checkpoint().unwrap()
        };
        std::fs::write(&path, &image).unwrap();
        std::fs::write(path.with_extension("pid"), std::process::id().to_string()).unwrap();
        image
    } else {
        assert_eq!(mode, "restore");
        assert_ne!(
            std::fs::read_to_string(path.with_extension("pid")).unwrap(),
            std::process::id().to_string()
        );
        let image = std::fs::read(&path).unwrap();
        if engine == "core" {
            let mut vm = machine(entry(&phase));
            vm.restore_checkpoint(&image).unwrap();
            core = Some(vm);
        } else {
            let mut vm = session(&phase);
            vm.restore_checkpoint(&image).unwrap();
            headless = Some(vm);
        }
        image
    };
    let final_image = if let Some(mut vm) = core {
        assert_eq!(vm.checkpoint().unwrap(), image);
        finish_core_image(&mut vm, &phase)
    } else {
        let mut vm = headless.unwrap();
        assert_eq!(vm.checkpoint().unwrap(), image);
        assert_eq!(vm.run(3_000), SchedulerRunStop::Complete);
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
fn core_and_scheduler_char_checkpoints_restore_in_fresh_processes() {
    let directory = std::env::temp_dir().join(format!(
        "j2me-char-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&directory).unwrap();
    for engine in ["core", "scheduler"] {
        for phase in ["copy", "collected"] {
            let image = directory.join(format!("{engine}-{phase}"));
            for mode in ["produce", "restore"] {
                let output = std::process::Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", "char_checkpoint_process_probe", "--nocapture"])
                    .env("J2ME_CHAR_PROCESS_MODE", mode)
                    .env("J2ME_CHAR_PROCESS_ENGINE", engine)
                    .env("J2ME_CHAR_PROCESS_PHASE", phase)
                    .env("J2ME_CHAR_PROCESS_IMAGE", &image)
                    .output()
                    .unwrap();
                assert!(
                    output.status.success(),
                    "{engine} {phase} {mode}: {} {}",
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
    }
    std::fs::remove_dir(directory).unwrap();
}
