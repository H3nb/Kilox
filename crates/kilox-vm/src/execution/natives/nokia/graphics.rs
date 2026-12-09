// SPDX-License-Identifier: GPL-3.0-only
use crate::execution::midp_ui::lcdui::graphics_error;
use crate::execution::midp_ui::screen_raster::SurfaceBlit;
use crate::execution::vm::{
    distinct_objects_mut, object_index, ClassId, ExecutionError, GraphicsTarget, IntMachine,
    NativeFault, ObjectBody, ObjectRecord, Value,
};
use crate::graphics::image::RasterImage;
use crate::graphics::nokia::{IntPixelFormat, Manipulation, NokiaError, ShortPixelFormat};
use crate::graphics::{Graphics, ImageAnchor, Region, RgbLayout};
use crate::surface::{Point, Surface, SurfaceError};

pub(in crate::execution::natives) fn create_image(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let width = local_int(machine, frame_index, 0)?;
    let height = local_int(machine, frame_index, 1)?;
    let argb = local_int(machine, frame_index, 2)? as u32;
    if width <= 0 || height <= 0 {
        return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
    }
    machine.check_image_budget(width, height)?;
    machine.reserve_lcdui_object()?;
    let surface = Surface::new(width as u32, height as u32, argb).map_err(surface_fault)?;
    let image = RasterImage::from_surface(surface, true);
    Ok(Some(machine.commit_lcdui_object(
        ClassId::Image,
        ObjectBody::Image(image),
    )))
}

pub(in crate::execution::natives) fn set_argb_color(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let g_idx = local_graphics(machine, frame_index, 0)?;
    let argb = local_int(machine, frame_index, 1)? as u32;
    let ObjectBody::Graphics { state, .. } = &mut machine.objects[g_idx].body else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    state.set_argb_color(argb);
    Ok(None)
}

pub(in crate::execution::natives) fn get_alpha_component(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let g_idx = local_graphics(machine, frame_index, 0)?;
    let ObjectBody::Graphics { state, .. } = &machine.objects[g_idx].body else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    Ok(Some(Value::Int(i32::from(state.alpha()))))
}

pub(in crate::execution::natives) fn draw_image(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let g_idx = local_graphics(machine, frame_index, 0)?;
    let img_val = local_value(machine, frame_index, 1)?;
    let img_idx = machine.lcdui_index(img_val, ClassId::Image)?;
    let x = local_int(machine, frame_index, 2)?;
    let y = local_int(machine, frame_index, 3)?;
    let anchor =
        ImageAnchor::try_from(local_int(machine, frame_index, 4)?).map_err(graphics_error)?;
    let manipulation =
        Manipulation::try_from(local_int(machine, frame_index, 5)?).map_err(nokia_fault)?;

    let target = match &machine.objects[g_idx].body {
        ObjectBody::Graphics { target, .. } => target.clone(),
        _ => return Err(ExecutionError::InvalidHeapState.into()),
    };
    match target {
        GraphicsTarget::Screen { .. } => {
            let source_id = machine.objects[img_idx].id;
            if machine.is_hd_image(source_id) {
                let (w, h) = match &machine.objects[img_idx].body {
                    ObjectBody::Image(img) => img.surface().dimensions(),
                    _ => return Err(ExecutionError::InvalidHeapState.into()),
                };
                let state_copy = match &machine.objects[g_idx].body {
                    ObjectBody::Graphics { state, .. } => state.clone(),
                    _ => return Err(ExecutionError::InvalidHeapState.into()),
                };
                if machine.try_draw_screen_hd_blit(
                    img_idx,
                    source_id,
                    &state_copy,
                    kilox_graphics::graphics::Region {
                        x: 0,
                        y: 0,
                        width: w as i32,
                        height: h as i32,
                    },
                    manipulation.image_transform(),
                    Point { x, y },
                    anchor,
                )? {
                    return Ok(None);
                }
                machine.sync_hd_image_for_read(source_id)?;
            }
            let (graphics_obj, source_obj) =
                distinct_objects_mut(&mut machine.objects, g_idx, img_idx);
            let (ObjectBody::Graphics { state, .. }, ObjectBody::Image(source)) =
                (&mut graphics_obj.body, &source_obj.body)
            else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            let Some(ui) = machine.ui.as_mut() else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            ui.draw_screen_blit(
                machine.renderer_3d.as_deref_mut(),
                state,
                SurfaceBlit::image(
                    source.surface(),
                    manipulation.image_transform(),
                    Point { x, y },
                    anchor,
                ),
            )?;
        }
        GraphicsTarget::Image(target_id) => {
            let target_idx = machine.lcdui_index(Value::Object(target_id), ClassId::Image)?;
            if target_idx == img_idx {
                machine.sync_hd_image_for_cpu_write(target_id)?;
                let source_snapshot = match &machine.objects[img_idx].body {
                    ObjectBody::Image(img) => img.surface().clone(),
                    _ => return Err(ExecutionError::InvalidHeapState.into()),
                };
                with_graphics(machine, g_idx, false, |graphics| {
                    graphics
                        .draw_nokia_image(&source_snapshot, Point { x, y }, anchor, manipulation)
                        .map_err(graphics_error)
                })?;
            } else {
                let source_id = machine.objects[img_idx].id;
                let (w, h) = match &machine.objects[img_idx].body {
                    ObjectBody::Image(img) => img.surface().dimensions(),
                    _ => return Err(ExecutionError::InvalidHeapState.into()),
                };
                let state_copy = match &machine.objects[g_idx].body {
                    ObjectBody::Graphics { state, .. } => state.clone(),
                    _ => return Err(ExecutionError::InvalidHeapState.into()),
                };
                if machine.try_draw_image_blit_hd(
                    target_idx,
                    target_id,
                    img_idx,
                    source_id,
                    &state_copy,
                    kilox_graphics::graphics::Region {
                        x: 0,
                        y: 0,
                        width: w as i32,
                        height: h as i32,
                    },
                    manipulation.image_transform(),
                    Point { x, y },
                    anchor,
                )? {
                    return Ok(None);
                }
                machine.sync_hd_image_for_read(source_id)?;
                machine.sync_hd_image_for_cpu_write(target_id)?;
                let (graphics_obj, target_obj, source_obj) =
                    distinct_three_objects_mut(&mut machine.objects, g_idx, target_idx, img_idx)?;
                let (
                    ObjectBody::Graphics { state, .. },
                    ObjectBody::Image(target_img),
                    ObjectBody::Image(source_img),
                ) = (
                    &mut graphics_obj.body,
                    &mut target_obj.body,
                    &source_obj.body,
                )
                else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                let mut graphics = target_img.bind_graphics(state).map_err(graphics_error)?;
                graphics
                    .draw_nokia_image(source_img.surface(), Point { x, y }, anchor, manipulation)
                    .map_err(graphics_error)?;
            }
        }
    }
    Ok(None)
}

