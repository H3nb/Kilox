// SPDX-License-Identifier: GPL-3.0-only
//! Borrow VM-owned LCDUI color and depth attachments for immediate 3D draws.

use crate::execution::*;
use kilox_host::{Point, Rect, RenderError3d, RenderTarget3d, RenderTargetId, Surface};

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
    match &machine.objects[index].body {
        ObjectBody::Image(_) => Some(Place::Image(index)),
        ObjectBody::Graphics {
            target: GraphicsTarget::Screen { canvas, .. },
            ..
        } => Some(Place::Screen(*canvas)),
        ObjectBody::Graphics {
            target: GraphicsTarget::Image(id),
            ..
        } => Some(Place::Image(object_index(&machine.objects, *id)?)),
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
                let ui = machine.ui.as_ref()?;
                let active = ui
                    .active
                    .filter(|active| active.kind == 2 && active.displayable == canvas)?;
                let ObjectBody::Graphics { state, .. } =
                    &heap_object(&machine.objects, active.graphics?)?.body
                else {
                    return None;
                };
                (state.target_dimensions(), state.physical_clip(), 4)
            }
            Place::Image(index) => {
                let record = &machine.objects[index];
                let ObjectBody::Image(image) = &record.body else {
                    return None;
                };
                if !image.is_mutable() {
                    return None;
                }
                let size = image.surface().dimensions();
                let graphics = heap_object(
                    &machine.objects,
                    match value {
                        Value::Object(id) => id,
                        _ => return None,
                    },
                )?;
                let clip = match &graphics.body {
                    ObjectBody::Graphics { state, .. } => state.physical_clip(),
                    _ => Rect {
                        origin: Point { x: 0, y: 0 },
                        width: size.0,
                        height: size.1,
                    },
                };
                let is_game_canvas = machine.ui.as_ref().is_some_and(|ui| {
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
            Place::Screen(_) => Some(&machine.ui.as_ref()?.screen),
            Place::Image(i) => match &machine.objects.get(i)?.body {
                ObjectBody::Image(image) => Some(image.surface()),
                _ => None,
            },
        }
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
                    .ui
                    .as_mut()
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
                let (image, depth) = distinct_objects_mut(&mut machine.objects, image_index, index);
                let id = RenderTargetId::LcduiImage(image.id.0);
                let (ObjectBody::Image(image), ObjectBody::FloatArray(values)) =
                    (&mut image.body, &mut depth.body)
                else {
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
