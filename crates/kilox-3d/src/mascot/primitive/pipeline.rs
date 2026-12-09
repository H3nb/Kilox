// SPDX-License-Identifier: GPL-3.0-only
use kilox_host::{
    BlendEquation, BlendFactor, BlendFunc, CompareFunc, Light3d, LightKind, PipelineState3d, Point,
    ShadingMode, Viewport3d,
};

pub(super) fn quad_indices(face: usize, out: &mut Vec<u16>) {
    let i = (face * 4) as u16;
    out.extend([i, i + 1, i + 2, i, i + 2, i + 3]);
}

#[allow(clippy::too_many_arguments)]
pub(super) fn sprite(
    [x, y, z]: [f32; 3],
    [w, h, angle, left, top, right, bottom, flags]: &[i32; 8],
    pipeline: &PipelineState3d,
    size: (u32, u32),
    local_scale: (f32, f32),
    near: f32,
    tex_size: Option<(u32, u32)>,
    positions: &mut Vec<[f32; 3]>,
    uv: &mut Vec<[f32; 2]>,
) -> bool {
    if !x.is_finite() || !y.is_finite() || !z.is_finite() {
        return false;
    }
    let angle = (*angle & 4095) as f32 * (std::f32::consts::TAU / 4096.0);
    let (s, c) = angle.sin_cos();
    let (width, height) = (size.0 as f32, size.1 as f32);
    let persp = pipeline.projection[11] != 0.0;
    let pixel_units = flags & 1 != 0;
    let no_pers = flags & 2 != 0;
    let (scale_x, scale_y) = if pixel_units {
        let denom_x = width * pipeline.projection[0];
        let denom_y = height * pipeline.projection[5];
        if !denom_x.is_finite()
            || !denom_y.is_finite()
            || denom_x.abs() <= 1e-12
            || denom_y.abs() <= 1e-12
        {
            return false;
        }
        let inv_x = 2.0 / denom_x;
        let inv_y = -2.0 / denom_y;
        let zoom = if persp {
            if no_pers {
                z
            } else {
                near
            }
        } else {
            1.0
        };
        (inv_x * zoom, inv_y * zoom)
    } else {
        let zoom = if persp && no_pers { z / near } else { 1.0 };
        let y_sign = -pipeline.projection[5].signum();
        (local_scale.0 * zoom, y_sign * local_scale.1 * zoom)
    };
    if !scale_x.is_finite() || !scale_y.is_finite() {
        return false;
    }
    let (w, h) = (*w as f32 * 0.5, *h as f32 * 0.5);
    let mut corners = [[0.0f32; 3]; 4];
    for (dst, (dx, dy)) in corners.iter_mut().zip([(-w, -h), (w, -h), (w, h), (-w, h)]) {
        let px = x + (dx * c - dy * s) * scale_x;
        let py = y + (dx * s + dy * c) * scale_y;
        if !px.is_finite() || !py.is_finite() {
            return false;
        }
        *dst = [px, py, z];
    }
    positions.extend_from_slice(&corners);
    if let Some((width, height)) = tex_size {
        for (u, v) in [
            (*left, *top),
            (*right, *top),
            (*right, *bottom),
            (*left, *bottom),
        ] {
            uv.push([u as f32 / width as f32, v as f32 / height as f32]);
        }
    }
    true
}

pub(super) fn resolve_aspect_pair(a: f32, b: f32, width: f32, height: f32) -> Option<(f32, f32)> {
    if a > 0.0 && b > 0.0 {
        Some((a, b))
    } else if a > 0.0 && b == 0.0 {
        Some((a, a * height / width))
    } else if a == 0.0 && b > 0.0 {
        Some((b * width / height, b))
    } else {
        None
    }
}

