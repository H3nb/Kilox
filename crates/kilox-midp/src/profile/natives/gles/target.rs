// SPDX-License-Identifier: GPL-3.0-only
use super::integer;
use kilox_host::Surface;
use kilox_vm::execution::{ExecutionError, IntMachine, Value};

pub(super) use kilox_vm::execution::profile_native::RenderTarget as Info;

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
    info.with_read_pixels(machine, args[5], |surface, words| {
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
    })
}

pub(super) fn copy(machine: &mut IntMachine, args: &[Value]) -> Result<bool, ExecutionError> {
    let Some((source, destination)) =
        Info::resolve(machine, args[0]).zip(Info::resolve(machine, args[1]))
    else {
        return Ok(false);
    };
    if destination.kind != 2
        || source.size != destination.size
        || (positive(args[2])?, positive(args[3])?)
            != (source.size.0 as usize, source.size.1 as usize)
    {
        return Ok(false);
    }
    source.with_copy_pixels(
        machine,
        destination,
        |input: &Surface, surface: &mut Surface| {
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
        },
    )
}
