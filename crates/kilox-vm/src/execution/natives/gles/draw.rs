// SPDX-License-Identifier: GPL-3.0-only
use super::super::Renderer3dSlot;
use super::{array_index, float_array, integer, intersect, pipeline, raster_state, rectangle};
use super::{target, texture};
use crate::execution::vm::{ExecutionError, IntMachine, ObjectBody, Value};
use kilox_host::{BlendFactor, DrawBatch3d, PrimitiveKind, Renderer3d};

pub(super) fn clear(machine: &mut IntMachine, args: &[Value]) -> Result<bool, ExecutionError> {
    let Some(target) = target::Info::resolve(machine, args[0]) else {
        return Ok(false);
    };
    let state = raster_state(machine, args[2])?;
    let mask = integer(args[3])?;
    let color = integer(args[4])? as u32;
    let Value::Float(depth_value) = args[5] else {
        return Err(ExecutionError::InvalidHeapState);
    };
    let area = if state[8] & 8 != 0 {
        intersect(target.clip, rectangle(&state[4..8], target.size.1))
    } else {
        target.clip
    };
    let mut color_mask = 0;
    for (bit, shift) in [16, 8, 0, 24].into_iter().enumerate() {
        if state[15] & (1 << bit) != 0 {
            color_mask |= 0xff << shift;
        }
    }
    let write_color = mask & 0x4000 != 0 && color_mask != 0;
    let write_depth = mask & 0x0100 != 0 && state[8] & 2 != 0;
    let on_screen = matches!(target.place, super::super::render_target::Place::Screen(_));
    if on_screen && write_color {
        if let Some(profile) = machine.profile.midp_mut() {
            if let Some(screen) = profile
                .renderer_3d
                .as_deref_mut()
                .and_then(|renderer| renderer.resident_screen())
            {
                profile
                    .ui
                    .as_mut()
                    .ok_or(ExecutionError::InvalidHeapState)?
                    .flush_screen_layer(screen)?;
            }
        }
    }
    let mut renderer = machine.profile.renderer_3d_mut().take();
    let resident = if on_screen {
        renderer
            .as_deref_mut()
            .and_then(|renderer| renderer.resident_screen())
    } else {
        None
    };
    let mut gpu_color = false;
    let result = target.with_attachments(machine, args[1], |_, surface, depths| {
        let stride = surface.dimensions().0 as usize;
        if area.width == 0 || area.height == 0 {
            return Ok(());
        }
        if let Some(screen) = resident {
            if write_depth {
                let Value::Object(owner) = args[1] else {
                    return Err(ExecutionError::InvalidHeapState);
                };
                screen.clear_depth(owner.0, area, f32::from_bits(depth_value))?;
            }
            if write_color {
                screen.clear_color(surface, area, color, color_mask)?;
                gpu_color = true;
            }
        }
        for row in (area.origin.y as usize)..(area.origin.y as usize + area.height as usize) {
            let start = row * stride + area.origin.x as usize;
            let span = start..start + area.width as usize;
            if write_color && !gpu_color {
                for pixel in &mut surface.pixels_mut()[span.clone()] {
                    *pixel = (*pixel & !color_mask) | (color & color_mask);
                }
            }
            if write_depth {
                depths[span].fill(depth_value);
            }
        }
        Ok(())
    });
    *machine.profile.renderer_3d_mut() = renderer;
    if gpu_color {
        machine
            .profile
            .ui_mut()
            .ok_or(ExecutionError::InvalidHeapState)?
            .mark_screen_rendered();
    }
    result
}

pub(super) fn draw(machine: &mut IntMachine, args: &[Value]) -> Result<bool, ExecutionError> {
    let mut renderer = machine
        .profile
        .renderer_3d_mut()
        .take()
        .unwrap_or_else(Renderer3dSlot::default_software);
    let result = draw_with_renderer(machine, args, &mut *renderer);
    *machine.profile.renderer_3d_mut() = Some(renderer);
    result
}

