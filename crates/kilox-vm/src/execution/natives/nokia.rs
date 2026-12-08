// SPDX-License-Identifier: GPL-3.0-only
//! NativeRegistry bindings for Nokia UI 1.1 `DirectUtils` and `DirectGraphics`,
//! backed directly by `kilox-graphics::nokia`.

use crate::execution::cldc::strings;
use crate::execution::midp_ui::lcdui::{graphics_error, LcduiFault};
use crate::execution::midp_ui::screen_raster::SurfaceBlit;
use crate::execution::vm::{
    distinct_objects_mut, object_index, ClassId, ExecutionError, GraphicsTarget, IntMachine,
    IntProgram, ObjectBody, ObjectRecord, SessionServiceHandler, Value,
};
use crate::graphics::image::RasterImage;
use crate::graphics::nokia::{IntPixelFormat, Manipulation, NokiaError, ShortPixelFormat};
use crate::graphics::{Graphics, ImageAnchor, Region, RgbLayout};
use crate::surface::{Point, Surface, SurfaceError};

pub(super) fn create_image(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, LcduiFault> {
    let width = local_int(machine, frame_index, 0)?;
    let height = local_int(machine, frame_index, 1)?;
    let argb = local_int(machine, frame_index, 2)? as u32;
    if width <= 0 || height <= 0 {
        return Err(LcduiFault::Guest(ClassId::IllegalArgumentException));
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

pub(super) fn set_argb_color(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, LcduiFault> {
    let g_idx = local_graphics(machine, frame_index, 0)?;
    let argb = local_int(machine, frame_index, 1)? as u32;
    let ObjectBody::Graphics { state, .. } = &mut machine.objects[g_idx].body else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    state.set_argb_color(argb);
    Ok(None)
}

pub(super) fn get_alpha_component(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, LcduiFault> {
    let g_idx = local_graphics(machine, frame_index, 0)?;
    let ObjectBody::Graphics { state, .. } = &machine.objects[g_idx].body else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    Ok(Some(Value::Int(i32::from(state.alpha()))))
}

pub(super) fn draw_image(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, LcduiFault> {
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

fn distinct_three_objects_mut(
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

pub(super) fn draw_triangle(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, LcduiFault> {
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

pub(super) fn fill_polygon(
    machine: &mut IntMachine,
    frame: usize,
) -> Result<Option<Value>, LcduiFault> {
    let graphics = local_graphics(machine, frame, 0)?;
    let x = local_array(machine, frame, 1, ClassId::IntArray)?;
    let y = local_array(machine, frame, 3, ClassId::IntArray)?;
    let out_of_bounds = || LcduiFault::Guest(ClassId::ArrayIndexOutOfBoundsException);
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

pub(super) fn draw_int_pixels(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, LcduiFault> {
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

pub(super) fn draw_short_pixels(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, LcduiFault> {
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

pub(super) fn get_int_pixels(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, LcduiFault> {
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

pub(super) fn get_short_pixels(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, LcduiFault> {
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

fn with_graphics(
    machine: &mut IntMachine,
    g_idx: usize,
    read: bool,
    action: impl FnOnce(&mut Graphics<'_>) -> Result<(), LcduiFault>,
) -> Result<(), LcduiFault> {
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

fn local_graphics(
    machine: &IntMachine,
    frame_index: usize,
    slot: usize,
) -> Result<usize, LcduiFault> {
    let value = local_value(machine, frame_index, slot)?;
    machine.lcdui_index(value, ClassId::Graphics)
}

fn local_array(
    machine: &IntMachine,
    frame_index: usize,
    slot: usize,
    expected: ClassId,
) -> Result<usize, LcduiFault> {
    let value = local_value(machine, frame_index, slot)?;
    if value == Value::Null {
        return Err(LcduiFault::Guest(ClassId::NullPointerException));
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

fn surface_fault(err: SurfaceError) -> LcduiFault {
    match err {
        SurfaceError::AllocationFailed => ExecutionError::AllocationFailed.into(),
        _ => LcduiFault::Guest(ClassId::IllegalArgumentException),
    }
}

fn nokia_fault(err: NokiaError) -> LcduiFault {
    match err {
        NokiaError::Graphics(g) => graphics_error(g),
        NokiaError::Surface(s) => surface_fault(s),
        NokiaError::InvalidManipulation | NokiaError::UnsupportedFormat => {
            LcduiFault::Guest(ClassId::IllegalArgumentException)
        }
    }
}

const DEVICE_CONTROL_CLASS: &[u8] = b"com/nokia/mid/ui/DeviceControl";
const DEVICE_BACKLIGHT_FIELD: &[u8] = b"backlightLevelPlusOne";
const DEVICE_ACTIVITY_FIELD: &[u8] = b"lastActivityNanos";

fn static_field_slot(program: &IntProgram, owner: &[u8], name: &[u8]) -> Option<usize> {
    let owner_id = program.class_environment.id_for_name(owner)?;
    program
        .fields
        .iter()
        .find(|field| field.is_static && field.owner == owner_id && field.name == name)
        .map(|field| field.slot)
}

pub(in crate::execution) fn device_backlight_level(
    program: &IntProgram,
    statics: &[Value],
) -> Option<u8> {
    let slot = static_field_slot(program, DEVICE_CONTROL_CLASS, DEVICE_BACKLIGHT_FIELD)?;
    match statics.get(slot)? {
        Value::Int(encoded) if (1..=101).contains(encoded) => Some((*encoded - 1) as u8),
        _ => None,
    }
}

pub(in crate::execution) fn record_user_activity(machine: &mut IntMachine, now_nanos: u64) {
    if let Some(slot) = static_field_slot(
        &machine.program,
        DEVICE_CONTROL_CLASS,
        DEVICE_ACTIVITY_FIELD,
    ) {
        if let Some(target) = machine.static_fields.get_mut(slot) {
            *target = Value::Long(now_nanos as i64);
        }
    }
}

pub(super) fn device_set_lights(
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, LcduiFault> {
    let light = local_int(machine, frame_index, 0)?;
    let level = local_int(machine, frame_index, 1)?;
    if light != 0 || !(0..=100).contains(&level) {
        return Err(LcduiFault::Guest(ClassId::IllegalArgumentException));
    }
    if let Some(slot) = static_field_slot(
        &machine.program,
        DEVICE_CONTROL_CLASS,
        DEVICE_BACKLIGHT_FIELD,
    ) {
        if let Some(target) = machine.static_fields.get_mut(slot) {
            *target = Value::Int(level + 1);
        }
    }
    if let Some(feedback) = services.and_then(SessionServiceHandler::device_feedback) {
        feedback.set_lights(light as u8, level as u8);
    }
    Ok(None)
}

pub(super) fn device_flash_lights(
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, LcduiFault> {
    let Some(Value::Long(duration)) = machine.frames[frame_index]
        .locals
        .first()
        .copied()
        .flatten()
    else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    if duration < 0 {
        return Err(LcduiFault::Guest(ClassId::IllegalArgumentException));
    }
    if let Some(feedback) = services.and_then(SessionServiceHandler::device_feedback) {
        feedback.flash_lights(duration as u64);
    }
    Ok(None)
}

pub(super) fn device_start_vibra(
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, LcduiFault> {
    let locals = &machine.frames[frame_index].locals;
    let Some(Value::Int(freq)) = locals.first().copied().flatten() else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    let Some(Value::Long(duration)) = locals.get(1).copied().flatten() else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    if !(0..=100).contains(&freq) || duration < 0 {
        return Err(LcduiFault::Guest(ClassId::IllegalArgumentException));
    }
    if let Some(feedback) = services.and_then(SessionServiceHandler::device_feedback) {
        if !feedback.start_vibra(freq as u8, duration as u64) {
            return Err(LcduiFault::Guest(ClassId::IllegalStateException));
        }
    }
    Ok(None)
}

pub(super) fn device_stop_vibra(
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, LcduiFault> {
    if let Some(feedback) = services.and_then(SessionServiceHandler::device_feedback) {
        feedback.stop_vibra();
    }
    Ok(None)
}

pub(super) fn device_get_user_inactivity_time(
    machine: &IntMachine,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, LcduiFault> {
    let now_nanos = services.map_or(0, SessionServiceHandler::now_nanos);
    let last_nanos = static_field_slot(
        &machine.program,
        DEVICE_CONTROL_CLASS,
        DEVICE_ACTIVITY_FIELD,
    )
    .and_then(|slot| machine.static_fields.get(slot))
    .and_then(|value| match *value {
        Value::Long(v) if v >= 0 => Some(v as u64),
        _ => None,
    })
    .unwrap_or(0);
    let elapsed_secs = now_nanos.saturating_sub(last_nanos) / 1_000_000_000;
    let clamped = i32::try_from(elapsed_secs).unwrap_or(i32::MAX);
    Ok(Some(Value::Int(clamped)))
}

pub(super) fn device_reset_user_inactivity_time(
    machine: &mut IntMachine,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, LcduiFault> {
    let now_nanos = services.map_or(0, SessionServiceHandler::now_nanos);
    record_user_activity(machine, now_nanos);
    Ok(None)
}

pub(super) fn clipboard_copy(
    machine: &IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, LcduiFault> {
    let value = local_value(machine, frame_index, 0)?;
    if value == Value::Null {
        return Ok(None);
    }
    let text = machine.string_value(value).map_err(|error| match error {
        strings::StringFault::Guest(class) => LcduiFault::Guest(class),
        strings::StringFault::Host(reason) => LcduiFault::Host(reason),
    })?;
    if let Some(clipboard) = services.and_then(SessionServiceHandler::host_clipboard) {
        let utf8 = String::from_utf16_lossy(text.as_units());
        clipboard.copy_text(&utf8);
    }
    Ok(None)
}

pub(super) fn multitouch_supported(
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, LcduiFault> {
    let supported = services.is_some_and(SessionServiceHandler::multitouch_supported);
    Ok(Some(Value::Int(i32::from(supported))))
}
