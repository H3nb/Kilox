// SPDX-License-Identifier: GPL-3.0-only
//! Borrow VM-owned LCDUI color and depth attachments for immediate 3D draws.

use crate::execution::midp_ui::screen_raster;
use crate::execution::vm::{
    heap_object_mut, object_index, ExecutionError, GraphicsTarget, IntMachine, ObjectBody,
    ObjectId, Value,
};
use kilox_host::{
    DrawBatch3d, PipelineState3d, Point, Rect, RenderError3d, RenderTarget3d, RenderTargetId,
    Renderer3d, Surface,
};

fn object_slot(machine: &IntMachine, value: Value) -> Option<usize> {
    match value {
        Value::Object(id) => object_index(&machine.objects, id),
        _ => None,
    }
}

#[derive(Copy, Clone, PartialEq, Eq)]
pub(in crate::execution::natives) enum Place {
    Screen(ObjectId),
    Image(usize),
}

pub(in crate::execution::natives) fn place(machine: &IntMachine, value: Value) -> Option<Place> {
    let index = object_slot(machine, value)?;
    let record = &machine.objects[index];
    match crate::execution::vm::profile_handle(&record.body)? {
        (crate::execution::vm::TAG_IMAGE, _) => Some(Place::Image(index)),
        (crate::execution::vm::TAG_GRAPHICS, _) => {
            match machine.profile_graphics(record.id)?.target {
                GraphicsTarget::Screen { canvas, .. } => Some(Place::Screen(canvas)),
                GraphicsTarget::Image(id) => {
                    Some(Place::Image(object_index(&machine.objects, id)?))
                }
            }
        }
        _ => None,
    }
}

#[derive(Copy, Clone)]
pub(in crate::execution::natives) struct Info {
    pub(in crate::execution::natives) place: Place,
    pub(in crate::execution::natives) size: (u32, u32),
    pub(in crate::execution::natives) clip: Rect,
    pub(in crate::execution::natives) kind: i32,
}

impl Info {
    pub(in crate::execution::natives) fn resolve(
        machine: &IntMachine,
        value: Value,
    ) -> Option<Self> {
        let place = place(machine, value)?;
        let (size, clip, kind) = match place {
            Place::Screen(canvas) => {
                let ui = machine.profile.ui()?;
                let active = ui
                    .active
                    .filter(|active| active.kind == 2 && active.displayable == canvas)?;
                let graphics_id = active.graphics?;
                let state = &machine.profile_graphics(graphics_id)?.state;
                (state.target_dimensions(), state.physical_clip(), 4)
            }
            Place::Image(index) => {
                let record = &machine.objects[index];
                let image = machine.profile_image(record.id)?;
                if !image.is_mutable() {
                    return None;
                }
                let size = image.surface().dimensions();
                let graphics_id = match value {
                    Value::Object(id) => id,
                    _ => return None,
                };
                let clip = match machine.profile_graphics(graphics_id) {
                    Some(graphics) => graphics.state.physical_clip(),
                    None => Rect {
                        origin: Point { x: 0, y: 0 },
                        width: size.0,
                        height: size.1,
                    },
                };
                let is_game_canvas = machine.profile.ui().is_some_and(|ui| {
                    ui.canvases.iter().any(|canvas| {
                        canvas
                            .game
                            .as_ref()
                            .is_some_and(|state| state.buffer == record.id)
                    })
                });
                (size, clip, if is_game_canvas { 4 } else { 2 })
            }
        };
        Some(Self {
            place,
            size,
            clip,
            kind,
        })
    }

    fn surface(self, machine: &IntMachine) -> Option<&Surface> {
        match self.place {
            Place::Screen(_) => Some(&machine.profile.ui()?.screen),
            Place::Image(i) => {
                let id = machine.objects.get(i)?.id;
                machine.profile_image(id).map(|image| image.surface())
            }
        }
    }

