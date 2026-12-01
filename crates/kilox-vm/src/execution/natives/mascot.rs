// SPDX-License-Identifier: GPL-3.0-only

use super::{render_target::Info, LcduiFault, NativeId, Renderer3dSlot};
use crate::execution::*;
use kilox_3d::mascot::{self, Bitmap, Mbac, ModelPosture, Mtra, PrimitiveArrays, PrimitiveTexture};
use kilox_host::{
    ImageKey, Point, Rect, Renderer3d, TexGenMode, TextureFormat3d, TextureUnitState,
    TextureUpload, WrapMode,
};

pub(super) fn invoke(
    id: NativeId,
    machine: &mut IntMachine,
    frame: usize,
) -> Result<Option<Value>, LcduiFault> {
    let locals = &machine.frames[frame].locals;
    let arg = |i: usize| {
        locals
            .get(i)
            .copied()
            .flatten()
            .ok_or(ExecutionError::InvalidHeapState)
    };
    let value = match id {
        NativeId::MascotTargetPixels => Info::resolve(machine, arg(0)?).map_or(0, |target| {
            let pixels = target.size.0 as usize * target.size.1 as usize;
            if pixels > ArrayKind::Float.element_limit(machine.heap_limits) {
                0
            } else {
                pixels as i32
            }
        }),
        NativeId::MascotValidBitmap => {
            let ObjectBody::ByteArray(bytes) = body(machine, arg(0)?)? else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            i32::from(Bitmap::parse(bytes).is_some())
        }
        NativeId::MascotLoadFigure => return load_figure(machine, arg(0)?),
        NativeId::MascotLoadActionTable => return load_action_table(machine, arg(0)?),
        NativeId::MascotDraw | NativeId::MascotDrawFigure => {
            let model = id == NativeId::MascotDrawFigure;
            let args = [
                arg(0)?,
                arg(1)?,
                arg(2)?,
                arg(3)?,
                arg(4)?,
                arg(5)?,
                arg(6)?,
                arg(7)?,
                arg(8)?,
                arg(9)?,
            ];
            let mut renderer = machine
                .renderer_3d
                .take()
                .unwrap_or_else(Renderer3dSlot::default_software);
            let result = draw(machine, args, &mut *renderer, model);
            machine.renderer_3d = Some(renderer);
            i32::from(result?)
        }
        _ => return Err(ExecutionError::InvalidHeapState.into()),
    };
    Ok(Some(Value::Int(value)))
}

fn load_figure(machine: &mut IntMachine, data: Value) -> Result<Option<Value>, LcduiFault> {
    let ObjectBody::ByteArray(bytes) = body(machine, data)? else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    let Some(model) = Mbac::parse(bytes) else {
        return Ok(Some(Value::Null));
    };
    if model.decoded_words() > ArrayKind::Int.element_limit(machine.heap_limits) {
        return Err(ExecutionError::ArrayLimitExceeded.into());
    }
    let Some(decoded) = model.decode() else {
        return Ok(Some(Value::Null));
    };
    let array = machine.install_int_array(decoded)?;
    Ok(Some(Value::Object(array)))
}

fn load_action_table(machine: &mut IntMachine, data: Value) -> Result<Option<Value>, LcduiFault> {
    let ObjectBody::ByteArray(bytes) = body(machine, data)? else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    let Some(table) = Mtra::parse(bytes) else {
        return Ok(Some(Value::Null));
    };
    if table.decoded_words() > ArrayKind::Int.element_limit(machine.heap_limits) {
        return Err(ExecutionError::ArrayLimitExceeded.into());
    }
    let Some(decoded) = table.decode() else {
        return Ok(Some(Value::Null));
    };
    let array = machine.install_int_array(decoded)?;
    Ok(Some(Value::Object(array)))
}

fn body(machine: &IntMachine, value: Value) -> Result<&ObjectBody, ExecutionError> {
    if let Value::Object(id) = value {
        if let Some(record) = heap_object(&machine.objects, id) {
            return Ok(&record.body);
        }
    }
    Err(ExecutionError::InvalidHeapState)
}

fn ints(machine: &IntMachine, value: Value) -> Result<&[i32], ExecutionError> {
    if value == Value::Null {
        return Ok(&[]);
    }
    match body(machine, value)? {
        ObjectBody::IntArray(data) => Ok(data),
        _ => Err(ExecutionError::InvalidHeapState),
    }
}

