// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{SchedulerRunStop, SchedulerTerminalOutcome, Value},
    session::{HeadlessSession, TimelineError},
    surface::Surface,
};
#[cfg(feature = "legacy-checkpoint")]
use std::{fs, path::PathBuf, process::Command, time::SystemTime};
use std::{io::Write, sync::OnceLock};

#[cfg(feature = "legacy-checkpoint")]
use kilox::session::SessionError;

#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_WALL_CLOCK_TRANSFER";
const EPOCH: i64 = -5;

fn open() -> HeadlessSession {
    static JAR: OnceLock<Vec<u8>> = OnceLock::new();
    let jar = JAR.get_or_init(|| {
        let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
        let (entry, config) = archive.new_file("WallClockProof.class").start().unwrap();
        let mut writer = config.wrap(entry);
        writer
            .write_all(include_bytes!("fixtures/compiled/WallClockProof.class"))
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

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn wall_clock_restore_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let image = fs::read(&path).unwrap();
    let mut vm = open();
    vm.set_wall_clock_millis(i64::MAX);
    vm.set_speed_percent(200).unwrap();
    vm.restore_checkpoint(&image).unwrap();
    assert_eq!(vm.checkpoint().unwrap(), image);
    finish(&mut vm);
    assert_eq!(
        vm.checkpoint().unwrap(),
        fs::read(path.with_extension("final")).unwrap()
    );
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn wall_clock_fraction_survives_in_a_fresh_process_with_independent_pacing() {
    let mut vm = blocked();
    let image = vm.checkpoint().unwrap();
    assert_eq!(&image[8..10], &7u16.to_be_bytes());
    finish(&mut vm);
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path =
        std::env::temp_dir().join(format!("kilox-wall-clock-{}-{nanos}", std::process::id()));
    let expected = path.with_extension("final");
    fs::write(&path, image).unwrap();
    fs::write(&expected, vm.checkpoint().unwrap()).unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "wall_clock_restore_worker", "--nocapture"])
        .env(TRANSFER, &path)
        .output();
    fs::remove_file(&path).unwrap();
    fs::remove_file(expected).unwrap();
    let child = child.unwrap();
    assert!(
        child.status.success(),
        "{} {}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
}

#[cfg(feature = "legacy-checkpoint")]
fn rechecksum(image: &mut [u8]) {
    let end = image.len() - 4;
    let crc = rawzip::crc32(&image[..end]).to_be_bytes();
    image[end..].copy_from_slice(&crc);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn invalid_clock_images_and_overflow_leave_both_clocks_intact() {
    let mut vm = blocked();
    vm.set_wall_clock_millis(i64::MAX);
    let valid = vm.checkpoint().unwrap();
    assert_eq!(vm.advance_time(1_000_000), Err(TimelineError::TimeLimit));
    assert_eq!(vm.checkpoint().unwrap(), valid);
    // One surface pixel and an empty event queue precede the wall-clock sample.
    let scheduler_bytes = u32::from_be_bytes(valid[42..46].try_into().unwrap()) as usize;
    let sample = 54 + scheduler_bytes + 4 + 10;
    let mut image = valid.clone();
    image[sample + 8..sample + 12].copy_from_slice(&1_000_000u32.to_be_bytes());
    rechecksum(&mut image);
    assert_eq!(
        vm.restore_checkpoint(&image),
        Err(SessionError::InvalidImage)
    );
    assert_eq!(vm.checkpoint().unwrap(), valid);

    let mut legacy = valid.clone();
    legacy[8..10].copy_from_slice(&3u16.to_be_bytes());
    legacy.drain(sample..sample + 13); // The sample and the absent-stream flag.
    rechecksum(&mut legacy);
    assert_eq!(
        vm.restore_checkpoint(&legacy),
        Err(SessionError::InvalidImage)
    );
    assert_eq!(vm.checkpoint().unwrap(), valid);
}
