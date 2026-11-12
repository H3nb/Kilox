// SPDX-License-Identifier: GPL-3.0-only
use j2me_vm::{
    execution::{HostObjectHandle, SchedulerRunStop, Value},
    session::{KeyInput, MidletRuntime, TimedInput},
    surface::Surface,
};

const JAR: &[u8] = include_bytes!("fixtures/midlet-composition-45_3.jar");

fn runtime() -> MidletRuntime<'static> {
    MidletRuntime::new(
        JAR,
        b"CompositionMidlet",
        Surface::new(3, 2, 0xff00_0000).unwrap(),
    )
    .unwrap()
}

fn canvas(vm: &MidletRuntime<'_>) -> Option<HostObjectHandle> {
    let scheduler = vm.session().scheduler();
    scheduler.instance_object_field(
        scheduler.launch_receiver()?,
        b"canvas",
        b"LCompositionCanvas;",
    )
}

fn field(vm: &MidletRuntime<'_>, name: &[u8]) -> Option<i32> {
    let Value::Int(value) = vm
        .session()
        .scheduler()
        .instance_field(canvas(vm)?, name, b"I")?
    else {
        return None;
    };
    Some(value)
}

fn suspended(phase: i32) -> MidletRuntime<'static> {
    let mut vm = runtime();
    assert_eq!(vm.run(2_000).unwrap(), SchedulerRunStop::Complete);
    vm.request_start().unwrap();
    let mut reached = false;
    for _ in 0..10_000 {
        if field(&vm, b"phase") == Some(phase) {
            reached = true;
            break;
        }
        vm.step().unwrap();
    }
    assert!(reached, "paint phase {phase} not reached");
    vm.enqueue_input(TimedInput {
        at_nanos: 7,
        key: KeyInput::Pressed(3),
    })
    .unwrap();
    vm.pause();
    vm.set_speed_percent(250).unwrap();
    vm
}

fn finish(vm: &mut MidletRuntime<'_>) -> Vec<u8> {
    assert!(vm.session().is_paused());
    assert_eq!(vm.session().speed_percent(), 250);
    let image = vm.checkpoint().unwrap();
    let now = vm.session().timeline().now_nanos();
    assert_eq!(vm.drive(100, 2_000).unwrap(), SchedulerRunStop::Paused);
    assert_eq!(vm.session().timeline().now_nanos(), now);
    assert_eq!(vm.checkpoint().unwrap(), image);
    vm.resume();
    assert_eq!(vm.drive(3, 2_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(vm.session().timeline().now_nanos(), 7);
    assert_eq!(field(vm, b"keys"), Some(3));
    assert_eq!(field(vm, b"phase"), Some(45));
    assert_eq!(vm.drive(1, 2_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(vm.session().timeline().now_nanos(), 10);
    assert_eq!(
        vm.session().surface().pixels(),
        &[
            0xff00_0000,
            0xff12_3456,
            0xffff_ffff,
            0xff10_2033,
            0xff10_2033,
            0xff10_2033,
        ]
    );
    vm.checkpoint().unwrap()
}

#[test]
fn composition_process_probe() {
    let Ok(mode) = std::env::var("J2ME_COMPOSITION_MODE") else {
        return;
    };
    let phase: i32 = std::env::var("J2ME_COMPOSITION_PHASE")
        .unwrap()
        .parse()
        .unwrap();
    let path = std::path::PathBuf::from(std::env::var_os("J2ME_COMPOSITION_IMAGE").unwrap());
    let mut vm = if mode == "produce" {
        let vm = suspended(phase);
        std::fs::write(&path, vm.checkpoint().unwrap()).unwrap();
        std::fs::write(path.with_extension("pid"), std::process::id().to_string()).unwrap();
        vm
    } else {
        assert_eq!(mode, "restore");
        assert_ne!(
            std::fs::read_to_string(path.with_extension("pid")).unwrap(),
            std::process::id().to_string()
        );
        let mut vm = runtime();
        vm.pause();
        vm.set_speed_percent(250).unwrap();
        let image = std::fs::read(&path).unwrap();
        vm.restore_checkpoint(&image).unwrap();
        assert_eq!(vm.checkpoint().unwrap(), image);
        assert_eq!(field(&vm, b"phase"), Some(phase));
        vm
    };
    let image = finish(&mut vm);
    if mode == "produce" {
        std::fs::write(path.with_extension("expected"), image).unwrap();
    } else {
        assert_eq!(
            image,
            std::fs::read(path.with_extension("expected")).unwrap()
        );
    }
}

#[test]
fn string_png_canvas_and_scaled_input_compose_across_process_restore() {
    let directory = std::env::temp_dir().join(format!(
        "j2me-composition-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&directory).unwrap();
    for phase in [1, 2] {
        let path = directory.join(format!("phase-{phase}"));
        for mode in ["produce", "restore"] {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "composition_process_probe", "--nocapture"])
                .env("J2ME_COMPOSITION_MODE", mode)
                .env("J2ME_COMPOSITION_PHASE", phase.to_string())
                .env("J2ME_COMPOSITION_IMAGE", &path)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "phase {phase}/{mode}: {} {}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
        for file in [
            path.with_extension("expected"),
            path.with_extension("pid"),
            path,
        ] {
            std::fs::remove_file(file).unwrap();
        }
    }
    std::fs::remove_dir(directory).unwrap();
}