fn draw(
    machine: &mut IntMachine,
    args: [Value; 10],
    renderer: &mut dyn Renderer3d,
    model: bool,
) -> Result<bool, ExecutionError> {
    let [graphics, depth, state, vertices, normals, coordinates, colors, texture, sphere, clear] =
        args;
    let Some(target) = Info::resolve(machine, graphics) else {
        return Ok(false);
    };
    let ObjectBody::Graphics { state: lcd, .. } = body(machine, graphics)? else {
        return Ok(false);
    };
    let state: &[i32; 39] = ints(machine, state)?
        .try_into()
        .map_err(|_| ExecutionError::InvalidHeapState)?;
    let command = state[32];
    let texture = upload(machine, renderer, texture, command & 0x10 != 0, 0)?;
    let sphere = if command & 2 != 0 {
        upload(machine, renderer, sphere, false, 1)?.map(|mut texture| {
            texture.unit.tex_gen = TexGenMode::SphereMap;
            texture.unit
        })
    } else {
        None
    };
    let translation = lcd.translation();
    let clip = if state[34] == 1 {
        command_clip(
            target.clip,
            translation,
            [state[35], state[36], state[37], state[38]],
        )
    } else {
        target.clip
    };
    let state = state.first_chunk().expect("primitive state prefix");
    let batches = if model {
        let posture = if normals != Value::Null {
            let table = ints(machine, normals)?;
            let Value::Int(action) = coordinates else {
                return Err(ExecutionError::InvalidHeapState);
            };
            let Value::Int(frame_fixed) = colors else {
                return Err(ExecutionError::InvalidHeapState);
            };
            let action = usize::try_from(action).map_err(|_| ExecutionError::InvalidHeapState)?;
            Some(ModelPosture {
                action_table: table,
                action,
                frame_fixed,
            })
        } else {
            None
        };
        mascot::prepare_model(
            state,
            ints(machine, vertices)?,
            target.size,
            translation,
            texture,
            sphere,
            posture,
        )
        .ok_or(ExecutionError::InvalidHeapState)?
    } else {
        let arrays = PrimitiveArrays {
            vertices: ints(machine, vertices)?,
            normals: ints(machine, normals)?,
            coordinates: ints(machine, coordinates)?,
            colors: ints(machine, colors)?,
        };
        vec![
            mascot::prepare(state, arrays, target.size, translation, texture, sphere)
                .ok_or(ExecutionError::InvalidHeapState)?,
        ]
    };
    target.with_attachments(machine, depth, |surface, depths| {
        if clear == Value::Int(1) {
            depths.fill(1.0f32.to_bits());
        }
        for prepared in &batches {
            let batch = prepared.batch();
            renderer.draw_into(surface, Some(depths), clip, &prepared.pipeline, &batch);
        }
    })
}

fn command_clip(clip: Rect, translation: Point, [left, top, right, bottom]: [i32; 4]) -> Rect {
    let bounds = |origin, length, delta, from, to| {
        let low = i64::from(origin);
        let high = low + i64::from(length);
        let from = (i64::from(from) + i64::from(delta)).clamp(low, high);
        let to = (i64::from(to) + i64::from(delta)).clamp(from, high);
        (from as i32, (to - from) as u32)
    };
    let (x, width) = bounds(clip.origin.x, clip.width, translation.x, left, right);
    let (y, height) = bounds(clip.origin.y, clip.height, translation.y, top, bottom);
    Rect {
        origin: Point { x, y },
        width,
        height,
    }
}

fn upload(
    machine: &IntMachine,
    renderer: &mut dyn Renderer3d,
    bitmap: Value,
    keyed: bool,
    unit: u32,
) -> Result<Option<PrimitiveTexture>, ExecutionError> {
    let Value::Object(object) = bitmap else {
        return Ok(None);
    };
    let ObjectBody::ByteArray(bytes) = body(machine, bitmap)? else {
        return Err(ExecutionError::InvalidHeapState);
    };
    let bitmap = Bitmap::parse(bytes).ok_or(ExecutionError::InvalidHeapState)?;
    let (width, height) = bitmap.dimensions();
    // Leave the two uppermost scratch IDs to GLES.
    let reserved = u32::MAX - 3;
    let cached = u32::try_from(object.0).ok().filter(|&id| id < reserved);
    let id = cached.unwrap_or(reserved + unit);
    if cached.is_none() {
        renderer.release_texture(id);
    }
    let key = ImageKey {
        id,
        version: u64::from(keyed),
    };
    if !renderer.has_texture(key) {
        renderer.sync_texture(TextureUpload {
            key,
            width,
            height,
            format: TextureFormat3d::Rgba32,
            pixels: &bitmap.rgba(keyed),
            generate_mipmaps: false,
        });
    }
    let mut state = TextureUnitState::new(key);
    state.wrap_s = WrapMode::Clamp;
    state.wrap_t = WrapMode::Clamp;
    Ok(Some(PrimitiveTexture {
        unit: state,
        dimensions: (width, height),
    }))
}
