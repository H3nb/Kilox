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
const TRANSFER: &str = "KILOX_THREAD_PRIORITY_IMAGE";
const FIVE_MILLISECONDS: u64 = 5_000_000;

fn midlet() -> MidletRuntime {
    midlet_entry(1)
}

fn midlet_entry(entry: u16) -> MidletRuntime {
    static SUITE: OnceLock<Vec<u8>> = OnceLock::new();
    let suite = SUITE.get_or_init(|| {
        let manifest = b"Manifest-Version: 1.0\n\
MIDlet-Name: Thread Priority Test\n\
MIDlet-Version: 1.0\n\
MIDlet-Vendor: Kilox Tests\n\
MicroEdition-Configuration: CLDC-1.1\n\
MicroEdition-Profile: MIDP-2.1\n\
MIDlet-1: Priority Test, , ThreadPriorityMidlet\n\
MIDlet-2: Foreground Priority Test, , ForegroundPriorityMidlet\n\n";
        let entries: &[(&str, &[u8])] = &[
            ("META-INF/MANIFEST.MF", manifest),
            (
                "ThreadPriorityMidlet.class",
                include_bytes!("fixtures/compiled/ThreadPriorityMidlet.class"),
            ),
            (
                "PriorityWorker.class",
                include_bytes!("fixtures/compiled/PriorityWorker.class"),
            ),
            (
                "ForegroundPriorityMidlet.class",
                include_bytes!("fixtures/compiled/ForegroundPriorityMidlet.class"),
            ),
            (
                "PriorityCanvas.class",
                include_bytes!("fixtures/compiled/PriorityCanvas.class"),
            ),
        ];
        let mut zip = rawzip::ZipArchiveWriter::new(Vec::new());
        for &(name, data) in entries {
            let (entry, config) = zip.new_file(name).start().unwrap();
            let mut writer = config.wrap(entry);
            writer.write_all(data).unwrap();
            let (entry, descriptor) = writer.finish().unwrap();
            entry.finish(descriptor).unwrap();
        }
        zip.finish().unwrap()
    });
    MidletRuntime::new_from_package(suite, None, entry, Surface::new(1, 1, 0).unwrap()).unwrap()
}

#[test]
fn foreground_canvas_paints_while_a_max_priority_worker_is_runnable() {
    let mut vm = midlet_entry(2);
    assert_eq!(vm.run(256).unwrap(), SchedulerRunStop::Complete);
    vm.request_start().unwrap();
    assert_eq!(vm.run(2_000).unwrap(), SchedulerRunStop::Quiescent);
    assert_field(&vm, b"paintedDuringInitialization", 0);
    assert_field(&vm, b"painted", 1);
    assert_field(&vm, b"framesWhileWorkerRuns", 1);
    assert_eq!(
        vm.drive(FIVE_MILLISECONDS, 2_000).unwrap(),
        SchedulerRunStop::Complete
    );
}

fn assert_field(vm: &MidletRuntime, field: &[u8], expected: i32) {
    assert_eq!(
        vm.session().scheduler().static_field(field, b"I"),
        Some(Value::Int(expected)),
        "field {field:?}"
    );
}

