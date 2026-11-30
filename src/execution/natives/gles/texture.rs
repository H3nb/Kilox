// SPDX-License-Identifier: GPL-3.0-only

use super::{array_index, float_array, floats, integer, reserved};
use crate::execution::{ExecutionError, IntMachine, ObjectBody, ObjectId, Value};
use kilox_3d::SoftwareRenderer3d;
use kilox_host::{
    FilterMode, ImageKey, PipelineState3d, TexEnvMode, TextureCoords3d, TextureFormat3d,
    TextureUnitState, WrapMode, MAX_TEX_UNITS,
};

const MAX_LEVELS: usize = 11;
const SCRATCH_ID: u32 = u32::MAX - MAX_TEX_UNITS as u32 + 1;

pub(super) enum Coordinates {
    Vertices(Vec<[f32; 3]>),
    Constant([f32; 3]),
}

impl Coordinates {
    pub(super) fn borrow(&self) -> TextureCoords3d<'_> {
        match self {
            Self::Vertices(v) => TextureCoords3d::Projective(v),
            Self::Constant(c) => TextureCoords3d::Constant(*c),
        }
    }
}

fn references(machine: &IntMachine, value: Value) -> Result<&[ObjectId], ExecutionError> {
    match &machine.objects[array_index(machine, value)?].body {
        ObjectBody::ReferenceArray(values) => Ok(values),
        _ => Err(ExecutionError::InvalidHeapState),
    }
}

fn pixels(machine: &IntMachine, id: ObjectId) -> Result<&[i8], ExecutionError> {
    match &machine.objects[array_index(machine, Value::Object(id))?].body {
        ObjectBody::ByteArray(values) => Ok(values),
        _ => Err(ExecutionError::InvalidHeapState),
    }
}

pub(super) fn prepare(
    machine: &IntMachine,
    value: Value,
    count: usize,
    renderer: &mut SoftwareRenderer3d,
    pipeline: &mut PipelineState3d,
) -> Result<[Option<Coordinates>; MAX_TEX_UNITS], ExecutionError> {
    let mut coords = [None, None];
    if value == Value::Null {
        return Ok(coords);
    }
    let units = references(machine, value)?;
    if units.len() != MAX_TEX_UNITS {
        return Err(ExecutionError::InvalidHeapState);
    }
    for (unit, &data) in units.iter().enumerate() {
        if data.0 == 0 {
            continue;
        }
        let &[description, levels, coordinates, env_color] =
            references(machine, Value::Object(data))?
        else {
            return Err(ExecutionError::InvalidHeapState);
        };
        let ObjectBody::IntArray(description) =
            &machine.objects[array_index(machine, Value::Object(description))?].body
        else {
            return Err(ExecutionError::InvalidHeapState);
        };
        // See GlesTextureUnit.prepare for the guest transfer layout.
        let &[width, height, format, wrap_s, wrap_t, min, mag, env, version_lo, version_hi, mips, n] =
            description.as_ref()
        else {
            return Err(ExecutionError::InvalidHeapState);
        };
        let cached_id = u32::try_from(levels.0)
            .ok()
            .filter(|&id| id < SCRATCH_ID - 2);
        let id = cached_id.unwrap_or(SCRATCH_ID + unit as u32);
        let key = ImageKey {
            id,
            version: (u64::from(version_hi as u32) << 32) | u64::from(version_lo as u32),
        };
        if cached_id.is_none() {
            // These reserved slots have no stable guest-to-renderer identity.
            renderer.retain_textures(|old| old != id);
        }
        if !renderer.has_texture(key) {
            let format = match format {
                0x1906 => TextureFormat3d::Alpha8,
                0x1907 => TextureFormat3d::Rgb24,
                0x1908 => TextureFormat3d::Rgba32,
                0x1909 => TextureFormat3d::Luminance8,
                0x190a => TextureFormat3d::LuminanceAlpha16,
                _ => return Err(ExecutionError::InvalidHeapState),
            };
            let mips = usize::try_from(mips)
                .ok()
                .filter(|v| (1..=MAX_LEVELS).contains(v))
                .ok_or(ExecutionError::InvalidHeapState)?;
            let levels = references(machine, Value::Object(levels))?
                .get(..mips)
                .ok_or(ExecutionError::InvalidHeapState)?;
            let mut payloads: [&[i8]; MAX_LEVELS] = [&[]; MAX_LEVELS];
            for (out, &level) in payloads.iter_mut().zip(levels) {
                *out = pixels(machine, level)?;
            }
            if !renderer.sync_texture_levels(
                key,
                (width as u32, height as u32),
                format,
                &payloads[..mips],
            ) {
                return Err(ExecutionError::InvalidHeapState);
            }
        }
        let mut state = TextureUnitState::new(key);
        state.wrap_s = wrap(wrap_s);
        state.wrap_t = wrap(wrap_t);
        state.min_filter = filter(min);
        state.mag_filter = filter(mag);
        state.env_mode = match env {
            0x0104 => TexEnvMode::Add,
            0x0be2 => TexEnvMode::Blend,
            0x1e01 => TexEnvMode::Replace,
            0x2101 => TexEnvMode::Decal,
            _ => TexEnvMode::Modulate,
        };
        let env_color = float_array(machine, Value::Object(env_color))?;
        if env_color.len() != 4 {
            return Err(ExecutionError::InvalidHeapState);
        }
        state.env_color = floats(env_color, 0);
        pipeline.textures[unit] = Some(state);

        let n = usize::try_from(n).map_err(|_| ExecutionError::InvalidHeapState)?;
        let data = float_array(machine, Value::Object(coordinates))?;
        coords[unit] = Some(if n == 1 {
            Coordinates::Constant(floats(
                data.get(..3).ok_or(ExecutionError::InvalidHeapState)?,
                0,
            ))
        } else if n == count {
            let data = data
                .as_chunks::<3>()
                .0
                .get(..n)
                .ok_or(ExecutionError::InvalidHeapState)?;
            let mut vertices = reserved(n)?;
            vertices.extend(data.iter().map(|coordinate| coordinate.map(f32::from_bits)));
            Coordinates::Vertices(vertices)
        } else {
            return Err(ExecutionError::InvalidHeapState);
        });
    }
    Ok(coords)
}

