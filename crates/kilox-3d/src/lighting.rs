// SPDX-License-Identifier: GPL-3.0-only
//! Fixed-function OpenGL ES 1.1 / M3G 1.1 vertex lighting + Mascot v3 toon quantization.

use crate::math::{clamp01, vec3_add, vec3_dot, vec3_length, vec3_normalize, vec3_sub};
use kilox_host::{LightKind, PipelineState3d, ShadingMode, MAX_LIGHTS};

/// Evaluates fixed-function per-vertex lighting in eye space.
///
/// `vertex_color` is normalized `[R, G, B, A]` from the vertex color attribute (or
/// `default_color`), used when `state.lighting_enabled == false` or `state.color_material == true`.
/// `flip_normal` flips the surface normal for back-facing polygons when `two_sided_lighting` is on.
pub(crate) fn shade_vertex(
    state: &PipelineState3d,
    eye_pos: [f32; 3],
    eye_normal: [f32; 3],
    vertex_color: [f32; 4],
    flip_normal: bool,
) -> [f32; 4] {
    if !state.lighting_enabled {
        return vertex_color;
    }

    let mut normal = if state.normalize_normals {
        vec3_normalize(eye_normal)
    } else {
        eye_normal
    };
    if flip_normal {
        normal = [-normal[0], -normal[1], -normal[2]];
    }

    let mat = &state.material;
    let (mat_ambient, mat_diffuse) = if state.color_material {
        (vertex_color, vertex_color)
    } else {
        (mat.ambient, mat.diffuse)
    };

    if let ShadingMode::Toon {
        threshold,
        high,
        low,
    } = state.shading
    {
        let active_lights = usize::from(state.light_count).min(MAX_LIGHTS);
        let mut intensity = state.global_ambient[0];
        for light in &state.lights[..active_lights] {
            match light.kind {
                LightKind::Ambient => intensity += light.ambient[0],
                LightKind::Directional => {
                    let dir =
                        vec3_normalize([light.position[0], light.position[1], light.position[2]]);
                    let ndotl = vec3_dot(normal, dir).max(0.0);
                    intensity += light.diffuse[0] * ndotl;
                }
                LightKind::Point | LightKind::Spot => {}
            }
        }
        let scale = if intensity.clamp(0.0, 1.0) >= threshold {
            high
        } else {
            low
        };
        return [
            clamp01(mat_diffuse[0] * scale),
            clamp01(mat_diffuse[1] * scale),
            clamp01(mat_diffuse[2] * scale),
            clamp01(mat_diffuse[3]),
        ];
    }

    let mut out = [
        mat.emissive[0] + mat_ambient[0] * state.global_ambient[0],
        mat.emissive[1] + mat_ambient[1] * state.global_ambient[1],
        mat.emissive[2] + mat_ambient[2] * state.global_ambient[2],
        clamp01(mat_diffuse[3]),
    ];

    let view_dir = if state.local_viewer {
        vec3_normalize([-eye_pos[0], -eye_pos[1], -eye_pos[2]])
    } else {
        [0.0, 0.0, 1.0]
    };

    let active_lights = usize::from(state.light_count).min(MAX_LIGHTS);
    for light in &state.lights[..active_lights] {
        if light.kind == LightKind::Ambient {
            for c in 0..3 {
                out[c] += mat_ambient[c] * light.ambient[c];
            }
            continue;
        }

        let (light_dir, attenuation) = match light.kind {
            LightKind::Directional => (
                vec3_normalize([light.position[0], light.position[1], light.position[2]]),
                1.0f32,
            ),
            LightKind::Point | LightKind::Spot => {
                let to_light = vec3_sub(
                    [light.position[0], light.position[1], light.position[2]],
                    eye_pos,
                );
                let dist = vec3_length(to_light);
                let dir = if dist > 1e-12 {
                    let inv = 1.0 / dist;
                    [to_light[0] * inv, to_light[1] * inv, to_light[2] * inv]
                } else {
                    [0.0, 0.0, 1.0]
                };
                let denom = light.attenuation[0]
                    + light.attenuation[1] * dist
                    + light.attenuation[2] * dist * dist;
                let dist_att = if denom > 1e-12 { 1.0 / denom } else { 1.0 };

                let spot_att = if light.kind == LightKind::Spot && light.spot_cutoff_deg < 180.0 {
                    let spot_dir = vec3_normalize(light.spot_direction);
                    let cos_angle = vec3_dot([-dir[0], -dir[1], -dir[2]], spot_dir);
                    let cos_cutoff = light.spot_cutoff_deg.clamp(0.0, 90.0).to_radians().cos();
                    if cos_angle < cos_cutoff {
                        0.0
                    } else if light.spot_exponent > 0.0 {
                        cos_angle.max(0.0).powf(light.spot_exponent)
                    } else {
                        1.0
                    }
                } else {
                    1.0
                };
                (dir, dist_att * spot_att)
            }
            LightKind::Ambient => unreachable!(),
        };

        if attenuation <= 0.0 {
            continue;
        }

        let raw_ndotl = vec3_dot(normal, light_dir).max(0.0);
        let ndotl = match state.shading {
            ShadingMode::Toon {
                threshold,
                high,
                low,
            } => {
                if raw_ndotl >= threshold {
                    high
                } else {
                    low
                }
            }
            ShadingMode::Flat | ShadingMode::Smooth => raw_ndotl,
        };

        let spec_factor = if raw_ndotl > 0.0
            && (mat.specular[0] > 0.0 || mat.specular[1] > 0.0 || mat.specular[2] > 0.0)
        {
            let half_vec = vec3_normalize(vec3_add(light_dir, view_dir));
            let ndoth = vec3_dot(normal, half_vec).max(0.0);
            if mat.shininess > 0.0 {
                ndoth.powf(mat.shininess)
            } else {
                1.0
            }
        } else {
            0.0
        };

        for c in 0..3 {
            let ambient = mat_ambient[c] * light.ambient[c];
            let diffuse = mat_diffuse[c] * light.diffuse[c] * ndotl;
            let specular = mat.specular[c] * light.specular[c] * spec_factor;
            out[c] += attenuation * (ambient + diffuse + specular);
        }
    }

    [
        clamp01(out[0]),
        clamp01(out[1]),
        clamp01(out[2]),
        clamp01(out[3]),
    ]
}