fn finish(vm: &mut MidletRuntime) {
    assert_field(vm, b"observed", 210);
    assert_field(vm, b"order", 0);
    assert_eq!(
        vm.drive(FIVE_MILLISECONDS, 1024).unwrap(),
        SchedulerRunStop::Complete
    );
    assert_field(vm, b"order", 23415);
    assert_field(vm, b"inherited", 10);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn priority_restore_worker() {
    let Some(path) = std::env::var_os(TRANSFER).map(PathBuf::from) else {
        return;
    };
    let image = fs::read(&path).unwrap();
    let mut vm = midlet();
    vm.restore_checkpoint(&image).unwrap();
    assert_eq!(vm.checkpoint().unwrap(), image);
    finish(&mut vm);
    assert_eq!(
        vm.checkpoint().unwrap(),
        fs::read(path.with_extension("expected")).unwrap()
    );
}

fn at_next_priority_deadline() -> MidletRuntime {
    let mut vm = midlet();
    assert_eq!(vm.run(128).unwrap(), SchedulerRunStop::Complete);
    vm.request_start().unwrap();
    assert_eq!(vm.run(1024).unwrap(), SchedulerRunStop::Quiescent);
    assert_eq!(
        vm.drive(FIVE_MILLISECONDS, 1024).unwrap(),
        SchedulerRunStop::Quiescent
    );
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(
        vm.session().scheduler().next_timer_deadline(),
        Some(2 * FIVE_MILLISECONDS)
    );
    vm
}

#[test]
fn priority_orders_ready_threads() {
    let mut vm = at_next_priority_deadline();
    finish(&mut vm);
}

#[cfg(feature = "legacy-checkpoint")]
#[test]
fn priority_orders_ready_threads_and_survives_fresh_process_restore() {
    let mut vm = at_next_priority_deadline();
    let image = vm.checkpoint().unwrap();
    finish(&mut vm);

    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("kilox-priority-{}-{nonce}", std::process::id()));
    fs::write(&path, image).unwrap();
    fs::write(path.with_extension("expected"), vm.checkpoint().unwrap()).unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "priority_restore_worker", "--nocapture"])
        .env(TRANSFER, &path)
        .output();
    fs::remove_file(path.with_extension("expected")).unwrap();
    fs::remove_file(path).unwrap();
    let child = child.unwrap();
    assert!(
        child.status.success(),
        "{} {}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
}

#[test]
fn priority_aging_prevents_starvation_of_norm_priority_thread_under_max_busy_loop() {
    let manifest = b"Manifest-Version: 1.0\n\
MIDlet-Name: Priority Starvation Test\n\
MIDlet-Version: 1.0\n\
MIDlet-Vendor: Kilox Tests\n\
MicroEdition-Configuration: CLDC-1.1\n\
MicroEdition-Profile: MIDP-2.1\n\
MIDlet-1: Starvation Test, , PriorityStarvationMidlet\n\n";
    let entries: &[(&str, &[u8])] = &[
        ("META-INF/MANIFEST.MF", manifest),
        (
            "PriorityStarvationMidlet.class",
            include_bytes!("fixtures/compiled/PriorityStarvationMidlet.class"),
        ),
        (
            "PriorityStarvationMidlet$1.class",
            include_bytes!("fixtures/compiled/PriorityStarvationMidlet$1.class"),
        ),
        (
            "PriorityStarvationMidlet$2.class",
            include_bytes!("fixtures/compiled/PriorityStarvationMidlet$2.class"),
        ),
    ];
    let mut zip = rawzip::ZipArchiveWriter::new(Vec::new());
    for &(name, data) in entries {
        let (entry, config) = zip.new_file(name).start().unwrap();
        let mut writer = config.wrap(entry);
        writer.write_all(data).unwrap();
        let (entry, descriptor) = writer.finish().unwrap();
        entry.finish(descriptor).unwrap();
    }
    let suite = zip.finish().unwrap();
    let mut vm =
        MidletRuntime::new_from_package(&suite, None, 1, Surface::new(1, 1, 0).unwrap()).unwrap();
    assert_eq!(vm.run(256).unwrap(), SchedulerRunStop::Complete);
    vm.request_start().unwrap();
    assert_eq!(vm.run(30_000).unwrap(), SchedulerRunStop::Complete);
    assert_field(&vm, b"normProgress", 42);
}

