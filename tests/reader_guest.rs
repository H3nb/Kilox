// SPDX-License-Identifier: GPL-3.0-only
use kilox::execution::{IntMachine, IntProgram, Step};

use std::{fs, process::Command, time::SystemTime};

const CHECKPOINT_ENV: &str = "KILOX_READER_CHECKPOINT";

fn machine() -> IntMachine {
    let jar = include_bytes!("fixtures/reader-45_3.jar");
    let program =
        IntProgram::prepare_class_bundle_from_jar(jar, b"ReaderProof", b"run", b"()I").unwrap();
    IntMachine::new(program)
}

#[test]
fn guest_reader_overloads_dispatch_to_subclass_with_the_correct_lock() {
    assert_eq!(machine().run(10_000), Some(1));
}

#[test]
fn checkpoint_inside_inherited_read_resumes_in_a_new_process() {
    if let Some(path) = std::env::var_os(CHECKPOINT_ENV) {
        let checkpoint = fs::read(path).unwrap();
        let mut restored = machine();
        restored.restore_checkpoint(&checkpoint).unwrap();
        assert_eq!(restored.checkpoint().unwrap(), checkpoint);
        assert_eq!(restored.run(10_000), Some(1));
        return;
    }

    let mut vm = machine();
    for _ in 0..1_000 {
        assert!(matches!(vm.step(), Step::Advanced { .. }));
        if vm.frame_owner_name(1) == Some(b"java/io/Reader")
            && vm.frame_method_signature(1) == Some((b"read", b"()I"))
            && vm.frame_owner_name(2) == Some(b"FixtureReader")
        {
            let time = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path =
                std::env::temp_dir().join(format!("kilox-reader-{}-{time}", std::process::id()));
            fs::write(&path, vm.checkpoint().unwrap()).unwrap();
            let result = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "checkpoint_inside_inherited_read_resumes_in_a_new_process",
                ])
                .env(CHECKPOINT_ENV, &path)
                .output();
            fs::remove_file(path).unwrap();
            let result = result.unwrap();
            assert!(
                result.status.success(),
                "{} {}",
                String::from_utf8_lossy(&result.stdout),
                String::from_utf8_lossy(&result.stderr),
            );
            return;
        }
    }
    panic!("did not reach the guest override from Reader.read()");
}
