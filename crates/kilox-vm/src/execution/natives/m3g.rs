// SPDX-License-Identifier: GPL-3.0-only
//! NativeRegistry bindings for JSR-184 M3G 1.1 `Graphics3D`, executing on `kilox-host::Renderer3d`.

mod draw;
mod image;
mod lighting;

use kilox_host::{
    BackgroundBlit, BackgroundRepeat, Clear3d, Point, Rect, RenderError3d, RenderTarget3d,
    RenderTargetId, Renderer3d, Surface, Viewport3d, MAX_TEX_UNITS,
};

use super::Renderer3dSlot;
use crate::execution::midp_ui::lcdui::LcduiFault;
use crate::execution::vm::{
    object_index, ClassId, ExecutionError, GraphicsTarget, IntMachine, ObjectBody, TraceCategory,
    Value,
};

pub(super) use self::draw::draw_batch;
pub(super) use self::image::zlib_inflate;
use self::image::{
    byte_array_slice, decode_m3g_image_to_surface, encode_surface_to_m3g_image, ensure_runtime,
    local_int, local_value, m3g_color_components,
};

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