fn wrap(value: i32) -> WrapMode {
    if value == 0x812f {
        WrapMode::Clamp
    } else {
        WrapMode::Repeat
    }
}

fn filter(value: i32) -> FilterMode {
    match value {
        0x2601 => FilterMode::Linear,
        0x2700 => FilterMode::NearestMipmapNearest,
        0x2701 => FilterMode::LinearMipmapNearest,
        0x2702 => FilterMode::NearestMipmapLinear,
        0x2703 => FilterMode::LinearMipmapLinear,
        _ => FilterMode::Nearest,
    }
}

pub(super) fn downsample(machine: &mut IntMachine, args: &[Value]) -> Result<(), ExecutionError> {
    let source = array_index(machine, args[0])?;
    let dest = array_index(machine, args[1])?;
    let [width, height, components] =
        [args[2], args[3], args[4]].map(|value| integer(value).map(|n| n as usize));
    let (width, height, components) = (width?, height?, components?);
    let src_len = width
        .checked_mul(height)
        .and_then(|n| n.checked_mul(components));
    let out_width = (width / 2).max(1);
    let out_height = (height / 2).max(1);
    if !(1..=4).contains(&components) || width == 0 || height == 0 || src_len.is_none() {
        return Err(ExecutionError::InvalidHeapState);
    }
    let [source, dest] = machine
        .objects
        .get_disjoint_mut([source, dest])
        .map_err(|_| ExecutionError::InvalidHeapState)?;
    let (ObjectBody::ByteArray(source), ObjectBody::ByteArray(dest)) =
        (&source.body, &mut dest.body)
    else {
        return Err(ExecutionError::InvalidHeapState);
    };
    if Some(source.len()) != src_len || dest.len() != out_width * out_height * components {
        return Err(ExecutionError::InvalidHeapState);
    }
    for y in 0..out_height {
        let y0 = y * 2;
        let y1 = (y0 + 1).min(height - 1);
        for x in 0..out_width {
            let x0 = x * 2;
            let x1 = (x0 + 1).min(width - 1);
            for c in 0..components {
                let pixel = |x, y| u16::from(source[(y * width + x) * components + c] as u8);
                let sum = pixel(x0, y0) + pixel(x1, y0) + pixel(x0, y1) + pixel(x1, y1);
                dest[(y * out_width + x) * components + c] = ((sum + 2) / 4) as i8;
            }
        }
    }
    Ok(())
}
