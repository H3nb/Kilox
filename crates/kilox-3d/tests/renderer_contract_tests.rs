// SPDX-License-Identifier: GPL-3.0-only

use kilox_3d::SoftwareRenderer3d;
use kilox_host::{
    Clear3d, DrawBatch3d, FilterMode, PipelineState3d, Point, PrimitiveKind, Rect, RenderError3d,
    RenderTarget3d, RenderTargetId, Renderer3d, Surface, TexEnvMode, TextureCoords3d,
    TextureFormat3d, TextureId, TextureKey, TextureUnitState, Viewport3d,
};

fn full_rect(width: u32, height: u32) -> Rect {
    Rect {
        origin: Point { x: 0, y: 0 },
        width,
        height,
    }
}

fn pixel(surface: &Surface, x: usize, y: usize) -> u32 {
    surface.pixels()[y * surface.dimensions().0 as usize + x]
}

#[test]
fn texture_retention_visits_owners_in_key_order() {
    for insertion_order in [[9, 2, 5], [5, 9, 2]] {
        let mut renderer = SoftwareRenderer3d::new();
        for levels in insertion_order {
            let key = TextureKey {
                id: TextureId::Gles { levels },
                version: 0,
            };
            renderer
                .sync_texture_levels(key, (1, 1), TextureFormat3d::Rgb24, &[&[0, 0, 0]])
                .unwrap();
        }
        let mut visited = Vec::new();
        renderer.retain_textures(&mut |owner| {
            visited.push(owner);
            owner != 5
        });
        assert_eq!(visited, [2, 5, 9]);
        for levels in visited {
            let key = TextureKey {
                id: TextureId::Gles { levels },
                version: 0,
            };
            assert_eq!(renderer.has_texture(key), levels != 5);
        }
    }
}

#[test]
fn authored_mips_are_sampled_and_invalid_replacement_keeps_the_previous_version() {
    let mut renderer = SoftwareRenderer3d::new();
    let key = TextureKey {
        id: TextureId::Gles { levels: 17 },
        version: 4,
    };
    let base = [127i8, 0, 0].repeat(16);
    let level_one = [0i8, 0, 127].repeat(4);
    let level_two = [0i8, -1, 0];
    renderer
        .sync_texture_levels(
            key,
            (4, 4),
            TextureFormat3d::Rgb24,
            &[&base, &level_one, &level_two],
        )
        .unwrap();
    let updated = TextureKey { version: 5, ..key };
    assert_eq!(
        renderer.sync_texture_levels(
            updated,
            (4, 4),
            TextureFormat3d::Rgb24,
            &[&base, &level_one, &level_two[..2]]
        ),
        Err(RenderError3d::InvalidTexture)
    );
    assert!(!renderer.has_texture(updated));
    assert!(renderer.has_texture(key));

    let mut unit = TextureUnitState::new(key);
    unit.env_mode = TexEnvMode::Replace;
    unit.min_filter = FilterMode::NearestMipmapNearest;
    let mut state = PipelineState3d {
        viewport: Viewport3d::full(8, 8),
        depth_test: false,
        textures: [Some(unit), None],
        ..PipelineState3d::default()
    };
    let positions = [[-1., -1., 0.], [1., -1., 0.], [1., 1., 0.], [-1., 1., 0.]];
    let uvs = [[0., 0.], [8., 0.], [8., 8.], [0., 8.]];
    let batch = DrawBatch3d {
        primitive: PrimitiveKind::Triangles,
        positions: &positions,
        position_w: None,
        normals: None,
        colors: None,
        default_color: [255; 4],
        tex_coords: [Some(TextureCoords3d::Uv(&uvs)), None],
        indices: Some(&[0, 1, 2, 0, 2, 3]),
    };
    let target = RenderTarget3d::Offscreen {
        id: RenderTargetId::LcduiImage(7),
        width: 8,
        height: 8,
    };
    let mut result = Surface::new(8, 8, 0).unwrap();
    renderer
        .draw_into(target, &mut result, None, full_rect(8, 8), &state, &batch)
        .unwrap();
    assert_eq!(pixel(&result, 4, 4), 0xff00_ff00);
    unit.min_filter = FilterMode::Nearest;
    state.textures[0] = Some(unit);
    renderer
        .draw_into(target, &mut result, None, full_rect(8, 8), &state, &batch)
        .unwrap();
    assert_eq!(pixel(&result, 4, 4), 0xff7f_0000);
}

