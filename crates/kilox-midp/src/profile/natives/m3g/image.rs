// SPDX-License-Identifier: GPL-3.0-only

use crate::profile::native_api::{self, m3g_pass, ArrayKind, ArrayView, ClassId, NativeFault};
use kilox_host::{
    RenderError3d, RenderTarget3d, RenderTargetId, Renderer3d, Surface, SurfaceAlpha,
    TextureFormat3d,
};
use kilox_vm::execution::{ExecutionError, IntMachine, Value};

const M3G_IMAGE_ALPHA: i32 = 96;
const M3G_IMAGE_LUMINANCE: i32 = 97;
const M3G_IMAGE_LUMINANCE_ALPHA: i32 = 98;
const M3G_IMAGE_RGB: i32 = 99;
const M3G_IMAGE_RGBA: i32 = 100;

pub(in crate::profile::natives) fn zlib_inflate(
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
    native_api::check_array_allocation(machine, ArrayKind::Byte, expected)?;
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

    let arr_id = native_api::install_byte_array(
        machine,
        inflated.into_iter().map(|byte| byte as i8).collect(),
    )?;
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
    if bpp == 3 {
        surface.set_alpha_class(SurfaceAlpha::Opaque);
    } else {
        surface.recompute_alpha_class();
    }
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
    native_api::local(machine, frame_index, slot)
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
    match native_api::array_view(machine, value)? {
        ArrayView::Ints(arr) => Ok(arr),
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}

pub(super) fn float_array_slice(machine: &IntMachine, value: Value) -> Result<&[u32], NativeFault> {
    match native_api::array_view(machine, value)? {
        ArrayView::Floats(arr) => Ok(arr),
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}

pub(super) fn byte_array_slice(machine: &IntMachine, value: Value) -> Result<&[i8], NativeFault> {
    match native_api::array_view(machine, value)? {
        ArrayView::Bytes(arr) => Ok(arr),
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}

pub(super) fn short_array_slice(machine: &IntMachine, value: Value) -> Result<&[i16], NativeFault> {
    match native_api::array_view(machine, value)? {
        ArrayView::Shorts(arr) => Ok(arr),
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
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
            id: RenderTargetId::M3gPixels(id.logical_id()),
            width,
            height,
        };
        if target != expected {
            return Err(RenderError3d::TargetMismatch.into());
        }
        let bytes =
            native_api::byte_array_mut(machine, id).ok_or(ExecutionError::InvalidHeapState)?;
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

    m3g_pass::end_lcd_target(machine, renderer, target, graphics)
}
