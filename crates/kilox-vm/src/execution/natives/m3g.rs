// SPDX-License-Identifier: GPL-3.0-only
//! NativeRegistry bindings for JSR-184 M3G 1.1 `Graphics3D`, executing on `kilox-host::Renderer3d`.

use super::Renderer3dSlot;
use crate::execution::lcdui::LcduiFault;
use crate::execution::*;
use kilox_host::{
    BackgroundBlit, BackgroundRepeat, BlendFunc, Clear3d, CompareFunc, CullMode, DrawBatch3d,
    FilterMode, FogMode, FogState, ImageKey, Light3d, LightKind, Material3d, PipelineState3d,
    Point, PrimitiveKind, Rect, RenderTarget3d, Renderer3d, ShadingMode, Surface, TexEnvMode,
    TexGenMode, TextureFormat3d, TextureUnitState, TextureUpload, Viewport3d, Winding, WrapMode,
    MAX_LIGHTS, MAX_TEX_UNITS,
};

const M3G_IMAGE_ALPHA: i32 = 96;
const M3G_IMAGE_LUMINANCE: i32 = 97;
const M3G_IMAGE_LUMINANCE_ALPHA: i32 = 98;
const M3G_IMAGE_RGB: i32 = 99;
const M3G_IMAGE_RGBA: i32 = 100;

const M3G_OVERWRITE_HINT: i32 = 16;

/// Cache-only M3G scratch buffers lazily attached to `IntMachine` on first M3G call.
/// The 3D backend itself lives in `IntMachine::renderer_3d` so M3G, GLES, and Mascot
/// share one host-injectable `Box<dyn Renderer3d + Send>`.
#[derive(Debug)]
pub(in crate::execution) struct M3gRuntime {
    bound_dims: Option<(u32, u32)>,
    bound_origin: Point,
    tex_bytes: Vec<u8>,
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[u8; 4]>,
    uvs: [Vec<[f32; 2]>; MAX_TEX_UNITS],
    indices: Vec<u16>,
}

impl Default for M3gRuntime {
    fn default() -> Self {
        Self {
            bound_dims: None,
            bound_origin: Point { x: 0, y: 0 },
            tex_bytes: Vec::new(),
            positions: Vec::new(),
            normals: Vec::new(),
            colors: Vec::new(),
            uvs: [Vec::new(), Vec::new()],
            indices: Vec::new(),
        }
    }
}

fn ensure_runtime(machine: &mut IntMachine) -> (&mut M3gRuntime, &mut dyn Renderer3d) {
    let rt = machine.m3g_runtime.get_or_insert_with(M3gRuntime::default);
    let renderer = machine
        .renderer_3d
        .get_or_insert_with(Renderer3dSlot::default_software);
    (rt, &mut **renderer)
}

