// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{last_prepare_error_detail, last_runtime_error_detail, SchedulerRunStop, Value},
    session::{MidletHeapProfile, MidletRuntime, MidletState},
    surface::Surface,
};
use std::{io::Write, sync::OnceLock};

fn runtime() -> MidletRuntime {
    static SUITE: OnceLock<Vec<u8>> = OnceLock::new();
    let suite = SUITE.get_or_init(|| {
        let mut jar = rawzip::ZipArchiveWriter::new(Vec::new());
        let entries: [(&str, &[u8]); 2] = [
            (
                "META-INF/MANIFEST.MF",
                b"Manifest-Version: 1.0\nMIDlet-Name: Micro3D Primitive Probe\nMIDlet-Version: 1.0\nMIDlet-Vendor: Kilox Tests\nMicroEdition-Configuration: CLDC-1.1\nMicroEdition-Profile: MIDP-2.0\nMIDlet-1: Micro3D Primitive Probe, , MascotPrimitiveProbe\n\n",
            ),
            (
                "MascotPrimitiveProbe.class",
                include_bytes!("../fixtures/compiled/MascotPrimitiveProbe.class"),
            ),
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

fn expect(runtime: &MidletRuntime, name: &[u8], value: u32) {
    assert_eq!(
        runtime.session().scheduler().static_field(name, b"I"),
        Some(Value::Int(value as i32)),
        "unexpected value of {}",
        String::from_utf8_lossy(name)
    );
}

#[test]
fn mascot_primitives_flush_in_guest_coordinates() {
    let ready = || {
        let mut original = runtime();
        assert_eq!(original.run(2_000).unwrap(), SchedulerRunStop::Complete);
        original.request_start().unwrap();
        assert_eq!(
            original.run(100_000),
            Ok(SchedulerRunStop::Quiescent),
            "{:?}",
            last_runtime_error_detail()
        );
        expect(&original, b"stage", 1);
        original
    };
    let mut original = ready();
    let mut restored = ready();

    for runtime in [&mut original, &mut restored] {
        assert_eq!(
            runtime.drive(5_000_000, 100_000),
            Ok(SchedulerRunStop::Complete),
            "{:?}",
            last_runtime_error_detail()
        );
        assert_eq!(runtime.state(), Some(MidletState::Active));
        expect(runtime, b"stage", 2);
        expect(runtime, b"transparent", 0xff00_00ff);
        expect(runtime, b"topRight", 0xffff_0000);
        expect(runtime, b"bottomLeft", 0xff00_ff00);
        expect(runtime, b"bottomRight", 0xffff_ffff);
        expect(runtime, b"clipped", 0xff00_00ff);
        expect(runtime, b"nearest", 0xffff_00ff);
        expect(runtime, b"commandPixel", 0xffff_ff00);
        expect(runtime, b"outsideCommand", 1);
        expect(runtime, b"commandLayout", 0xffab_cdef);
        expect(runtime, b"figureLeft", 0xff00_ff00);
        expect(runtime, b"figureRight", 0xffff_ffff);
        expect(runtime, b"figureImmediate", 0xffff_0000);
        expect(runtime, b"optionalPrimitiveTexture", 0xffff_ffff);
        expect(runtime, b"perspectiveUp", 0xffff_8000);
    }
}

#[test]
fn mascot_flat_mbac_v4_and_mtra_action_table_animate_bone_posture() {
    let mut jar = rawzip::ZipArchiveWriter::new(Vec::new());
    let entries: [(&str, &[u8]); 2] = [
        (
            "META-INF/MANIFEST.MF",
            b"Manifest-Version: 1.0\nMIDlet-Name: Micro3D Action Probe\nMIDlet-Version: 1.0\nMIDlet-Vendor: Kilox Tests\nMicroEdition-Configuration: CLDC-1.1\nMicroEdition-Profile: MIDP-2.0\nMIDlet-1: Micro3D Action Probe, , MascotActionProbe\n\n",
        ),
        (
            "MascotActionProbe.class",
            include_bytes!("../fixtures/compiled/MascotActionProbe.class"),
        ),
    ];
    for (name, bytes) in entries {
        let (entry, config) = jar.new_file(name).start().unwrap();
        let mut writer = config.wrap(entry);
        writer.write_all(bytes).unwrap();
        let (entry, descriptor) = writer.finish().unwrap();
        entry.finish(descriptor).unwrap();
    }
    let suite = jar.finish().unwrap();

    let mut rt = MidletRuntime::new_from_package_with_limits(
        &suite,
        None,
        1,
        Surface::new(16, 16, 0).unwrap(),
        MidletHeapProfile::Large.into(),
    )
    .unwrap_or_else(|error| panic!("{error:?}, {:?}", last_prepare_error_detail()));
    assert_eq!(rt.run(2_000).unwrap(), SchedulerRunStop::Complete);
    rt.request_start().unwrap();
    assert_eq!(
        rt.drive(5_000_000, 100_000),
        Ok(SchedulerRunStop::Complete),
        "{:?}",
        last_runtime_error_detail()
    );
    expect(&rt, b"done", 1);
    expect(&rt, b"numPatterns", 2);
    expect(&rt, b"badPatternRejected", 1);
    expect(&rt, b"numActions", 1);
    expect(&rt, b"numFramesFixed", 2 << 16);
    expect(&rt, b"leftFrame0", 0xff00_ff00);
    expect(&rt, b"rightFrame0", 0xff00_0000);
    expect(&rt, b"leftFrame1", 0xff00_0000);
    expect(&rt, b"rightFrame1", 0xff00_ff00);
}

#[test]
fn mascot_contracts_and_release_drain() {
    let mut jar = rawzip::ZipArchiveWriter::new(Vec::new());
    let entries: [(&str, &[u8]); 2] = [
        (
            "META-INF/MANIFEST.MF",
            b"Manifest-Version: 1.0\nMIDlet-Name: Micro3D Contract Probe\nMIDlet-Version: 1.0\nMIDlet-Vendor: Kilox Tests\nMicroEdition-Configuration: CLDC-1.1\nMicroEdition-Profile: MIDP-2.0\nMIDlet-1: Micro3D Contract Probe, , MascotContractProbe\n\n",
        ),
        (
            "MascotContractProbe.class",
            include_bytes!("../fixtures/compiled/MascotContractProbe.class"),
        ),
    ];
    for (name, bytes) in entries {
        let (entry, config) = jar.new_file(name).start().unwrap();
        let mut writer = config.wrap(entry);
        writer.write_all(bytes).unwrap();
        let (entry, descriptor) = writer.finish().unwrap();
        entry.finish(descriptor).unwrap();
    }
    let suite = jar.finish().unwrap();

    let make = || {
        MidletRuntime::new_from_package_with_limits(
            &suite,
            None,
            1,
            Surface::new(16, 16, 0).unwrap(),
            MidletHeapProfile::Large.into(),
        )
        .unwrap_or_else(|error| panic!("{error:?}, {:?}", last_prepare_error_detail()))
    };

    let ready = || {
        let mut original = make();
        assert_eq!(original.run(2_000).unwrap(), SchedulerRunStop::Complete);
        original.request_start().unwrap();
        let mut stop = Ok(SchedulerRunStop::BudgetExhausted);
        for _ in 0..4 {
            stop = original.run(65_536);
            if stop != Ok(SchedulerRunStop::BudgetExhausted) {
                break;
            }
        }
        assert_eq!(
            stop,
            Ok(SchedulerRunStop::Quiescent),
            "{:?}",
            last_runtime_error_detail()
        );
        expect(&original, b"stage", 1);
        original
    };
    let mut original = ready();
    let mut restored = ready();

    for runtime in [&mut original, &mut restored] {
        assert_eq!(
            runtime.drive(5_000_000, 100_000),
            Ok(SchedulerRunStop::Complete),
            "{:?}",
            last_runtime_error_detail()
        );
        expect(runtime, b"done", 1);
        expect(runtime, b"affineZeroOk", 1);
        expect(runtime, b"affineIdentityOk", 1);
        expect(runtime, b"rotationPreservesTranslationOk", 1);
        expect(runtime, b"perspectiveBoundsOk", 1);
        expect(runtime, b"figureTextureContractOk", 1);
        expect(runtime, b"releaseDrainPixel", 0xffff_0000);
        expect(runtime, b"flushThenReleasePixel", 0xff80_8080);
        expect(runtime, b"rejectedReleasePreservesPendingOk", 1);
        expect(runtime, b"emptyReleaseBackgroundPixel", 0xff00_00ff);
        expect(runtime, b"zeroScaleSpriteRecoveryPixel", 0xff12_3456);
        expect(runtime, b"overflowMtraRejectedOk", 1);
        expect(runtime, b"checkpointReleasePixel", 0xffab_cdef);
        expect(runtime, b"lookAtContractOk", 1);
    }
}

#[test]
fn mascot_v5_multi_pattern_multi_texture_flat_and_mtra_v5_dynamic_polygons_work() {
    let mut jar = rawzip::ZipArchiveWriter::new(Vec::new());
    let entries: [(&str, &[u8]); 2] = [
        (
            "META-INF/MANIFEST.MF",
            b"Manifest-Version: 1.0\nMIDlet-Name: Micro3D V5 Probe\nMIDlet-Version: 1.0\nMIDlet-Vendor: Kilox Tests\nMicroEdition-Configuration: CLDC-1.1\nMicroEdition-Profile: MIDP-2.0\nMIDlet-1: Micro3D V5 Probe, , MascotV5Probe\n\n",
        ),
        (
            "MascotV5Probe.class",
            include_bytes!("../fixtures/compiled/MascotV5Probe.class"),
        ),
    ];
    for (name, bytes) in entries {
        let (entry, config) = jar.new_file(name).start().unwrap();
        let mut writer = config.wrap(entry);
        writer.write_all(bytes).unwrap();
        let (entry, descriptor) = writer.finish().unwrap();
        entry.finish(descriptor).unwrap();
    }
    let suite = jar.finish().unwrap();

    let mut rt = MidletRuntime::new_from_package_with_limits(
        &suite,
        None,
        1,
        Surface::new(32, 32, 0).unwrap(),
        MidletHeapProfile::Large.into(),
    )
    .unwrap_or_else(|error| panic!("{error:?}, {:?}", last_prepare_error_detail()));
    assert_eq!(rt.run(2_000).unwrap(), SchedulerRunStop::Complete);
    rt.request_start().unwrap();
    // The expanded guest also builds and renders five pattern boundary models.
    let mut stop = rt.drive(5_000_000, 100_000);
    for _ in 0..9 {
        if stop != Ok(SchedulerRunStop::BudgetExhausted) {
            break;
        }
        stop = rt.drive(5_000_000, 100_000);
    }
    assert_eq!(
        stop,
        Ok(SchedulerRunStop::Complete),
        "{:?}",
        last_runtime_error_detail()
    );
    expect(&rt, b"done", 1);
    expect(&rt, b"numPatterns", 3);
    expect(&rt, b"numActions", 1);
    expect(&rt, b"pat0CommonFlat", 0xff00_00ff);
    expect(&rt, b"pat1Tex0Frame0", 0xffff_0000);
    expect(&rt, b"pat2Tex1Frame0", 0xff00_0000);
    expect(&rt, b"pat1Tex0Frame1", 0xff00_0000);
    expect(&rt, b"pat2Tex1Frame1", 0xff00_ff00);
    expect(&rt, b"overridePat1", 0xffff_0000);
    expect(&rt, b"overridePat2", 0xff00_ff00);
    expect(&rt, b"selectionOk", 1);
    expect(&rt, b"patternLimitsOk", 1);
    for field in [b"selectedCenter".as_slice(), b"selectedRight"] {
        let Some(Value::Int(pixel)) = rt.session().scheduler().static_field(field, b"I") else {
            panic!("missing selection pixel");
        };
        eprintln!(
            "two-slot selectTexture(1) {} = {pixel:08x}",
            String::from_utf8_lossy(field)
        );
    }
}