fn draw_with_renderer(
    machine: &mut IntMachine,
    args: &[Value],
    renderer: &mut dyn Renderer3d,
) -> Result<bool, ExecutionError> {
    let Some(target) = target::Info::resolve(machine, args[0]) else {
        return Ok(false);
    };
    let state = raster_state(machine, args[2])?;
    let mode = integer(args[5])?;
    let count = usize::try_from(integer(args[6])?).map_err(|_| ExecutionError::InvalidHeapState)?;
    let Some(primitive) = [
        PrimitiveKind::Points,
        PrimitiveKind::Lines,
        PrimitiveKind::LineLoop,
        PrimitiveKind::LineStrip,
        PrimitiveKind::Triangles,
        PrimitiveKind::TriangleStrip,
        PrimitiveKind::TriangleFan,
    ]
    .get(mode as usize)
    .copied() else {
        return Ok(false);
    };
    if mode >= 4 && state[8] & 4 != 0 && state[10] == 0x0408 {
        return Ok(true);
    }

    let matrix_data = float_array(machine, args[3])?;
    let light_data = float_array(machine, args[4])?;
    let mut pipeline = pipeline(&state, matrix_data, light_data, target.size.1)?;
    let position_data = float_array(machine, args[7])?
        .get(
            ..count
                .checked_mul(4)
                .ok_or(ExecutionError::InvalidHeapState)?,
        )
        .ok_or(ExecutionError::InvalidHeapState)?;
    let normal_data = float_array(machine, args[8])?
        .get(
            ..count
                .checked_mul(3)
                .ok_or(ExecutionError::InvalidHeapState)?,
        )
        .ok_or(ExecutionError::InvalidHeapState)?;
    let colors = if args[9] != Value::Null {
        let ObjectBody::ByteArray(bytes) = &machine.objects[array_index(machine, args[9])?].body
        else {
            return Err(ExecutionError::InvalidHeapState);
        };
        let mut colors = reserved(count)?;
        colors.extend(
            bytes
                .get(..position_data.len())
                .ok_or(ExecutionError::InvalidHeapState)?
                .as_chunks::<4>()
                .0
                .iter()
                .map(|color| color.map(|v| v as u8)),
        );
        Some(colors)
    } else {
        None
    };
    let indices = if args[10] != Value::Null {
        let n =
            usize::try_from(integer(args[11])?).map_err(|_| ExecutionError::InvalidHeapState)?;
        let ObjectBody::ShortArray(words) = &machine.objects[array_index(machine, args[10])?].body
        else {
            return Err(ExecutionError::InvalidHeapState);
        };
        let mut indices = reserved(n)?;
        indices.extend(
            words
                .get(..n)
                .ok_or(ExecutionError::InvalidHeapState)?
                .iter()
                .map(|&v| v as u16),
        );
        Some(indices)
    } else {
        None
    };
    let mut positions = reserved(count)?;
    let mut position_w = reserved(count)?;
    for &[x, y, z, w] in position_data.as_chunks::<4>().0 {
        positions.push([x, y, z].map(f32::from_bits));
        position_w.push(f32::from_bits(w));
    }
    let mut normals = reserved(count)?;
    normals.extend(
        normal_data
            .as_chunks::<3>()
            .0
            .iter()
            .map(|v| v.map(f32::from_bits)),
    );
    let [a, r, g, b] = (state[16] as u32).to_be_bytes();
    let texture_coords = texture::prepare(machine, args[12], count, renderer, &mut pipeline)?;
    let batch = DrawBatch3d {
        primitive,
        positions: &positions,
        position_w: Some(&position_w),
        normals: Some(&normals),
        colors: colors.as_deref(),
        default_color: [r, g, b, a],
        tex_coords: texture_coords
            .each_ref()
            .map(|coords| coords.as_ref().map(texture::Coordinates::borrow)),
        indices: indices.as_deref(),
    };

    target.with_draw(machine, args[1], renderer, |ctx| {
        ctx.draw(target.clip, &pipeline, &batch)
    })
}

pub(super) fn reserved<T>(count: usize) -> Result<Vec<T>, ExecutionError> {
    let mut values = Vec::new();
    values
        .try_reserve_exact(count)
        .map_err(|_| ExecutionError::AllocationFailed)?;
    Ok(values)
}

pub(super) fn floats<const N: usize>(source: &[u32], offset: usize) -> [f32; N] {
    std::array::from_fn(|i| f32::from_bits(source[offset + i]))
}

pub(super) fn blend_factor(value: i32) -> BlendFactor {
    match value {
        0 => BlendFactor::Zero,
        0x0300 => BlendFactor::SrcColor,
        0x0301 => BlendFactor::OneMinusSrcColor,
        0x0302 => BlendFactor::SrcAlpha,
        0x0303 => BlendFactor::OneMinusSrcAlpha,
        0x0304 => BlendFactor::DstAlpha,
        0x0305 => BlendFactor::OneMinusDstAlpha,
        0x0306 => BlendFactor::DstColor,
        0x0307 => BlendFactor::OneMinusDstColor,
        0x0308 => BlendFactor::SrcAlphaSaturate,
        _ => BlendFactor::One,
    }
}