#[test]
fn minimum_priority_guest_makes_four_turns_while_maximum_priority_stays_busy() {
    let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
    for (name, bytes) in [
        (
            "PriorityFloorMidlet.class",
            include_bytes!("fixtures/compiled/PriorityFloorMidlet.class").as_slice(),
        ),
        (
            "PriorityFloorMidlet$Worker.class",
            include_bytes!("fixtures/compiled/PriorityFloorMidlet$Worker.class").as_slice(),
        ),
    ] {
        let (entry, config) = archive.new_file(name).start().unwrap();
        let mut writer = config.wrap(entry);
        writer.write_all(bytes).unwrap();
        let (entry, descriptor) = writer.finish().unwrap();
        entry.finish(descriptor).unwrap();
    }
    let mut vm = MidletRuntime::new(
        &archive.finish().unwrap(),
        b"PriorityFloorMidlet",
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap();
    assert_eq!(vm.run(256).unwrap(), SchedulerRunStop::Complete);
    vm.request_start().unwrap();
    let steps_per_slice = 1_000;
    let mut slices = 0;
    let mut first_low_slice = None;
    loop {
        assert!(slices < 128, "min-priority worker was starved");
        slices += 1;
        let stop = vm.run(steps_per_slice).unwrap();
        let scheduler = vm.session().scheduler();
        if first_low_slice.is_none()
            && matches!(
                scheduler.static_field(b"lowTurns", b"I"),
                Some(Value::Int(1..=4))
            )
        {
            first_low_slice = Some(slices);
        }
        if stop == SchedulerRunStop::Complete {
            break;
        }
        assert_eq!(stop, SchedulerRunStop::BudgetExhausted);
    }
    assert_field(&vm, b"lowTurns", 4);
    let scheduler = vm.session().scheduler();
    let Some(Value::Int(first)) = scheduler.static_field(b"firstHigh", b"I") else {
        panic!("missing count at first low-priority turn");
    };
    let Some(Value::Int(last)) = scheduler.static_field(b"lastHigh", b"I") else {
        panic!("missing count at final low-priority turn");
    };
    assert!(first > 0 && last > first);
    println!(
        "min-priority worker: first progress in slice {}, four turns completed in {} slices ({} steps each); max-priority loop counts at first/last low turn: {first}/{last}",
        first_low_slice.unwrap(), slices, steps_per_slice
    );
}

#[test]
fn canvas_worker_thread_observes_is_shown_after_show_notify() {
    let manifest = b"Manifest-Version: 1.0\n\
MIDlet-Name: Canvas Shown Worker Test\n\
MIDlet-Version: 1.0\n\
MIDlet-Vendor: Kilox Tests\n\
MicroEdition-Configuration: CLDC-1.1\n\
MicroEdition-Profile: MIDP-2.1\n\
MIDlet-1: Shown Worker Test, , CanvasShownWorkerMidlet\n\n";
    let entries: &[(&str, &[u8])] = &[
        ("META-INF/MANIFEST.MF", manifest),
        (
            "CanvasShownWorkerMidlet.class",
            include_bytes!("fixtures/compiled/CanvasShownWorkerMidlet.class"),
        ),
        (
            "ShownCheckCanvas.class",
            include_bytes!("fixtures/compiled/ShownCheckCanvas.class"),
        ),
    ];
    let mut zip = rawzip::ZipArchiveWriter::new(Vec::new());
    for &(name, data) in entries {
        let (entry, config) = zip.new_file(name).start().unwrap();
        let mut writer = config.wrap(entry);
        writer.write_all(data).unwrap();
        let (entry, descriptor) = writer.finish().unwrap();
        entry.finish(descriptor).unwrap();
    }
    let suite = zip.finish().unwrap();
    let mut vm =
        MidletRuntime::new_from_package(&suite, None, 1, Surface::new(2, 2, 0xff00_0000).unwrap())
            .unwrap();
    assert_eq!(vm.run(256).unwrap(), SchedulerRunStop::Complete);
    vm.request_start().unwrap();
    assert_eq!(vm.run(2_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_field(&vm, b"sizeChangedBeforeRun", 1);
    assert_field(&vm, b"showNotifyBeforeRun", 1);
    assert_field(&vm, b"shownOnFirstRun", 1);
    assert_field(&vm, b"paintCount", 1);
    assert_eq!(vm.session().surface().pixels(), &[0xff00_ff00; 4]);
}
