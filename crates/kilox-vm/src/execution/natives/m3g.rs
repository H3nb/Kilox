// SPDX-License-Identifier: GPL-3.0-only
//! NativeRegistry bindings for JSR-184 M3G 1.1 `Graphics3D`, executing on `kilox-host::Renderer3d`.

use super::Renderer3dSlot;
use crate::execution::midp_ui::lcdui::LcduiFault;
use crate::execution::vm::{
    object_index, ArrayKind, ClassId, ExecutionError, GraphicsTarget, IntMachine, ObjectBody,
    TraceCategory, Value,
};
mod lighting;

use kilox_host::{
    BackgroundBlit, BackgroundRepeat, BlendFunc, Clear3d, CompareFunc, CullMode, DrawBatch3d,
    FilterMode, FogMode, FogState, Light3d, Material3d, PipelineState3d, Point, PrimitiveKind,
    Rect, RenderError3d, RenderTarget3d, RenderTargetId, Renderer3d, ShadingMode, Surface,
    TexEnvMode, TexGenMode, TextureFormat3d, TextureId, TextureKey, TextureUnitState,
    TextureUpload, Viewport3d, Winding, WrapMode, MAX_LIGHTS, MAX_TEX_UNITS,
};

const M3G_IMAGE_ALPHA: i32 = 96;
const M3G_IMAGE_LUMINANCE: i32 = 97;
const M3G_IMAGE_LUMINANCE_ALPHA: i32 = 98;
const M3G_IMAGE_RGB: i32 = 99;
const M3G_IMAGE_RGBA: i32 = 100;

const M3G_OVERWRITE_HINT: i32 = 16;

/// M3G binding state and reusable scratch buffers owned by the VM.
/// The 3D backend itself lives in `IntMachine::renderer_3d` so M3G, GLES, and Mascot
/// share one host-injectable `Box<dyn Renderer3d + Send>`.
#[derive(Debug)]
pub(in crate::execution) struct M3gRuntime {
    bound_target: Option<RenderTarget3d>,
    bound_origin: Point,
    tex_bytes: Vec<u8>,
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[u8; 4]>,
    uvs: [Vec<[f32; 3]>; MAX_TEX_UNITS],
    indices: Vec<u16>,
}

