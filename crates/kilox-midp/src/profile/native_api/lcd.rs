// SPDX-License-Identifier: GPL-3.0-only
//! Borrow logical LCDUI surfaces for native draw commands.

use super::{ClassId, NativeFault};
use crate::execution::{ExecutionError, IntMachine, ObjectId, Value};
use crate::graphics::{
    image::RasterImage, Graphics, GraphicsError, GraphicsState, ImageAnchor, ImageTransform,
};
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::midp_ui::lcdui;
use crate::profile::midp_ui::screen_raster::SurfaceBlit;
use crate::profile::vm::{heap_object, GraphicsTarget, MidpClass, ObjectRecord};
use kilox_host::{Point, Shape2d, Surface};

pub fn new_mutable_image(
    machine: &mut IntMachine,
    width: i32,
    height: i32,
    initialize: impl FnOnce() -> Result<RasterImage, NativeFault>,
) -> Result<Value, NativeFault> {
    machine.check_image_budget(width, height)?;
    machine.reserve_lcdui_object()?;
    Ok(machine.commit_lcdui_image(initialize()?)?)
}

pub fn graphics_index(machine: &IntMachine, value: Value) -> Result<usize, NativeFault> {
    machine.lcdui_index(value, machine.midp_id(MidpClass::Graphics))
}

pub fn image_index(machine: &IntMachine, value: Value) -> Result<usize, NativeFault> {
    machine.lcdui_index(value, machine.midp_id(MidpClass::Image))
}

pub fn graphics_state_at(machine: &IntMachine, index: usize) -> Option<&GraphicsState> {
    let id = machine.objects.get(index)?.id;
    Some(&machine.profile_graphics(id)?.state)
}

pub fn graphics_state_mut_at(machine: &mut IntMachine, index: usize) -> Option<&mut GraphicsState> {
    let id = machine.objects.get(index)?.id;
    Some(&mut machine.profile_graphics_mut(id)?.state)
}

pub fn with_shape(
    machine: &mut IntMachine,
    graphics_index: usize,
    shape: Shape2d,
    argb: u32,
) -> Result<bool, NativeFault> {
    let graphics_id = machine.objects[graphics_index].id;
    let target = machine
        .profile_graphics(graphics_id)
        .ok_or(ExecutionError::InvalidHeapState)?
        .target
        .clone();
    match target {
        GraphicsTarget::Screen { .. } => {
            let graphics_slot =
                match crate::profile::vm::profile_handle(&machine.objects[graphics_index].body) {
                    Some((crate::profile::vm::TAG_GRAPHICS, slot)) => slot,
                    _ => return Err(ExecutionError::InvalidHeapState.into()),
                };
            let profile = machine
                .profile
                .midp_mut()
                .ok_or(ExecutionError::InvalidHeapState)?;
            let graphics = profile
                .arena
                .graphics_mut(graphics_slot)
                .ok_or(ExecutionError::InvalidHeapState)?;
            profile
                .ui
                .as_mut()
                .ok_or(ExecutionError::InvalidHeapState)?
                .draw_screen_shape(
                    profile.renderer_3d.as_deref_mut(),
                    &mut graphics.state,
                    shape,
                    Some(argb),
                )?;
            Ok(true)
        }
        GraphicsTarget::Image(target_id) => {
            let target_idx =
                machine.lcdui_index(Value::Object(target_id), machine.midp_id(MidpClass::Image))?;
            let state_copy = machine
                .profile_graphics(graphics_id)
                .ok_or(ExecutionError::InvalidHeapState)?
                .state
                .clone();
            machine.try_draw_image_shape_hd(target_idx, target_id, &state_copy, shape, Some(argb))
        }
    }
}

