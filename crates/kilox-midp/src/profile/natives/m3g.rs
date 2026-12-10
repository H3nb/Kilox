// SPDX-License-Identifier: GPL-3.0-only
//! NativeRegistry bindings for JSR-184 M3G 1.1 `Graphics3D`, executing on `kilox-host::Renderer3d`.

mod draw;
mod image;
mod lighting;

use kilox_host::{
    BackgroundBlit, BackgroundRepeat, Clear3d, Point, Rect, RenderError3d, RenderTarget3d,
    RenderTargetId, Viewport3d,
};
use kilox_vm::execution::profile_native::{self, m3g_pass, ClassId, NativeFault};
use kilox_vm::execution::{ExecutionError, IntMachine, Value};

pub(super) use self::draw::draw_batch;
pub(super) use self::image::zlib_inflate;
use self::image::{byte_array_slice, decode_m3g_image_to_surface, local_int, local_value};

const M3G_OVERWRITE_HINT: i32 = 16;

pub(super) fn bind_target(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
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
        let prepared = m3g_pass::lcd_target(machine, g_val)?;
        let (clip, origin, dims) = (prepared.clip, prepared.origin, prepared.dimensions);
        if dims.0 > 1024 || dims.1 > 1024 {
            if profile_native::tracing_graphics(machine) {
                let msg = format!(
                    "M3G bindTarget rejected {}x{} (exceeds 1024x1024)",
                    dims.0, dims.1
                );
                profile_native::record_trace(machine, Some(frame_index), msg);
            }
            return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
        }
        m3g_pass::begin_lcd_target(machine, prepared, depth_buffer, overwrite)?;
        (clip, origin)
    } else {
        if img_w <= 0 || img_h <= 0 {
            return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
        }
        let w = img_w as u32;
        let h = img_h as u32;
        if w > 1024 || h > 1024 {
            return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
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
            id: RenderTargetId::M3gPixels(pixels.logical_id()),
            width: w,
            height: h,
        };
        let clip = Rect {
            origin: Point { x: 0, y: 0 },
            width: w,
            height: h,
        };
        let origin = Point { x: 0, y: 0 };
        let (rt, renderer) = m3g_pass::ensure_runtime(machine)?;
        renderer.begin_target(target, clip, depth_buffer, initial.as_ref())?;
        rt.bound_target = Some(target);
        rt.bound_origin = origin;
        (clip, origin)
    };

    if let Ok([x, y, width, height, ..]) = profile_native::int_array_mut(machine, out_viewport_val)
    {
        *x = clip.origin.x.saturating_sub(origin.x);
        *y = clip.origin.y.saturating_sub(origin.y);
        *width = clip.width as i32;
        *height = clip.height as i32;
    }
    Ok(None)
}

pub(super) fn release_target(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let g_val = local_value(machine, frame_index, 0)?;
    let img_fmt = local_int(machine, frame_index, 1)?;
    let img_pixels_val = local_value(machine, frame_index, 2)?;

    let target = m3g_pass::runtime_mut(machine)
        .and_then(|runtime| runtime.bound_target)
        .ok_or(RenderError3d::NoActiveTarget)?;
    let mut renderer =
        profile_native::exchange_renderer(machine, None)?.ok_or(RenderError3d::NoActiveTarget)?;
    let result = image::resolve_target(
        machine,
        &mut *renderer,
        target,
        g_val,
        img_fmt,
        img_pixels_val,
    );
    profile_native::set_renderer(machine, renderer)?;
    if result.is_ok() {
        if let Some(runtime) = m3g_pass::runtime_mut(machine) {
            runtime.bound_target = None;
        }
    }
    result?;
    Ok(None)
}

pub(super) fn clear(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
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

    let (rt, renderer) = m3g_pass::ensure_runtime(machine)?;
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
