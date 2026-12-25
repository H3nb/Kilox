// SPDX-License-Identifier: MPL-2.0

use crate::profile::native_api::{
    self, AllocationNeed, ArrayKind, ArrayView, NativeFault, NativeId, RenderTarget, Renderer3dSlot,
};
use kilox_3d::mascot::{self, Bitmap, Mbac, ModelPosture, Mtra, PrimitiveArrays, PrimitiveTexture};
use kilox_host::{
    Point, Rect, Renderer3d, TexGenMode, TextureFormat3d, TextureId, TextureKey, TextureUnitState,
    TextureUpload, WrapMode,
};
use kilox_vm::execution::{ExecutionError, IntFrame, IntMachine, Value};

pub(super) fn invoke(
    id: NativeId,
    machine: &mut IntMachine,
    frame: usize,
) -> Result<Option<Value>, NativeFault> {
    let arg = |i| native_api::local(machine, frame, i).ok_or(ExecutionError::InvalidHeapState);
    let value = match id {
        NativeId::MascotTargetPixels => {
            RenderTarget::resolve(machine, arg(0)?).map_or(0, |target| {
                let Some(pixels) = (target.size.0 as usize).checked_mul(target.size.1 as usize)
                else {
                    return 0;
                };
                if pixels > native_api::array_limit(machine, ArrayKind::Float) {
                    0
                } else {
                    i32::try_from(pixels).unwrap_or(0)
                }
            })
        }
        NativeId::MascotValidBitmap => {
            let ArrayView::Bytes(bytes) = native_api::array_view(machine, arg(0)?)? else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            let valid = Bitmap::parse(bytes).is_some();
            if !valid && native_api::tracing_graphics(machine) {
                let len = bytes.len();
                native_api::record_trace(
                    machine,
                    Some(frame),
                    format!("Mascot Capsule Texture bitmap parse failed ({len}B)"),
                );
            }
            i32::from(valid)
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
            let mut renderer = native_api::take_renderer(machine)?;
            let result = draw(machine, args, &mut renderer, model);
            native_api::set_renderer(machine, renderer)?;
            i32::from(result?)
        }
        _ => return Err(ExecutionError::InvalidHeapState.into()),
    };
    Ok(Some(Value::Int(value)))
}

fn load_figure(machine: &mut IntMachine, data: Value) -> Result<Option<Value>, NativeFault> {
    let ArrayView::Bytes(bytes) = native_api::array_view(machine, data)? else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    let Some(model) = Mbac::parse(bytes) else {
        if native_api::tracing_graphics(machine) {
            let len = bytes.len();
            native_api::record_trace(
                machine,
                None,
                format!("Mascot Capsule Figure MBAC parse failed ({len}B)"),
            );
        }
        return Ok(Some(Value::Null));
    };
    if model.decoded_words() > native_api::array_limit(machine, ArrayKind::Int) {
        return Err(ExecutionError::ArrayLimitExceeded.into());
    }
    let Some(decoded) = model.decode() else {
        return Ok(Some(Value::Null));
    };
    let array = native_api::install_int_array(machine, decoded)?;
    Ok(Some(Value::Object(array)))
}

fn load_action_table(machine: &mut IntMachine, data: Value) -> Result<Option<Value>, NativeFault> {
    let ArrayView::Bytes(bytes) = native_api::array_view(machine, data)? else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    let Some(table) = Mtra::parse(bytes) else {
        if native_api::tracing_graphics(machine) {
            let len = bytes.len();
            native_api::record_trace(
                machine,
                None,
                format!("Mascot Capsule ActionTable MTRA parse failed ({len}B)"),
            );
        }
        return Ok(Some(Value::Null));
    };
    if table.decoded_words() > native_api::array_limit(machine, ArrayKind::Int) {
        return Err(ExecutionError::ArrayLimitExceeded.into());
    }
    let Some(decoded) = table.decode() else {
        return Ok(Some(Value::Null));
    };
    let array = native_api::install_int_array(machine, decoded)?;
    Ok(Some(Value::Object(array)))
}

fn ints(machine: &IntMachine, value: Value) -> Result<&[i32], ExecutionError> {
    if value == Value::Null {
        return Ok(&[]);
    }
    match native_api::array_view(machine, value)? {
        ArrayView::Ints(data) => Ok(data),
        _ => Err(ExecutionError::InvalidHeapState),
    }
}