#[test]
fn offscreen_pass_and_immediate_attachments_keep_independent_color_and_depth() {
    let mut renderer = SoftwareRenderer3d::new();
    let bound = RenderTarget3d::Offscreen {
        id: RenderTargetId::M3gPixels(9),
        width: 8,
        height: 8,
    };
    let immediate = RenderTarget3d::Offscreen {
        id: RenderTargetId::LcduiImage(9),
        width: 8,
        height: 8,
    };
    let clip = full_rect(8, 8);
    let state = PipelineState3d {
        viewport: Viewport3d::full(8, 8),
        ..PipelineState3d::default()
    };
    let mut first = Surface::new(8, 8, 0xff00_0000).unwrap();
    let mut second = first.clone();
    let wrong_size = Surface::new(2, 2, 0).unwrap();
    let empty = RenderTarget3d::Screen {
        width: 0,
        height: 8,
    };
    assert_eq!(
        renderer.begin_target(empty, clip, true, None),
        Err(RenderError3d::InvalidDimensions)
    );
    assert_eq!(
        renderer.begin_target(bound, clip, true, Some(&wrong_size)),
        Err(RenderError3d::TargetMismatch)
    );
    renderer
        .begin_target(bound, clip, true, Some(&first))
        .unwrap();
    assert_eq!(
        renderer.begin_target(immediate, clip, true, Some(&second)),
        Err(RenderError3d::TargetAlreadyActive)
    );
    renderer
        .clear(
            Clear3d {
                color: Some(0xff22_0044),
                depth: Some(1.0),
                ..Clear3d::default()
            },
            state.viewport,
            None,
        )
        .unwrap();
    let near = [[-1., -1., -0.5], [1., -1., -0.5], [0., 1., -0.5]];
    let far = [[-1., -1., 0.5], [1., -1., 0.5], [0., 1., 0.5]];
    let triangle = |positions, color| DrawBatch3d {
        primitive: PrimitiveKind::Triangles,
        positions,
        position_w: None,
        normals: None,
        colors: None,
        default_color: color,
        tex_coords: [None; 2],
        indices: None,
    };
    let red = triangle(&near, [255, 0, 0, 255]);
    let green = triangle(&far, [0, 255, 0, 255]);
    renderer.draw(&state, &red).unwrap();
    let mut depth = [1.0f32.to_bits(); 64];
    assert_eq!(
        renderer.draw_into(
            immediate,
            &mut second,
            Some(&mut depth[..32]),
            clip,
            &state,
            &red
        ),
        Err(RenderError3d::DepthAttachmentMismatch)
    );
    assert_eq!(pixel(&second, 4, 4), 0xff00_0000);
    renderer
        .draw_into(immediate, &mut second, Some(&mut depth), clip, &state, &red)
        .unwrap();
    renderer
        .draw_into(
            immediate,
            &mut second,
            Some(&mut depth),
            clip,
            &state,
            &green,
        )
        .unwrap();
    assert_eq!(pixel(&second, 4, 4), 0xffff_0000);
    assert_eq!(f32::from_bits(depth[4 * 8 + 4]), 0.25);
    renderer.draw(&state, &green).unwrap();
    assert_eq!(
        renderer.end_target(immediate, Some(&mut second)),
        Err(RenderError3d::TargetMismatch)
    );
    renderer.end_target(bound, Some(&mut first)).unwrap();
    assert_eq!(pixel(&first, 4, 4), 0xffff_0000);
    assert_eq!(pixel(&first, 0, 0), 0xff22_0044);
    assert_eq!(pixel(&second, 0, 0), 0xff00_0000);

    renderer
        .begin_target(bound, clip, true, Some(&first))
        .unwrap();
    renderer.invalidate_caches();
    assert_eq!(
        renderer.clear(Clear3d::default(), state.viewport, None),
        Err(RenderError3d::NoActiveTarget)
    );
    assert_eq!(
        renderer.end_target(bound, Some(&mut first)),
        Err(RenderError3d::NoActiveTarget)
    );
    renderer
        .begin_target(immediate, clip, true, Some(&second))
        .unwrap();
    renderer.draw(&state, &green).unwrap();
    renderer.end_target(immediate, Some(&mut second)).unwrap();
    assert_eq!(pixel(&second, 4, 4), 0xff00_ff00);
    assert_eq!(pixel(&first, 4, 4), 0xffff_0000);
}
