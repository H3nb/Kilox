// SPDX-License-Identifier: GPL-3.0-only
use crate::graphics::image::RasterImage;
use crate::graphics::nokia::{
    ByteMaskDest, BytePixelFormat, IntPixelFormat, Manipulation, NokiaError, ShortPixelFormat,
};
use crate::graphics::{ImageAnchor, Region, RgbLayout};
use crate::profile::midp_profile::access::MidpStateExt;
use crate::profile::midp_ui::font::{FontDispatchExt, FontSpec};
use crate::profile::midp_ui::lcdui::{self, dispatch::LcduiDispatchExt};
use crate::profile::native_api::{
    self,
    lcd::{self, graphics_error, with_graphics, with_graphics_and_objects},
    ArrayView, ClassId, NativeFault,
};
use crate::profile::vm::{heap_object, heap_object_mut, object_index, ObjectBody};
use crate::surface::{Point, Surface, SurfaceError};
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

pub(in crate::profile::natives) fn create_image_from_bytes(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let args = [
        local_value(machine, frame_index, 0)?,
        local_value(machine, frame_index, 1)?,
        local_value(machine, frame_index, 2)?,
    ];
    let source = lcdui::encoded_image_source(&args, &machine.objects)?;
    let (width, height) = lcdui::encoded_image_dimensions(source)?;
    machine.check_image_budget(width as i32, height as i32)?;
    machine.reserve_lcdui_object()?;
    let source = lcdui::encoded_image_source(&args, &machine.objects)?;
    let mut encoded = Vec::new();
    encoded
        .try_reserve_exact(source.len())
        .map_err(|_| ExecutionError::AllocationFailed)?;
    encoded.extend(source.iter().map(|&byte| byte as u8));
    let image = RasterImage::from_encoded(&encoded)
        .map_err(lcdui::png_error)?
        .into_mutable();
    Ok(Some(machine.commit_lcdui_image(image)?))
}