pub(super) fn bind_target(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, LcduiFault> {
    let g_val = local_value(machine, frame_index, 0)?;
    let img_w = local_int(machine, frame_index, 1)?;
    let img_h = local_int(machine, frame_index, 2)?;
    let img_fmt = local_int(machine, frame_index, 3)?;
    let img_pixels_val = local_value(machine, frame_index, 4)?;
    let depth_buffer = local_int(machine, frame_index, 5)? != 0;
    let hints = local_int(machine, frame_index, 6)?;
    let out_viewport_val = local_value(machine, frame_index, 7)?;
    let overwrite = (hints & M3G_OVERWRITE_HINT) != 0;

    let (clip, origin) = if g_val != Value::Null {
        let g_idx = machine.lcdui_index(g_val, ClassId::Graphics)?;
        let (target_kind, clip, origin, dims) = match &machine.objects[g_idx].body {
            ObjectBody::Graphics { target, state, .. } => (
                target.clone(),
                state.physical_clip(),
                state.translation(),
                state.target_dimensions(),
            ),
            _ => return Err(ExecutionError::InvalidHeapState.into()),
        };
        if dims.0 > 1024 || dims.1 > 1024 {
            return Err(LcduiFault::Guest(ClassId::IllegalArgumentException));
        }
        match target_kind {
            GraphicsTarget::Screen { .. } => {
                let Some(ui) = machine.ui.as_ref() else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                let (screen_w, screen_h) = ui.screen.dimensions();
                let target = RenderTarget3d::Screen {
                    width: screen_w,
                    height: screen_h,
                };
                let rt = machine.m3g_runtime.get_or_insert_with(M3gRuntime::default);
                let renderer = machine
                    .renderer_3d
                    .get_or_insert_with(Renderer3dSlot::default_software);
                rt.bound_dims = Some((screen_w, screen_h));
                rt.bound_origin = origin;
                // Always preserve existing screen pixels outside the active Canvas clip (e.g. softkey bar).
                renderer.begin_target(target, clip, depth_buffer, Some(&ui.screen));
            }
            GraphicsTarget::Image(image_id) => {
                let img_idx = machine.lcdui_index(Value::Object(image_id), ClassId::Image)?;
                let ObjectBody::Image(image) = &machine.objects[img_idx].body else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                let target = RenderTarget3d::Offscreen {
                    key: ImageKey {
                        id: image_id.0 as u32,
                        version: image.version(),
                    },
                    width: dims.0,
                    height: dims.1,
                };
                let initial = (!overwrite).then_some(image.surface());
                let rt = machine.m3g_runtime.get_or_insert_with(M3gRuntime::default);
                let renderer = machine
                    .renderer_3d
                    .get_or_insert_with(Renderer3dSlot::default_software);
                rt.bound_dims = Some(dims);
                rt.bound_origin = origin;
                renderer.begin_target(target, clip, depth_buffer, initial);
            }
        }
        (clip, origin)
    } else {
        if img_w <= 0 || img_h <= 0 {
            return Err(LcduiFault::Guest(ClassId::IllegalArgumentException));
        }
        let w = img_w as u32;
        let h = img_h as u32;
        if w > 1024 || h > 1024 {
            return Err(LcduiFault::Guest(ClassId::IllegalArgumentException));
        }
        let initial = if !overwrite && img_pixels_val != Value::Null {
            let bytes = byte_array_slice(machine, img_pixels_val)?;
            decode_m3g_image_to_surface(w, h, img_fmt, bytes)
        } else {
            None
        };
        let target = RenderTarget3d::Offscreen {
            key: ImageKey { id: 0, version: 0 },
            width: w,
            height: h,
        };
        let clip = Rect {
            origin: Point { x: 0, y: 0 },
            width: w,
            height: h,
        };
        let origin = Point { x: 0, y: 0 };
        let (rt, renderer) = ensure_runtime(machine);
        rt.bound_dims = Some((w, h));
        rt.bound_origin = origin;
        renderer.begin_target(target, clip, depth_buffer, initial.as_ref());
        (clip, origin)
    };

    if let Value::Object(viewport_id) = out_viewport_val {
        if let Some(idx) = object_index(&machine.objects, viewport_id) {
            if let ObjectBody::IntArray(arr) = &mut machine.objects[idx].body {
                if arr.len() >= 4 {
                    arr[0] = clip.origin.x.saturating_sub(origin.x);
                    arr[1] = clip.origin.y.saturating_sub(origin.y);
                    arr[2] = clip.width as i32;
                    arr[3] = clip.height as i32;
                }
            }
        }
    }
    Ok(None)
}

pub(super) fn release_target(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, LcduiFault> {
    let g_val = local_value(machine, frame_index, 0)?;
    let img_fmt = local_int(machine, frame_index, 1)?;
    let img_pixels_val = local_value(machine, frame_index, 2)?;

    let Some(mut rt) = machine.m3g_runtime.take() else {
        return Ok(None);
    };
    let Some(mut renderer) = machine.renderer_3d.take() else {
        machine.m3g_runtime = Some(rt);
        return Ok(None);
    };
    let dims = rt.bound_dims.take();

    let result = if g_val != Value::Null {
        let g_idx = machine.lcdui_index(g_val, ClassId::Graphics)?;
        let target_kind = match &machine.objects[g_idx].body {
            ObjectBody::Graphics { target, .. } => target.clone(),
            _ => return Err(ExecutionError::InvalidHeapState.into()),
        };
        match target_kind {
            GraphicsTarget::Screen { .. } => {
                if let Some(ui) = machine.ui.as_mut() {
                    renderer.end_target(Some(&mut ui.screen));
                    for px in ui.screen.pixels_mut_preserving_opacity() {
                        *px |= 0xff00_0000;
                    }
                    ui.screen.set_known_opaque(true);
                } else {
                    renderer.end_target(None);
                }
            }
            GraphicsTarget::Image(image_id) => {
                let img_idx = machine.lcdui_index(Value::Object(image_id), ClassId::Image)?;
                if let ObjectBody::Image(image) = &mut machine.objects[img_idx].body {
                    if let Some(surface) = image.render_surface() {
                        renderer.end_target(Some(surface));
                        for px in surface.pixels_mut_preserving_opacity() {
                            *px |= 0xff00_0000;
                        }
                        surface.set_known_opaque(true);
                    } else {
                        renderer.end_target(None);
                    }
                } else {
                    renderer.end_target(None);
                }
            }
        }
        Ok(None)
    } else if let Some((w, h)) = dims {
        let mut surface = Surface::new(w, h, 0).map_err(|_| ExecutionError::AllocationFailed)?;
        renderer.end_target(Some(&mut surface));
        if let Value::Object(px_id) = img_pixels_val {
            if let Some(idx) = object_index(&machine.objects, px_id) {
                if let ObjectBody::ByteArray(dst) = &mut machine.objects[idx].body {
                    encode_surface_to_m3g_image(&surface, img_fmt, dst);
                }
            }
        }
        Ok(None)
    } else {
        renderer.end_target(None);
        Ok(None)
    };

    machine.renderer_3d = Some(renderer);
    machine.m3g_runtime = Some(rt);
    result
}

pub(super) fn clear(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, LcduiFault> {
    let vp_x = local_int(machine, frame_index, 0)?;
    let vp_y = local_int(machine, frame_index, 1)?;
    let vp_w = local_int(machine, frame_index, 2)?.max(0) as u32;
    let vp_h = local_int(machine, frame_index, 3)?.max(0) as u32;
    let clear_color = local_int(machine, frame_index, 4)? != 0;
    let argb = local_int(machine, frame_index, 5)? as u32;
    let clear_depth = local_int(machine, frame_index, 6)? != 0;
    let bg_fmt = local_int(machine, frame_index, 7)?;
    let bg_w = local_int(machine, frame_index, 8)?;
    let bg_h = local_int(machine, frame_index, 9)?;
    let bg_pixels_val = local_value(machine, frame_index, 10)?;
    let crop_x = local_int(machine, frame_index, 11)?;
    let crop_y = local_int(machine, frame_index, 12)?;
    let crop_w = local_int(machine, frame_index, 13)?.max(0) as u32;
    let crop_h = local_int(machine, frame_index, 14)?.max(0) as u32;
    let mode_x = local_int(machine, frame_index, 15)?;
    let mode_y = local_int(machine, frame_index, 16)?;

    let bg_surface = if bg_pixels_val != Value::Null && bg_w > 0 && bg_h > 0 {
        let bytes = byte_array_slice(machine, bg_pixels_val)?;
        decode_m3g_image_to_surface(bg_w as u32, bg_h as u32, bg_fmt, bytes)
    } else {
        None
    };

    let bg_blit = bg_surface.as_ref().map(|surf| BackgroundBlit {
        image: surf,
        crop_x,
        crop_y,
        crop_width: crop_w,
        crop_height: crop_h,
        mode_x: if mode_x == 33 {
            BackgroundRepeat::Repeat
        } else {
            BackgroundRepeat::Border
        },
        mode_y: if mode_y == 33 {
            BackgroundRepeat::Repeat
        } else {
            BackgroundRepeat::Border
        },
    });

    let (rt, renderer) = ensure_runtime(machine);
    let vp = Viewport3d {
        x: vp_x.saturating_add(rt.bound_origin.x),
        y: vp_y.saturating_add(rt.bound_origin.y),
        width: vp_w,
        height: vp_h,
        min_depth: 0.0,
        max_depth: 1.0,
    };
    let clear_desc = Clear3d {
        color: clear_color.then_some(argb),
        depth: clear_depth.then_some(1.0),
        background_image: bg_blit,
    };
    renderer.clear(clear_desc, vp, None);
    Ok(None)
}

pub(super) fn sync_texture(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, LcduiFault> {
    let tex_id = local_int(machine, frame_index, 0)? as u32;
    let version = local_int(machine, frame_index, 1)? as u64;
    let width = local_int(machine, frame_index, 2)?;
    let height = local_int(machine, frame_index, 3)?;
    let format = local_int(machine, frame_index, 4)?;
    let pixels_val = local_value(machine, frame_index, 5)?;
    let generate_mipmaps = local_int(machine, frame_index, 6)? != 0;

    if width <= 0 || height <= 0 || pixels_val == Value::Null {
        return Ok(None);
    }
    let Some(tex_fmt) = map_texture_format(format) else {
        return Ok(None);
    };

    let mut rt = machine.m3g_runtime.take().unwrap_or_default();
    let mut renderer = machine
        .renderer_3d
        .take()
        .unwrap_or_else(Renderer3dSlot::default_software);
    if let Ok(src) = byte_array_slice(machine, pixels_val) {
        rt.tex_bytes.clear();
        rt.tex_bytes.extend(src.iter().map(|&b| b as u8));
        renderer.sync_texture(TextureUpload {
            key: ImageKey {
                id: tex_id,
                version,
            },
            width: width as u32,
            height: height as u32,
            format: tex_fmt,
            pixels: &rt.tex_bytes,
            generate_mipmaps,
        });
    }
    machine.renderer_3d = Some(renderer);
    machine.m3g_runtime = Some(rt);
    Ok(None)
}

pub(super) fn draw_batch(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, LcduiFault> {
    let mut rt = machine.m3g_runtime.take().unwrap_or_default();
    let mut renderer = machine
        .renderer_3d
        .take()
        .unwrap_or_else(Renderer3dSlot::default_software);
    let result = draw_batch_with_runtime(machine, frame_index, &mut rt, &mut *renderer);
    machine.renderer_3d = Some(renderer);
    machine.m3g_runtime = Some(rt);
    result
}

fn draw_batch_with_runtime(
    machine: &IntMachine,
    frame_index: usize,
    rt: &mut M3gRuntime,
    renderer: &mut dyn Renderer3d,
) -> Result<Option<Value>, LcduiFault> {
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
    if ints.len() < 44 || float_bits.len() < 273 {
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
        let mode = ints[35 + l];
        let fb = 113 + l * 20;
        let rgb = [f(fb + 9), f(fb + 10), f(fb + 11), 1.0];
        let kind = match mode {
            128 => LightKind::Ambient,
            130 => LightKind::Point,
            131 => LightKind::Spot,
            _ => LightKind::Directional,
        };
        state.lights[l] = Light3d {
            kind,
            position: [f(fb), f(fb + 1), f(fb + 2), f(fb + 3)],
            spot_direction: [f(fb + 4), f(fb + 5), f(fb + 6)],
            spot_exponent: f(fb + 7),
            spot_cutoff_deg: f(fb + 8),
            ambient: if kind == LightKind::Ambient {
                rgb
            } else {
                [0.0, 0.0, 0.0, 1.0]
            },
            diffuse: if kind == LightKind::Ambient {
                [0.0, 0.0, 0.0, 1.0]
            } else {
                rgb
            },
            specular: if kind == LightKind::Ambient {
                [0.0, 0.0, 0.0, 1.0]
            } else {
                rgb
            },
            attenuation: [f(fb + 13), f(fb + 14), f(fb + 15)],
        };
    }

    for u in 0..MAX_TEX_UNITS {
        let ib = 15 + u * 10;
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
            state.textures[u] = Some(TextureUnitState {
                texture: ImageKey {
                    id: ints[ib + 1] as u32,
                    version: ints[ib + 9] as u64,
                },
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
    if ints[11] == 1 {
        let src = byte_array_slice(machine, pos_b_val)?;
        if src.len() < vertex_count * 3 {
            return Ok(None);
        }
        rt.positions.reserve(vertex_count);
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
        if src.len() < vertex_count * 3 {
            return Ok(None);
        }
        rt.positions.reserve(vertex_count);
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
        if src.len() >= vertex_count * 3 {
            rt.normals.reserve(vertex_count);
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
        if src.len() >= vertex_count * 3 {
            rt.normals.reserve(vertex_count);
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
        if src.len() >= vertex_count * comps {
            rt.colors.reserve(vertex_count);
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
        let ib = 15 + u * 10;
        let fb = 65 + u * 24;
        if ints[ib] == 0 {
            continue;
        }
        let comp_size = ints[ib + 7];
        let comp_count = ints[ib + 8].max(2) as usize;
        let scale = f(fb + 20);
        let bias_u = f(fb + 21);
        let bias_v = f(fb + 22);
        if comp_size == 1 && ub != Value::Null {
            let src = byte_array_slice(machine, ub)?;
            if src.len() >= vertex_count * comp_count {
                rt.uvs[u].reserve(vertex_count);
                for v in 0..vertex_count {
                    let o = v * comp_count;
                    rt.uvs[u].push([
                        f32::from(src[o]) * scale + bias_u,
                        f32::from(src[o + 1]) * scale + bias_v,
                    ]);
                }
                has_uv[u] = true;
            }
        } else if comp_size == 2 && us != Value::Null {
            let src = short_array_slice(machine, us)?;
            if src.len() >= vertex_count * comp_count {
                rt.uvs[u].reserve(vertex_count);
                for v in 0..vertex_count {
                    let o = v * comp_count;
                    rt.uvs[u].push([
                        f32::from(src[o]) * scale + bias_u,
                        f32::from(src[o + 1]) * scale + bias_v,
                    ]);
                }
                has_uv[u] = true;
            }
        }
    }

    // Unpack triangle indices.
    rt.indices.clear();
    let idx_src = int_array_slice(machine, tri_idx_val)?;
    rt.indices.reserve(idx_src.len());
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
            has_uv[0].then_some(kilox_host::TextureCoords3d::Uv(&rt.uvs[0])),
            has_uv[1].then_some(kilox_host::TextureCoords3d::Uv(&rt.uvs[1])),
        ],
        indices: Some(&rt.indices),
    };
    renderer.draw(&state, &batch);
    Ok(None)
}

pub(super) fn zlib_inflate(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, LcduiFault> {
    let src_val = local_value(machine, frame_index, 0)?;
    let offset = local_int(machine, frame_index, 1)?;
    let len = local_int(machine, frame_index, 2)?;
    let expected = local_int(machine, frame_index, 3)?;
    if src_val == Value::Null || offset < 0 || len <= 0 || expected < 0 {
        return Err(LcduiFault::Guest(ClassId::IoException));
    }
    let offset = offset as usize;
    let len = len as usize;
    let expected = expected as usize;

    let src_len = byte_array_slice(machine, src_val)?.len();
    let end = offset
        .checked_add(len)
        .filter(|&end| end <= src_len)
        .ok_or(LcduiFault::Guest(ClassId::IoException))?;
    machine.array_allocation_budget(ArrayKind::Byte, expected)?;
    let compressed: Vec<u8> = byte_array_slice(machine, src_val)?[offset..end]
        .iter()
        .map(|&byte| byte as u8)
        .collect();
    let inflated =
        miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&compressed, expected.max(1))
            .map_err(|_| LcduiFault::Guest(ClassId::IoException))?;
    if inflated.len() != expected {
        return Err(LcduiFault::Guest(ClassId::IoException));
    }

    let arr_id =
        machine.install_byte_array(inflated.into_iter().map(|byte| byte as i8).collect())?;
    Ok(Some(Value::Object(arr_id)))
}

fn map_texture_format(m3g_fmt: i32) -> Option<TextureFormat3d> {
    match m3g_fmt {
        M3G_IMAGE_ALPHA => Some(TextureFormat3d::Alpha8),
        M3G_IMAGE_LUMINANCE => Some(TextureFormat3d::Luminance8),
        M3G_IMAGE_LUMINANCE_ALPHA => Some(TextureFormat3d::LuminanceAlpha16),
        M3G_IMAGE_RGB => Some(TextureFormat3d::Rgb24),
        M3G_IMAGE_RGBA => Some(TextureFormat3d::Rgba32),
        _ => None,
    }
}

fn decode_m3g_image_to_surface(w: u32, h: u32, fmt: i32, src: &[i8]) -> Option<Surface> {
    let count = (w as usize).checked_mul(h as usize)?;
    let bpp = match fmt {
        M3G_IMAGE_RGB => 3,
        M3G_IMAGE_RGBA => 4,
        _ => return None,
    };
    if src.len() < count.checked_mul(bpp)? {
        return None;
    }
    let mut pixels = Vec::with_capacity(count);
    for i in 0..count {
        let o = i * bpp;
        let r = u32::from(src[o] as u8);
        let g = u32::from(src[o + 1] as u8);
        let b = u32::from(src[o + 2] as u8);
        let a = if bpp == 4 {
            u32::from(src[o + 3] as u8)
        } else {
            255
        };
        pixels.push((a << 24) | (r << 16) | (g << 8) | b);
    }
    Surface::from_pixels(w, h, pixels.into_boxed_slice()).ok()
}

fn encode_surface_to_m3g_image(surface: &Surface, fmt: i32, dst: &mut [i8]) {
    let bpp = match fmt {
        M3G_IMAGE_RGB => 3,
        M3G_IMAGE_RGBA => 4,
        _ => return,
    };
    let pixels = surface.pixels();
    if dst.len() < pixels.len() * bpp {
        return;
    }
    for (i, &px) in pixels.iter().enumerate() {
        let o = i * bpp;
        dst[o] = ((px >> 16) & 255) as u8 as i8;
        dst[o + 1] = ((px >> 8) & 255) as u8 as i8;
        dst[o + 2] = (px & 255) as u8 as i8;
        if bpp == 4 {
            dst[o + 3] = ((px >> 24) & 255) as u8 as i8;
        }
    }
}

fn local_value(machine: &IntMachine, frame_index: usize, slot: usize) -> Result<Value, LcduiFault> {
    machine.frames[frame_index]
        .locals
        .get(slot)
        .copied()
        .flatten()
        .ok_or_else(|| ExecutionError::InvalidHeapState.into())
}

fn local_int(machine: &IntMachine, frame_index: usize, slot: usize) -> Result<i32, LcduiFault> {
    match local_value(machine, frame_index, slot)? {
        Value::Int(v) => Ok(v),
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}

fn int_array_slice(machine: &IntMachine, value: Value) -> Result<&[i32], LcduiFault> {
    let Value::Object(id) = value else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    let idx = object_index(&machine.objects, id).ok_or(ExecutionError::InvalidHeapState)?;
    match &machine.objects[idx].body {
        ObjectBody::IntArray(arr) => Ok(arr),
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}

fn float_array_slice(machine: &IntMachine, value: Value) -> Result<&[u32], LcduiFault> {
    let Value::Object(id) = value else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    let idx = object_index(&machine.objects, id).ok_or(ExecutionError::InvalidHeapState)?;
    match &machine.objects[idx].body {
        ObjectBody::FloatArray(arr) => Ok(arr),
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}

fn byte_array_slice(machine: &IntMachine, value: Value) -> Result<&[i8], LcduiFault> {
    let Value::Object(id) = value else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    let idx = object_index(&machine.objects, id).ok_or(ExecutionError::InvalidHeapState)?;
    match &machine.objects[idx].body {
        ObjectBody::ByteArray(arr) => Ok(arr),
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}

fn short_array_slice(machine: &IntMachine, value: Value) -> Result<&[i16], LcduiFault> {
    let Value::Object(id) = value else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    let idx = object_index(&machine.objects, id).ok_or(ExecutionError::InvalidHeapState)?;
    match &machine.objects[idx].body {
        ObjectBody::ShortArray(arr) => Ok(arr),
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}