fn draw(
    machine: &mut IntMachine,
    args: [Value; 10],
    renderer: &mut Renderer3dSlot,
    model: bool,
) -> Result<bool, ExecutionError> {
    let [graphics, depth, state, vertices, normals, coordinates, colors, texture, sphere, clear] =
        args;
    let Some(target) = RenderTarget::resolve(machine, graphics) else {
        return Ok(false);
    };
    let renderer = renderer.for_mascot(target);
    let Value::Object(graphics_id) = graphics else {
        return Ok(false);
    };
    let translation = native_api::graphics_translation(machine, graphics_id)
        .ok_or(ExecutionError::InvalidHeapState)?;
    let state: &[i32; 39] = ints(machine, state)?
        .try_into()
        .map_err(|_| ExecutionError::InvalidHeapState)?;
    let command = state[32];
    let sphere = if command & 2 != 0 {
        upload(machine, renderer, sphere, false)?.map(|mut texture| {
            texture.unit.tex_gen = TexGenMode::SphereMap;
            texture.unit
        })
    } else {
        None
    };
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
        let tex_infos = prepare_texture_infos(machine, texture)?;
        let base_textures: Vec<PrimitiveTexture> = tex_infos
            .iter()
            .map(|info| {
                let key = texture_cache_key(info.object_id, false);
                let mut unit = TextureUnitState::new(key);
                unit.wrap_s = WrapMode::Clamp;
                unit.wrap_t = WrapMode::Clamp;
                PrimitiveTexture {
                    unit,
                    dimensions: info.dimensions,
                }
            })
            .collect();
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
            &base_textures,
            sphere,
            posture,
        ) else {
            return Ok(false);
        };
        if !tex_infos.is_empty() {
            let mut needed = vec![(false, false); tex_infos.len()];
            for batch in &mut batches {
                let keyed = batch.uses_color_key();
                if let (Some(slot), Some(ref mut unit)) =
                    (batch.texture_slot(), &mut batch.pipeline.textures[0])
                {
                    if let Some(info) = tex_infos.get(slot) {
                        unit.texture = texture_cache_key(info.object_id, keyed);
                        if keyed {
                            needed[slot].1 = true;
                        } else {
                            needed[slot].0 = true;
                        }
                    }
                }
            }
            for (slot, &(need_opaque, need_keyed)) in needed.iter().enumerate() {
                if !need_opaque && !need_keyed {
                    continue;
                }
                let info = tex_infos[slot];
                let mut parsed_bitmap = None;
                for (need, keyed) in [(need_opaque, false), (need_keyed, true)] {
                    if !need {
                        continue;
                    }
                    let key = texture_cache_key(info.object_id, keyed);
                    if !renderer.has_texture(key) {
                        if parsed_bitmap.is_none() {
                            let ArrayView::Bytes(bytes) =
                                native_api::array_view(machine, info.value)?
                            else {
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
                            })?;
                        }
                    }
                }
            }
        }
        batches
    } else {
        let texture = upload(machine, renderer, texture, command & 0x10 != 0)?;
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
    target.with_draw(machine, depth, renderer, |ctx| {
        if clear == Value::Int(1) {
            ctx.clear_depth()?;
        }
        for prepared in &batches {
            ctx.draw(clip, &prepared.pipeline, &prepared.batch())?;
        }
        Ok(())
    })
}

/// Cached texture heap object id and dimensions parsed from a Mascot BMP payload.
#[derive(Clone, Copy)]
struct TextureInfo {
    value: Value,
    object_id: u64,
    dimensions: (u32, u32),
}

fn texture_cache_key(bitmap: u64, color_key: bool) -> TextureKey {
    TextureKey {
        id: TextureId::Mascot { bitmap, color_key },
        version: 0,
    }
}

fn prepare_single_texture_info(
    machine: &IntMachine,
    bitmap: Value,
) -> Result<Option<TextureInfo>, ExecutionError> {
    let Value::Object(object) = bitmap else {
        return Ok(None);
    };
    let ArrayView::Bytes(bytes) = native_api::array_view(machine, bitmap)? else {
        return Err(ExecutionError::InvalidHeapState);
    };
    let dimensions = Bitmap::header_dimensions(bytes).ok_or(ExecutionError::InvalidHeapState)?;
    Ok(Some(TextureInfo {
        value: bitmap,
        object_id: object.logical_id(),
        dimensions,
    }))
}

fn prepare_texture_infos(
    machine: &IntMachine,
    textures: Value,
) -> Result<Vec<TextureInfo>, ExecutionError> {
    let Value::Object(_) = textures else {
        return Ok(Vec::new());
    };
    match native_api::array_view(machine, textures)? {
        ArrayView::Bytes(_) => Ok(prepare_single_texture_info(machine, textures)?
            .into_iter()
            .collect()),
        ArrayView::References(elements) => {
            let mut out = Vec::with_capacity(elements.len());
            for &elem in elements {
                if elem.logical_id() == 0 {
                    return Err(ExecutionError::InvalidHeapState);
                }
                if let Some(info) = prepare_single_texture_info(machine, Value::Object(elem))? {
                    out.push(info);
                } else {
                    return Err(ExecutionError::InvalidHeapState);
                }
            }
            Ok(out)
        }
        _ => Err(ExecutionError::InvalidHeapState),
    }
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
) -> Result<Option<PrimitiveTexture>, ExecutionError> {
    let Value::Object(object) = bitmap else {
        return Ok(None);
    };
    let ArrayView::Bytes(bytes) = native_api::array_view(machine, bitmap)? else {
        return Err(ExecutionError::InvalidHeapState);
    };
    let key = texture_cache_key(object.logical_id(), keyed);
    let (width, height) = if renderer.has_texture(key) {
        Bitmap::header_dimensions(bytes).ok_or(ExecutionError::InvalidHeapState)?
    } else {
        let parsed = Bitmap::parse(bytes).ok_or(ExecutionError::InvalidHeapState)?;
        let (width, height) = parsed.dimensions();
        renderer.sync_texture(TextureUpload {
            key,
            width,
            height,
            format: TextureFormat3d::Rgba32,
            pixels: &parsed.rgba(keyed),
            generate_mipmaps: false,
        })?;
        (width, height)
    };
    let mut state = TextureUnitState::new(key);
    state.wrap_s = WrapMode::Clamp;
    state.wrap_t = WrapMode::Clamp;
    Ok(Some(PrimitiveTexture {
        unit: state,
        dimensions: (width, height),
    }))
}

