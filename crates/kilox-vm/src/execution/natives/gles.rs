// SPDX-License-Identifier: GPL-3.0-only
//! Native JSR 239 draw commands. Context, buffer, and depth lifetimes are Java-owned.

mod target;
mod texture;

use super::{LcduiFault, NativeId, Renderer3dSlot};
use crate::execution::vm::{
    object_index, ArrayKind, ExecutionError, IntMachine, ObjectBody, TraceCategory, Value,
};
use kilox_host::{
    BlendEquation, BlendFactor, BlendFunc, CompareFunc, CullMode, DrawBatch3d, FogMode, FogState,
    Light3d, LightKind, Material3d, PipelineState3d, Point, PrimitiveKind, Rect, Renderer3d,
    ShadingMode, Viewport3d, Winding,
};

pub(super) fn invoke(
    id: NativeId,
    machine: &mut IntMachine,
    frame: usize,
) -> Result<Option<Value>, LcduiFault> {
    let locals = &machine.frames[frame].locals;
    // These native entry points use static, single-slot arguments.
    let mut args = [Value::Null; 13];
    for (arg, local) in args.iter_mut().zip(locals) {
        *arg = local.ok_or(ExecutionError::InvalidHeapState)?;
    }
    let result = match id {
        NativeId::GlesMaxPixels => ArrayKind::Float
            .element_limit(machine.heap_limits)
            .min(machine.heap_limits.image_bytes / 4)
            .min(kilox_host::MAX_PIXELS) as i32,
        NativeId::GlesTargetInfo => match target::Info::resolve(machine, args[0]) {
            Some(info) => {
                let index = array_index(machine, args[1])?;
                let ObjectBody::IntArray(data) = &mut machine.objects[index].body else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                let output = data.get_mut(..2).ok_or(ExecutionError::InvalidHeapState)?;
                output[0] = info.size.0 as i32;
                output[1] = info.size.1 as i32;
                info.kind
            }
            None => {
                if machine.trace_enabled(TraceCategory::Graphics3d) {
                    machine.record_trace_at_frame(
                        TraceCategory::Graphics3d,
                        frame,
                        None,
                        "GLES targetInfo returned unsupported target (0)".to_owned(),
                    );
                }
                0
            }
        },
        NativeId::GlesSameTarget => i32::from(
            target::place(machine, args[0])
                .zip(target::place(machine, args[1]))
                .is_some_and(|(a, b)| a == b),
        ),
        NativeId::GlesCanDraw => i32::from(target::Info::resolve(machine, args[0]).is_some()),
        NativeId::GlesCopy => i32::from(target::copy(machine, &args)?),
        NativeId::GlesRead => i32::from(target::read(machine, &args)?),
        NativeId::GlesClear => {
            let ok = clear(machine, &args)?;
            if !ok && machine.trace_enabled(TraceCategory::Graphics3d) {
                machine.record_trace_at_frame(
                    TraceCategory::Graphics3d,
                    frame,
                    None,
                    "GLES clear returned false (invalid target or state)".to_owned(),
                );
            }
            i32::from(ok)
        }
        NativeId::GlesDraw => {
            let ok = draw(machine, &args)?;
            if !ok && machine.trace_enabled(TraceCategory::Graphics3d) {
                machine.record_trace_at_frame(
                    TraceCategory::Graphics3d,
                    frame,
                    None,
                    "GLES draw returned false (invalid target or batch)".to_owned(),
                );
            }
            i32::from(ok)
        }
        NativeId::GlesDownsample => {
            texture::downsample(machine, &args)?;
            return Ok(None);
        }
        _ => return Err(ExecutionError::InvalidHeapState.into()),
    };
    Ok(Some(Value::Int(result)))
}

fn integer(value: Value) -> Result<i32, ExecutionError> {
    if let Value::Int(v) = value {
        Ok(v)
    } else {
        Err(ExecutionError::InvalidHeapState)
    }
}

