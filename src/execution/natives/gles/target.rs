// SPDX-License-Identifier: GPL-3.0-only
use super::{array_index, integer};
use crate::execution::*;
use kilox_host::Surface;

use crate::execution::natives::render_target::Place;
pub(super) use crate::execution::natives::render_target::{place, Info};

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