pub(super) fn allocation_need(
    id: NativeId,
    machine: &IntMachine,
    stack: &kilox_vm::execution::ThreadStack,
    frame: &IntFrame,
) -> Option<AllocationNeed> {
    let data = match native_api::frame_local(stack, frame, 0) {
        Some(Value::Object(id)) => machine.byte_array(id),
        _ => None,
    };
    let words = match id {
        NativeId::MascotLoadFigure => data
            .and_then(Mbac::parse)
            .map(|model| model.decoded_words()),
        NativeId::MascotLoadActionTable => data
            .and_then(Mtra::parse)
            .map(|table| table.decoded_words()),
        _ => return None,
    };
    Some(words.map_or(AllocationNeed::Object, |words| {
        AllocationNeed::Array(words.saturating_mul(std::mem::size_of::<i32>()))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kilox_vm::execution::IntProgram;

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
    fn variants_keep_the_full_backing_object_id() {
        let bitmap = u64::from(u32::MAX) + 42;
        let opaque = texture_cache_key(bitmap, false);
        let keyed = texture_cache_key(bitmap, true);
        assert_ne!(opaque, keyed);
        assert_eq!(opaque.id.owner(), bitmap);
        assert_eq!(keyed.id.owner(), bitmap);
    }

    #[test]
    fn dual_variant_mascot_texture_cache_coexists_and_collects_with_gc() {
        let program = IntProgram::prepare_class_bundle_from_jar_with_classlibs(
            include_bytes!("../../../../../tests/fixtures/gc-proof-45_3.jar"),
            b"GcProof",
            b"makeGarbage",
            b"()I",
            &crate::midp_classlib_bundles(),
        )
        .expect("program prepares");
        let mut machine = IntMachine::new(program);

        let bmp_id =
            native_api::install_byte_array(&mut machine, minimal_2x2_bmp()).expect("bmp installs");
        let mut renderer = native_api::take_renderer(&mut machine).expect("software renderer");

        let opaque = upload(&machine, &mut *renderer, Value::Object(bmp_id), false)
            .expect("opaque upload succeeds")
            .expect("opaque texture returned");
        let keyed = upload(&machine, &mut *renderer, Value::Object(bmp_id), true)
            .expect("keyed upload succeeds")
            .expect("keyed texture returned");

        assert_ne!(opaque.unit.texture.id, keyed.unit.texture.id);
        assert!(renderer.has_texture(opaque.unit.texture));
        assert!(renderer.has_texture(keyed.unit.texture));
        let m3g_owner = native_api::install_byte_array(&mut machine, vec![0]).unwrap();
        let gles_owner = native_api::install_byte_array(&mut machine, vec![0]).unwrap();
        let m3g = TextureKey {
            id: TextureId::M3g {
                pixels: m3g_owner.logical_id(),
                mipmaps: true,
            },
            version: 1,
        };
        let gles = TextureKey {
            id: TextureId::Gles {
                levels: gles_owner.logical_id(),
            },
            version: 1,
        };
        for key in [m3g, gles] {
            renderer
                .sync_texture(TextureUpload {
                    key,
                    width: 1,
                    height: 1,
                    format: TextureFormat3d::Alpha8,
                    pixels: &[255],
                    generate_mipmaps: false,
                })
                .unwrap();
        }

        native_api::set_renderer(&mut machine, renderer)
            .expect("Mascot machine has a MIDP profile");

        // While rooted, GC retains both opaque and colorkey variants.
        native_api::collect_with_roots(
            &mut machine,
            &[Value::Object(bmp_id), Value::Object(m3g_owner)],
        )
        .expect("plan succeeds");
        let kept_renderer = native_api::take_renderer(&mut machine).expect("renderer kept");
        assert!(kept_renderer.has_texture(opaque.unit.texture));
        assert!(kept_renderer.has_texture(keyed.unit.texture));
        assert!(kept_renderer.has_texture(m3g));
        assert!(!kept_renderer.has_texture(gles));

        native_api::set_renderer(&mut machine, kept_renderer).expect("renderer reinstalls");
        // Once unrooted, GC sweeps both the byte[] object and both cached variants.
        native_api::collect_with_roots(&mut machine, &[]).expect("sweep plan succeeds");
        let swept_renderer = native_api::take_renderer(&mut machine).expect("renderer swept");
        assert!(!swept_renderer.has_texture(opaque.unit.texture));
        assert!(!swept_renderer.has_texture(keyed.unit.texture));
        assert!(!swept_renderer.has_texture(m3g));
    }
}