pub fn with_polygon(
    machine: &mut IntMachine,
    graphics_index: usize,
    vertices: &[Point],
    filled: bool,
    argb: u32,
) -> Result<bool, NativeFault> {
    let graphics_id = machine.objects[graphics_index].id;
    let target = machine
        .profile_graphics(graphics_id)
        .ok_or(ExecutionError::InvalidHeapState)?
        .target
        .clone();
    match target {
        GraphicsTarget::Screen { .. } => {
            let graphics_slot =
                match crate::profile::vm::profile_handle(&machine.objects[graphics_index].body) {
                    Some((crate::profile::vm::TAG_GRAPHICS, slot)) => slot,
                    _ => return Err(ExecutionError::InvalidHeapState.into()),
                };
            let profile = machine
                .profile
                .midp_mut()
                .ok_or(ExecutionError::InvalidHeapState)?;
            let graphics = profile
                .arena
                .graphics_mut(graphics_slot)
                .ok_or(ExecutionError::InvalidHeapState)?;
            profile
                .ui
                .as_mut()
                .ok_or(ExecutionError::InvalidHeapState)?
                .draw_screen_polygon(
                    profile.renderer_3d.as_deref_mut(),
                    &mut graphics.state,
                    vertices,
                    filled,
                    argb,
                )?;
            Ok(true)
        }
        GraphicsTarget::Image(target_id) => {
            let target_idx =
                machine.lcdui_index(Value::Object(target_id), machine.midp_id(MidpClass::Image))?;
            let state_copy = machine
                .profile_graphics(graphics_id)
                .ok_or(ExecutionError::InvalidHeapState)?
                .state
                .clone();
            machine.try_draw_image_polygon_hd(
                target_idx,
                target_id,
                &state_copy,
                vertices,
                filled,
                argb,
            )
        }
    }
}

