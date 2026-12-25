// SPDX-License-Identifier: MPL-2.0

use kilox_host::{
    BlendFunc, CompareFunc, CullMode, DrawBatch3d, FilterMode, FogMode, FogState, Light3d,
    Material3d, PipelineState3d, PrimitiveKind, Renderer3d, ShadingMode, TexEnvMode, TexGenMode,
    TextureId, TextureKey, TextureUnitState, TextureUpload, Viewport3d, Winding, WrapMode,
    MAX_LIGHTS, MAX_TEX_UNITS,
};

use crate::profile::native_api::{self, m3g_pass, NativeFault};
use kilox_vm::execution::{ExecutionError, IntMachine, Value};

use super::image::{
    byte_array_slice, float_array_slice, int_array_slice, local_value, map_texture_format,
    short_array_slice,
};
use super::lighting;
use m3g_pass::M3gRuntime;

pub(in crate::profile::natives) fn draw_batch(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    if let Some(midp) = machine
        .profile
        .as_any_mut()
        .downcast_mut::<crate::profile::midp_profile::MidpProfileState>()
    {
        midp.perf_stats.m3g_render_calls = midp.perf_stats.m3g_render_calls.saturating_add(1);
    }
    let mut rt = m3g_pass::exchange_runtime(machine, None)?.unwrap_or_default();
    let mut renderer = native_api::take_renderer(machine)?;
    let result = draw_batch_with_runtime(machine, frame_index, &mut rt, &mut *renderer);
    native_api::set_renderer(machine, renderer)?;
    m3g_pass::exchange_runtime(machine, Some(rt))?;
    result
}

