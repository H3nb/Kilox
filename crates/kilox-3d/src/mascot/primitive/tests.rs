// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::mascot::{Mbac, Mtra};

fn lit_state() -> [i32; 34] {
    let mut s = [0i32; 34];
    s[0] = 4096;
    s[5] = 4096;
    s[10] = 4096;
    s[13] = 4096;
    s[14] = 4096;
    s[26] = 1; // light present
    s[27] = 0;
    s[28] = 0;
    s[29] = 4096;
    s[30] = 4096;
    s[32] = 1; // PATTR_LIGHTING
    s
}

fn push_u16(out: &mut Vec<i8>, v: u16) {
    for b in v.to_le_bytes() {
        out.push(b as i8);
    }
}

#[test]
fn rotated_bind_bone_matches_static_and_identity_action_normals() {
    // Uncompressed v4 with 2 bones:
    // bone 0: root rotated +90 deg around Y (3 vertices: triangle in local XY -> YZ in bind world)
    // bone 1: child of bone 0 with +90 deg around Z (3 vertices)
    let mut mbac_bytes = Vec::new();
    mbac_bytes.extend_from_slice(&[b'M' as i8, b'B' as i8, 4, 0, 1, 0, 3, 1]);
    for w in [6u16, 0, 0, 2, 2, 0, 1] {
        push_u16(&mut mbac_bytes, w);
    }
    // Vertices in local bone space (triangle facing +Z in local space for bone 0, so +X in bind world)
    for v in [
        0i16, 0, 0, 4, 0, 0, 0, 4, 0, // bone 0
        0, 0, 0, 4, 0, 0, 0, 4, 0, // bone 1
    ] {
        push_u16(&mut mbac_bytes, v as u16);
    }
    // Two flat triangles
    for (color, a, b, c) in [(0x00ff_0000u32, 0u16, 1, 2), (0x0000_ff00u32, 3, 4, 5)] {
        for by in color.to_le_bytes() {
            mbac_bytes.push(by as i8);
        }
        push_u16(&mut mbac_bytes, a);
        push_u16(&mut mbac_bytes, b);
        push_u16(&mut mbac_bytes, c);
    }
    // Bone 0: +90 deg Y rotation -> local +Z maps to +X
    for w in [
        3i16, -1, //
        0, 0, 4096, 0, //
        0, 4096, 0, 0, //
        -4096, 0, 0, 0, //
    ] {
        push_u16(&mut mbac_bytes, w as u16);
    }
    // Bone 1: child of bone 0, +90 deg Z rotation
    for w in [
        3i16, 0, //
        0, -4096, 0, 0, //
        4096, 0, 0, 0, //
        0, 0, 4096, 0, //
    ] {
        push_u16(&mut mbac_bytes, w as u16);
    }

    let model = Mbac::parse(&mbac_bytes)
        .expect("valid MBAC")
        .decode()
        .expect("decoded MBAC");

    // Identity MTRA for 2 bones
    let mut mtra_bytes = Vec::new();
    mtra_bytes.extend_from_slice(&[b'M' as i8, b'T' as i8]);
    push_u16(&mut mtra_bytes, 3);
    push_u16(&mut mtra_bytes, 1);
    push_u16(&mut mtra_bytes, 2);
    push_u16(&mut mtra_bytes, 1); // 1 frame
    mtra_bytes.push(0); // bone 0 identity
    mtra_bytes.push(0); // bone 1 identity
    let action = Mtra::parse(&mtra_bytes)
        .expect("valid MTRA")
        .decode()
        .expect("decoded MTRA");

    let state = lit_state();
    let static_batches = prepare_model(
        &state,
        &model,
        (32, 32),
        Point { x: 0, y: 0 },
        &[],
        None,
        None,
    )
    .expect("static prepare");
    let anim_batches = prepare_model(
        &state,
        &model,
        (32, 32),
        Point { x: 0, y: 0 },
        &[],
        None,
        Some(ModelPosture {
            action_table: &action,
            action: 0,
            frame_fixed: 0,
        }),
    )
    .expect("identity action prepare");

    let static_batch = static_batches[0].batch();
    let anim_batch = anim_batches[0].batch();
    assert_eq!(static_batch.positions, anim_batch.positions);
    let sn = static_batch.normals.expect("static normals");
    let an = anim_batch.normals.expect("anim normals");
    assert_eq!(sn.len(), 6);
    for (a, b) in sn.iter().zip(an.iter()) {
        for c in 0..3 {
            assert!((a[c] - b[c]).abs() < 1e-4, "static {a:?} != anim {b:?}");
        }
    }
    // Bone 0 triangle normal in bind-world must point along +X (not rotated twice!)
    assert!((sn[0][0] - 1.0).abs() < 1e-3 && sn[0][1].abs() < 1e-3 && sn[0][2].abs() < 1e-3);
}