fn array_index(machine: &IntMachine, value: Value) -> Result<usize, ExecutionError> {
    if let Value::Object(id) = value {
        object_index(&machine.objects, id).ok_or(ExecutionError::InvalidHeapState)
    } else {
        Err(ExecutionError::InvalidHeapState)
    }
}

fn float_array(machine: &IntMachine, value: Value) -> Result<&[u32], ExecutionError> {
    match &machine.objects[array_index(machine, value)?].body {
        ObjectBody::FloatArray(values) => Ok(values),
        _ => Err(ExecutionError::InvalidHeapState),
    }
}

fn raster_state(machine: &IntMachine, value: Value) -> Result<[i32; 19], ExecutionError> {
    match &machine.objects[array_index(machine, value)?].body {
        ObjectBody::IntArray(data) => data
            .as_ref()
            .try_into()
            .map_err(|_| ExecutionError::InvalidHeapState),
        _ => Err(ExecutionError::InvalidHeapState),
    }
}

fn rectangle(state: &[i32], height: u32) -> Rect {
    let [x, y, w, h] = state[..4].try_into().expect("rectangular state");
    Rect {
        origin: Point {
            x,
            y: (i64::from(height) - i64::from(y) - i64::from(h))
                .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
        },
        width: w.max(0) as u32,
        height: h.max(0) as u32,
    }
}

fn intersect(a: Rect, b: Rect) -> Rect {
    let x = a.origin.x.max(b.origin.x);
    let y = a.origin.y.max(b.origin.y);
    let right = (i64::from(a.origin.x) + i64::from(a.width))
        .min(i64::from(b.origin.x) + i64::from(b.width));
    let bottom = (i64::from(a.origin.y) + i64::from(a.height))
        .min(i64::from(b.origin.y) + i64::from(b.height));
    Rect {
        origin: Point { x, y },
        width: (right - i64::from(x)).max(0) as u32,
        height: (bottom - i64::from(y)).max(0) as u32,
    }
}

fn clear(machine: &mut IntMachine, args: &[Value]) -> Result<bool, ExecutionError> {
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
    let on_screen = matches!(target.place, super::render_target::Place::Screen(_));
    if on_screen && write_color {
        if let Some(screen) = machine
            .renderer_3d
            .as_deref_mut()
            .and_then(|renderer| renderer.resident_screen())
        {
            machine
                .ui
                .as_mut()
                .ok_or(ExecutionError::InvalidHeapState)?
                .flush_screen_layer(screen)?;
        }
    }
    let mut renderer = machine.renderer_3d.take();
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
    machine.renderer_3d = renderer;
    if gpu_color {
        machine
            .ui
            .as_mut()
            .ok_or(ExecutionError::InvalidHeapState)?
            .mark_screen_rendered();
    }
    result
}