pub(super) fn distinct_three_objects_mut(
    objects: &mut [ObjectRecord],
    a: usize,
    b: usize,
    c: usize,
) -> Result<(&mut ObjectRecord, &mut ObjectRecord, &mut ObjectRecord), ExecutionError> {
    if a == b || a == c || b == c {
        return Err(ExecutionError::InvalidHeapState);
    }
    let mut order = [a, b, c];
    order.sort_unstable();
    let (low, rest) = objects.split_at_mut(order[1]);
    let (mid, high) = rest.split_at_mut(order[2] - order[1]);
    let mut refs = [
        Some(&mut low[order[0]]),
        Some(&mut mid[0]),
        Some(&mut high[0]),
    ];
    let mut take = |idx: usize| -> Result<&mut ObjectRecord, ExecutionError> {
        let pos = order
            .iter()
            .position(|&candidate| candidate == idx)
            .ok_or(ExecutionError::InvalidHeapState)?;
        refs[pos].take().ok_or(ExecutionError::InvalidHeapState)
    };
    Ok((take(a)?, take(b)?, take(c)?))
}

pub(in crate::execution::natives) fn draw_triangle(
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
    if let ObjectBody::Graphics {
        state,
        target: GraphicsTarget::Screen { .. },
        ..
    } = &mut machine.objects[g_idx].body
    {
        let shape = if fill {
            kilox_host::Shape2d::FillTriangle([a, b, c])
        } else {
            kilox_host::Shape2d::DrawTriangle([a, b, c])
        };
        machine
            .ui
            .as_mut()
            .ok_or(ExecutionError::InvalidHeapState)?
            .draw_screen_shape(machine.renderer_3d.as_deref_mut(), state, shape, Some(argb))?;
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

pub(in crate::execution::natives) fn fill_polygon(
    machine: &mut IntMachine,
    frame: usize,
) -> Result<Option<Value>, NativeFault> {
    let graphics = local_graphics(machine, frame, 0)?;
    let x = local_array(machine, frame, 1, ClassId::IntArray)?;
    let y = local_array(machine, frame, 3, ClassId::IntArray)?;
    let out_of_bounds = || NativeFault::Guest(ClassId::ArrayIndexOutOfBoundsException);
    let count = usize::try_from(local_int(machine, frame, 5)?).map_err(|_| out_of_bounds())?;
    let coordinate_range = |index: usize, offset| {
        let offset =
            usize::try_from(local_int(machine, frame, offset)?).map_err(|_| out_of_bounds())?;
        let end = offset.checked_add(count).ok_or_else(out_of_bounds)?;
        let ObjectBody::IntArray(ref coordinates) = machine.objects[index].body else {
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

pub(in crate::execution::natives) fn draw_int_pixels(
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

    let pixels: Vec<u32> = match &machine.objects[arr_idx].body {
        ObjectBody::IntArray(words) => words.iter().map(|&w| w as u32).collect(),
        _ => return Err(ExecutionError::InvalidHeapState.into()),
    };

    with_graphics(machine, g_idx, false, |graphics| {
        graphics
            .draw_nokia_pixels(&pixels, layout, region, manipulation, format, transparency)
            .map_err(nokia_fault)
    })?;
    Ok(None)
}

pub(in crate::execution::natives) fn draw_short_pixels(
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

    let pixels: Vec<u16> = match &machine.objects[arr_idx].body {
        ObjectBody::ShortArray(words) => words.iter().map(|&w| w as u16).collect(),
        _ => return Err(ExecutionError::InvalidHeapState.into()),
    };

    with_graphics(machine, g_idx, false, |graphics| {
        graphics
            .draw_nokia_short_pixels(&pixels, layout, region, manipulation, format, transparency)
            .map_err(nokia_fault)
    })?;
    Ok(None)
}

pub(in crate::execution::natives) fn get_int_pixels(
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

    let mut buffer: Vec<u32> = match &machine.objects[arr_idx].body {
        ObjectBody::IntArray(words) => words.iter().map(|&w| w as u32).collect(),
        _ => return Err(ExecutionError::InvalidHeapState.into()),
    };

    with_graphics(machine, g_idx, true, |graphics| {
        graphics
            .read_nokia_pixels(&mut buffer, layout, region, format)
            .map_err(nokia_fault)
    })?;

    if let ObjectBody::IntArray(words) = &mut machine.objects[arr_idx].body {
        for (dst, &src) in words.iter_mut().zip(&buffer) {
            *dst = src as i32;
        }
    }
    Ok(None)
}

pub(in crate::execution::natives) fn get_short_pixels(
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

    let mut buffer: Vec<u16> = match &machine.objects[arr_idx].body {
        ObjectBody::ShortArray(words) => words.iter().map(|&w| w as u16).collect(),
        _ => return Err(ExecutionError::InvalidHeapState.into()),
    };

    with_graphics(machine, g_idx, true, |graphics| {
        graphics
            .read_nokia_short_pixels(&mut buffer, layout, region, format)
            .map_err(nokia_fault)
    })?;

    if let ObjectBody::ShortArray(words) = &mut machine.objects[arr_idx].body {
        for (dst, &src) in words.iter_mut().zip(&buffer) {
            *dst = src as i16;
        }
    }
    Ok(None)
}

pub(super) fn with_graphics(
    machine: &mut IntMachine,
    g_idx: usize,
    read: bool,
    action: impl FnOnce(&mut Graphics<'_>) -> Result<(), NativeFault>,
) -> Result<(), NativeFault> {
    let target = match &machine.objects[g_idx].body {
        ObjectBody::Graphics { target, .. } => target.clone(),
        _ => return Err(ExecutionError::InvalidHeapState.into()),
    };
    match target {
        GraphicsTarget::Image(image_id) => {
            if read {
                machine.sync_hd_image_for_read(image_id)?;
            } else {
                machine.sync_hd_image_for_cpu_write(image_id)?;
            }
            let img_idx = machine.lcdui_index(Value::Object(image_id), ClassId::Image)?;
            let (graphics_obj, image_obj) =
                distinct_objects_mut(&mut machine.objects, g_idx, img_idx);
            let (ObjectBody::Graphics { state, .. }, ObjectBody::Image(image)) =
                (&mut graphics_obj.body, &mut image_obj.body)
            else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            let mut graphics = image.bind_graphics(state).map_err(graphics_error)?;
            action(&mut graphics)
        }
        GraphicsTarget::Screen { .. } => {
            let ObjectBody::Graphics { state, .. } = &mut machine.objects[g_idx].body else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            let Some(ui) = machine.ui.as_mut() else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            if read {
                ui.read_screen(machine.renderer_3d.as_deref_mut())?;
                let mut graphics =
                    Graphics::bind_screen(&mut ui.screen, state).map_err(graphics_error)?;
                action(&mut graphics)
            } else {
                ui.draw_screen(machine.renderer_3d.as_deref_mut(), state, |mut graphics| {
                    action(&mut graphics)
                })
            }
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

pub(super) fn local_graphics(
    machine: &IntMachine,
    frame_index: usize,
    slot: usize,
) -> Result<usize, NativeFault> {
    let value = local_value(machine, frame_index, slot)?;
    machine.lcdui_index(value, ClassId::Graphics)
}

pub(super) fn local_array(
    machine: &IntMachine,
    frame_index: usize,
    slot: usize,
    expected: ClassId,
) -> Result<usize, NativeFault> {
    let value = local_value(machine, frame_index, slot)?;
    if value == Value::Null {
        return Err(NativeFault::Guest(ClassId::NullPointerException));
    }
    let Value::Object(id) = value else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    let idx = object_index(&machine.objects, id).ok_or(ExecutionError::InvalidHeapState)?;
    if machine.objects[idx].class != expected {
        return Err(ExecutionError::InvalidHeapState.into());
    }
    Ok(idx)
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