#[test]
fn nonuniform_scale_bone_uses_inverse_transpose_and_singular_bone_stays_finite() {
    // Model with 1 bone: authored local normal (1, 1, 0) normalized, bone scaled (2, 1, 1).
    let mut mbac_bytes = Vec::new();
    mbac_bytes.extend_from_slice(&[b'M' as i8, b'B' as i8, 4, 0, 1, 1, 3, 1]);
    for w in [3u16, 0, 0, 1, 1, 0, 1] {
        push_u16(&mut mbac_bytes, w);
    }
    for v in [0i16, 0, 0, 4, 0, 0, 0, 4, 0] {
        push_u16(&mut mbac_bytes, v as u16);
    }
    // Authored local normals: (2896, 2896, 0) ~ (1/sqrt(2), 1/sqrt(2), 0)
    for _ in 0..3 {
        push_u16(&mut mbac_bytes, 2896);
        push_u16(&mut mbac_bytes, 2896);
        push_u16(&mut mbac_bytes, 0);
    }
    for by in 0x00ff_ffffu32.to_le_bytes() {
        mbac_bytes.push(by as i8);
    }
    for idx in [0u16, 1, 2] {
        push_u16(&mut mbac_bytes, idx);
    }
    // Non-uniform scale (2, 1, 1) -> diag(8192, 4096, 4096)
    for w in [
        3i16, -1, //
        8192, 0, 0, 0, //
        0, 4096, 0, 0, //
        0, 0, 4096, 0, //
    ] {
        push_u16(&mut mbac_bytes, w as u16);
    }

    let mut model = Mbac::parse(&mbac_bytes).unwrap().decode().unwrap();
    let state = lit_state();
    let batches = prepare_model(
        &state,
        &model,
        (16, 16),
        Point { x: 0, y: 0 },
        &[],
        None,
        None,
    )
    .unwrap();
    let n = batches[0].batch().normals.unwrap()[0];
    // Inverse-transpose scales X by 0.5 and Y by 1.0 -> normal proportional to (0.5, 1.0, 0)
    assert!(
        n[1] > n[0] * 1.9,
        "expected inverse-transpose normal, got {n:?}"
    );

    // Now zero out bone X scale (singular matrix) -> must remain finite without NaN.
    let bone_off = MODEL_HEADER_WORDS + 3 * 6;
    model[bone_off + 2] = 0;
    let singular_batches = prepare_model(
        &state,
        &model,
        (16, 16),
        Point { x: 0, y: 0 },
        &[],
        None,
        None,
    )
    .unwrap();
    for n in singular_batches[0].batch().normals.unwrap() {
        assert!(n.iter().all(|c| c.is_finite()), "non-finite normal {n:?}");
    }
}

#[test]
fn zero_scale_pixel_sprite_skips_nonfinite_geometry_safely() {
    let mut state = [0i32; 34];
    state[0] = 4096;
    state[5] = 4096;
    state[10] = 4096;
    state[12] = 0; // parallel scale = (0, 0) -> projection[0]=0, projection[5]=0
    state[32] = 0x0500_2000; // PRIMITVE_POINT_SPRITES | PDATA_POINT_SPRITE_PARAMS_PER_FACE
    state[33] = 1;
    let vertices = [0, 0, 0];
    let params = [8, 8, 0, 0, 0, 8, 8, 1]; // flags=1 -> POINT_SPRITE_PIXEL_SIZE
    let prepared = prepare(
        &state,
        PrimitiveArrays {
            vertices: &vertices,
            normals: &[],
            coordinates: &params,
            colors: &[],
        },
        (16, 16),
        Point { x: 0, y: 0 },
        None,
        None,
    )
    .expect("prepares cleanly");
    assert!(prepared.batch().positions.is_empty());
    assert!(prepared.batch().indices.is_none());
}

