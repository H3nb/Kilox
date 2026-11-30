// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{last_prepare_error_detail, last_runtime_error_detail, SchedulerRunStop, Value},
    session::{MidletHeapProfile, MidletRuntime, MidletState},
    surface::Surface,
};
use std::{io::Write, sync::OnceLock};

fn runtime() -> MidletRuntime<'static> {
    static SUITE: OnceLock<Vec<u8>> = OnceLock::new();
    let suite = SUITE.get_or_init(|| {
        let mut jar = rawzip::ZipArchiveWriter::new(Vec::new());
        let entries: [(&str, &[u8]); 2] = [
            (
                "META-INF/MANIFEST.MF",
                b"Manifest-Version: 1.0\nMIDlet-Name: GLES Proof\nMIDlet-Version: 1.0\nMIDlet-Vendor: Kilox Tests\nMicroEdition-Configuration: CLDC-1.1\nMicroEdition-Profile: MIDP-2.0\nMIDlet-1: GLES Proof, , GlesProbe\n\n",
            ),
            ("GlesProbe.class", include_bytes!("fixtures/compiled/GlesProbe.class")),
        ];
        for (name, bytes) in entries {
            let (entry, config) = jar.new_file(name).start().unwrap();
            let mut writer = config.wrap(entry);
            writer.write_all(bytes).unwrap();
            let (entry, descriptor) = writer.finish().unwrap();
            entry.finish(descriptor).unwrap();
        }
        jar.finish().unwrap()
    });
    MidletRuntime::new_from_package_with_limits(
        suite,
        None,
        1,
        Surface::new(16, 16, 0).unwrap(),
        MidletHeapProfile::Large.into(),
    )
    .unwrap_or_else(|error| panic!("{error:?}, {:?}", last_prepare_error_detail()))
}

fn field(runtime: &MidletRuntime<'_>, name: &[u8]) -> i32 {
    match runtime.session().scheduler().static_field(name, b"I") {
        Some(Value::Int(value)) => value,
        other => panic!("missing integer {name:?}: {other:?}"),
    }
}

fn finish(runtime: &mut MidletRuntime<'_>) {
    let result = runtime.drive(5_000_000, 100_000);
    assert_eq!(
        result,
        Ok(SchedulerRunStop::Complete),
        "{:?}",
        last_runtime_error_detail()
    );
    assert_eq!(runtime.state(), Some(MidletState::Active));
    assert_eq!(field(runtime, b"stage"), 42);
    assert_eq!(field(runtime, b"center") as u32, 0xff00_00ff);
    assert_eq!(field(runtime, b"corner") as u32, 0xffff_0000);
    assert_eq!(field(runtime, b"copied") as u32, 0xff00_00ff);
    assert_eq!(field(runtime, b"restoredTexture") as u32, 0xff00_0000);
}

#[test]
fn nio_views_and_egl_gles_framebuffer_survive_restore() {
    let mut original = runtime();
    assert_eq!(original.run(2_000).unwrap(), SchedulerRunStop::Complete);
    original.request_start().unwrap();
    let result = original.run(100_000);
    assert_eq!(
        result,
        Ok(SchedulerRunStop::Quiescent),
        "{:?}",
        last_runtime_error_detail()
    );
    assert_eq!(field(&original, b"stage"), 2);

    let checkpoint = original.checkpoint().unwrap();
    let mut restored = runtime();
    restored.restore_checkpoint(&checkpoint).unwrap();
    finish(&mut original);
    finish(&mut restored);
    assert_eq!(
        original.checkpoint().unwrap(),
        restored.checkpoint().unwrap()
    );
}
