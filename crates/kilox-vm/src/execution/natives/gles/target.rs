// SPDX-License-Identifier: GPL-3.0-only
use super::{array_index, integer};
use crate::execution::vm::{heap_object_mut, ExecutionError, IntMachine, ObjectBody, Value};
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
    let x = i64::from(integer(args[1])?);
    let y = i64::from(integer(args[2])?);
    let (width, height) = (positive(args[3])?, positive(args[4])?);
    let count = width
        .checked_mul(height)
        .ok_or(ExecutionError::InvalidHeapState)?;
    let (logical_w, logical_h) = (info.size.0 as usize, info.size.1 as usize);
    let output_index = array_index(machine, args[5])?;
    let convert = |surface: &Surface, output: &mut ObjectBody| -> Result<bool, ExecutionError> {
        let ObjectBody::IntArray(words) = output else {
            return Err(ExecutionError::InvalidHeapState);
        };
        let (source_w, source_h) = surface.dimensions();
        let Some(out) = words.get_mut(..count) else {
            return Ok(false);
        };
        if source_w as usize != logical_w || (source_h as usize) < logical_h {
            return Ok(false);
        }
        // ES leaves pixels outside the drawable undefined. Zero just those
        // pixels so reads stay deterministic and retain their requested layout.
        let cols = (-x).clamp(0, width as i64) as usize
            ..(logical_w as i64 - x).clamp(0, width as i64) as usize;
        let rows = (-y).clamp(0, height as i64) as usize
            ..(logical_h as i64 - y).clamp(0, height as i64) as usize;
        if out.is_empty() || cols.is_empty() {
            out.fill(0);
            return Ok(true);
        }
        let start_x = (x + cols.start as i64) as usize;
        for (row, dest) in out.chunks_mut(width).enumerate() {
            if rows.contains(&row) {
                let start = (logical_h - (y + row as i64) as usize - 1) * logical_w + start_x;
                let src = &surface.pixels()[start..start + cols.len()];
                dest[..cols.start].fill(0);
                dest[cols.end..].fill(0);
                for (dst, &pixel) in dest[cols.clone()].iter_mut().zip(src) {
                    *dst = pixel as i32;
                }
            } else {
                dest.fill(0);
            }
        }
        Ok(true)
    };
    match info.place {
        Place::Screen(_) => {
            machine.sync_screen()?;
            let surface = &machine
                .profile
                .ui()
                .ok_or(ExecutionError::InvalidHeapState)?
                .screen;
            convert(surface, &mut machine.objects[output_index].body)
        }
        Place::Image(index) => {
            if index == output_index {
                return Err(ExecutionError::InvalidHeapState);
            }
            let image_id = machine.objects[index].id;
            machine.sync_hd_image_for_read(image_id)?;
            let image_slot =
                match crate::execution::vm::profile_handle(&machine.objects[index].body) {
                    Some((crate::execution::vm::TAG_IMAGE, slot)) => slot,
                    _ => return Err(ExecutionError::InvalidHeapState),
                };
            let Some(image) = machine.profile.arena().image(image_slot) else {
                return Err(ExecutionError::InvalidHeapState);
            };
            let output_id = machine.objects[output_index].id;
            let Some(out) = heap_object_mut(&mut machine.objects, output_id) else {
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
    let copy = |input: &Surface,
                output: &mut crate::graphics::image::RasterImage|
     -> Result<bool, ExecutionError> {
        let Some(surface) = output.render_surface() else {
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
            machine.sync_screen()?;
            let profile = machine
                .profile
                .midp_mut()
                .ok_or(ExecutionError::InvalidHeapState)?;
            let surface = &profile
                .ui
                .as_ref()
                .ok_or(ExecutionError::InvalidHeapState)?
                .screen;
            let dst_slot = match crate::execution::vm::profile_handle(&machine.objects[index].body)
            {
                Some((crate::execution::vm::TAG_IMAGE, slot)) => slot,
                _ => return Err(ExecutionError::InvalidHeapState),
            };
            let Some(dst) = profile.arena.image_mut(dst_slot) else {
                return Err(ExecutionError::InvalidHeapState);
            };
            copy(surface, dst)
        }
        Place::Image(src) if src == index => Ok(true),
        Place::Image(src) => {
            let src_id = machine.objects[src].id;
            let dst_id = machine.objects[index].id;
            machine.sync_hd_image_for_read(src_id)?;
            machine.sync_hd_image_for_cpu_write(dst_id)?;
            let src_slot = match crate::execution::vm::profile_handle(&machine.objects[src].body) {
                Some((crate::execution::vm::TAG_IMAGE, slot)) => slot,
                _ => return Err(ExecutionError::InvalidHeapState),
            };
            let dst_slot = match crate::execution::vm::profile_handle(&machine.objects[index].body)
            {
                Some((crate::execution::vm::TAG_IMAGE, slot)) => slot,
                _ => return Err(ExecutionError::InvalidHeapState),
            };
            let Some((output, input)) = machine
                .profile
                .arena_mut()?
                .image_mut_and_ref(dst_slot, src_slot)
            else {
                return Err(ExecutionError::InvalidHeapState);
            };
            copy(input.surface(), output)
        }
    }
}