    pub(in crate::execution::natives) fn with_draw(
        self,
        machine: &mut IntMachine,
        depth: Value,
        renderer: &mut dyn Renderer3d,
        draw: impl FnOnce(&mut Immediate<'_>) -> Result<(), ExecutionError>,
    ) -> Result<bool, ExecutionError> {
        let Value::Object(owner) = depth else {
            return Err(ExecutionError::InvalidHeapState);
        };
        if let Place::Image(index) = self.place {
            let image_id = machine.objects[index].id;
            if let Some(screen) = renderer.resident_screen() {
                if machine.is_hd_image(image_id) {
                    if let Some((crate::execution::vm::TAG_IMAGE, slot)) =
                        crate::execution::vm::profile_handle(&machine.objects[index].body)
                    {
                        if let Some(image) = machine.profile.arena_mut()?.image_mut(slot) {
                            if let Some(surface) = image.render_surface() {
                                let _ = screen.read_offscreen(image_id.0, surface)?;
                            }
                        }
                    }
                    screen.invalidate_offscreen(image_id.0);
                    if let Some(ui) = machine.profile.ui_mut() {
                        ui.raster.hd_images.remove(&image_id);
                    }
                }
            }
        }
        if matches!(self.place, Place::Screen(_)) {
            if let Some(screen) = renderer.resident_screen() {
                let ui = machine
                    .profile
                    .ui_mut()
                    .ok_or(ExecutionError::InvalidHeapState)?;
                ui.flush_screen_layer(screen)?;
                if ui.raster.depth_owner != Some(owner) {
                    screen_raster::sync_depth_owner(
                        screen,
                        &mut machine.objects,
                        &mut ui.raster.depth_owner,
                    )?;
                }
            }
        }
        let mut changed = false;
        let mut depth_changed = false;
        let result = self.with_attachments(machine, depth, |target, surface, depth| {
            let mut ctx = Immediate {
                renderer,
                target,
                surface,
                owner: owner.0,
                depth,
                changed: false,
                depth_changed: false,
            };
            let result = draw(&mut ctx);
            changed = ctx.changed;
            depth_changed = ctx.depth_changed;
            result
        });
        if changed {
            let ui = machine
                .profile
                .ui_mut()
                .ok_or(ExecutionError::InvalidHeapState)?;
            ui.mark_screen_rendered();
            if depth_changed {
                ui.raster.depth_owner = Some(owner);
            }
        }
        result
    }

    pub(in crate::execution::natives) fn with_attachments(
        self,
        machine: &mut IntMachine,
        depth: Value,
        draw: impl FnOnce(RenderTarget3d, &mut Surface, &mut [u32]) -> Result<(), ExecutionError>,
    ) -> Result<bool, ExecutionError> {
        let index = object_slot(machine, depth).ok_or(ExecutionError::InvalidHeapState)?;
        let expected = self.size.0 as usize * self.size.1 as usize;
        let ObjectBody::FloatArray(values) = &machine.objects[index].body else {
            return Err(ExecutionError::InvalidHeapState);
        };
        if values.len() != expected {
            // A resized Canvas can invalidate the guest's existing EGL attachment.
            // The frontend reports an invalid operation and can bind a fresh surface.
            return Ok(false);
        }
        if self.surface(machine).is_none_or(|surface| {
            let (width, height) = surface.dimensions();
            width != self.size.0 || height < self.size.1
        }) {
            return Err(RenderError3d::TargetMismatch.into());
        }
        match self.place {
            Place::Screen(_) => {
                let screen = &mut machine
                    .profile
                    .ui_mut()
                    .ok_or(ExecutionError::InvalidHeapState)?
                    .screen;
                let ObjectBody::FloatArray(values) = &mut machine.objects[index].body else {
                    return Err(ExecutionError::InvalidHeapState);
                };
                let (width, height) = screen.dimensions();
                draw(RenderTarget3d::Screen { width, height }, screen, values)?;
            }
            Place::Image(image_index) => {
                if image_index == index {
                    return Err(ExecutionError::InvalidHeapState);
                }
                let id = RenderTargetId::LcduiImage(machine.objects[image_index].id.0);
                let image_slot = match crate::execution::vm::profile_handle(
                    &machine.objects[image_index].body,
                ) {
                    Some((crate::execution::vm::TAG_IMAGE, slot)) => slot,
                    _ => return Err(ExecutionError::InvalidHeapState),
                };
                let Some(image) = machine.profile.arena_mut()?.image_mut(image_slot) else {
                    return Err(ExecutionError::InvalidHeapState);
                };
                let depth_id = machine.objects[index].id;
                let Some(depth) = heap_object_mut(&mut machine.objects, depth_id) else {
                    return Err(ExecutionError::InvalidHeapState);
                };
                let ObjectBody::FloatArray(values) = &mut depth.body else {
                    return Err(ExecutionError::InvalidHeapState);
                };
                if let Some(surface) = image.render_surface() {
                    draw(
                        RenderTarget3d::Offscreen {
                            id,
                            width: self.size.0,
                            height: self.size.1,
                        },
                        surface,
                        values,
                    )?;
                } else {
                    return Err(RenderError3d::TargetMismatch.into());
                }
            }
        }
        Ok(true)
    }
}

pub(in crate::execution::natives) struct Immediate<'a> {
    renderer: &'a mut dyn Renderer3d,
    target: RenderTarget3d,
    surface: &'a mut Surface,
    owner: u64,
    depth: &'a mut [u32],
    changed: bool,
    depth_changed: bool,
}

impl Immediate<'_> {
    pub(in crate::execution::natives) fn clear_depth(&mut self) -> Result<(), ExecutionError> {
        if let RenderTarget3d::Screen { width, height } = self.target {
            if let Some(screen) = self.renderer.resident_screen() {
                screen.clear_depth(
                    self.owner,
                    Rect {
                        origin: Point { x: 0, y: 0 },
                        width,
                        height,
                    },
                    1.0,
                )?;
            }
        }
        self.depth.fill(1.0f32.to_bits());
        Ok(())
    }

    pub(in crate::execution::natives) fn draw(
        &mut self,
        clip: Rect,
        state: &PipelineState3d,
        batch: &DrawBatch3d<'_>,
    ) -> Result<(), ExecutionError> {
        if matches!(self.target, RenderTarget3d::Screen { .. }) {
            if let Some(screen) = self.renderer.resident_screen() {
                if screen.draw_3d(self.surface, (self.owner, self.depth), clip, state, batch)? {
                    self.changed = true;
                    self.depth_changed |= state.depth_test && state.depth_write;
                }
                return Ok(());
            }
        }
        self.renderer.draw_into(
            self.target,
            self.surface,
            Some(self.depth),
            clip,
            state,
            batch,
        )?;
        Ok(())
    }
}
