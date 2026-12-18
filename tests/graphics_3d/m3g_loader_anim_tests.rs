// SPDX-License-Identifier: GPL-3.0-only
//! End-to-end guest Java test for Phase C3 (zlib .m3g binary Loader) & Phase C4
//! (KeyframeSequence/AnimationTrack/AnimationController, SkinnedMesh, MorphingMesh, Sprite3D, Group.pick).

use kilox::execution::midp::*;
use kilox::{
    execution::{SchedulerRunStop, Value},
    session::{MidletHeapLimits, MidletHeapProfile, MidletLimits, MidletRuntime},
    surface::Surface,
};

const JAR: &[u8] = include_bytes!("../fixtures/m3g-loader-anim.jar");
const CLASS: &[u8] = b"m3gprobe/M3gLoaderAnimProof";

fn static_int(runtime: &MidletRuntime, name: &[u8]) -> i32 {
    let Some(Value::Int(value)) = runtime.session().scheduler().static_field(name, b"I") else {
        panic!("missing fixture field {name:?}");
    };
    value
}

#[test]
fn compressed_m3g_load_collects_dead_arrays_before_inflating() {
    let mut limits = MidletLimits::from(MidletHeapProfile::Large);
    limits.heap.array_bytes = 2048;
    let mut vm = MidletRuntime::new_with_limits(
        JAR,
        b"m3gprobe/M3gArrayPressureProbe",
        Surface::new(1, 1, 0xff00_0000).unwrap(),
        limits,
    )
    .unwrap();
    assert_eq!(vm.run(500), Ok(SchedulerRunStop::Complete));
    vm.request_start().unwrap();
    assert_eq!(vm.run(50_000), Ok(SchedulerRunStop::Complete));
    assert_eq!(static_int(&vm, b"loaded"), 42);
}

#[test]
fn guest_m3g_loader_zlib_animation_picking_skinning_morphing_and_sprite3d_work() {
    let limits = MidletLimits {
        heap: MidletHeapLimits::from(MidletHeapProfile::Large),
        ..Default::default()
    };

    let mut runtime = MidletRuntime::new_with_limits(
        JAR,
        CLASS,
        Surface::new(64, 64, 0xff00_0000).unwrap(),
        limits,
    )
    .unwrap();

    assert_eq!(runtime.run(500), Ok(SchedulerRunStop::Complete));
    runtime.request_start().unwrap();
    let mut stop = Ok(SchedulerRunStop::BudgetExhausted);
    for _ in 0..20 {
        stop = runtime.run(200_000);
        if stop != Ok(SchedulerRunStop::BudgetExhausted) {
            break;
        }
    }
    assert_eq!(stop, Ok(SchedulerRunStop::Complete));

    assert_eq!(static_int(&runtime, b"loaderOk"), 42);
    assert_eq!(static_int(&runtime, b"framingOk"), 42);
    assert_eq!(static_int(&runtime, b"pngFormatOk"), 42);
    assert_eq!(static_int(&runtime, b"pickOk"), 42);
    assert_eq!(static_int(&runtime, b"skinnedMorphSpriteOk"), 42);

    // Verify loaded + animated .m3g scene rendered red quad at center (32, 32).
    let loaded_handle = runtime
        .session()
        .scheduler()
        .static_object_field(b"loadedImage", b"Ljavax/microedition/lcdui/Image;")
        .expect("loadedImage field");
    let loaded = runtime
        .session()
        .scheduler()
        .image(loaded_handle)
        .unwrap()
        .surface();
    let lpx = |x: usize, y: usize| loaded.pixels()[y * 64 + x];
    assert_eq!(lpx(0, 0), 0xff10_2030);
    assert_eq!(lpx(32, 32), 0xffe6_1e1e);

    // Verify SkinnedMesh (green center), MorphingMesh (blue left), and Sprite3D (yellow right).
    let adv_handle = runtime
        .session()
        .scheduler()
        .static_object_field(b"advancedImage", b"Ljavax/microedition/lcdui/Image;")
        .expect("advancedImage field");
    let adv = runtime
        .session()
        .scheduler()
        .image(adv_handle)
        .unwrap()
        .surface();
    let apx = |x: usize, y: usize| adv.pixels()[y * 64 + x];
    assert_eq!(apx(0, 0), 0xff10_2030);
    assert_eq!(apx(32, 32), 0xff20_d040); // SkinnedMesh shifted to center by bone!
    assert_eq!(apx(10, 32), 0xff30_60f0); // MorphingMesh at left!
    assert_eq!(apx(54, 32), 0xfffa_dc14); // Sprite3D billboard at right!
}

