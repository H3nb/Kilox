// SPDX-License-Identifier: GPL-3.0-only
use crate::graphics::image::RasterImage;
use crate::graphics::nokia::{IntPixelFormat, Manipulation, NokiaError, ShortPixelFormat};
use crate::graphics::{ImageAnchor, Region, RgbLayout};
use crate::surface::{Point, Surface, SurfaceError};
use kilox_vm::execution::profile_native::{
    self,
    lcd::{self, graphics_error, with_graphics},
    ArrayView, ClassId, NativeFault,
};
use kilox_vm::execution::{ExecutionError, IntMachine, ObjectId, Value};

pub(in crate::profile::natives) fn create_image(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let width = local_int(machine, frame_index, 0)?;
    let height = local_int(machine, frame_index, 1)?;
    let argb = local_int(machine, frame_index, 2)? as u32;
    if width <= 0 || height <= 0 {
        return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
    }
    let image = lcd::new_mutable_image(machine, width, height, || {
        let surface = Surface::new(width as u32, height as u32, argb).map_err(surface_fault)?;
        Ok(RasterImage::from_surface(surface, true))
    })?;
    Ok(Some(image))
}

pub(in crate::profile::natives) fn set_argb_color(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let g_idx = local_graphics(machine, frame_index, 0)?;
    let argb = local_int(machine, frame_index, 1)? as u32;
    let Some(state) = lcd::graphics_state_mut_at(machine, g_idx) else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    state.set_argb_color(argb);
    Ok(None)
}

pub(in crate::profile::natives) fn get_alpha_component(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let g_idx = local_graphics(machine, frame_index, 0)?;
    let Some(state) = lcd::graphics_state_at(machine, g_idx) else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    Ok(Some(Value::Int(i32::from(state.alpha()))))
}

pub(in crate::profile::natives) fn draw_image(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let g_idx = local_graphics(machine, frame_index, 0)?;
    let img_val = local_value(machine, frame_index, 1)?;
    let img_idx = lcd::image_index(machine, img_val)?;
    let x = local_int(machine, frame_index, 2)?;
    let y = local_int(machine, frame_index, 3)?;
    let anchor =
        ImageAnchor::try_from(local_int(machine, frame_index, 4)?).map_err(graphics_error)?;
    let manipulation =
        Manipulation::try_from(local_int(machine, frame_index, 5)?).map_err(nokia_fault)?;

    lcd::with_image_blit(
        machine,
        g_idx,
        img_idx,
        manipulation.image_transform(),
        Point { x, y },
        anchor,
        |graphics, source| {
            graphics
                .draw_nokia_image(source, Point { x, y }, anchor, manipulation)
                .map_err(graphics_error)
        },
    )?;
    Ok(None)
}

pub(in crate::profile::natives) fn draw_triangle(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let g_idx = local_graphics(machine, frame_index, 0)?;
    let a = Point {
        x: local_int(machine, frame_index, 1)?,
        y: local_int(machine, frame_index, 2)?,
    };
    let b = Point {
        x: local_int(machine, frame_index, 3)?,
        y: local_int(machine, frame_index, 4)?,
    };
    let c = Point {
        x: local_int(machine, frame_index, 5)?,
        y: local_int(machine, frame_index, 6)?,
    };
    let argb = local_int(machine, frame_index, 7)? as u32;
    let fill = local_int(machine, frame_index, 8)? != 0;
    let shape = if fill {
        kilox_host::Shape2d::FillTriangle([a, b, c])
    } else {
        kilox_host::Shape2d::DrawTriangle([a, b, c])
    };
    if lcd::with_screen_shape(machine, g_idx, shape, argb)? {
        return Ok(None);
    }
    with_graphics(machine, g_idx, false, |graphics| {
        if fill {
            graphics.fill_nokia_triangle(a, b, c, argb);
        } else {
            graphics.draw_nokia_triangle(a, b, c, argb);
        }
        Ok(())
    })?;
    Ok(None)
}