#[test]
fn parallel_and_perspective_projections_both_map_positive_eye_y_downward() {
    for mode in [0, 1, 2, 3] {
        let mut state = [0i32; 34];
        state[0] = 4096;
        state[5] = 4096;
        state[10] = 4096;
        state[12] = mode;
        state[13] = if mode == 2 { 512 } else { 4096 };
        state[14] = if mode == 2 { 0 } else { 4096 };
        state[15] = 16;
        state[16] = 4096;
        state[17] = 120;
        state[18] = 160;
        let pipe = pipeline(&state, (240, 320), Point { x: 0, y: 0 }).expect("valid pipeline");
        assert!(
            pipe.projection[0] > 0.0 && pipe.projection[5] < 0.0,
            "mode {mode} projection diagonal wrong: [{}, {}]",
            pipe.projection[0],
            pipe.projection[5]
        );
    }
}

#[test]
fn zero_dimension_projection_derives_aspect_from_nonzero_axis_without_blowup() {
    // Parallel size (240, 0) on 240x320 -> height derives to 320 -> sy = 1.0 -> proj[5] = -2/320
    let mut s_par = [0i32; 34];
    s_par[0] = 4096;
    s_par[5] = 4096;
    s_par[10] = 4096;
    s_par[12] = 1;
    s_par[13] = 240;
    s_par[14] = 0;
    let p_par = pipeline(&s_par, (240, 320), Point { x: 0, y: 0 }).unwrap();
    assert!((p_par.projection[0] - 2.0 / 240.0).abs() < 1e-6);
    assert!((p_par.projection[5] - (-2.0 / 320.0)).abs() < 1e-6);

    // Perspective WH (near=100, width=4096*200, height=0) on 240x320 -> height = 4096*200*(320/240)
    let mut s_pers = [0i32; 34];
    s_pers[0] = 4096;
    s_pers[5] = 4096;
    s_pers[10] = 4096;
    s_pers[12] = 3;
    s_pers[13] = 4096 * 200;
    s_pers[14] = 0;
    s_pers[15] = 100;
    s_pers[16] = 4096;
    let p_pers = pipeline(&s_pers, (240, 320), Point { x: 0, y: 0 }).unwrap();
    assert!((p_pers.projection[0] - 1.0).abs() < 1e-6);
    assert!((p_pers.projection[5] - (-0.75)).abs() < 1e-6);

    // Both zero -> safe 0.0 scale without 8192x blowup
    s_pers[13] = 0;
    let p_zero = pipeline(&s_pers, (240, 320), Point { x: 0, y: 0 }).unwrap();
    assert_eq!(p_zero.projection[0], 0.0);
    assert_eq!(p_zero.projection[5], 0.0);
}

