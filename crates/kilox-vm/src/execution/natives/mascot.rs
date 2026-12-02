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
            let Some(pixels) = (target.size.0 as usize).checked_mul(target.size.1 as usize) else {
                return 0;
            };
            if pixels > ArrayKind::Float.element_limit(machine.heap_limits) {
                0
            } else {
                i32::try_from(pixels).unwrap_or(0)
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
    let state: &[i32; 34] = state
        .first_chunk()
        .ok_or(ExecutionError::InvalidHeapState)?;
    let batches = if model {
        let tex_info = prepare_texture_info(machine, texture)?;
        let base_tex = tex_info.map(|info| {
            let (key, _) = texture_cache_key(info.object_id, 0, false);
            let mut unit = TextureUnitState::new(key);
            unit.wrap_s = WrapMode::Clamp;
            unit.wrap_t = WrapMode::Clamp;
            PrimitiveTexture {
                unit,
                dimensions: info.dimensions,
            }
        });
        let posture = if normals != Value::Null {
            let table = ints(machine, normals)?;
            let Value::Int(action) = coordinates else {
                return Err(ExecutionError::InvalidHeapState);
            };
            let Value::Int(frame_fixed) = colors else {
                return Err(ExecutionError::InvalidHeapState);
            };
            let Ok(action) = usize::try_from(action) else {
                return Ok(false);
            };
            Some(ModelPosture {
                action_table: table,
                action,
                frame_fixed,
            })
        } else {
            None
        };
        let Some(mut batches) = mascot::prepare_model(
            state,
            ints(machine, vertices)?,
            target.size,
            translation,
            base_tex,
            sphere,
            posture,
        ) else {
            return Ok(false);
        };
        if let Some(info) = tex_info {
            let mut need_opaque = false;
            let mut need_keyed = false;
            for batch in &mut batches {
                let keyed = batch.uses_color_key();
                if let Some(ref mut unit) = batch.pipeline.textures[0] {
                    unit.texture = texture_cache_key(info.object_id, 0, keyed).0;
                    if keyed {
                        need_keyed = true;
                    } else {
                        need_opaque = true;
                    }
                }
            }
            let mut parsed_bitmap = None;
            for (needed, keyed) in [(need_opaque, false), (need_keyed, true)] {
                if !needed {
                    continue;
                }
                let (key, is_cached) = texture_cache_key(info.object_id, 0, keyed);
                if !is_cached {
                    renderer.release_texture(key.id);
                }
                if !renderer.has_texture(key) {
                    if parsed_bitmap.is_none() {
                        let ObjectBody::ByteArray(bytes) = body(machine, texture)? else {
                            return Err(ExecutionError::InvalidHeapState);
                        };
                        parsed_bitmap =
                            Some(Bitmap::parse(bytes).ok_or(ExecutionError::InvalidHeapState)?);
                    }
                    if let Some(ref parsed) = parsed_bitmap {
                        let pixels = parsed.rgba(keyed);
                        renderer.sync_texture(TextureUpload {
                            key,
                            width: info.dimensions.0,
                            height: info.dimensions.1,
                            format: TextureFormat3d::Rgba32,
                            pixels: &pixels,
                            generate_mipmaps: false,
                        });
                    }
                }
            }
        }
        batches
    } else {
        let texture = upload(machine, renderer, texture, command & 0x10 != 0, 0)?;
        let arrays = PrimitiveArrays {
            vertices: ints(machine, vertices)?,
            normals: ints(machine, normals)?,
            coordinates: ints(machine, coordinates)?,
            colors: ints(machine, colors)?,
        };
        let Some(prepared) =
            mascot::prepare(state, arrays, target.size, translation, texture, sphere)
        else {
            return Ok(false);
        };
        vec![prepared]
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

const MASCOT_COLORKEY_ID_BIT: u32 = 0x8000_0000;
// Leaves u32::MAX - 5 ..= u32::MAX - 2 for uncached dual-unit Mascot fallbacks and
// u32::MAX - 1 ..= u32::MAX for GLES scratch textures.
const MASCOT_MAX_CACHED_ID: u32 = 0x7fff_fffa;
const MASCOT_RESERVED_BASE: u32 = u32::MAX - 5;

/// Cached texture heap object id and dimensions parsed from a Mascot BMP payload.
#[derive(Clone, Copy)]
struct TextureInfo {
    object_id: u64,
    dimensions: (u32, u32),
}

fn texture_cache_key(object_id: u64, unit: u32, keyed: bool) -> (ImageKey, bool) {
    if let Some(base) = u32::try_from(object_id)
        .ok()
        .filter(|&id| id < MASCOT_MAX_CACHED_ID)
    {
        let id = if keyed {
            base | MASCOT_COLORKEY_ID_BIT
        } else {
            base
        };
        (
            ImageKey {
                id,
                version: u64::from(keyed),
            },
            true,
        )
    } else {
        (
            ImageKey {
                id: MASCOT_RESERVED_BASE + unit * 2 + u32::from(keyed),
                version: u64::from(keyed),
            },
            false,
        )
    }
}

fn prepare_texture_info(
    machine: &IntMachine,
    bitmap: Value,
) -> Result<Option<TextureInfo>, ExecutionError> {
    let Value::Object(object) = bitmap else {
        return Ok(None);
    };
    let ObjectBody::ByteArray(bytes) = body(machine, bitmap)? else {
        return Err(ExecutionError::InvalidHeapState);
    };
    let bitmap = Bitmap::parse(bytes).ok_or(ExecutionError::InvalidHeapState)?;
    Ok(Some(TextureInfo {
        object_id: object.0,
        dimensions: bitmap.dimensions(),
    }))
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
    let (key, is_cached) = texture_cache_key(object.0, unit, keyed);
    if !is_cached {
        renderer.release_texture(key.id);
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_2x2_bmp() -> Vec<i8> {
        let mut bytes = vec![0u8; 1086];
        bytes[0..2].copy_from_slice(b"BM");
        bytes[2..6].copy_from_slice(&1086u32.to_le_bytes());
        bytes[10..14].copy_from_slice(&1078u32.to_le_bytes());
        bytes[14..18].copy_from_slice(&40u32.to_le_bytes());
        bytes[18..22].copy_from_slice(&2i32.to_le_bytes());
        bytes[22..26].copy_from_slice(&2i32.to_le_bytes());
        bytes[26..28].copy_from_slice(&1u16.to_le_bytes());
        bytes[28..30].copy_from_slice(&8u16.to_le_bytes());
        // Palette entry 1 = white (B=255, G=255, R=255)
        bytes[54 + 4..54 + 8].copy_from_slice(&[255, 255, 255, 0]);
        // Two rows (stride 4): [0, 1] and [1, 0]
        bytes[1078] = 0;
        bytes[1079] = 1;
        bytes[1082] = 1;
        bytes[1083] = 0;
        bytes.into_iter().map(|b| b as i8).collect()
    }

    #[test]
    fn texture_cache_key_separates_variants_and_reserves_gles_slots() {
        let (opaque, opaque_cached) = texture_cache_key(42, 0, false);
        let (keyed, keyed_cached) = texture_cache_key(42, 0, true);
        assert!(opaque_cached && keyed_cached);
        assert_eq!(opaque.id, 42);
        assert_eq!(keyed.id, 42 | MASCOT_COLORKEY_ID_BIT);
        assert_eq!(opaque.version, 0);
        assert_eq!(keyed.version, 1);

        let fallback = [
            texture_cache_key(u64::from(MASCOT_MAX_CACHED_ID), 0, false),
            texture_cache_key(u64::from(MASCOT_MAX_CACHED_ID), 0, true),
            texture_cache_key(u64::from(MASCOT_MAX_CACHED_ID), 1, false),
            texture_cache_key(u64::from(MASCOT_MAX_CACHED_ID), 1, true),
        ];
        let mut ids = [0u32; 4];
        for (i, (key, is_cached)) in fallback.into_iter().enumerate() {
            assert!(!is_cached);
            assert!(key.id < u32::MAX - 1, "must stay below GLES scratch IDs");
            ids[i] = key.id;
        }
        assert_eq!(
            ids,
            [u32::MAX - 5, u32::MAX - 4, u32::MAX - 3, u32::MAX - 2]
        );
    }

    #[test]
    fn dual_variant_mascot_texture_cache_coexists_and_collects_with_gc() {
        let archive = PackageArchive::open(include_bytes!(
            "../../../../../tests/fixtures/gc-session-45_3.jar"
        ))
        .expect("gc test jar opens");
        let program = IntProgram::prepare_constructor_bundle_from_archive(
            &archive,
            b"GcSessionProof",
            &[CallbackEntry {
                receiver_class: b"GcSessionProof",
                name: b"tick",
                descriptor: b"(I)V",
            }],
        )
        .expect("program prepares");
        let mut machine = SchedulerMachine::new(program).expect("scheduler creates");

        let bmp_id = machine
            .engine
            .install_byte_array(minimal_2x2_bmp())
            .expect("bmp installs");
        let mut renderer = Renderer3dSlot::default_software();

        let opaque = upload(
            &machine.engine,
            &mut *renderer,
            Value::Object(bmp_id),
            false,
            0,
        )
        .expect("opaque upload succeeds")
        .expect("opaque texture returned");
        let keyed = upload(
            &machine.engine,
            &mut *renderer,
            Value::Object(bmp_id),
            true,
            0,
        )
        .expect("keyed upload succeeds")
        .expect("keyed texture returned");

        assert_ne!(opaque.unit.texture.id, keyed.unit.texture.id);
        assert!(renderer.has_texture(opaque.unit.texture));
        assert!(renderer.has_texture(keyed.unit.texture));

        machine.engine.renderer_3d = Some(renderer);

        // While rooted, GC retains both opaque and colorkey variants.
        machine.engine.static_fields.push(Value::Object(bmp_id));
        let keep_plan = machine
            .engine
            .plan_collection(&[], &[])
            .expect("plan succeeds");
        machine.engine.apply_collection(keep_plan, &mut [], None);
        let kept_renderer = machine.engine.renderer_3d.as_ref().expect("renderer kept");
        assert!(kept_renderer.has_texture(opaque.unit.texture));
        assert!(kept_renderer.has_texture(keyed.unit.texture));

        // Once unrooted, GC sweeps both the byte[] object and both cached variants.
        machine.engine.static_fields.pop();
        let sweep_plan = machine
            .engine
            .plan_collection(&[], &[])
            .expect("sweep plan succeeds");
        machine.engine.apply_collection(sweep_plan, &mut [], None);
        let swept_renderer = machine.engine.renderer_3d.as_ref().expect("renderer swept");
        assert!(!swept_renderer.has_texture(opaque.unit.texture));
        assert!(!swept_renderer.has_texture(keyed.unit.texture));
    }
}