pub(in crate::profile::natives) fn fill_polygon(
    machine: &mut IntMachine,
    frame: usize,
) -> Result<Option<Value>, NativeFault> {
    let graphics = local_graphics(machine, frame, 0)?;
    let x = local_array(machine, frame, 1, ClassId::IntArray)?;
    let y = local_array(machine, frame, 3, ClassId::IntArray)?;
    let out_of_bounds = || NativeFault::Guest(ClassId::ArrayIndexOutOfBoundsException);
    let count = usize::try_from(local_int(machine, frame, 5)?).map_err(|_| out_of_bounds())?;
    let coordinate_range = |id: ObjectId, offset| {
        let offset =
            usize::try_from(local_int(machine, frame, offset)?).map_err(|_| out_of_bounds())?;
        let end = offset.checked_add(count).ok_or_else(out_of_bounds)?;
        let ArrayView::Ints(coordinates) = profile_native::array_view(machine, Value::Object(id))?
        else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        coordinates.get(offset..end).ok_or_else(out_of_bounds)
    };
    let xs = coordinate_range(x, 2)?;
    let ys = coordinate_range(y, 4)?;
    let argb = local_int(machine, frame, 6)? as u32;
    if count < 3 || argb >> 24 == 0 {
        return Ok(None);
    }
    let mut vertices = Vec::new();
    vertices
        .try_reserve_exact(count)
        .map_err(|_| ExecutionError::AllocationFailed)?;
    vertices.extend(xs.iter().zip(ys).map(|(&x, &y)| Point { x, y }));
    with_graphics(machine, graphics, false, |graphics| {
        graphics
            .fill_nokia_polygon(&vertices, argb)
            .map_err(surface_fault)
    })?;
    Ok(None)
}

pub(in crate::profile::natives) fn draw_int_pixels(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let g_idx = local_graphics(machine, frame_index, 0)?;
    let arr_idx = local_array(machine, frame_index, 1, ClassId::IntArray)?;
    let transparency = local_int(machine, frame_index, 2)? != 0;
    let layout = RgbLayout {
        offset: local_int(machine, frame_index, 3)?,
        scanlength: local_int(machine, frame_index, 4)?,
    };
    let region = Region {
        x: local_int(machine, frame_index, 5)?,
        y: local_int(machine, frame_index, 6)?,
        width: local_int(machine, frame_index, 7)?,
        height: local_int(machine, frame_index, 8)?,
    };
    let manipulation =
        Manipulation::try_from(local_int(machine, frame_index, 9)?).map_err(nokia_fault)?;
    let format =
        IntPixelFormat::try_from(local_int(machine, frame_index, 10)?).map_err(nokia_fault)?;

    let pixels: Vec<u32> = match profile_native::array_view(machine, Value::Object(arr_idx))? {
        ArrayView::Ints(words) => words.iter().map(|&w| w as u32).collect(),
        _ => return Err(ExecutionError::InvalidHeapState.into()),
    };

    with_graphics(machine, g_idx, false, |graphics| {
        graphics
            .draw_nokia_pixels(&pixels, layout, region, manipulation, format, transparency)
            .map_err(nokia_fault)
    })?;
    Ok(None)
}

pub(in crate::profile::natives) fn draw_short_pixels(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let g_idx = local_graphics(machine, frame_index, 0)?;
    let arr_idx = local_array(machine, frame_index, 1, ClassId::ShortArray)?;
    let transparency = local_int(machine, frame_index, 2)? != 0;
    let layout = RgbLayout {
        offset: local_int(machine, frame_index, 3)?,
        scanlength: local_int(machine, frame_index, 4)?,
    };
    let region = Region {
        x: local_int(machine, frame_index, 5)?,
        y: local_int(machine, frame_index, 6)?,
        width: local_int(machine, frame_index, 7)?,
        height: local_int(machine, frame_index, 8)?,
    };
    let manipulation =
        Manipulation::try_from(local_int(machine, frame_index, 9)?).map_err(nokia_fault)?;
    let format =
        ShortPixelFormat::try_from(local_int(machine, frame_index, 10)?).map_err(nokia_fault)?;

    let pixels: Vec<u16> = match profile_native::array_view(machine, Value::Object(arr_idx))? {
        ArrayView::Shorts(words) => words.iter().map(|&w| w as u16).collect(),
        _ => return Err(ExecutionError::InvalidHeapState.into()),
    };

    with_graphics(machine, g_idx, false, |graphics| {
        graphics
            .draw_nokia_short_pixels(&pixels, layout, region, manipulation, format, transparency)
            .map_err(nokia_fault)
    })?;
    Ok(None)
}

