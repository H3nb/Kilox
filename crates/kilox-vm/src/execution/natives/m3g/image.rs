// SPDX-License-Identifier: GPL-3.0-only

use crate::execution::vm::MidpClass;
use kilox_host::{
    RenderError3d, RenderTarget3d, RenderTargetId, Renderer3d, Surface, TextureFormat3d,
};

use crate::execution::vm::NativeFault;
use crate::execution::vm::{
    object_index, ArrayKind, ClassId, ExecutionError, GraphicsTarget, IntMachine, ObjectBody, Value,
};

use super::super::Renderer3dSlot;
use super::M3gRuntime;

const M3G_IMAGE_ALPHA: i32 = 96;
const M3G_IMAGE_LUMINANCE: i32 = 97;
const M3G_IMAGE_LUMINANCE_ALPHA: i32 = 98;
const M3G_IMAGE_RGB: i32 = 99;
const M3G_IMAGE_RGBA: i32 = 100;

pub(in crate::execution) fn zlib_inflate(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let src_val = local_value(machine, frame_index, 0)?;
    let offset = local_int(machine, frame_index, 1)?;
    let len = local_int(machine, frame_index, 2)?;
    let expected = local_int(machine, frame_index, 3)?;
    if src_val == Value::Null || offset < 0 || len <= 0 || expected < 0 {
        return Err(NativeFault::Guest(ClassId::IoException));
    }
    let offset = offset as usize;
    let len = len as usize;
    let expected = expected as usize;

    let src_len = byte_array_slice(machine, src_val)?.len();
    let end = offset
        .checked_add(len)
        .filter(|&end| end <= src_len)
        .ok_or(NativeFault::Guest(ClassId::IoException))?;
    machine.array_allocation_budget(ArrayKind::Byte, expected)?;
    let compressed: Vec<u8> = byte_array_slice(machine, src_val)?[offset..end]
        .iter()
        .map(|&byte| byte as u8)
        .collect();
    let inflated =
        miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&compressed, expected.max(1))
            .map_err(|_| NativeFault::Guest(ClassId::IoException))?;
    if inflated.len() != expected {
        return Err(NativeFault::Guest(ClassId::IoException));
    }

    let arr_id =
        machine.install_byte_array(inflated.into_iter().map(|byte| byte as i8).collect())?;
    Ok(Some(Value::Object(arr_id)))
}

pub(super) fn map_texture_format(m3g_fmt: i32) -> Option<TextureFormat3d> {
    match m3g_fmt {
        M3G_IMAGE_ALPHA => Some(TextureFormat3d::Alpha8),
        M3G_IMAGE_LUMINANCE => Some(TextureFormat3d::Luminance8),
        M3G_IMAGE_LUMINANCE_ALPHA => Some(TextureFormat3d::LuminanceAlpha16),
        M3G_IMAGE_RGB => Some(TextureFormat3d::Rgb24),
        M3G_IMAGE_RGBA => Some(TextureFormat3d::Rgba32),
        _ => None,
    }
}

pub(super) fn m3g_color_components(format: i32) -> Result<usize, RenderError3d> {
    match format {
        M3G_IMAGE_RGB => Ok(3),
        M3G_IMAGE_RGBA => Ok(4),
        _ => Err(RenderError3d::InvalidTexture),
    }
}

pub(super) fn decode_m3g_image_to_surface(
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

pub(super) fn encode_surface_to_m3g_image(surface: &Surface, bpp: usize, dst: &mut [i8]) {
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

pub(super) fn local_value(
    machine: &IntMachine,
    frame_index: usize,
    slot: usize,
) -> Result<Value, NativeFault> {
    machine.frames[frame_index]
        .locals
        .get(slot)
        .copied()
        .flatten()
        .ok_or_else(|| ExecutionError::InvalidHeapState.into())
}

pub(super) fn local_int(
    machine: &IntMachine,
    frame_index: usize,
    slot: usize,
) -> Result<i32, NativeFault> {
    match local_value(machine, frame_index, slot)? {
        Value::Int(v) => Ok(v),
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}

pub(super) fn int_array_slice(machine: &IntMachine, value: Value) -> Result<&[i32], NativeFault> {
    let Value::Object(id) = value else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    let idx = object_index(&machine.objects, id).ok_or(ExecutionError::InvalidHeapState)?;
    match &machine.objects[idx].body {
        ObjectBody::IntArray(arr) => Ok(arr),
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}

pub(super) fn float_array_slice(machine: &IntMachine, value: Value) -> Result<&[u32], NativeFault> {
    let Value::Object(id) = value else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    let idx = object_index(&machine.objects, id).ok_or(ExecutionError::InvalidHeapState)?;
    match &machine.objects[idx].body {
        ObjectBody::FloatArray(arr) => Ok(arr),
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}

pub(super) fn byte_array_slice(machine: &IntMachine, value: Value) -> Result<&[i8], NativeFault> {
    let Value::Object(id) = value else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    let idx = object_index(&machine.objects, id).ok_or(ExecutionError::InvalidHeapState)?;
    match &machine.objects[idx].body {
        ObjectBody::ByteArray(arr) => Ok(arr),
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}

pub(super) fn short_array_slice(machine: &IntMachine, value: Value) -> Result<&[i16], NativeFault> {
    let Value::Object(id) = value else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    let idx = object_index(&machine.objects, id).ok_or(ExecutionError::InvalidHeapState)?;
    match &machine.objects[idx].body {
        ObjectBody::ShortArray(arr) => Ok(arr),
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}
pub(super) fn ensure_runtime(
    machine: &mut IntMachine,
) -> Result<(&mut M3gRuntime, &mut dyn Renderer3d), ExecutionError> {
    let profile = machine
        .profile
        .midp_mut()
        .ok_or(ExecutionError::UnsupportedClassOperation)?;
    let rt = profile.m3g_runtime.get_or_insert_with(M3gRuntime::default);
    let renderer = profile
        .renderer_3d
        .get_or_insert_with(Renderer3dSlot::default_software);
    Ok((rt, &mut **renderer))
}

pub(super) fn resolve_target(
    machine: &mut IntMachine,
    renderer: &mut dyn Renderer3d,
    target: RenderTarget3d,
    graphics: Value,
    format: i32,
    pixels: Value,
) -> Result<(), NativeFault> {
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

    let g_idx = machine.lcdui_index(graphics, machine.midp_id(MidpClass::Graphics))?;
    let place = {
        let graphics_id = machine.objects[g_idx].id;
        let Some(profile) = machine.profile_graphics(graphics_id) else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        profile.target.clone()
    };
    let (actual, surface) = match place {
        GraphicsTarget::Screen { .. } => {
            let ui = machine
                .profile
                .ui_mut()
                .ok_or(RenderError3d::TargetMismatch)?;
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
            let index =
                machine.lcdui_index(Value::Object(image_id), machine.midp_id(MidpClass::Image))?;
            let image_slot =
                match crate::execution::vm::profile_handle(&machine.objects[index].body) {
                    Some((crate::execution::vm::TAG_IMAGE, slot)) => slot,
                    _ => return Err(ExecutionError::InvalidHeapState.into()),
                };
            let Some(image) = machine.profile.arena_mut()?.image_mut(image_slot) else {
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