pub(in crate::profile::natives) fn get_font(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let face = local_int(machine, frame_index, 0)?;
    let style = local_int(machine, frame_index, 1)?;
    let height = local_int(machine, frame_index, 2)?;
    let spec = FontSpec::new_nokia(face, style, height)
        .ok_or(NativeFault::Guest(ClassId::IllegalArgumentException))?;
    machine.font_object(spec).map(Some)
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
    if lcd::with_shape(machine, g_idx, shape, argb)? {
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

pub(in crate::profile::natives) fn draw_polygon(
    machine: &mut IntMachine,
    frame: usize,
) -> Result<Option<Value>, NativeFault> {
    raster_polygon(machine, frame, false)
}

pub(in crate::profile::natives) fn fill_polygon(
    machine: &mut IntMachine,
    frame: usize,
) -> Result<Option<Value>, NativeFault> {
    raster_polygon(machine, frame, true)
}

fn raster_polygon(
    machine: &mut IntMachine,
    frame: usize,
    fill: bool,
) -> Result<Option<Value>, NativeFault> {
    let profile = machine
        .profile
        .midp_mut()
        .ok_or(ExecutionError::InvalidHeapState)?;
    let mut vertices = std::mem::take(&mut profile.polygon_vertices);
    let result = draw_polygon_arrays(machine, frame, fill, &mut vertices);
    vertices.clear();
    if let Some(profile) = machine.profile.midp_mut() {
        profile.polygon_vertices = vertices;
    }
    result
}

fn draw_polygon_arrays(
    machine: &mut IntMachine,
    frame: usize,
    fill: bool,
    vertices: &mut Vec<Point>,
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
        let ArrayView::Ints(coordinates) = native_api::array_view(machine, Value::Object(id))?
        else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        coordinates.get(offset..end).ok_or_else(out_of_bounds)
    };
    let xs = coordinate_range(x, 2)?;
    let ys = coordinate_range(y, 4)?;
    let argb = local_int(machine, frame, 6)? as u32;
    let min_points = if fill { 3 } else { 1 };
    if count < min_points || argb >> 24 == 0 {
        return Ok(None);
    }
    vertices
        .try_reserve_exact(count)
        .map_err(|_| ExecutionError::AllocationFailed)?;
    vertices.extend(xs.iter().zip(ys).map(|(&x, &y)| Point { x, y }));
    if lcd::with_polygon(machine, graphics, vertices, fill, argb)? {
        return Ok(None);
    }
    with_graphics(machine, graphics, false, |graphics| {
        if fill {
            graphics.fill_nokia_polygon(vertices, argb)
        } else {
            graphics.draw_nokia_polygon(vertices, argb)
        }
        .map_err(surface_fault)
    })?;
    Ok(None)
}

pub(in crate::profile::natives) fn draw_int_pixels(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let g_idx = local_graphics(machine, frame_index, 0)?;
    let arr_id = local_array(machine, frame_index, 1, ClassId::IntArray)?;
    let transparency = local_int(machine, frame_index, 2)? != 0;
    let (layout, region) = local_layout_and_region(machine, frame_index, 3)?;
    let manipulation =
        Manipulation::try_from(local_int(machine, frame_index, 9)?).map_err(nokia_fault)?;
    let format =
        IntPixelFormat::try_from(local_int(machine, frame_index, 10)?).map_err(nokia_fault)?;

    with_graphics_and_objects(machine, g_idx, false, |graphics, objects| {
        let Some(ObjectBody::IntArray(words)) = heap_object(objects, arr_id).map(|o| &o.body)
        else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        graphics
            .draw_nokia_int_pixels(words, layout, region, manipulation, format, transparency)
            .map_err(nokia_fault)
    })?;
    Ok(None)
}

pub(in crate::profile::natives) fn draw_short_pixels(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let g_idx = local_graphics(machine, frame_index, 0)?;
    let arr_id = local_array(machine, frame_index, 1, ClassId::ShortArray)?;
    let transparency = local_int(machine, frame_index, 2)? != 0;
    let (layout, region) = local_layout_and_region(machine, frame_index, 3)?;
    let manipulation =
        Manipulation::try_from(local_int(machine, frame_index, 9)?).map_err(nokia_fault)?;
    let format =
        ShortPixelFormat::try_from(local_int(machine, frame_index, 10)?).map_err(nokia_fault)?;

    with_graphics_and_objects(machine, g_idx, false, |graphics, objects| {
        let Some(ObjectBody::ShortArray(words)) = heap_object(objects, arr_id).map(|o| &o.body)
        else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        graphics
            .draw_nokia_i16_pixels(words, layout, region, manipulation, format, transparency)
            .map_err(nokia_fault)
    })?;
    Ok(None)
}

pub(in crate::profile::natives) fn draw_byte_pixels(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let g_idx = local_graphics(machine, frame_index, 0)?;
    let arr_id = local_array(machine, frame_index, 1, ClassId::ByteArray)?;
    let mask_id = local_optional_array(machine, frame_index, 2, ClassId::ByteArray)?;
    let (layout, region) = local_layout_and_region(machine, frame_index, 3)?;
    let manipulation =
        Manipulation::try_from(local_int(machine, frame_index, 9)?).map_err(nokia_fault)?;
    let format =
        BytePixelFormat::try_from(local_int(machine, frame_index, 10)?).map_err(nokia_fault)?;

    with_graphics_and_objects(machine, g_idx, false, |graphics, objects| {
        let Some(ObjectBody::ByteArray(pixels)) = heap_object(objects, arr_id).map(|o| &o.body)
        else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        let mask = match mask_id {
            None => None,
            Some(id) => match heap_object(objects, id).map(|o| &o.body) {
                Some(ObjectBody::ByteArray(bytes)) => Some(&**bytes),
                _ => return Err(ExecutionError::InvalidHeapState.into()),
            },
        };
        graphics
            .draw_nokia_byte_pixels(pixels, mask, layout, region, manipulation, format)
            .map_err(nokia_fault)
    })?;
    Ok(None)
}

pub(in crate::profile::natives) fn get_int_pixels(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let g_idx = local_graphics(machine, frame_index, 0)?;
    let arr_id = local_array(machine, frame_index, 1, ClassId::IntArray)?;
    let (layout, region) = local_layout_and_region(machine, frame_index, 2)?;
    let format =
        IntPixelFormat::try_from(local_int(machine, frame_index, 8)?).map_err(nokia_fault)?;

    with_graphics_and_objects(machine, g_idx, true, |graphics, objects| {
        let Some(ObjectBody::IntArray(words)) =
            heap_object_mut(objects, arr_id).map(|o| &mut o.body)
        else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        graphics
            .read_nokia_int_pixels(words, layout, region, format)
            .map_err(nokia_fault)
    })?;
    Ok(None)
}

pub(in crate::profile::natives) fn get_short_pixels(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let g_idx = local_graphics(machine, frame_index, 0)?;
    let arr_id = local_array(machine, frame_index, 1, ClassId::ShortArray)?;
    let (layout, region) = local_layout_and_region(machine, frame_index, 2)?;
    let format =
        ShortPixelFormat::try_from(local_int(machine, frame_index, 8)?).map_err(nokia_fault)?;

    with_graphics_and_objects(machine, g_idx, true, |graphics, objects| {
        let Some(ObjectBody::ShortArray(words)) =
            heap_object_mut(objects, arr_id).map(|o| &mut o.body)
        else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        graphics
            .read_nokia_i16_pixels(words, layout, region, format)
            .map_err(nokia_fault)
    })?;
    Ok(None)
}

pub(in crate::profile::natives) fn get_byte_pixels(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let g_idx = local_graphics(machine, frame_index, 0)?;
    let arr_id = local_array(machine, frame_index, 1, ClassId::ByteArray)?;
    let mask_id = local_optional_array(machine, frame_index, 2, ClassId::ByteArray)?;
    let (layout, region) = local_layout_and_region(machine, frame_index, 3)?;
    let format =
        BytePixelFormat::try_from(local_int(machine, frame_index, 9)?).map_err(nokia_fault)?;

    with_graphics_and_objects(machine, g_idx, true, |graphics, objects| match mask_id {
        None => {
            let Some(ObjectBody::ByteArray(pixels)) =
                heap_object_mut(objects, arr_id).map(|o| &mut o.body)
            else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            graphics
                .read_nokia_byte_pixels(pixels, ByteMaskDest::None, layout, region, format)
                .map_err(nokia_fault)
        }
        Some(id) if id == arr_id => {
            let Some(ObjectBody::ByteArray(pixels)) =
                heap_object_mut(objects, arr_id).map(|o| &mut o.body)
            else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            graphics
                .read_nokia_byte_pixels(pixels, ByteMaskDest::Aliased, layout, region, format)
                .map_err(nokia_fault)
        }
        Some(id) => {
            let Some(px_idx) = object_index(objects, arr_id) else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            let Some(mask_idx) = object_index(objects, id) else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            let Ok([px_obj, mask_obj]) = objects.get_disjoint_mut([px_idx, mask_idx]) else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            let (ObjectBody::ByteArray(pixels), ObjectBody::ByteArray(mask)) =
                (&mut px_obj.body, &mut mask_obj.body)
            else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            graphics
                .read_nokia_byte_pixels(
                    pixels,
                    ByteMaskDest::Separate(mask),
                    layout,
                    region,
                    format,
                )
                .map_err(nokia_fault)
        }
    })?;
    Ok(None)
}

fn local_layout_and_region(
    machine: &IntMachine,
    frame_index: usize,
    start_slot: usize,
) -> Result<(RgbLayout, Region), NativeFault> {
    Ok((
        RgbLayout {
            offset: local_int(machine, frame_index, start_slot)?,
            scanlength: local_int(machine, frame_index, start_slot + 1)?,
        },
        Region {
            x: local_int(machine, frame_index, start_slot + 2)?,
            y: local_int(machine, frame_index, start_slot + 3)?,
            width: local_int(machine, frame_index, start_slot + 4)?,
            height: local_int(machine, frame_index, start_slot + 5)?,
        },
    ))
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

fn local_optional_array(
    machine: &IntMachine,
    frame_index: usize,
    slot: usize,
    expected: ClassId,
) -> Result<Option<ObjectId>, NativeFault> {
    let value = local_value(machine, frame_index, slot)?;
    if value == Value::Null {
        return Ok(None);
    }
    lcd::array_id(machine, value, expected).map(Some)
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