pub(in crate::profile::natives) fn get_int_pixels(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let g_idx = local_graphics(machine, frame_index, 0)?;
    let arr_idx = local_array(machine, frame_index, 1, ClassId::IntArray)?;
    let layout = RgbLayout {
        offset: local_int(machine, frame_index, 2)?,
        scanlength: local_int(machine, frame_index, 3)?,
    };
    let region = Region {
        x: local_int(machine, frame_index, 4)?,
        y: local_int(machine, frame_index, 5)?,
        width: local_int(machine, frame_index, 6)?,
        height: local_int(machine, frame_index, 7)?,
    };
    let format =
        IntPixelFormat::try_from(local_int(machine, frame_index, 8)?).map_err(nokia_fault)?;

    let mut buffer: Vec<u32> = match profile_native::array_view(machine, Value::Object(arr_idx))? {
        ArrayView::Ints(words) => words.iter().map(|&w| w as u32).collect(),
        _ => return Err(ExecutionError::InvalidHeapState.into()),
    };

    with_graphics(machine, g_idx, true, |graphics| {
        graphics
            .read_nokia_pixels(&mut buffer, layout, region, format)
            .map_err(nokia_fault)
    })?;

    if let Ok(words) = profile_native::int_array_mut(machine, Value::Object(arr_idx)) {
        for (dst, &src) in words.iter_mut().zip(&buffer) {
            *dst = src as i32;
        }
    }
    Ok(None)
}

pub(in crate::profile::natives) fn get_short_pixels(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let g_idx = local_graphics(machine, frame_index, 0)?;
    let arr_idx = local_array(machine, frame_index, 1, ClassId::ShortArray)?;
    let layout = RgbLayout {
        offset: local_int(machine, frame_index, 2)?,
        scanlength: local_int(machine, frame_index, 3)?,
    };
    let region = Region {
        x: local_int(machine, frame_index, 4)?,
        y: local_int(machine, frame_index, 5)?,
        width: local_int(machine, frame_index, 6)?,
        height: local_int(machine, frame_index, 7)?,
    };
    let format =
        ShortPixelFormat::try_from(local_int(machine, frame_index, 8)?).map_err(nokia_fault)?;

    let mut buffer: Vec<u16> = match profile_native::array_view(machine, Value::Object(arr_idx))? {
        ArrayView::Shorts(words) => words.iter().map(|&w| w as u16).collect(),
        _ => return Err(ExecutionError::InvalidHeapState.into()),
    };

    with_graphics(machine, g_idx, true, |graphics| {
        graphics
            .read_nokia_short_pixels(&mut buffer, layout, region, format)
            .map_err(nokia_fault)
    })?;

    if let Ok(words) = profile_native::short_array_mut(machine, arr_idx) {
        for (dst, &src) in words.iter_mut().zip(&buffer) {
            *dst = src as i16;
        }
    }
    Ok(None)
}

pub(super) fn local_value(
    machine: &IntMachine,
    frame_index: usize,
    slot: usize,
) -> Result<Value, NativeFault> {
    profile_native::local(machine, frame_index, slot)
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

pub(super) fn local_graphics(
    machine: &IntMachine,
    frame_index: usize,
    slot: usize,
) -> Result<usize, NativeFault> {
    let value = local_value(machine, frame_index, slot)?;
    lcd::graphics_index(machine, value)
}

pub(super) fn local_array(
    machine: &IntMachine,
    frame_index: usize,
    slot: usize,
    expected: ClassId,
) -> Result<ObjectId, NativeFault> {
    lcd::array_id(machine, local_value(machine, frame_index, slot)?, expected)
}

pub(super) fn surface_fault(err: SurfaceError) -> NativeFault {
    match err {
        SurfaceError::AllocationFailed => ExecutionError::AllocationFailed.into(),
        _ => NativeFault::Guest(ClassId::IllegalArgumentException),
    }
}

pub(super) fn nokia_fault(err: NokiaError) -> NativeFault {
    match err {
        NokiaError::Graphics(g) => graphics_error(g),
        NokiaError::Surface(s) => surface_fault(s),
        NokiaError::InvalidManipulation | NokiaError::UnsupportedFormat => {
            NativeFault::Guest(ClassId::IllegalArgumentException)
        }
    }
}