#[test]
fn point_sprite_local_and_pixel_flags_scale_consistently() {
    let mut base = [0i32; 34];
    // Scale 0.25 with Y flipped (as in Le Mans.jar)
    base[0] = 1024;
    base[5] = -1024;
    base[10] = 1024;
    base[12] = 3;
    base[13] = 4096 * 120;
    base[14] = 4096 * 160;
    base[15] = 100;
    base[16] = 4096;
    base[17] = 120;
    base[18] = 160;
    base[32] = 0x0500_2000;
    base[33] = 1;

    // 1. LOCAL_SIZE (flags=0) scales by model_view column scale (0.25) and maps corner 0 to top-left
    let local = prepare(
        &base,
        PrimitiveArrays {
            vertices: &[0, 0, 800],
            normals: &[],
            coordinates: &[40, 20, 0, 0, 0, 8, 8, 0],
            colors: &[],
        },
        (240, 320),
        Point { x: 0, y: 0 },
        None,
        None,
    )
    .unwrap();
    let pos = local.batch().positions;
    // 40 * 0.25 = 10 wide -> half-width 5; 20 * 0.25 = 5 tall -> half-height 2.5
    assert!((pos[0][0] - (-5.0)).abs() < 1e-5);
    assert!((pos[1][0] - 5.0).abs() < 1e-5);
    assert!((pos[0][1] - (-2.5)).abs() < 1e-5);
    assert!((pos[2][1] - 2.5).abs() < 1e-5);

    // 2. PIXEL_SIZE (flags=1) vs PIXEL_SIZE | NO_PERS (flags=3) at z = 2 * near (local 800 * 0.25 = 200)
    let persp_px = prepare(
        &base,
        PrimitiveArrays {
            vertices: &[0, 0, 800],
            normals: &[],
            coordinates: &[20, 20, 0, 0, 0, 8, 8, 1],
            colors: &[],
        },
        (240, 320),
        Point { x: 0, y: 0 },
        None,
        None,
    )
    .unwrap();
    let no_pers_px = prepare(
        &base,
        PrimitiveArrays {
            vertices: &[0, 0, 800],
            normals: &[],
            coordinates: &[20, 20, 0, 0, 0, 8, 8, 3],
            colors: &[],
        },
        (240, 320),
        Point { x: 0, y: 0 },
        None,
        None,
    )
    .unwrap();
    let pp = persp_px.batch().positions;
    let np = no_pers_px.batch().positions;
    // At z = 2 * near, NO_PERS eye extent is 2x the PERSPECTIVE pixel-size extent
    assert!((np[1][0] - np[0][0] - 2.0 * (pp[1][0] - pp[0][0])).abs() < 1e-4);
    // Check actual projected pixel width for NO_PERS equals requested 20 px
    let proj = no_pers_px.pipeline.projection;
    let screen_w = ((np[1][0] - np[0][0]) * proj[0] / np[0][2]) * (240.0 * 0.5);
    let screen_h = (-(np[2][1] - np[0][1]) * proj[5] / np[0][2]) * (320.0 * 0.5);
    assert!((screen_w - 20.0).abs() < 1e-4, "screen_w={screen_w}");
    assert!((screen_h - 20.0).abs() < 1e-4, "screen_h={screen_h}");
}

#[test]
fn mixed_mbac_materials_split_opaque_and_colorkey_batches() {
    let mut model = vec![
        4,
        0,
        2,
        0,
        0,
        1,
        1,
        MODEL_FLAG_POLY_MATERIALS, // header
        0,
        0,
        0,
        4,
        0,
        0,
        0,
        4,
        0,
        4,
        4,
        0, // 4 vertices
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0, // 4 normals
        4,
        -1,
        4096,
        0,
        0,
        0,
        0,
        4096,
        0,
        0,
        0,
        0,
        4096,
        0, // 1 bone
    ];
    // 2 textured quads (8 corner words)
    model.extend([
        0x0000_0000,
        0x0001_0100,
        0x0002_0001,
        0x0003_0101,
        0x0000_0000,
        0x0001_0100,
        0x0002_0001,
        0x0003_0101,
    ]);
    // materials: quad 0 opaque (0x220), quad 1 colorkey (0x231)
    model.extend([0x220, 0x231]);

    let mut state = lit_state();
    state[32] = 0;
    let tex = PrimitiveTexture {
        unit: TextureUnitState::new(kilox_host::TextureKey {
            id: kilox_host::TextureId::Gles { levels: 12 },
            version: 0,
        }),
        dimensions: (8, 8),
    };
    let batches = prepare_model(
        &state,
        &model,
        (32, 32),
        Point { x: 0, y: 0 },
        &[tex],
        None,
        None,
    )
    .expect("mixed model prepares");
    assert_eq!(batches.len(), 2);
    assert!(!batches[0].uses_color_key());
    assert_eq!(batches[0].pipeline.textures[0].unwrap().texture.version, 0);
    assert!(batches[1].uses_color_key());
    assert_eq!(batches[1].pipeline.textures[0].unwrap().texture.version, 1);
}