pub fn with_image_blit(
    machine: &mut IntMachine,
    g_idx: usize,
    img_idx: usize,
    transform: ImageTransform,
    origin: Point,
    anchor: ImageAnchor,
    cpu_draw: impl Fn(&mut Graphics<'_>, &Surface) -> Result<(), NativeFault>,
) -> Result<(), NativeFault> {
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
                    transform,
                    origin,
                    anchor,
                )? {
                    return Ok(());
                }
                machine.sync_hd_image_for_read(source_id)?;
            }
            let graphics_slot =
                match crate::profile::vm::profile_handle(&machine.objects[g_idx].body) {
                    Some((crate::profile::vm::TAG_GRAPHICS, slot)) => slot,
                    _ => return Err(ExecutionError::InvalidHeapState.into()),
                };
            let source_slot =
                match crate::profile::vm::profile_handle(&machine.objects[img_idx].body) {
                    Some((crate::profile::vm::TAG_IMAGE, slot)) => slot,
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
                SurfaceBlit::image(source.surface(), transform, origin, anchor)
                    .with_cache_key(Some((source_id.0, source.version()))),
            )?;
        }
        GraphicsTarget::Image(target_id) => {
            let target_idx =
                machine.lcdui_index(Value::Object(target_id), machine.midp_id(MidpClass::Image))?;
            if target_idx == img_idx {
                if machine.is_hd_image(target_id) {
                    let (w, h) = {
                        let Some(img) = machine.profile_image(target_id) else {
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
                        target_id,
                        &state_copy,
                        kilox_graphics::graphics::Region {
                            x: 0,
                            y: 0,
                            width: w as i32,
                            height: h as i32,
                        },
                        transform,
                        origin,
                        anchor,
                    )? {
                        return Ok(());
                    }
                }
                machine.sync_hd_image_for_cpu_write(target_id)?;
                let source_snapshot = {
                    let source_id = machine.objects[img_idx].id;
                    let Some(img) = machine.profile_image(source_id) else {
                        return Err(ExecutionError::InvalidHeapState.into());
                    };
                    img.surface().clone()
                };
                with_graphics(machine, g_idx, false, |graphics| {
                    cpu_draw(graphics, &source_snapshot)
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
                    transform,
                    origin,
                    anchor,
                )? {
                    return Ok(());
                }
                machine.sync_hd_image_for_read(source_id)?;
                machine.sync_hd_image_for_cpu_write(target_id)?;
                let graphics_slot =
                    match crate::profile::vm::profile_handle(&machine.objects[g_idx].body) {
                        Some((crate::profile::vm::TAG_GRAPHICS, slot)) => slot,
                        _ => return Err(ExecutionError::InvalidHeapState.into()),
                    };
                let target_slot =
                    match crate::profile::vm::profile_handle(&machine.objects[target_idx].body) {
                        Some((crate::profile::vm::TAG_IMAGE, slot)) => slot,
                        _ => return Err(ExecutionError::InvalidHeapState.into()),
                    };
                let source_slot =
                    match crate::profile::vm::profile_handle(&machine.objects[img_idx].body) {
                        Some((crate::profile::vm::TAG_IMAGE, slot)) => slot,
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
                cpu_draw(&mut graphics, source_img.surface())?;
            }
        }
    }
    Ok(())
}

pub fn with_graphics(
    machine: &mut IntMachine,
    g_idx: usize,
    read: bool,
    action: impl FnOnce(&mut Graphics<'_>) -> Result<(), NativeFault>,
) -> Result<(), NativeFault> {
    with_graphics_and_objects(machine, g_idx, read, |graphics, _| action(graphics))
}

pub fn with_graphics_and_objects(
    machine: &mut IntMachine,
    g_idx: usize,
    read: bool,
    action: impl FnOnce(&mut Graphics<'_>, &mut [ObjectRecord]) -> Result<(), NativeFault>,
) -> Result<(), NativeFault> {
    let target = {
        let graphics_id = machine.objects[g_idx].id;
        let Some(graphics) = machine.profile_graphics(graphics_id) else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        graphics.target.clone()
    };
    let graphics_slot = match crate::profile::vm::profile_handle(&machine.objects[g_idx].body) {
        Some((crate::profile::vm::TAG_GRAPHICS, slot)) => slot,
        _ => return Err(ExecutionError::InvalidHeapState.into()),
    };
    match target {
        GraphicsTarget::Image(image_id) => {
            if read {
                machine.sync_hd_image_for_read(image_id)?;
            } else {
                let mut action = Some(action);
                if machine.try_compose_hd_image_cpu_write(
                    image_id,
                    graphics_slot,
                    |graphics, objects| {
                        if let Some(run) = action.take() {
                            run(graphics, objects)
                        } else {
                            Ok(())
                        }
                    },
                )? {
                    return Ok(());
                }
                machine.sync_hd_image_for_cpu_write(image_id)?;
                let img_idx = machine
                    .lcdui_index(Value::Object(image_id), machine.midp_id(MidpClass::Image))?;
                let image_slot =
                    match crate::profile::vm::profile_handle(&machine.objects[img_idx].body) {
                        Some((crate::profile::vm::TAG_IMAGE, slot)) => slot,
                        _ => return Err(ExecutionError::InvalidHeapState.into()),
                    };
                let IntMachine {
                    objects, profile, ..
                } = machine;
                let Some((state, image)) = profile
                    .arena_mut()?
                    .bind_graphics_and_image_mut(graphics_slot, image_slot)
                else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                let mut graphics = image.bind_graphics(state).map_err(graphics_error)?;
                return if let Some(run) = action.take() {
                    run(&mut graphics, objects)
                } else {
                    Ok(())
                };
            }
            let img_idx =
                machine.lcdui_index(Value::Object(image_id), machine.midp_id(MidpClass::Image))?;
            let image_slot =
                match crate::profile::vm::profile_handle(&machine.objects[img_idx].body) {
                    Some((crate::profile::vm::TAG_IMAGE, slot)) => slot,
                    _ => return Err(ExecutionError::InvalidHeapState.into()),
                };
            let IntMachine {
                objects, profile, ..
            } = machine;
            let Some((state, image)) = profile
                .arena_mut()?
                .bind_graphics_and_image_mut(graphics_slot, image_slot)
            else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            let mut graphics = image.bind_graphics(state).map_err(graphics_error)?;
            action(&mut graphics, objects)
        }
        GraphicsTarget::Screen { .. } => {
            let IntMachine {
                objects, profile, ..
            } = machine;
            let profile = profile.midp_mut().ok_or(ExecutionError::InvalidHeapState)?;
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
                action(&mut graphics, objects)
            } else {
                ui.draw_screen(profile.renderer_3d.as_deref_mut(), state, |mut graphics| {
                    action(&mut graphics, objects)
                })
            }
        }
    }
}

pub fn array_id(
    machine: &IntMachine,
    value: Value,
    expected: ClassId,
) -> Result<ObjectId, NativeFault> {
    if value == Value::Null {
        return Err(NativeFault::Guest(ClassId::NullPointerException));
    }
    let Value::Object(id) = value else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    let record = heap_object(&machine.objects, id).ok_or(ExecutionError::InvalidHeapState)?;
    if record.class != expected {
        return Err(ExecutionError::InvalidHeapState.into());
    }
    Ok(id)
}

pub fn graphics_error(error: GraphicsError) -> NativeFault {
    lcdui::graphics_error(error)
}
