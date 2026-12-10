// SPDX-License-Identifier: GPL-3.0-only
//! Native JSR 239 draw commands. Context, buffer, and depth lifetimes are Java-owned.

mod target;
mod texture;

mod draw;

use super::{NativeFault, NativeId};
use crate::execution::vm::{
    object_index, ArrayKind, ExecutionError, IntMachine, ObjectBody, TraceCategory, Value,
};
use draw::{blend_factor, clear, draw, floats, reserved};
use kilox_host::{
    BlendEquation, BlendFunc, CompareFunc, CullMode, FogMode, FogState, Light3d, LightKind,
    Material3d, PipelineState3d, Point, Rect, ShadingMode, Viewport3d, Winding,
};
pub(super) fn invoke(
    id: NativeId,
    machine: &mut IntMachine,
    frame: usize,
) -> Result<Option<Value>, NativeFault> {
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

fn rectangle(state: &[i32], height: u32) -> Result<Rect, ExecutionError> {
    let &[x, y, w, h] = state
        .first_chunk()
        .ok_or(ExecutionError::InvalidHeapState)?;
    Ok(Rect {
        origin: Point {
            x,
            y: (i64::from(height) - i64::from(y) - i64::from(h))
                .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
        },
        width: w.max(0) as u32,
        height: h.max(0) as u32,
    })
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
    let rect = rectangle(state, height)?;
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
        scissor: if flags & 8 != 0 {
            Some(rectangle(&state[4..], height)?)
        } else {
            None
        },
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incomplete_rectangle_state_returns_heap_error() {
        assert_eq!(
            rectangle(&[0, 0, 4], 10),
            Err(ExecutionError::InvalidHeapState)
        );
    }
}