#[test]
fn translucent_blend_modes_disable_depth_write_only_when_transparency_enabled() {
    let mut state = lit_state();
    for (transparency, cmd_blend, expect_depth_write) in [
        (0, 0x00, true),
        (0, 0x20, true),
        (1, 0x00, true),
        (1, 0x20, false),
        (1, 0x40, false),
        (1, 0x60, false),
    ] {
        state[21] = transparency;
        state[32] = cmd_blend;
        let p = pipeline(&state, (32, 32), Point { x: 0, y: 0 }).expect("valid pipeline");
        assert_eq!(
            p.depth_write, expect_depth_write,
            "transparency={transparency} cmd_blend=0x{cmd_blend:02x}"
        );
        assert_eq!(p.blend.is_some(), !expect_depth_write);
    }
}

#[test]
fn mbac_material_bit0_controls_backface_culling() {
    use crate::SoftwareRenderer3d;
    use kilox_host::{Rect, Surface};

    // 3 vertices, 2 tex_tris, 0 tex_quads, 0 flat, 1 pattern, 1 bone, POLY_MATERIALS
    let mut model = vec![3, 2, 0, 0, 0, 1, 1, MODEL_FLAG_POLY_MATERIALS];
    // Vertices (0,0,0), (12,0,0), (0,12,0): in Mascot +Y down coords, [0,2,1] is CCW (back-facing for Winding::Cw).
    model.extend([0, 0, 0, 12, 0, 0, 0, 12, 0]);
    model.extend([0; 9]); // 3 normals
    model.extend([3, -1, 4096, 0, 0, 0, 0, 4096, 0, 0, 0, 0, 4096, 0]); // 1 bone
                                                                        // Tri 0: [0, 2, 1], Tri 1: [0, 2, 1]
    model.extend([0x0000_0000, 0x0002_0001, 0x0001_0100]);
    model.extend([0x0000_0000, 0x0002_0001, 0x0001_0100]);
    // Materials: tri 0 single-sided opaque (0x20), tri 1 double-sided opaque (0x21).
    model.extend([0x20, 0x21]);

    let mut state = lit_state();
    state[32] = 0;
    let tex = PrimitiveTexture {
        unit: TextureUnitState::new(kilox_host::TextureKey {
            id: kilox_host::TextureId::Gles { levels: 12 },
            version: 0,
        }),
        dimensions: (8, 8),
    };
    let batches = prepare_model(
        &state,
        &model,
        (32, 32),
        Point { x: 16, y: 16 },
        &[tex],
        None,
        None,
    )
    .expect("model with culling flags prepares");
    assert_eq!(batches.len(), 2);
    assert_eq!(batches[0].pipeline.cull_mode, CullMode::Back);
    assert_eq!(batches[0].pipeline.front_face, Winding::Cw);
    assert!(!batches[0].uses_color_key());
    assert_eq!(batches[1].pipeline.cull_mode, CullMode::None);
    assert_eq!(batches[1].pipeline.front_face, Winding::Cw);
    assert!(!batches[1].uses_color_key());

    // Rasterize back-facing [0, 2, 1] without texture so fallback color tests visibility directly.
    let unlit_batches = prepare_model(
        &state,
        &model,
        (32, 32),
        Point { x: 16, y: 16 },
        &[],
        None,
        None,
    )
    .expect("untextured model prepares");
    let clip = Rect {
        origin: Point { x: 0, y: 0 },
        width: 32,
        height: 32,
    };
    use kilox_host::Renderer3d;
    let mut renderer = SoftwareRenderer3d::new();
    let mut surface_single = Surface::new(32, 32, 0xff00_0000).expect("surface");
    let b0 = unlit_batches[0].batch();
    renderer
        .draw_into(
            kilox_host::RenderTarget3d::Screen {
                width: 32,
                height: 32,
            },
            &mut surface_single,
            None,
            clip,
            &unlit_batches[0].pipeline,
            &b0,
        )
        .unwrap();
    assert_eq!(surface_single.pixels()[18 * 32 + 18], 0xff00_0000);

    let mut surface_double = Surface::new(32, 32, 0xff00_0000).expect("surface");
    let b1 = unlit_batches[1].batch();
    renderer
        .draw_into(
            kilox_host::RenderTarget3d::Screen {
                width: 32,
                height: 32,
            },
            &mut surface_double,
            None,
            clip,
            &unlit_batches[1].pipeline,
            &b1,
        )
        .unwrap();
    assert_eq!(surface_double.pixels()[18 * 32 + 18], 0xffff_ffff);
}
