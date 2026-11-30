// SPDX-License-Identifier: GPL-3.0-only
use super::{array_index, integer};
use crate::execution::*;
use kilox_host::{Point, Rect, Surface};

#[derive(Copy, Clone, PartialEq, Eq)]
pub(super) enum Place {
    Screen(ObjectId),
    Image(usize),
}

pub(super) fn place(machine: &IntMachine, value: Value) -> Option<Place> {
    let index = array_index(machine, value).ok()?;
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
pub(super) struct Info {
    place: Place,
    pub(super) size: (u32, u32),
    pub(super) clip: Rect,
    pub(super) kind: i32,
}

impl Info {
    pub(super) fn resolve(machine: &IntMachine, value: Value) -> Option<Self> {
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

    pub(super) fn with_attachments(
        self,
        machine: &mut IntMachine,
        depth: Value,
        draw: impl FnOnce(&mut Surface, &mut [u32]),
    ) -> Result<bool, ExecutionError> {
        let index = array_index(machine, depth)?;
        let expected = self.size.0 as usize * self.size.1 as usize;
        let ObjectBody::FloatArray(values) = &machine.objects[index].body else {
            return Err(ExecutionError::InvalidHeapState);
        };
        if values.len() != expected
            || self
                .surface(machine)
                .is_none_or(|s| s.dimensions().0 != self.size.0)
        {
            return Ok(false);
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
                draw(screen, values);
            }
            Place::Image(image_index) => {
                if image_index == index {
                    return Err(ExecutionError::InvalidHeapState);
                }
                let (image, depth) = distinct_objects_mut(&mut machine.objects, image_index, index);
                let (ObjectBody::Image(image), ObjectBody::FloatArray(values)) =
                    (&mut image.body, &mut depth.body)
                else {
                    return Err(ExecutionError::InvalidHeapState);
                };
                if let Some(surface) = image.render_surface() {
                    draw(surface, values);
                } else {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }
}

fn positive(value: Value) -> Result<usize, ExecutionError> {
    usize::try_from(integer(value)?).map_err(|_| ExecutionError::InvalidHeapState)
}

pub(super) fn read(machine: &mut IntMachine, args: &[Value]) -> Result<bool, ExecutionError> {
    let Some(info) = Info::resolve(machine, args[0]) else {
        return Ok(false);
    };
    let (x, y, width, height) = (
        positive(args[1])?,
        positive(args[2])?,
        positive(args[3])?,
        positive(args[4])?,
    );
    let (logical_w, logical_h) = (info.size.0 as usize, info.size.1 as usize);
    if width == 0
        || height == 0
        || x > logical_w
        || y > logical_h
        || width > logical_w - x
        || height > logical_h - y
    {
        return Ok(false);
    }
    let output_index = array_index(machine, args[5])?;
    let convert = |surface: &Surface, output: &mut ObjectBody| -> Result<bool, ExecutionError> {
        let ObjectBody::IntArray(words) = output else {
            return Err(ExecutionError::InvalidHeapState);
        };
        let (source_w, source_h) = surface.dimensions();
        if source_w as usize != logical_w
            || (source_h as usize) < logical_h
            || words.len() < width * height
        {
            return Ok(false);
        }
        for row in 0..height {
            let offset = (logical_h - y - row - 1) * logical_w + x;
            let source = &surface.pixels()[offset..offset + width];
            for (dst, &pixel) in words[row * width..(row + 1) * width].iter_mut().zip(source) {
                *dst = pixel as i32;
            }
        }
        Ok(true)
    };
    match info.place {
        Place::Screen(_) => {
            let surface = &machine
                .ui
                .as_ref()
                .ok_or(ExecutionError::InvalidHeapState)?
                .screen;
            convert(surface, &mut machine.objects[output_index].body)
        }
        Place::Image(index) => {
            if index == output_index {
                return Err(ExecutionError::InvalidHeapState);
            }
            let (image, out) = distinct_objects_mut(&mut machine.objects, index, output_index);
            let ObjectBody::Image(image) = &image.body else {
                return Err(ExecutionError::InvalidHeapState);
            };
            convert(image.surface(), &mut out.body)
        }
    }
}

pub(super) fn copy(machine: &mut IntMachine, args: &[Value]) -> Result<bool, ExecutionError> {
    let Some((source, destination)) =
        Info::resolve(machine, args[0]).zip(Info::resolve(machine, args[1]))
    else {
        return Ok(false);
    };
    let Place::Image(index) = destination.place else {
        return Ok(false);
    };
    if destination.kind != 2
        || source.size != destination.size
        || (positive(args[2])?, positive(args[3])?)
            != (source.size.0 as usize, source.size.1 as usize)
    {
        return Ok(false);
    }
    let copy = |input: &Surface, output: &mut ObjectBody| -> Result<bool, ExecutionError> {
        let ObjectBody::Image(image) = output else {
            return Err(ExecutionError::InvalidHeapState);
        };
        let Some(surface) = image.render_surface() else {
            return Ok(false);
        };
        let (width, height) = surface.dimensions();
        let count = width as usize * height as usize;
        let Some(pixels) = input.pixels().get(..count) else {
            return Ok(false);
        };
        if width != input.dimensions().0 {
            return Ok(false);
        }
        surface.pixels_mut().copy_from_slice(pixels);
        Ok(true)
    };
    match source.place {
        Place::Screen(_) => {
            let surface = &machine
                .ui
                .as_ref()
                .ok_or(ExecutionError::InvalidHeapState)?
                .screen;
            copy(surface, &mut machine.objects[index].body)
        }
        Place::Image(src) if src == index => Ok(true),
        Place::Image(src) => {
            let (input, output) = distinct_objects_mut(&mut machine.objects, src, index);
            let ObjectBody::Image(input) = &input.body else {
                return Err(ExecutionError::InvalidHeapState);
            };
            copy(input.surface(), &mut output.body)
        }
    }
}
