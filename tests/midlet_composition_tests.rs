// SPDX-License-Identifier: GPL-3.0-only
use kilox::{
    archive::PackageArchive,
    descriptor::PackageMatchError,
    execution::{HostObjectHandle, SchedulerRunStop, Value},
    session::{KeyInput, MidletError, MidletPackageError, MidletRuntime, MidletState, TimedInput},
    surface::Surface,
};
use std::io::Write;
use std::sync::OnceLock;

const COMPOSITION_CLASSES: &[u8] = include_bytes!("fixtures/midlet-composition-45_3.jar");

fn surface() -> Surface {
    Surface::new(3, 2, 0xff00_0000).unwrap()
}

fn suite_jar() -> &'static [u8] {
    static SUITE: OnceLock<Vec<u8>> = OnceLock::new();
    SUITE.get_or_init(|| {
        let classes = PackageArchive::open(COMPOSITION_CLASSES).unwrap();
        let manifest = b"Manifest-Version: 1.0\n\
MIDlet-Name: Composition Suite\n\
MIDlet-Version: 1.0\n\
MIDlet-Vendor: Kilox Tests\n\
MicroEdition-Configuration: CLDC-1.1\n\
MicroEdition-Profile: MIDP-2.0\n\
MIDlet-1: Composition, , CompositionMidlet\n\
MIDlet-2: Override Class, , CompositionCanvas\n\
MIDlet-4: After Gap, , CompositionMidlet\n\n";
        let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
        let resources = classes
            .names()
            .map(|name| (name, classes.read(name).unwrap().unwrap()));
        let manifest_entry = (
            "META-INF/MANIFEST.MF",
            std::borrow::Cow::Borrowed(&manifest[..]),
        );
        for (name, bytes) in std::iter::once(manifest_entry).chain(resources) {
            let (entry, config) = archive.new_file(name).start().unwrap();
            let mut writer = config.wrap(entry);
            writer.write_all(&bytes).unwrap();
            let (entry, descriptor) = writer.finish().unwrap();
            entry.finish(descriptor).unwrap();
        }
        archive.finish().unwrap()
    })
}

fn jad(jar_size: usize, extra: &str) -> String {
    format!(
        "MIDlet-Name: Composition Suite\n\
MIDlet-Version: 1.0\n\
MIDlet-Vendor: Kilox Tests\n\
MIDlet-Jar-URL: composition.jar\n\
MIDlet-Jar-Size: {jar_size}\n{extra}"
    )
}

fn runtime() -> MidletRuntime {
    let jar = suite_jar();
    let descriptor = jad(
        jar.len(),
        "MIDlet-2: Composition, , CompositionMidlet\n\
MicroEdition-Profile: MIDP-2.1\n\
Runtime-Execution-Environment: MIDP.CLDC\n",
    );
    MidletRuntime::new_from_package(jar, Some(descriptor.as_bytes()), 2, surface()).unwrap()
}

#[test]
fn manifest_only_package_launch_runs_midlet_lifecycle() {
    let mut vm = MidletRuntime::new_from_package(suite_jar(), None, 1, surface()).unwrap();
    assert_eq!(vm.run(2_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(vm.state(), Some(MidletState::Paused));
    assert!(canvas(&vm).is_none());
    vm.request_start().unwrap();
    assert_eq!(vm.run(2_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert!(canvas(&vm).is_some());
}

#[test]
fn midp_21_defaults_to_midp_cldc_environment() {
    let jar = suite_jar();
    let descriptor = jad(jar.len(), "MicroEdition-Profile: MIDP-2.1\n");
    let mut vm =
        MidletRuntime::new_from_package(jar, Some(descriptor.as_bytes()), 1, surface()).unwrap();
    assert_eq!(vm.run(2_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(vm.state(), Some(MidletState::Paused));
}

#[test]
fn package_launch_rejects_invalid_metadata_before_execution() {
    let jar = suite_jar();
    assert!(matches!(
        MidletRuntime::new_from_package(jar, None, 4, surface()),
        Err(MidletError::Package(MidletPackageError::MissingEntry(3)))
    ));
    assert!(matches!(
        MidletRuntime::new_from_package(jar, None, 2, surface()),
        Err(MidletError::Session(_))
    ));
    for (size, attributes, expected) in [
        (
            jar.len() - 1,
            "",
            MidletPackageError::Match(PackageMatchError::JarSizeMismatch),
        ),
        (
            jar.len(),
            "MicroEdition-Profile: MIDP-3.0\n",
            MidletPackageError::UnsupportedProfile,
        ),
        (
            jar.len(),
            "MicroEdition-Profile: MIDP-2.1\nRuntime-Execution-Environment: UNKNOWN\n",
            MidletPackageError::UnsupportedRuntimeEnvironment,
        ),
        (
            jar.len(),
            "MicroEdition-Configuration: CDC-1.1\n",
            MidletPackageError::UnsupportedConfiguration,
        ),
        (
            jar.len(),
            "MIDlet-1: Invalid, , org..CompositionMidlet\n",
            MidletPackageError::InvalidEntry(1),
        ),
    ] {
        let descriptor = jad(size, attributes);
        assert!(matches!(
            MidletRuntime::new_from_package(jar, Some(descriptor.as_bytes()), 1, surface()),
            Err(MidletError::Package(error)) if error == expected
        ));
    }
}

fn canvas(vm: &MidletRuntime) -> Option<HostObjectHandle> {
    let scheduler = vm.session().scheduler();
    scheduler.instance_object_field(
        scheduler.launch_receiver()?,
        b"canvas",
        b"LCompositionCanvas;",
    )
}

fn field(vm: &MidletRuntime, name: &[u8]) -> Option<i32> {
    let Value::Int(value) = vm
        .session()
        .scheduler()
        .instance_field(canvas(vm)?, name, b"I")?
    else {
        return None;
    };
    Some(value)
}

fn suspended(phase: i32) -> MidletRuntime {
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

fn finish(vm: &mut MidletRuntime) {
    assert!(vm.session().is_paused());
    assert_eq!(vm.session().speed_percent(), 250);
    #[cfg(feature = "legacy-checkpoint")]
    let image = vm.checkpoint().unwrap();
    let now = vm.session().timeline().now_nanos();
    assert_eq!(vm.drive(100, 2_000).unwrap(), SchedulerRunStop::Paused);
    assert_eq!(vm.session().timeline().now_nanos(), now);
    #[cfg(feature = "legacy-checkpoint")]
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
}

#[test]
fn string_png_canvas_and_scaled_input_compose() {
    for phase in [1, 2] {
        let mut vm = suspended(phase);
        assert_eq!(field(&vm, b"phase"), Some(phase));
        finish(&mut vm);
    }
}

#[cfg(feature = "legacy-checkpoint")]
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
        #[cfg(feature = "legacy-checkpoint")]
        assert_eq!(vm.checkpoint().unwrap(), image);
        assert_eq!(field(&vm, b"phase"), Some(phase));
        vm
    };
    finish(&mut vm);
    let image = vm.checkpoint().unwrap();
    if mode == "produce" {
        std::fs::write(path.with_extension("expected"), image).unwrap();
    } else {
        assert_eq!(
            image,
            std::fs::read(path.with_extension("expected")).unwrap()
        );
    }
}

#[cfg(feature = "legacy-checkpoint")]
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
