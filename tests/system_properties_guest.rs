// SPDX-License-Identifier: GPL-3.0-only
#[cfg(feature = "legacy-checkpoint")]
use std::{
    io::{self, Read},
    process::{Command, Stdio},
};

use std::io::Write;

use kilox::{
    execution::{IntMachine, IntProgram, SchedulerRunStop, Value},
    session::{DeviceProfile, MidletRuntime, MidletState},
    surface::Surface,
};

#[cfg(feature = "legacy-checkpoint")]
use kilox::session::{MidletError, SessionError};

const CLASS: &[u8] = include_bytes!("fixtures/compiled/SystemPropertyProof.class");
const MIDLET: &[u8] = include_bytes!("fixtures/compiled/SystemProfileMidlet.class");
#[cfg(feature = "legacy-checkpoint")]
const TRANSFER: &str = "KILOX_SYSTEM_PROPERTY_RESTORE";

fn bundle() -> IntMachine {
    IntMachine::new(
        IntProgram::prepare_class_bundle_from_bytes(
            &[CLASS],
            b"SystemPropertyProof",
            b"answer",
            b"()I",
        )
        .unwrap(),
    )
}

#[test]
fn system_properties_and_identity_hash_survive_collection() {
    #[cfg(feature = "legacy-checkpoint")]
    if std::env::var_os(TRANSFER).is_some() {
        let mut image = Vec::new();
        io::stdin().read_to_end(&mut image).unwrap();
        let mut restored = bundle();
        restored.restore_checkpoint(&image).unwrap();
        assert_eq!(restored.checkpoint().unwrap(), image);
        assert_eq!(restored.run(2_000), Some(42));
        return;
    }

    let mut singleton = IntMachine::new(
        IntProgram::prepare_reference_program_from_bytes(CLASS, b"answer", b"()I").unwrap(),
    );
    assert_eq!(singleton.run(2_000), Some(42), "{:?}", singleton.failure());

    let mut vm = bundle();
    for _ in 0..2_000 {
        vm.step();
        if vm.static_field(b"phase", b"I") == Some(Value::Int(1)) {
            let object_count = vm.object_count();
            #[cfg(feature = "legacy-checkpoint")]
            let image = vm.checkpoint().unwrap();
            assert_eq!(vm.run(2_000), Some(42));
            assert!(vm.object_count() < object_count);

            #[cfg(feature = "legacy-checkpoint")]
            {
                let mut child = Command::new(std::env::current_exe().unwrap())
                    .args([
                        "--exact",
                        "system_properties_and_identity_hash_survive_collection",
                    ])
                    .env(TRANSFER, "1")
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .unwrap();
                child.stdin.take().unwrap().write_all(&image).unwrap();
                let output = child.wait_with_output().unwrap();
                assert!(
                    output.status.success(),
                    "{} {}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr),
                );
            }
            return;
        }
    }
    panic!("system call probe never reached the pre-collection checkpoint");
}

