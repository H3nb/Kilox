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
const TRANSFER: &str = "KILOX_MIDP_TIMER_TRANSFER";

fn suite() -> &'static [u8] {
    const MANIFEST: &[u8] = b"Manifest-Version: 1.0\n\
MIDlet-Name: Timer Test\n\
MIDlet-Version: 1.0\n\
MIDlet-Vendor: Kilox Tests\n\
MicroEdition-Configuration: CLDC-1.1\n\
MicroEdition-Profile: MIDP-2.1\n\
MIDlet-1: Timed Callbacks, , timers.TimerMidlet\n\n";

    static SUITE: OnceLock<Vec<u8>> = OnceLock::new();
    SUITE.get_or_init(|| {
        let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
        for (name, bytes) in [
            ("META-INF/MANIFEST.MF", MANIFEST),
            (
                "timers/TimerMidlet.class",
                include_bytes!("fixtures/compiled/TimerMidlet.class"),
            ),
            (
                "timers/TimerProbe.class",
                include_bytes!("fixtures/compiled/TimerProbe.class"),
            ),
        ] {
            let (entry, config) = archive.new_file(name).start().unwrap();
            let mut writer = config.wrap(entry);
            writer.write_all(bytes).unwrap();
            let (entry, descriptor) = writer.finish().unwrap();
            entry.finish(descriptor).unwrap();
        }
        archive.finish().unwrap()
    })
}

fn runtime() -> MidletRuntime {
    MidletRuntime::new_from_package(suite(), None, 1, Surface::new(1, 1, 0).unwrap()).unwrap()
}

fn check_fields(vm: &MidletRuntime, expected: &[(&[u8], Value)]) {
    for &(name, value) in expected {
        let descriptor = if matches!(value, Value::Long(_)) {
            b"J"
        } else {
            b"I"
        };
        assert_eq!(
            vm.session().scheduler().static_field(name, descriptor),
            Some(value),
            "{}",
            String::from_utf8_lossy(name)
        );
    }
}

fn advance(vm: &mut MidletRuntime, millis: u64, outcome: SchedulerRunStop) {
    assert_eq!(vm.drive(millis * 1_000_000, 4_096).unwrap(), outcome);
}

fn finish(vm: &mut MidletRuntime) {
    advance(vm, 3, SchedulerRunStop::Quiescent);
    check_fields(
        vm,
        &[
            (b"delayRuns", Value::Int(2)),
            (b"delayTime", Value::Long(8)),
            (b"rateRuns", Value::Int(3)),
            (b"rateTimes", Value::Long(357)),
            (b"onceRuns", Value::Int(0)),
            (b"badRuns", Value::Int(0)),
        ],
    );
    assert_eq!(
        vm.session().scheduler().next_timer_deadline(),
        Some(20_000_000)
    );
    advance(vm, 12, SchedulerRunStop::Complete);
    advance(vm, 10, SchedulerRunStop::Complete);
    check_fields(
        vm,
        &[
            (b"onceRuns", Value::Int(1)),
            (b"invalidCalls", Value::Int(127)),
            (b"badRuns", Value::Int(0)),
        ],
    );
    assert_eq!(vm.session().scheduler().next_timer_deadline(), None);
    assert_eq!(vm.state(), Some(MidletState::Active));
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn timer_restore_worker() {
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
        fs::read(path.with_extension("expected")).unwrap()
    );
}

fn with_sleeping_timer_task() -> MidletRuntime {
    let mut vm = runtime();
    assert_eq!(vm.run(4_096).unwrap(), SchedulerRunStop::Complete);
    vm.request_start().unwrap();
    assert_eq!(vm.run(4_096).unwrap(), SchedulerRunStop::Quiescent);
    assert_eq!(vm.state(), Some(MidletState::Active));
    check_fields(&vm, &[(b"invalidCalls", Value::Int(63))]);
    assert_eq!(
        vm.session().scheduler().next_timer_deadline(),
        Some(2_000_000)
    );
    advance(&mut vm, 5, SchedulerRunStop::Quiescent);
    check_fields(
        &vm,
        &[
            (b"delayRuns", Value::Int(1)),
            (b"delayTime", Value::Long(5)),
            (b"rateRuns", Value::Int(0)),
            (b"otherRuns", Value::Int(1)),
        ],
    );
    assert_eq!(
        vm.session().scheduler().next_timer_deadline(),
        Some(8_000_000)
    );
    vm
}

#[test]
fn timer_serializes_callbacks_and_wakes_the_sleeping_task() {
    let mut vm = with_sleeping_timer_task();
    finish(&mut vm);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn timer_serializes_callbacks_and_restores_a_sleeping_task_in_a_new_process() {
    let mut vm = with_sleeping_timer_task();
    let image = vm.checkpoint().unwrap();
    finish(&mut vm);
    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("kilox-timer-{}-{nonce}", std::process::id()));
    let expected = path.with_extension("expected");
    fs::write(&path, image).unwrap();
    fs::write(&expected, vm.checkpoint().unwrap()).unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "timer_restore_worker", "--nocapture"])
        .env(TRANSFER, &path)
        .output();
    fs::remove_file(path).unwrap();
    fs::remove_file(expected).unwrap();
    let child = child.unwrap();
    assert!(
        child.status.success(),
        "{} {}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
}
