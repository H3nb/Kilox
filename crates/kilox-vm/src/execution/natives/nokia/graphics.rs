// SPDX-License-Identifier: GPL-3.0-only
use crate::execution::midp_ui::lcdui::graphics_error;
use crate::execution::midp_ui::screen_raster::SurfaceBlit;
use crate::execution::vm::MidpClass;
use crate::execution::vm::{
    object_index, ClassId, ExecutionError, GraphicsTarget, IntMachine, NativeFault, ObjectBody,
    Value,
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
    Ok(Some({
        let slot = machine.profile.arena_mut()?.insert_image(image);
        machine.commit_lcdui_object(
            machine.midp_id(MidpClass::Image),
            ObjectBody::ProfileHandle {
                tag: crate::execution::vm::TAG_IMAGE,
                slot,
            },
        )
    }))
}

pub(in crate::execution::natives) fn set_argb_color(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let g_idx = local_graphics(machine, frame_index, 0)?;
    let argb = local_int(machine, frame_index, 1)? as u32;
    let graphics_id = machine.objects[g_idx].id;
    let Some(graphics) = machine.profile_graphics_mut(graphics_id) else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    graphics.state.set_argb_color(argb);
    Ok(None)
}

pub(in crate::execution::natives) fn get_alpha_component(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let g_idx = local_graphics(machine, frame_index, 0)?;
    let graphics_id = machine.objects[g_idx].id;
    let Some(graphics) = machine.profile_graphics(graphics_id) else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    Ok(Some(Value::Int(i32::from(graphics.state.alpha()))))
}