impl Default for M3gRuntime {
    fn default() -> Self {
        Self {
            bound_target: None,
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

impl M3gRuntime {
    pub(in crate::execution) fn has_bound_target(&self) -> bool {
        self.bound_target.is_some()
    }

    pub(in crate::execution) fn clear_bound_target(&mut self) {
        self.bound_target = None;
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
            if machine.trace_enabled(TraceCategory::Graphics3d) {
                machine.record_trace_at_frame(
                    TraceCategory::Graphics3d,
                    frame_index,
                    None,
                    format!(
                        "M3G bindTarget rejected target {}x{} (exceeds 1024x1024)",
                        dims.0, dims.1
                    ),
                );
            }
            return Err(LcduiFault::Guest(ClassId::IllegalArgumentException));
        }
        match target_kind {
            GraphicsTarget::Screen { .. } => {
                let Some(ui) = machine.ui.as_mut() else {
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
                // Preserve existing screen pixels outside the active Canvas clip (e.g. softkey bar).
                if let Some(screen) = renderer.resident_screen() {
                    ui.flush_screen_layer(screen)?;
                    screen.begin_3d(&ui.screen, clip, depth_buffer)?;
                } else {
                    renderer.begin_target(target, clip, depth_buffer, Some(&ui.screen))?;
                }
                rt.bound_target = Some(target);
                rt.bound_origin = origin;
            }
            GraphicsTarget::Image(image_id) => {
                machine.sync_hd_image_for_cpu_write(image_id)?;
                let img_idx = machine.lcdui_index(Value::Object(image_id), ClassId::Image)?;
                let ObjectBody::Image(image) = &machine.objects[img_idx].body else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                let target = RenderTarget3d::Offscreen {
                    id: RenderTargetId::LcduiImage(image_id.0),
                    width: dims.0,
                    height: dims.1,
                };
                let initial = (!overwrite).then_some(image.surface());
                let rt = machine.m3g_runtime.get_or_insert_with(M3gRuntime::default);
                let renderer = machine
                    .renderer_3d
                    .get_or_insert_with(Renderer3dSlot::default_software);
                renderer.begin_target(target, clip, depth_buffer, initial)?;
                rt.bound_target = Some(target);
                rt.bound_origin = origin;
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
        let Value::Object(pixels) = img_pixels_val else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        let initial = if !overwrite {
            let bytes = byte_array_slice(machine, img_pixels_val)?;
            Some(decode_m3g_image_to_surface(w, h, img_fmt, bytes)?)
        } else {
            None
        };
        let target = RenderTarget3d::Offscreen {
            id: RenderTargetId::M3gPixels(pixels.0),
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
        renderer.begin_target(target, clip, depth_buffer, initial.as_ref())?;
        rt.bound_target = Some(target);
        rt.bound_origin = origin;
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

    let target = machine
        .m3g_runtime
        .as_ref()
        .and_then(|runtime| runtime.bound_target)
        .ok_or(RenderError3d::NoActiveTarget)?;
    let mut renderer = machine
        .renderer_3d
        .take()
        .ok_or(RenderError3d::NoActiveTarget)?;
    let result = resolve_target(
        machine,
        &mut *renderer,
        target,
        g_val,
        img_fmt,
        img_pixels_val,
    );
    machine.renderer_3d = Some(renderer);
    if result.is_ok() {
        if let Some(runtime) = &mut machine.m3g_runtime {
            runtime.bound_target = None;
        }
    }
    result?;
    Ok(None)
}

fn resolve_target(
    machine: &mut IntMachine,
    renderer: &mut dyn Renderer3d,
    target: RenderTarget3d,
    graphics: Value,
    format: i32,
    pixels: Value,
) -> Result<(), LcduiFault> {
    if graphics == Value::Null {
        let Value::Object(id) = pixels else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        let (width, height) = target.dimensions();
        let expected = RenderTarget3d::Offscreen {
            id: RenderTargetId::M3gPixels(id.0),
            width,
            height,
        };
        if target != expected {
            return Err(RenderError3d::TargetMismatch.into());
        }
        let idx = object_index(&machine.objects, id).ok_or(ExecutionError::InvalidHeapState)?;
        let ObjectBody::ByteArray(bytes) = &mut machine.objects[idx].body else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        let bpp = m3g_color_components(format)?;
        if bytes.len() != width as usize * height as usize * bpp {
            return Err(RenderError3d::InvalidTexture.into());
        }
        let mut surface =
            Surface::new(width, height, 0).map_err(|_| RenderError3d::AllocationFailed)?;
        renderer.end_target(target, Some(&mut surface))?;
        encode_surface_to_m3g_image(&surface, bpp, bytes);
        return Ok(());
    }

    let g_idx = machine.lcdui_index(graphics, ClassId::Graphics)?;
    let ObjectBody::Graphics { target: place, .. } = &machine.objects[g_idx].body else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    let (actual, surface) = match *place {
        GraphicsTarget::Screen { .. } => {
            let ui = machine.ui.as_mut().ok_or(RenderError3d::TargetMismatch)?;
            let (width, height) = ui.screen.dimensions();
            let actual = RenderTarget3d::Screen { width, height };
            if actual != target {
                return Err(RenderError3d::TargetMismatch.into());
            }
            if let Some(screen) = renderer.resident_screen() {
                ui.flush_screen_layer(screen)?;
                screen.end_3d(target)?;
                ui.mark_screen_rendered();
                return Ok(());
            }
            (actual, &mut ui.screen)
        }
        GraphicsTarget::Image(image_id) => {
            let index = machine.lcdui_index(Value::Object(image_id), ClassId::Image)?;
            let ObjectBody::Image(image) = &mut machine.objects[index].body else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            let (width, height) = image.surface().dimensions();
            let actual = RenderTarget3d::Offscreen {
                id: RenderTargetId::LcduiImage(image_id.0),
                width,
                height,
            };
            if target != actual {
                return Err(RenderError3d::TargetMismatch.into());
            }
            (
                actual,
                image
                    .render_surface()
                    .ok_or(RenderError3d::TargetMismatch)?,
            )
        }
    };
    if target != actual {
        return Err(RenderError3d::TargetMismatch.into());
    }
    renderer.end_target(target, Some(surface))?;
    for px in surface.pixels_mut_preserving_opacity() {
        *px |= 0xff00_0000;
    }
    surface.set_known_opaque(true);
    Ok(())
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
        Some(decode_m3g_image_to_surface(
            bg_w as u32,
            bg_h as u32,
            bg_fmt,
            bytes,
        )?)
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
    renderer.clear(clear_desc, vp, None)?;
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
                    pixels: owner.0,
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
        let ib = 15 + u * 13;
        let fb = 65 + u * 24;
        if ints[ib] == 0 {
            continue;
        }
        let comp_size = ints[ib + 7];
        let comp_count = ints[ib + 8].max(2) as usize;
        let scale = f(fb + 20);
        let bias_u = f(fb + 21);
        let bias_v = f(fb + 22);
        let bias_r = f(fb + 23);
        if comp_size == 1 && ub != Value::Null {
            let src = byte_array_slice(machine, ub)?;
            if src.len() >= vertex_count * comp_count {
                rt.uvs[u].reserve(vertex_count);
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
            if src.len() >= vertex_count * comp_count {
                rt.uvs[u].reserve(vertex_count);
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
            has_uv[0].then_some(kilox_host::TextureCoords3d::Uvr(&rt.uvs[0])),
            has_uv[1].then_some(kilox_host::TextureCoords3d::Uvr(&rt.uvs[1])),
        ],
        indices: Some(&rt.indices),
    };
    renderer.draw(&state, &batch)?;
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

fn m3g_color_components(format: i32) -> Result<usize, RenderError3d> {
    match format {
        M3G_IMAGE_RGB => Ok(3),
        M3G_IMAGE_RGBA => Ok(4),
        _ => Err(RenderError3d::InvalidTexture),
    }
}

fn decode_m3g_image_to_surface(
    w: u32,
    h: u32,
    fmt: i32,
    src: &[i8],
) -> Result<Surface, RenderError3d> {
    let bpp = m3g_color_components(fmt)?;
    let count = u64::from(w) * u64::from(h);
    if count == 0 || count > kilox_host::MAX_PIXELS as u64 || src.len() != count as usize * bpp {
        return Err(RenderError3d::InvalidTexture);
    }
    let mut surface = Surface::new(w, h, 0).map_err(|_| RenderError3d::AllocationFailed)?;
    let pixels = surface.pixels_mut();
    for (pixel, raw) in pixels.iter_mut().zip(src.chunks_exact(bpp)) {
        let r = u32::from(raw[0] as u8);
        let g = u32::from(raw[1] as u8);
        let b = u32::from(raw[2] as u8);
        let a = if bpp == 4 {
            u32::from(raw[3] as u8)
        } else {
            255
        };
        *pixel = (a << 24) | (r << 16) | (g << 8) | b;
    }
    surface.set_known_opaque(bpp == 3);
    Ok(surface)
}

fn encode_surface_to_m3g_image(surface: &Surface, bpp: usize, dst: &mut [i8]) {
    let pixels = surface.pixels();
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