#[test]
fn a_packaged_midlet_reads_the_emulated_profile_and_default_locale() {
    let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
    let manifest = b"Manifest-Version: 1.0\n\
        MIDlet-Name: System Profile Proof\n\
        MIDlet-Version: 1.0\n\
        MIDlet-Vendor: Kilox Tests\n\
        MicroEdition-Configuration: CLDC-1.1\n\
        MicroEdition-Profile: MIDP-2.0\n\
        MIDlet-1: System Profile, , SystemProfileMidlet\n\n";
    for (name, payload) in [
        ("META-INF/MANIFEST.MF", manifest.as_slice()),
        ("SystemProfileMidlet.class", MIDLET),
    ] {
        let (entry, config) = archive.new_file(name).start().unwrap();
        let mut writer = config.wrap(entry);
        writer.write_all(payload).unwrap();
        let (entry, descriptor) = writer.finish().unwrap();
        entry.finish(descriptor).unwrap();
    }
    let jar = archive.finish().unwrap();
    let new_runtime =
        || MidletRuntime::new_from_package(&jar, None, 1, Surface::new(1, 1, 0).unwrap()).unwrap();
    let mut vm = new_runtime();
    assert_eq!(vm.run(2_000).unwrap(), SchedulerRunStop::Complete);
    vm.request_start().unwrap();
    assert_eq!(vm.run(2_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(
        vm.session()
            .scheduler()
            .static_field_for_class(b"SystemProfileMidlet", b"result", b"I"),
        Some(Value::Int(42)),
    );

    let mut k800i = new_runtime();
    k800i.set_device_profile(DeviceProfile::SonyEricssonK800i);
    assert_eq!(k800i.run(2_000).unwrap(), SchedulerRunStop::Complete);
    k800i.request_start().unwrap();
    assert_eq!(k800i.run(2_000).unwrap(), SchedulerRunStop::Complete);
    assert_eq!(
        k800i
            .session()
            .scheduler()
            .static_field_for_class(b"SystemProfileMidlet", b"result", b"I"),
        Some(Value::Int(0)),
    );
    for runtime in [&vm, &k800i] {
        assert_eq!(
            runtime.session().scheduler().static_field_for_class(
                b"SystemProfileMidlet",
                b"m3gVersionOk",
                b"I"
            ),
            Some(Value::Int(1)),
        );
    }

    #[cfg(feature = "legacy-checkpoint")]
    {
        let checkpoint = k800i.checkpoint().unwrap();
        assert!(matches!(
            vm.restore_checkpoint(&checkpoint),
            Err(MidletError::Session(SessionError::PackageMismatch))
        ));
        let mut restored = new_runtime();
        restored.set_device_profile(DeviceProfile::SonyEricssonK800i);
        restored.restore_checkpoint(&checkpoint).unwrap();
        assert_eq!(restored.checkpoint().unwrap(), checkpoint);
    }
}

#[test]
fn midlet_reports_jsr_versions_and_honest_samsung_audioclip_support() {
    let mut archive = rawzip::ZipArchiveWriter::new(Vec::new());
    let manifest = b"Manifest-Version: 1.0\n\
        MIDlet-Name: JSR Properties Probe\n\
        MIDlet-Version: 1.0\n\
        MIDlet-Vendor: Kilox Tests\n\
        MicroEdition-Configuration: CLDC-1.1\n\
        MicroEdition-Profile: MIDP-2.0\n\
        MIDlet-1: JSR Properties Probe, , JsrPropertiesProbe\n\n";
    for (name, payload) in [
        ("META-INF/MANIFEST.MF", manifest.as_slice()),
        (
            "JsrPropertiesProbe.class",
            include_bytes!("fixtures/compiled/JsrPropertiesProbe.class").as_slice(),
        ),
    ] {
        let (entry, config) = archive.new_file(name).start().unwrap();
        let mut writer = config.wrap(entry);
        writer.write_all(payload).unwrap();
        let (entry, descriptor) = writer.finish().unwrap();
        entry.finish(descriptor).unwrap();
    }
    let jar = archive.finish().unwrap();

    for profile in [DeviceProfile::Generic, DeviceProfile::SonyEricssonK800i] {
        let mut vm =
            MidletRuntime::new_from_package(&jar, None, 1, Surface::new(1, 1, 0).unwrap()).unwrap();
        vm.set_device_profile(profile);
        assert_eq!(vm.run(2_000).unwrap(), SchedulerRunStop::Complete);
        vm.request_start().unwrap();
        assert_eq!(vm.run(10_000).unwrap(), SchedulerRunStop::Complete);
        assert_eq!(vm.state(), Some(MidletState::Active));

        let scheduler = vm.session().scheduler();
        for field in [
            b"m3gOk".as_slice(),
            b"mediaOk".as_slice(),
            b"nokiaUiOk".as_slice(),
            b"samsungClipUnsupported".as_slice(),
        ] {
            assert_eq!(
                scheduler.static_field_for_class(b"JsrPropertiesProbe", field, b"I"),
                Some(Value::Int(42)),
                "profile={profile:?} field={}",
                String::from_utf8_lossy(field)
            );
        }
    }
}