fn draw(machine: &mut IntMachine, args: &[Value]) -> Result<bool, ExecutionError> {
    let mut renderer = machine
        .renderer_3d
        .take()
        .unwrap_or_else(Renderer3dSlot::default_software);
    let result = draw_with_renderer(machine, args, &mut *renderer);
    machine.renderer_3d = Some(renderer);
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

fn reserved<T>(count: usize) -> Result<Vec<T>, ExecutionError> {
    let mut values = Vec::new();
    values
        .try_reserve_exact(count)
        .map_err(|_| ExecutionError::AllocationFailed)?;
    Ok(values)
}

fn compare_func(value: i32) -> CompareFunc {
    match value {
        0x0200 => CompareFunc::Never,
        0x0201 => CompareFunc::Less,
        0x0202 => CompareFunc::Equal,
        0x0203 => CompareFunc::Lequal,
        0x0204 => CompareFunc::Greater,
        0x0205 => CompareFunc::Notequal,
        0x0206 => CompareFunc::Gequal,
        _ => CompareFunc::Always,
    }
}

fn pipeline(
    state: &[i32; 19],
    matrices: &[u32],
    lighting: &[u32],
    height: u32,
) -> Result<PipelineState3d, ExecutionError> {
    if matrices.len() != 47 || lighting.len() != 17 + 8 * 16 {
        return Err(ExecutionError::InvalidHeapState);
    }
    let flags = state[8];
    let rect = rectangle(&state[..4], height);
    let polygon_offset_enabled = flags & (1 << 18) != 0;
    let mut pipeline = PipelineState3d {
        viewport: Viewport3d {
            x: rect.origin.x,
            y: rect.origin.y,
            width: rect.width,
            height: rect.height,
            min_depth: f32::from_bits(matrices[32]),
            max_depth: f32::from_bits(matrices[33]),
        },
        scissor: (flags & 8 != 0).then(|| rectangle(&state[4..8], height)),
        projection: floats(matrices, 0),
        model_view: floats(matrices, 16),
        depth_test: flags & 1 != 0,
        depth_write: flags & 3 == 3,
        depth_func: compare_func(state[9]),
        alpha_test: (flags & (1 << 16) != 0)
            .then(|| (compare_func(state[17]), f32::from_bits(matrices[37]))),
        fog: (flags & (1 << 17) != 0).then(|| FogState {
            mode: match state[18] {
                0x2601 => FogMode::Linear {
                    start: f32::from_bits(matrices[39]),
                    end: f32::from_bits(matrices[40]),
                },
                0x0801 => FogMode::Exp2 {
                    density: f32::from_bits(matrices[38]),
                },
                _ => FogMode::Exp {
                    density: f32::from_bits(matrices[38]),
                },
            },
            color: floats(matrices, 41),
        }),
        polygon_offset_factor: if polygon_offset_enabled {
            f32::from_bits(matrices[45])
        } else {
            0.0
        },
        polygon_offset_units: if polygon_offset_enabled {
            f32::from_bits(matrices[46])
        } else {
            0.0
        },
        cull_mode: if flags & 4 == 0 {
            CullMode::None
        } else {
            match state[10] {
                0x0404 => CullMode::Front,
                0x0408 => CullMode::Both,
                _ => CullMode::Back,
            }
        },
        front_face: if state[11] == 0x0900 {
            Winding::Cw
        } else {
            Winding::Ccw
        },
        shading: if state[12] == 0x1d00 {
            ShadingMode::Flat
        } else {
            ShadingMode::Smooth
        },
        blend: (flags & 16 != 0).then(|| {
            BlendFunc::simple(
                blend_factor(state[13]),
                blend_factor(state[14]),
                BlendEquation::Add,
            )
        }),
        color_write_mask: [1, 2, 4, 8].map(|component| state[15] & component != 0),
        lighting_enabled: flags & 32 != 0,
        normalize_normals: flags & 64 != 0,
        color_material: flags & 128 != 0,
        material: Material3d {
            ambient: floats(lighting, 0),
            diffuse: floats(lighting, 4),
            specular: floats(lighting, 8),
            emissive: floats(lighting, 12),
            shininess: f32::from_bits(lighting[16]),
        },
        ..PipelineState3d::default()
    };
    for i in 0..pipeline.lights.len() {
        if flags & (1 << (8 + i)) == 0 {
            continue;
        }
        let offset = 17 + i * 16;
        let position = floats::<4>(lighting, offset + 12);
        pipeline.lights[pipeline.light_count as usize] = Light3d {
            kind: if position[3] == 0.0 {
                LightKind::Directional
            } else {
                LightKind::Point
            },
            position,
            ambient: floats(lighting, offset),
            diffuse: floats(lighting, offset + 4),
            specular: floats(lighting, offset + 8),
            ..Light3d::default()
        };
        pipeline.light_count += 1;
    }
    Ok(pipeline)
}

fn floats<const N: usize>(source: &[u32], offset: usize) -> [f32; N] {
    std::array::from_fn(|i| f32::from_bits(source[offset + i]))
}

fn blend_factor(value: i32) -> BlendFactor {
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