fn draw_batch_with_runtime(
    machine: &IntMachine,
    frame_index: usize,
    rt: &mut M3gRuntime,
    renderer: &mut dyn Renderer3d,
) -> Result<Option<Value>, NativeFault> {
    let ints_val = local_value(machine, frame_index, 0)?;
    let floats_val = local_value(machine, frame_index, 1)?;
    let pos_b_val = local_value(machine, frame_index, 2)?;
    let pos_s_val = local_value(machine, frame_index, 3)?;
    let norm_b_val = local_value(machine, frame_index, 4)?;
    let norm_s_val = local_value(machine, frame_index, 5)?;
    let col_b_val = local_value(machine, frame_index, 6)?;
    let uv0_b_val = local_value(machine, frame_index, 7)?;
    let uv0_s_val = local_value(machine, frame_index, 8)?;
    let uv1_b_val = local_value(machine, frame_index, 9)?;
    let uv1_s_val = local_value(machine, frame_index, 10)?;
    let tri_idx_val = local_value(machine, frame_index, 11)?;

    let ints = int_array_slice(machine, ints_val)?;
    let float_bits = float_array_slice(machine, floats_val)?;
    if ints.len() < 49 || float_bits.len() < 273 {
        return Err(ExecutionError::InvalidHeapState.into());
    }
    let f = |i: usize| f32::from_bits(float_bits[i]);

    let vertex_count = usize::try_from(ints[10]).unwrap_or(0);
    if vertex_count == 0 {
        return Ok(None);
    }

    let flags = ints[7];
    let depth_test = (flags & (1 << 0)) != 0;
    let depth_write = (flags & (1 << 1)) != 0;
    let color_write = (flags & (1 << 2)) != 0;
    let alpha_write = (flags & (1 << 3)) != 0;
    let persp = (flags & (1 << 4)) != 0;
    let two_sided = (flags & (1 << 5)) != 0;
    let local_cam = (flags & (1 << 6)) != 0;
    let lighting = (flags & (1 << 7)) != 0;
    let color_mat = (flags & (1 << 8)) != 0;
    let fog_enabled = (flags & (1 << 9)) != 0;
    let fog_exp = (flags & (1 << 10)) != 0;

    let mut projection = [0.0f32; 16];
    let mut model_view = [0.0f32; 16];
    for i in 0..16 {
        projection[i] = f(i);
        model_view[i] = f(16 + i);
    }

    let alpha_thresh = f(34);
    let mut state = PipelineState3d {
        viewport: Viewport3d {
            x: ints[0].saturating_add(rt.bound_origin.x),
            y: ints[1].saturating_add(rt.bound_origin.y),
            width: ints[2].max(0) as u32,
            height: ints[3].max(0) as u32,
            min_depth: f(32),
            max_depth: f(33),
        },
        scissor: None,
        projection,
        model_view,
        cull_mode: match ints[4] {
            160 => CullMode::Back,
            161 => CullMode::Front,
            _ => CullMode::None,
        },
        front_face: if ints[5] == 169 {
            Winding::Cw
        } else {
            Winding::Ccw
        },
        shading: if ints[6] == 164 {
            ShadingMode::Flat
        } else {
            ShadingMode::Smooth
        },
        polygon_offset_factor: f(35),
        polygon_offset_units: f(36),
        perspective_correction: persp,
        depth_test,
        depth_write,
        depth_func: CompareFunc::Lequal,
        alpha_test: (alpha_thresh > 0.0).then_some((CompareFunc::Gequal, alpha_thresh)),
        blend: match ints[8] {
            64 => Some(BlendFunc::ALPHA),
            65 => Some(BlendFunc::ALPHA_ADD),
            66 => Some(BlendFunc::MODULATE),
            67 => Some(BlendFunc::MODULATE_X2),
            _ => None,
        },
        color_write_mask: [color_write, color_write, color_write, alpha_write],
        fog: fog_enabled.then(|| FogState {
            mode: if fog_exp {
                FogMode::Exp { density: f(64) }
            } else {
                FogMode::Linear {
                    start: f(62),
                    end: f(63),
                }
            },
            color: [f(58), f(59), f(60), f(61)],
        }),
        lighting_enabled: lighting,
        two_sided_lighting: two_sided,
        local_viewer: local_cam,
        normalize_normals: true,
        color_material: color_mat,
        global_ambient: [0.0, 0.0, 0.0, 1.0],
        material: Material3d {
            ambient: [f(41), f(42), f(43), f(44)],
            diffuse: [f(45), f(46), f(47), f(48)],
            specular: [f(49), f(50), f(51), f(52)],
            emissive: [f(53), f(54), f(55), f(56)],
            shininess: f(57),
        },
        light_count: (ints[14].clamp(0, MAX_LIGHTS as i32)) as u8,
        lights: [Light3d::default(); MAX_LIGHTS],
        textures: [None; MAX_TEX_UNITS],
    };

    for l in 0..usize::from(state.light_count) {
        state.lights[l] = lighting::decode_light(ints[41 + l], |offset| f(113 + l * 20 + offset));
    }

    for (u, texture_slot) in state.textures.iter_mut().enumerate() {
        let ib = 15 + u * 13;
        let fb = 65 + u * 24;
        if ints[ib] != 0 {
            let mut matrix = [0.0f32; 16];
            for (k, slot) in matrix.iter_mut().enumerate() {
                *slot = f(fb + k);
            }
            let level_filter = ints[ib + 4];
            let image_filter = ints[ib + 5];
            let mag_filter = if image_filter == 209 {
                FilterMode::Linear
            } else {
                FilterMode::Nearest
            };
            let min_filter = match (level_filter, image_filter) {
                (208, 209) => FilterMode::Linear,
                (208, _) => FilterMode::Nearest,
                (210, 209) => FilterMode::LinearMipmapNearest,
                (210, _) => FilterMode::NearestMipmapNearest,
                (_, 209) => FilterMode::LinearMipmapLinear,
                _ => FilterMode::NearestMipmapLinear,
            };
            let pixels = local_value(machine, frame_index, 12 + u)?;
            let Value::Object(owner) = pixels else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            let mipmaps = level_filter != 208;
            let key = TextureKey {
                id: TextureId::M3g {
                    pixels: owner.logical_id(),
                    mipmaps,
                },
                version: u64::from(ints[ib + 9] as u32) | (u64::from(ints[ib + 10] as u32) << 32),
            };
            if !renderer.has_texture(key) {
                let src = byte_array_slice(machine, pixels)?;
                rt.tex_bytes.clear();
                rt.tex_bytes
                    .try_reserve(src.len())
                    .map_err(|_| ExecutionError::AllocationFailed)?;
                rt.tex_bytes.extend(src.iter().map(|&b| b as u8));
                renderer.sync_texture(TextureUpload {
                    key,
                    width: ints[ib + 1] as u32,
                    height: ints[ib + 11] as u32,
                    format: map_texture_format(ints[ib + 12])
                        .ok_or(ExecutionError::InvalidHeapState)?,
                    pixels: &rt.tex_bytes,
                    generate_mipmaps: mipmaps,
                })?;
            }
            *texture_slot = Some(TextureUnitState {
                texture: key,
                matrix,
                wrap_s: if ints[ib + 2] == 240 {
                    WrapMode::Clamp
                } else {
                    WrapMode::Repeat
                },
                wrap_t: if ints[ib + 3] == 240 {
                    WrapMode::Clamp
                } else {
                    WrapMode::Repeat
                },
                min_filter,
                mag_filter,
                env_mode: match ints[ib + 6] {
                    224 => TexEnvMode::Add,
                    225 => TexEnvMode::Blend,
                    226 => TexEnvMode::Decal,
                    228 => TexEnvMode::Replace,
                    _ => TexEnvMode::Modulate,
                },
                env_color: [f(fb + 16), f(fb + 17), f(fb + 18), f(fb + 19)],
                tex_gen: TexGenMode::ExplicitUv,
            });
        }
    }

    // Unpack positions (scale & bias).
    rt.positions.clear();
    let pos_scale = f(37);
    let pos_bias = [f(38), f(39), f(40)];
    let Some(pos_elems) = vertex_count.checked_mul(3) else {
        return Ok(None);
    };
    if ints[11] == 1 {
        let src = byte_array_slice(machine, pos_b_val)?;
        if src.len() < pos_elems {
            return Ok(None);
        }
        rt.positions
            .try_reserve(vertex_count)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        for v in 0..vertex_count {
            let o = v * 3;
            rt.positions.push([
                f32::from(src[o]) * pos_scale + pos_bias[0],
                f32::from(src[o + 1]) * pos_scale + pos_bias[1],
                f32::from(src[o + 2]) * pos_scale + pos_bias[2],
            ]);
        }
    } else {
        let src = short_array_slice(machine, pos_s_val)?;
        if src.len() < pos_elems {
            return Ok(None);
        }
        rt.positions
            .try_reserve(vertex_count)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        for v in 0..vertex_count {
            let o = v * 3;
            rt.positions.push([
                f32::from(src[o]) * pos_scale + pos_bias[0],
                f32::from(src[o + 1]) * pos_scale + pos_bias[1],
                f32::from(src[o + 2]) * pos_scale + pos_bias[2],
            ]);
        }
    }

    // Unpack optional normals.
    rt.normals.clear();
    let has_normals = if ints[12] == 1 && norm_b_val != Value::Null {
        let src = byte_array_slice(machine, norm_b_val)?;
        if src.len() >= pos_elems {
            rt.normals
                .try_reserve(vertex_count)
                .map_err(|_| ExecutionError::AllocationFailed)?;
            for v in 0..vertex_count {
                let o = v * 3;
                rt.normals.push([
                    f32::from(src[o]) / 127.0,
                    f32::from(src[o + 1]) / 127.0,
                    f32::from(src[o + 2]) / 127.0,
                ]);
            }
            true
        } else {
            false
        }
    } else if ints[12] == 2 && norm_s_val != Value::Null {
        let src = short_array_slice(machine, norm_s_val)?;
        if src.len() >= pos_elems {
            rt.normals
                .try_reserve(vertex_count)
                .map_err(|_| ExecutionError::AllocationFailed)?;
            for v in 0..vertex_count {
                let o = v * 3;
                rt.normals.push([
                    f32::from(src[o]) / 32767.0,
                    f32::from(src[o + 1]) / 32767.0,
                    f32::from(src[o + 2]) / 32767.0,
                ]);
            }
            true
        } else {
            false
        }
    } else {
        false
    };

    // Unpack optional vertex colors (RGB or RGBA unsigned bytes).
    rt.colors.clear();
    let has_colors = if (ints[13] == 3 || ints[13] == 4) && col_b_val != Value::Null {
        let comps = ints[13] as usize;
        let src = byte_array_slice(machine, col_b_val)?;
        if vertex_count
            .checked_mul(comps)
            .is_some_and(|need| src.len() >= need)
        {
            rt.colors
                .try_reserve(vertex_count)
                .map_err(|_| ExecutionError::AllocationFailed)?;
            for v in 0..vertex_count {
                let o = v * comps;
                let a = if comps == 4 { src[o + 3] as u8 } else { 255 };
                rt.colors
                    .push([src[o] as u8, src[o + 1] as u8, src[o + 2] as u8, a]);
            }
            true
        } else {
            false
        }
    } else {
        false
    };

    // Unpack optional UVs for units 0 and 1.
    let uv_vals = [(uv0_b_val, uv0_s_val), (uv1_b_val, uv1_s_val)];
    let mut has_uv = [false; MAX_TEX_UNITS];
    for (u, &(ub, us)) in uv_vals.iter().enumerate() {
        rt.uvs[u].clear();
        let ib = 15 + u * 13;
        let fb = 65 + u * 24;
        if ints[ib] == 0 {
            continue;
        }
        let comp_size = ints[ib + 7];
        let comp_count = ints[ib + 8].max(2) as usize;
        let Some(uv_elems) = vertex_count.checked_mul(comp_count) else {
            continue;
        };
        let scale = f(fb + 20);
        let bias_u = f(fb + 21);
        let bias_v = f(fb + 22);
        let bias_r = f(fb + 23);
        if comp_size == 1 && ub != Value::Null {
            let src = byte_array_slice(machine, ub)?;
            if src.len() >= uv_elems {
                rt.uvs[u]
                    .try_reserve(vertex_count)
                    .map_err(|_| ExecutionError::AllocationFailed)?;
                for v in 0..vertex_count {
                    let o = v * comp_count;
                    rt.uvs[u].push([
                        f32::from(src[o]) * scale + bias_u,
                        f32::from(src[o + 1]) * scale + bias_v,
                        if comp_count == 3 {
                            f32::from(src[o + 2]) * scale + bias_r
                        } else {
                            0.0
                        },
                    ]);
                }
                has_uv[u] = true;
            }
        } else if comp_size == 2 && us != Value::Null {
            let src = short_array_slice(machine, us)?;
            if src.len() >= uv_elems {
                rt.uvs[u]
                    .try_reserve(vertex_count)
                    .map_err(|_| ExecutionError::AllocationFailed)?;
                for v in 0..vertex_count {
                    let o = v * comp_count;
                    rt.uvs[u].push([
                        f32::from(src[o]) * scale + bias_u,
                        f32::from(src[o + 1]) * scale + bias_v,
                        if comp_count == 3 {
                            f32::from(src[o + 2]) * scale + bias_r
                        } else {
                            0.0
                        },
                    ]);
                }
                has_uv[u] = true;
            }
        }
    }

    // Unpack triangle indices.
    rt.indices.clear();
    let idx_src = int_array_slice(machine, tri_idx_val)?;
    rt.indices
        .try_reserve(idx_src.len())
        .map_err(|_| ExecutionError::AllocationFailed)?;
    for &idx in idx_src {
        if let Ok(v) = u16::try_from(idx) {
            rt.indices.push(v);
        }
    }

    let def_argb = ints[9] as u32;
    let default_color = [
        ((def_argb >> 16) & 255) as u8,
        ((def_argb >> 8) & 255) as u8,
        (def_argb & 255) as u8,
        ((def_argb >> 24) & 255) as u8,
    ];

    let batch = DrawBatch3d {
        primitive: PrimitiveKind::Triangles,
        positions: &rt.positions,
        position_w: None,
        normals: has_normals.then_some(rt.normals.as_slice()),
        colors: has_colors.then_some(rt.colors.as_slice()),
        default_color,
        tex_coords: [
            has_uv[0].then_some(kilox_host::TextureCoords3d::Uvr(&rt.uvs[0])),
            has_uv[1].then_some(kilox_host::TextureCoords3d::Uvr(&rt.uvs[1])),
        ],
        indices: Some(&rt.indices),
    };
    renderer.draw(&state, &batch)?;
    Ok(None)
}
