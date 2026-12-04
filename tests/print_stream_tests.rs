// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{SchedulerRunStop, Value},
    session::{MidletRuntime, MidletState},
    surface::Surface,
};
#[cfg(feature = "legacy-checkpoint")]
use std::{fs, path::PathBuf, process::Command, time::SystemTime};
use std::{io::Write, sync::OnceLock};

#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_PRINT_STREAM_TRANSFER";
const OUT: &[u8] = b"true:\xe9?null\nx.";
const ERR: &[u8] = b"-9223372036854775808\n-2147483648\n0.1\n-0.0\n";

fn runtime() -> MidletRuntime {
    static SUITE: OnceLock<Vec<u8>> = OnceLock::new();
    let suite = SUITE.get_or_init(|| {
        let mut jar = rawzip::ZipArchiveWriter::new(Vec::new());
        let entries: [(&str, &[u8]); 4] = [
            (
                "META-INF/MANIFEST.MF",
                b"Manifest-Version: 1.0\n\
MIDlet-Name: PrintStream Test\n\
MIDlet-Version: 1.0\n\
MIDlet-Vendor: Kilox Tests\n\
MicroEdition-Configuration: CLDC-1.1\n\
MicroEdition-Profile: MIDP-2.1\n\
MIDlet-1: PrintStream, , printprobe.PrintStreamMidlet\n\n",
            ),
            (
                "printprobe/PrintStreamMidlet.class",
                include_bytes!("fixtures/compiled/PrintStreamMidlet.class"),
            ),
            (
                "printprobe/PrintProbeSink.class",
                include_bytes!("fixtures/compiled/PrintProbeSink.class"),
            ),
            (
                "printprobe/FlaggedPrintStream.class",
                include_bytes!("fixtures/compiled/FlaggedPrintStream.class"),
            ),
        ];
        for (name, data) in entries {
            let (entry, config) = jar.new_file(name).start().unwrap();
            let mut writer = config.wrap(entry);
            writer.write_all(data).unwrap();
            let (entry, descriptor) = writer.finish().unwrap();
            entry.finish(descriptor).unwrap();
        }
        jar.finish().unwrap()
    });
    MidletRuntime::new_from_package(suite, None, 1, Surface::new(1, 1, 0).unwrap()).unwrap()
}

fn field(vm: &MidletRuntime, name: &[u8]) -> i32 {
    let Some(Value::Int(value)) = vm.session().scheduler().static_field(name, b"I") else {
        panic!("missing fixture field {name:?}");
    };
    value
}

fn check_standard_bytes(vm: &MidletRuntime) {
    let scheduler = vm.session().scheduler();
    for (actual, expected) in [
        (scheduler.standard_output(), OUT),
        (scheduler.standard_error(), ERR),
    ] {
        let actual = actual
            .unwrap()
            .iter()
            .map(|&byte| byte as u8)
            .collect::<Vec<_>>();
        assert_eq!(actual, expected);
    }
}

fn finish(vm: &mut MidletRuntime) {
    check_standard_bytes(vm);
    assert_eq!(field(vm, b"phase"), 1);
    assert_eq!(field(vm, b"writes"), 1);
    assert_eq!(field(vm, b"flushes"), 0);
    assert_eq!(
        vm.session().scheduler().next_timer_deadline(),
        Some(12_000_000)
    );
    assert_eq!(
        vm.drive(12_000_000, 10_000).unwrap(),
        SchedulerRunStop::Complete
    );
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(field(vm, b"ready"), 1);

    vm.request_pause().unwrap();
    assert_eq!(vm.run(10_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(vm.state(), Some(MidletState::Paused));
    assert_eq!(field(vm, b"ready"), 2);
    assert_eq!(field(vm, b"writes"), 5);
    assert_eq!(field(vm, b"flushes"), 3);
    assert_eq!(field(vm, b"closes"), 1);
    let scheduler = vm.session().scheduler();
    let output = scheduler.static_object_field(b"bytes", b"[B").unwrap();
    assert_eq!(
        scheduler.byte_array(output).unwrap(),
        &[65, 66, 67, 10, 66, 0]
    );
    check_standard_bytes(vm);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn print_stream_restore_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let image = fs::read(&path).unwrap();
    let mut vm = runtime();
    vm.restore_checkpoint(&image).unwrap();
    assert_eq!(vm.checkpoint().unwrap(), image);
    finish(&mut vm);
    assert_eq!(
        vm.checkpoint().unwrap(),
        fs::read(path.with_extension("final")).unwrap()
    );
}

#[test]
fn output_and_suspended_print_stream_write_complete() {
    let mut vm = runtime();
    assert_eq!(
        vm.session().scheduler().standard_output(),
        Some([].as_slice())
    );
    assert_eq!(vm.run(10_000).unwrap(), SchedulerRunStop::Complete);
    vm.request_start().unwrap();
    let stop = vm.run(10_000).unwrap();
    let scheduler = vm.session().scheduler();
    assert_eq!(
        stop,
        SchedulerRunStop::Quiescent,
        "state {:?}, phase {}, writes {}, flushes {}, stdout {:?}, stderr {:?}",
        vm.state(),
        field(&vm, b"phase"),
        field(&vm, b"writes"),
        field(&vm, b"flushes"),
        scheduler.standard_output(),
        scheduler.standard_error()
    );
    #[cfg(feature = "legacy-checkpoint")]
    let image = vm.checkpoint().unwrap();
    finish(&mut vm);
    #[cfg(feature = "legacy-checkpoint")]
    {
        let final_image = vm.checkpoint().unwrap();
        let mut restored = runtime();
        restored.restore_checkpoint(&final_image).unwrap();
        check_standard_bytes(&restored);

        let time = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("kilox-print-stream-{}-{time}", std::process::id()));
        fs::write(&path, image).unwrap();
        fs::write(path.with_extension("final"), final_image).unwrap();
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "print_stream_restore_worker", "--nocapture"])
            .env(TRANSFER, &path)
            .output();
        fs::remove_file(path.with_extension("final")).unwrap();
        fs::remove_file(&path).unwrap();
        let child = child.unwrap();
        assert!(
            child.status.success(),
            "{} {}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
    }
}
