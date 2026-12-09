// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{SchedulerRunStop, SchedulerTerminalOutcome, Value},
    session::{HeadlessSession, TimelineError},
    surface::Surface,
};
use std::{io::Write, sync::OnceLock};

const EPOCH: i64 = -5;

fn open() -> HeadlessSession {
    static JAR: OnceLock<Vec<u8>> = OnceLock::new();
    let jar = JAR.get_or_init(|| {
        let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
        let (entry, config) = archive.new_file("WallClockProof.class").start().unwrap();
        let mut writer = config.wrap(entry);
        writer
            .write_all(include_bytes!("../fixtures/compiled/WallClockProof.class"))
            .unwrap();
        let (entry, descriptor) = writer.finish().unwrap();
        entry.finish(descriptor).unwrap();
        archive.finish().unwrap()
    });
    HeadlessSession::new(
        jar,
        &[
            (b"WallClockProof", b"waitAndRead", b"()I"),
            (b"WallClockProof", b"observer", b"()I"),
        ],
        Surface::new(1, 1, 0xff12_3456).unwrap(),
    )
    .unwrap()
}

fn blocked() -> HeadlessSession {
    let mut vm = open();
    vm.set_wall_clock_millis(EPOCH);
    vm.set_speed_percent(200).unwrap();
    assert_eq!(vm.run(1_000), SchedulerRunStop::Quiescent);
    assert_eq!(
        vm.drive(300_000, 1_000).unwrap(),
        SchedulerRunStop::Quiescent
    );
    vm
}

fn finish(vm: &mut HeadlessSession) {
    assert_eq!(vm.wall_clock_millis(), Some(EPOCH));
    assert_eq!(vm.timeline().now_nanos(), 600_000);
    assert_eq!(vm.surface().pixels(), &[0xff12_3456]);
    vm.pause();
    assert_eq!(vm.drive(700_000, 1_000).unwrap(), SchedulerRunStop::Paused);
    assert_eq!(vm.wall_clock_millis(), Some(EPOCH + 1));
    assert_eq!(vm.timeline().now_nanos(), 600_000);
    assert_eq!(vm.scheduler().thread_terminal_outcome(1), None);
    vm.resume();
    assert_eq!(
        vm.drive(200_000, 1_000).unwrap(),
        SchedulerRunStop::Complete
    );
    assert_eq!(vm.timeline().now_nanos(), 1_000_000);
    assert_eq!(
        vm.scheduler().thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(42))
    );
    assert_eq!(
        vm.scheduler().static_field(b"before", b"J"),
        Some(Value::Long(EPOCH))
    );
    assert_eq!(
        vm.scheduler().static_field(b"after", b"J"),
        Some(Value::Long(EPOCH + 1))
    );
}

#[test]
fn wall_clock_fraction_advances_independently_of_guest_pacing() {
    finish(&mut blocked());
}

#[test]
fn overflowing_wall_clock_does_not_advance_either_clock() {
    let mut vm = blocked();
    vm.set_wall_clock_millis(i64::MAX);
    let now = vm.timeline().now_nanos();
    assert_eq!(vm.advance_time(1_000_000), Err(TimelineError::TimeLimit));
    assert_eq!(vm.timeline().now_nanos(), now);
    assert_eq!(vm.wall_clock_millis(), Some(i64::MAX));
}