pub(in crate::execution::natives) fn draw_image(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let g_idx = local_graphics(machine, frame_index, 0)?;
    let img_val = local_value(machine, frame_index, 1)?;
    let img_idx = machine.lcdui_index(img_val, machine.midp_id(MidpClass::Image))?;
    let x = local_int(machine, frame_index, 2)?;
    let y = local_int(machine, frame_index, 3)?;
    let anchor =
        ImageAnchor::try_from(local_int(machine, frame_index, 4)?).map_err(graphics_error)?;
    let manipulation =
        Manipulation::try_from(local_int(machine, frame_index, 5)?).map_err(nokia_fault)?;

    let target = {
        let graphics_id = machine.objects[g_idx].id;
        let Some(graphics) = machine.profile_graphics(graphics_id) else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        graphics.target.clone()
    };
    match target {
        GraphicsTarget::Screen { .. } => {
            let source_id = machine.objects[img_idx].id;
            if machine.is_hd_image(source_id) {
                let (w, h) = {
                    let Some(img) = machine.profile_image(source_id) else {
                        return Err(ExecutionError::InvalidHeapState.into());
                    };
                    img.surface().dimensions()
                };
                let state_copy = {
                    let graphics_id = machine.objects[g_idx].id;
                    let Some(graphics) = machine.profile_graphics(graphics_id) else {
                        return Err(ExecutionError::InvalidHeapState.into());
                    };
                    graphics.state.clone()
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
            let graphics_slot =
                match crate::execution::vm::profile_handle(&machine.objects[g_idx].body) {
                    Some((crate::execution::vm::TAG_GRAPHICS, slot)) => slot,
                    _ => return Err(ExecutionError::InvalidHeapState.into()),
                };
            let source_slot =
                match crate::execution::vm::profile_handle(&machine.objects[img_idx].body) {
                    Some((crate::execution::vm::TAG_IMAGE, slot)) => slot,
                    _ => return Err(ExecutionError::InvalidHeapState.into()),
                };
            let profile = machine
                .profile
                .midp_mut()
                .ok_or(ExecutionError::InvalidHeapState)?;
            let Some((state, source)) = profile
                .arena
                .bind_graphics_state_and_image(graphics_slot, source_slot)
            else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            let Some(ui) = profile.ui.as_mut() else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            ui.draw_screen_blit(
                profile.renderer_3d.as_deref_mut(),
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
            let target_idx =
                machine.lcdui_index(Value::Object(target_id), machine.midp_id(MidpClass::Image))?;
            if target_idx == img_idx {
                machine.sync_hd_image_for_cpu_write(target_id)?;
                let source_snapshot = {
                    let source_id = machine.objects[img_idx].id;
                    let Some(img) = machine.profile_image(source_id) else {
                        return Err(ExecutionError::InvalidHeapState.into());
                    };
                    img.surface().clone()
                };
                with_graphics(machine, g_idx, false, |graphics| {
                    graphics
                        .draw_nokia_image(&source_snapshot, Point { x, y }, anchor, manipulation)
                        .map_err(graphics_error)
                })?;
            } else {
                let source_id = machine.objects[img_idx].id;
                let (w, h) = {
                    let Some(img) = machine.profile_image(source_id) else {
                        return Err(ExecutionError::InvalidHeapState.into());
                    };
                    img.surface().dimensions()
                };
                let state_copy = {
                    let graphics_id = machine.objects[g_idx].id;
                    let Some(graphics) = machine.profile_graphics(graphics_id) else {
                        return Err(ExecutionError::InvalidHeapState.into());
                    };
                    graphics.state.clone()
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
                let graphics_slot =
                    match crate::execution::vm::profile_handle(&machine.objects[g_idx].body) {
                        Some((crate::execution::vm::TAG_GRAPHICS, slot)) => slot,
                        _ => return Err(ExecutionError::InvalidHeapState.into()),
                    };
                let target_slot =
                    match crate::execution::vm::profile_handle(&machine.objects[target_idx].body) {
                        Some((crate::execution::vm::TAG_IMAGE, slot)) => slot,
                        _ => return Err(ExecutionError::InvalidHeapState.into()),
                    };
                let source_slot =
                    match crate::execution::vm::profile_handle(&machine.objects[img_idx].body) {
                        Some((crate::execution::vm::TAG_IMAGE, slot)) => slot,
                        _ => return Err(ExecutionError::InvalidHeapState.into()),
                    };
                let Some((state, target_img, source_img)) = machine
                    .profile
                    .arena_mut()?
                    .bind_draw_target(graphics_slot, target_slot, source_slot)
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
    let graphics_id = machine.objects[g_idx].id;
    let is_screen = machine
        .profile_graphics(graphics_id)
        .is_some_and(|graphics| matches!(graphics.target, GraphicsTarget::Screen { .. }));
    if is_screen {
        let graphics_slot = match crate::execution::vm::profile_handle(&machine.objects[g_idx].body)
        {
            Some((crate::execution::vm::TAG_GRAPHICS, slot)) => slot,
            _ => return Err(ExecutionError::InvalidHeapState.into()),
        };
        let profile = machine
            .profile
            .midp_mut()
            .ok_or(ExecutionError::InvalidHeapState)?;
        let Some(graphics) = profile.arena.graphics_mut(graphics_slot) else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        let state = &mut graphics.state;
        let shape = if fill {
            kilox_host::Shape2d::FillTriangle([a, b, c])
        } else {
            kilox_host::Shape2d::DrawTriangle([a, b, c])
        };
        profile
            .ui
            .as_mut()
            .ok_or(ExecutionError::InvalidHeapState)?
            .draw_screen_shape(profile.renderer_3d.as_deref_mut(), state, shape, Some(argb))?;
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
    let target = {
        let graphics_id = machine.objects[g_idx].id;
        let Some(graphics) = machine.profile_graphics(graphics_id) else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        graphics.target.clone()
    };
    match target {
        GraphicsTarget::Image(image_id) => {
            if read {
                machine.sync_hd_image_for_read(image_id)?;
            } else {
                machine.sync_hd_image_for_cpu_write(image_id)?;
            }
            let img_idx =
                machine.lcdui_index(Value::Object(image_id), machine.midp_id(MidpClass::Image))?;
            let graphics_slot =
                match crate::execution::vm::profile_handle(&machine.objects[g_idx].body) {
                    Some((crate::execution::vm::TAG_GRAPHICS, slot)) => slot,
                    _ => return Err(ExecutionError::InvalidHeapState.into()),
                };
            let image_slot =
                match crate::execution::vm::profile_handle(&machine.objects[img_idx].body) {
                    Some((crate::execution::vm::TAG_IMAGE, slot)) => slot,
                    _ => return Err(ExecutionError::InvalidHeapState.into()),
                };
            let Some((state, image)) = machine
                .profile
                .arena_mut()?
                .bind_graphics_and_image_mut(graphics_slot, image_slot)
            else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            let mut graphics = image.bind_graphics(state).map_err(graphics_error)?;
            action(&mut graphics)
        }
        GraphicsTarget::Screen { .. } => {
            let graphics_slot =
                match crate::execution::vm::profile_handle(&machine.objects[g_idx].body) {
                    Some((crate::execution::vm::TAG_GRAPHICS, slot)) => slot,
                    _ => return Err(ExecutionError::InvalidHeapState.into()),
                };
            let profile = machine
                .profile
                .midp_mut()
                .ok_or(ExecutionError::InvalidHeapState)?;
            let Some(graphics_profile) = profile.arena.graphics_mut(graphics_slot) else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            let state = &mut graphics_profile.state;
            let Some(ui) = profile.ui.as_mut() else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            if read {
                ui.read_screen(profile.renderer_3d.as_deref_mut())?;
                let mut graphics =
                    Graphics::bind_screen(&mut ui.screen, state).map_err(graphics_error)?;
                action(&mut graphics)
            } else {
                ui.draw_screen(profile.renderer_3d.as_deref_mut(), state, |mut graphics| {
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
    machine.lcdui_index(value, machine.midp_id(MidpClass::Graphics))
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
