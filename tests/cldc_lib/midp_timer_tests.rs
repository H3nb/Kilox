// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{SchedulerRunStop, Value},
    session::{MidletRuntime, MidletState},
    surface::Surface,
};
use std::{io::Write, sync::OnceLock};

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
                include_bytes!("../fixtures/compiled/TimerMidlet.class"),
            ),
            (
                "timers/TimerProbe.class",
                include_bytes!("../fixtures/compiled/TimerProbe.class"),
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

fn start_at(wall_clock_millis: i64) -> MidletRuntime {
    let mut vm = runtime();
    vm.set_wall_clock_millis(wall_clock_millis);
    assert_eq!(vm.run(4_096).unwrap(), SchedulerRunStop::Complete);
    vm.request_start().unwrap();
    assert_eq!(vm.run(4_096).unwrap(), SchedulerRunStop::Quiescent);
    vm
}

#[test]
fn date_tasks_use_the_guest_wall_clock_and_preserve_fixed_rate_catchup() {
    let mut vm = start_at(1000);
    check_fields(
        &vm,
        &[
            (b"datedFirst", Value::Long(996)),
            (b"datedLast", Value::Long(1000)),
            (b"rateRuns", Value::Int(3)),
        ],
    );
    assert_eq!(
        vm.session().scheduler().next_timer_deadline(),
        Some(4_000_000)
    );
    advance(&mut vm, 3, SchedulerRunStop::Quiescent);
    check_fields(
        &vm,
        &[(b"onceRuns", Value::Int(0)), (b"badRuns", Value::Int(0))],
    );
    advance(&mut vm, 1, SchedulerRunStop::Complete);
    check_fields(
        &vm,
        &[(b"onceRuns", Value::Int(1)), (b"badRuns", Value::Int(0))],
    );
    assert_eq!(vm.session().scheduler().next_timer_deadline(), None);
}

#[test]
fn date_beyond_clock_horizon_waits_until_cancelled() {
    let mut vm = start_at(2000);
    assert_eq!(vm.session().scheduler().next_timer_deadline(), None);
    assert_eq!(
        vm.drive(i64::MAX as u64, 4_096).unwrap(),
        SchedulerRunStop::Quiescent
    );
    check_fields(&vm, &[(b"badRuns", Value::Int(0))]);
    vm.request_destroy(true).unwrap();
    assert_eq!(vm.run(4_096).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(vm.session().scheduler().next_timer_deadline(), None);
    assert_eq!(vm.state(), Some(MidletState::Destroyed));
}