pub(super) fn pipeline(
    state: &[i32; 34],
    (w, h): (u32, u32),
    translation: Point,
) -> Option<PipelineState3d> {
    let (width, height) = (w as f32, h as f32);
    if w == 0 || h == 0 {
        return None;
    }
    let command = state[32];
    let model_view = std::array::from_fn(|i| {
        let row = i % 4;
        let col = i / 4;
        if row == 3 {
            return if i == 15 { 1.0 } else { 0.0 };
        }
        let value = state[row * 4 + col] as f32;
        if col == 3 {
            value
        } else {
            value / 4096.0
        }
    });
    let x = 2.0 * (state[17] as f32 + state[19] as f32 + translation.x as f32) / width - 1.0;
    let y = 1.0 - 2.0 * (state[18] as f32 + state[20] as f32 + translation.y as f32) / height;
    let (a, b) = (state[13] as f32, state[14] as f32);
    let projection = match state[12] {
        0 | 1 => {
            let (sx, sy) = if state[12] == 0 {
                (a / 4096.0, b / 4096.0)
            } else if let Some((pw, ph)) = resolve_aspect_pair(a, b, width, height) {
                (width / pw, height / ph)
            } else {
                (0.0, 0.0)
            };
            [
                2.0 * sx / width,
                0.0,
                0.0,
                0.0,
                0.0,
                -2.0 * sy / height,
                0.0,
                0.0,
                0.0,
                0.0,
                1.0 / 32768.0,
                0.0,
                x,
                y,
                0.0,
                1.0,
            ]
        }
        2 | 3 => {
            let (near, far) = (state[15] as f32, state[16] as f32);
            if near <= 0.0 || far <= near {
                return None;
            }
            let (sx, sy) = if state[12] == 2 {
                let f = 1.0 / (a * (std::f32::consts::PI / 4096.0)).tan();
                (f * height / width, f)
            } else if let Some((pw, ph)) = resolve_aspect_pair(a, b, width, height) {
                (8192.0 * near / pw, 8192.0 * near / ph)
            } else {
                (0.0, 0.0)
            };
            [
                sx,
                0.0,
                0.0,
                0.0,
                0.0,
                -sy,
                0.0,
                0.0,
                x,
                y,
                (far + near) / (far - near),
                1.0,
                0.0,
                0.0,
                -2.0 * far * near / (far - near),
                0.0,
            ]
        }
        _ => return None,
    };
    let mut pipeline = PipelineState3d {
        viewport: Viewport3d {
            width: w,
            height: h,
            ..Viewport3d::default()
        },
        model_view,
        projection,
        depth_func: CompareFunc::Lequal,
        alpha_test: (command & 0x10 != 0).then_some((CompareFunc::Greater, 0.0)),
        color_material: true,
        ..PipelineState3d::default()
    };
    if state[21] != 0 {
        let blend = match command & 0x60 {
            0x20 => Some(BlendFunc::ALPHA),
            0x40 => Some(BlendFunc::simple(
                BlendFactor::One,
                BlendFactor::One,
                BlendEquation::Add,
            )),
            0x60 => Some(BlendFunc::simple(
                BlendFactor::One,
                BlendFactor::One,
                BlendEquation::ReverseSubtract,
            )),
            _ => None,
        };
        pipeline.blend = blend.map(|b| BlendFunc {
            src_alpha: BlendFactor::Zero,
            dst_alpha: BlendFactor::One,
            ..b
        });
        if pipeline.blend.is_some() {
            pipeline.depth_write = false;
        }
    }
    if state[26] != 0 && command & 1 != 0 {
        pipeline.lighting_enabled = true;
        let intensity = (state[30] as f32 / 4096.0).clamp(0.0, 1.0);
        let ambient = (state[31] as f32 / 4096.0).clamp(0.0, 1.0);
        pipeline.global_ambient = [ambient, ambient, ambient, 1.0];
        pipeline.lights[0] = Light3d {
            kind: LightKind::Directional,
            position: [state[27] as f32, state[28] as f32, state[29] as f32, 0.0],
            diffuse: [intensity, intensity, intensity, 1.0],
            ..Light3d::default()
        };
        pipeline.light_count = 1;
        if state[22] == 1 {
            pipeline.shading = ShadingMode::Toon {
                threshold: state[23] as f32 / 255.0,
                high: state[24] as f32 / 255.0,
                low: state[25] as f32 / 255.0,
            };
        }
    }
    Some(pipeline)
}