#[test]
fn m3g_loader_populates_user_parameters_hashtable() {
    use std::io::Write;

    fn adler32(data: &[u8]) -> u32 {
        let mut s1 = 1u32;
        let mut s2 = 0u32;
        for &b in data {
            s1 = (s1 + u32::from(b)) % 65_521;
            s2 = (s2 + s1) % 65_521;
        }
        (s2 << 16) | s1
    }

    fn push_section(out: &mut Vec<u8>, payload: &[u8]) {
        let start = out.len();
        out.push(0); // uncompressed
        let total_len = (13 + payload.len()) as u32;
        out.extend_from_slice(&total_len.to_le_bytes());
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(payload);
        let checksum = adler32(&out[start..]);
        out.extend_from_slice(&checksum.to_le_bytes());
    }

    // Section 1: Group (type 9) with 1 user parameter (134217727 -> [42, 127]).
    let mut group_body = Vec::new();
    group_body.extend_from_slice(&7u32.to_le_bytes()); // userID
    group_body.extend_from_slice(&0u32.to_le_bytes()); // animationTracks
    group_body.extend_from_slice(&1u32.to_le_bytes()); // userParameterCount
    group_body.extend_from_slice(&134_217_727u32.to_le_bytes()); // parameterID
    group_body.extend_from_slice(&2u32.to_le_bytes()); // parameterValue length
    group_body.extend_from_slice(&[42u8, 127u8]);
    group_body.extend_from_slice(&[0, 0]); // Transformable: !hasComp, !hasGen
    group_body.extend_from_slice(&[1, 1, 255]); // Node: render, pick, alpha=255
    group_body.extend_from_slice(&(-1i32).to_le_bytes()); // scope
    group_body.push(0); // !hasAlignment
    group_body.extend_from_slice(&0u32.to_le_bytes()); // Group: childCount=0

    let mut sec1 = Vec::new();
    sec1.push(9); // type 9 = Group
    sec1.extend_from_slice(&(group_body.len() as u32).to_le_bytes());
    sec1.extend_from_slice(&group_body);

    let total_file_size = (12 + (13 + 17) + (13 + sec1.len())) as u32;
    let mut m3g = vec![
        0xAB, b'J', b'S', b'R', b'1', b'8', b'4', 0xBB, 0x0D, 0x0A, 0x1A, 0x0A,
    ];
    // Section 0: M3G header object (type 0).
    let mut header_obj = Vec::new();
    header_obj.push(0); // type 0
    header_obj.extend_from_slice(&12u32.to_le_bytes());
    header_obj.extend_from_slice(&[1, 0, 0]); // v1.0, no external refs
    header_obj.extend_from_slice(&total_file_size.to_le_bytes()); // totalFileSize
    header_obj.extend_from_slice(&total_file_size.to_le_bytes()); // approximateContentSize
    header_obj.push(0); // empty authoring string
    push_section(&mut m3g, &header_obj);
    push_section(&mut m3g, &sec1);

    let manifest = b"Manifest-Version: 1.0\n\
MIDlet-Name: M3G UserParam Test\n\
MIDlet-Version: 1.0\n\
MIDlet-Vendor: Kilox Tests\n\
MicroEdition-Configuration: CLDC-1.1\n\
MicroEdition-Profile: MIDP-2.0\n\
MIDlet-1: UserParam, , M3gUserParamProbe\n\n";
    let entries: &[(&str, &[u8])] = &[
        ("META-INF/MANIFEST.MF", manifest),
        (
            "M3gUserParamProbe.class",
            include_bytes!("../fixtures/compiled/M3gUserParamProbe.class"),
        ),
        ("userparam.m3g", &m3g),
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
    assert_eq!(vm.run(500), Ok(SchedulerRunStop::Complete));
    vm.request_start().unwrap();
    assert_eq!(vm.run(20_000), Ok(SchedulerRunStop::Complete));
    assert_eq!(static_int(&vm, b"paramOk"), 42);
}

#[test]
fn m3g_p43_skinning_morphing_picking_sprite_anim_and_extref_work() {
    use std::io::Write;

    fn adler32(data: &[u8]) -> u32 {
        let mut s1 = 1u32;
        let mut s2 = 0u32;
        for &b in data {
            s1 = (s1 + u32::from(b)) % 65_521;
            s2 = (s2 + s1) % 65_521;
        }
        (s2 << 16) | s1
    }

    fn push_section(out: &mut Vec<u8>, payload: &[u8]) {
        let start = out.len();
        out.push(0);
        let total_len = (13 + payload.len()) as u32;
        out.extend_from_slice(&total_len.to_le_bytes());
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(payload);
        let checksum = adler32(&out[start..]);
        out.extend_from_slice(&checksum.to_le_bytes());
    }

    fn build_m3g(has_ext: bool, sections: &[&[u8]]) -> Vec<u8> {
        let mut header_obj = vec![0u8];
        header_obj.extend_from_slice(&12u32.to_le_bytes());
        header_obj.extend_from_slice(&[1, 0, u8::from(has_ext)]);
        let sec_total: usize = sections.iter().map(|s| 13 + s.len()).sum();
        let total_file_size = (12 + (13 + 17) + sec_total) as u32;
        header_obj.extend_from_slice(&total_file_size.to_le_bytes());
        header_obj.extend_from_slice(&total_file_size.to_le_bytes());
        header_obj.push(0);

        let mut m3g = vec![
            0xAB, b'J', b'S', b'R', b'1', b'8', b'4', 0xBB, 0x0D, 0x0A, 0x1A, 0x0A,
        ];
        push_section(&mut m3g, &header_obj);
        for sec in sections {
            push_section(&mut m3g, sec);
        }
        m3g
    }

    // Build /tex.m3g: 1x1 RGB Image2D (type 10).
    let mut img_body = Vec::new();
    img_body.extend_from_slice(&0u32.to_le_bytes()); // userID
    img_body.extend_from_slice(&0u32.to_le_bytes()); // tracks
    img_body.extend_from_slice(&0u32.to_le_bytes()); // userParams
    img_body.push(99); // Image2D.RGB
    img_body.push(0); // immutable
    img_body.extend_from_slice(&1u32.to_le_bytes()); // width=1
    img_body.extend_from_slice(&1u32.to_le_bytes()); // height=1
    img_body.extend_from_slice(&0u32.to_le_bytes()); // palLen=0
    img_body.extend_from_slice(&3u32.to_le_bytes()); // pxLen=3
    img_body.extend_from_slice(&[0xff, 0x80, 0x40]);
    let mut tex_sec = vec![10u8];
    tex_sec.extend_from_slice(&(img_body.len() as u32).to_le_bytes());
    tex_sec.extend_from_slice(&img_body);
    let tex_m3g = build_m3g(false, &[&tex_sec]);

    // Build /sub/extref.m3g: Section 1 has ExternalReference (type 255) = "..\\tex.m3g\0"
    // and Section 2 has Texture2D (type 17) referencing object index 2 (the ExternalReference).
    let uri = b"..\\tex.m3g\0";
    let mut ext_sec = vec![255u8];
    ext_sec.extend_from_slice(&(uri.len() as u32).to_le_bytes());
    ext_sec.extend_from_slice(uri);

    let mut t2d_body = Vec::new();
    t2d_body.extend_from_slice(&0u32.to_le_bytes()); // userID
    t2d_body.extend_from_slice(&0u32.to_le_bytes()); // tracks
    t2d_body.extend_from_slice(&0u32.to_le_bytes()); // userParams
    t2d_body.extend_from_slice(&[0, 0]); // Transformable: !hasComp, !hasGen
    t2d_body.extend_from_slice(&2u32.to_le_bytes()); // image ref = slot 2 (ExternalReference)
    t2d_body.extend_from_slice(&[0, 0, 0]); // blendColor RGB
    t2d_body.push(227); // Texture2D.FUNC_MODULATE
    t2d_body.push(241); // WRAP_REPEAT
    t2d_body.push(241); // WRAP_REPEAT
    t2d_body.push(208); // FILTER_BASE_LEVEL
    t2d_body.push(210); // FILTER_NEAREST
    let mut t2d_sec = vec![17u8];
    t2d_sec.extend_from_slice(&(t2d_body.len() as u32).to_le_bytes());
    t2d_sec.extend_from_slice(&t2d_body);
    let extref_m3g = build_m3g(true, &[&ext_sec, &t2d_sec]);

    let manifest = b"Manifest-Version: 1.0\n\
MIDlet-Name: M3G P4.3 Spec Fixes Probe\n\
MIDlet-Version: 1.0\n\
MIDlet-Vendor: Kilox Tests\n\
MicroEdition-Configuration: CLDC-1.1\n\
MicroEdition-Profile: MIDP-2.0\n\
MIDlet-1: M3G Spec Fixes, , M3gSpecFixesProbe\n\n";
    let entries: &[(&str, &[u8])] = &[
        ("META-INF/MANIFEST.MF", manifest),
        (
            "M3gSpecFixesProbe.class",
            include_bytes!("../fixtures/compiled/M3gSpecFixesProbe.class"),
        ),
        ("tex.m3g", &tex_m3g),
        ("sub/extref.m3g", &extref_m3g),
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

    let mut vm = MidletRuntime::new_from_package_with_limits(
        &suite,
        None,
        1,
        Surface::new(32, 32, 0).unwrap(),
        MidletHeapProfile::Large.into(),
    )
    .unwrap();
    assert_eq!(vm.run(2_000), Ok(SchedulerRunStop::Complete));
    vm.request_start().unwrap();
    let mut stop = Ok(SchedulerRunStop::BudgetExhausted);
    for _ in 0..30 {
        stop = vm.run(200_000);
        if stop != Ok(SchedulerRunStop::BudgetExhausted) {
            break;
        }
    }
    assert_eq!(stop, Ok(SchedulerRunStop::Complete));
    assert_eq!(static_int(&vm, b"skinnedBoneVerticesOk"), 1);
    assert_eq!(static_int(&vm, b"skinnedNormalsOk"), 1);
    assert_eq!(static_int(&vm, b"morphAttrsOk"), 1);
    assert_eq!(static_int(&vm, b"morphAnimShortOk"), 1);
    assert_eq!(static_int(&vm, b"pickMeshTexNormCullOk"), 1);
    assert_eq!(static_int(&vm, b"pickSpriteOk"), 1);
    assert_eq!(static_int(&vm, b"nullSpriteRenderOk"), 1);
    assert_eq!(static_int(&vm, b"animWeightBlendOk"), 1);
    assert_eq!(static_int(&vm, b"loaderExtRefOk"), 1);
    assert_eq!(static_int(&vm, b"allOk"), 42);
}

#[test]
fn m3g_animation_contracts() {
    let vm = run_probe(
        "M3gTracksProbe",
        include_bytes!("../fixtures/compiled/M3gTracksProbe.class"),
    );
    assert_eq!(static_int(&vm, b"validationOk"), 1);
    assert_eq!(static_int(&vm, b"paletteOk"), 1);
    assert_eq!(static_int(&vm, b"checksumOk"), 1);
    assert_eq!(static_int(&vm, b"squadOk"), 1);
    assert_eq!(static_int(&vm, b"splineOk"), 1);
    assert_eq!(static_int(&vm, b"cropOk"), 1);
    assert_eq!(static_int(&vm, b"lightingOk"), 1);
    assert_eq!(static_int(&vm, b"colorsOk"), 1);
    assert_eq!(static_int(&vm, b"intervalOk"), 1);
}

fn run_probe(name: &str, class: &[u8]) -> MidletRuntime {
    use std::io::Write;

    let manifest = format!("Manifest-Version: 1.0\nMIDlet-Name: {name}\nMIDlet-Version: 1.0\nMIDlet-Vendor: Kilox Tests\nMicroEdition-Configuration: CLDC-1.1\nMicroEdition-Profile: MIDP-2.0\nMIDlet-1: {name}, , {name}\n\n");
    let filename = format!("{name}.class");
    let entries: &[(&str, &[u8])] = &[
        ("META-INF/MANIFEST.MF", manifest.as_bytes()),
        (&filename, class),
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

    let mut vm = MidletRuntime::new_from_package_with_limits(
        &suite,
        None,
        1,
        Surface::new(32, 32, 0).unwrap(),
        MidletHeapProfile::Large.into(),
    )
    .unwrap();
    assert_eq!(vm.run(2_000), Ok(SchedulerRunStop::Complete));
    vm.request_start().unwrap();
    let mut stop = Ok(SchedulerRunStop::BudgetExhausted);
    for _ in 0..30 {
        stop = vm.run(200_000);
        if stop != Ok(SchedulerRunStop::BudgetExhausted) {
            break;
        }
    }
    assert_eq!(stop, Ok(SchedulerRunStop::Complete));
    vm
}

#[test]
fn m3g_perf_opt_transform_node_orientation_and_skinned_mesh_regressions() {
    let vm = run_probe(
        "M3gPerfOptProbe",
        include_bytes!("../fixtures/compiled/M3gPerfOptProbe.class"),
    );
    assert_eq!(static_int(&vm, b"transformOk"), 1);
    assert_eq!(static_int(&vm, b"nodeTransformOk"), 1);
    assert_eq!(static_int(&vm, b"orientAnimOk"), 1);
    assert_eq!(static_int(&vm, b"skinnedMultiEntryOk"), 1);
    assert_eq!(static_int(&vm, b"skinnedDuplicateOk"), 1);
    assert_eq!(static_int(&vm, b"nodeAlignOk"), 1);
    assert_eq!(static_int(&vm, b"allOk"), 42);
}
