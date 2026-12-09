// SPDX-License-Identifier: GPL-3.0-only

use crate::execution::cldc::{double_text, legacy_charset, strings};
use crate::execution::midp_media as media;
use crate::execution::midp_net_rms::rms;
use crate::execution::midp_ui::{alert, form_items};
use crate::execution::vm::{
    out_of_memory, ClassId, ExecutionError, IntMachine, IntProgram, NativeFault,
    SessionServiceHandler, Value,
};

use super::gles;
use super::m3g;
use super::mascot;
use super::nokia;
use super::vfs;
use super::NativeId;

pub(in crate::execution) fn invoke(
    id: NativeId,
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    if matches!(
        id,
        NativeId::VfsIsSupported
            | NativeId::VfsListRoots
            | NativeId::VfsOpenCheck
            | NativeId::VfsValidateStream
            | NativeId::VfsStatLong
            | NativeId::VfsDirectorySize
            | NativeId::VfsList
            | NativeId::VfsCreateFile
            | NativeId::VfsMkdir
            | NativeId::VfsDelete
            | NativeId::VfsRename
            | NativeId::VfsTruncate
            | NativeId::VfsSetAttr
            | NativeId::VfsSetFileConnection
            | NativeId::VfsPathPart
            | NativeId::VfsReadAt
            | NativeId::VfsWriteAt
            | NativeId::VfsSync
    ) {
        return vfs::invoke(id, machine, frame_index, services);
    }
    let services = services.as_deref();
    match id {
        NativeId::GlesTargetInfo
        | NativeId::GlesMaxPixels
        | NativeId::GlesSameTarget
        | NativeId::GlesCanDraw
        | NativeId::GlesCopy
        | NativeId::GlesClear
        | NativeId::GlesDraw
        | NativeId::GlesRead
        | NativeId::GlesDownsample => gles::invoke(id, machine, frame_index),
        NativeId::MascotTargetPixels
        | NativeId::MascotValidBitmap
        | NativeId::MascotDraw
        | NativeId::MascotLoadFigure
        | NativeId::MascotLoadActionTable
        | NativeId::MascotDrawFigure => mascot::invoke(id, machine, frame_index),
        NativeId::RuntimeTotalMemory => {
            Ok(Some(Value::Long(out_of_memory::heap_memory(machine).0)))
        }
        NativeId::RuntimeFreeMemory => Ok(Some(Value::Long(out_of_memory::heap_memory(machine).1))),
        NativeId::ByteArrayOutputClosed => Err(NativeFault::Guest(ClassId::IoException)),
        NativeId::ByteArrayOutputCapacity => {
            use crate::class_library::byte_array_output::MAX_BUFFER_BYTES;
            let locals = &machine.frames[frame_index].locals;
            let [Some(Value::Int(current)), Some(Value::Long(required)), ..] = locals.as_slice()
            else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            let limit = MAX_BUFFER_BYTES as i64;
            if *required > limit {
                return Err(ExecutionError::ArrayLimitExceeded.into());
            }
            let capacity = (i64::from(*current) * 2).min(limit).max(*required);
            Ok(Some(Value::Int(capacity as i32)))
        }
        NativeId::NokiaCreateImage => nokia::create_image(machine, frame_index),
        NativeId::NokiaSetArgbColor => nokia::set_argb_color(machine, frame_index),
        NativeId::NokiaGetAlphaComponent => nokia::get_alpha_component(machine, frame_index),
        NativeId::NokiaDrawImage => nokia::draw_image(machine, frame_index),
        NativeId::NokiaDrawTriangle => nokia::draw_triangle(machine, frame_index),
        NativeId::NokiaFillPolygon => nokia::fill_polygon(machine, frame_index),
        NativeId::NokiaDrawIntPixels => nokia::draw_int_pixels(machine, frame_index),
        NativeId::NokiaDrawShortPixels => nokia::draw_short_pixels(machine, frame_index),
        NativeId::NokiaGetIntPixels => nokia::get_int_pixels(machine, frame_index),
        NativeId::NokiaGetShortPixels => nokia::get_short_pixels(machine, frame_index),
        NativeId::NokiaDeviceSetLights => nokia::device_set_lights(machine, frame_index, services),
        NativeId::NokiaDeviceStartVibra => {
            nokia::device_start_vibra(machine, frame_index, services)
        }
        NativeId::NokiaDeviceStopVibra => nokia::device_stop_vibra(services),
        NativeId::NokiaDeviceFlashLights => {
            nokia::device_flash_lights(machine, frame_index, services)
        }
        NativeId::NokiaDeviceGetUserInactivityTime => {
            nokia::device_get_user_inactivity_time(machine, services)
        }
        NativeId::NokiaDeviceResetUserInactivityTime => {
            nokia::device_reset_user_inactivity_time(machine, services)
        }
        NativeId::NokiaClipboardCopy => nokia::clipboard_copy(machine, frame_index, services),
        NativeId::NokiaTouchIsSupported => nokia::multitouch_supported(services),
        NativeId::ResolveInputStreamEncoding
        | NativeId::ResolveLegacyEncoding
        | NativeId::MidletCheckPermission => {
            let enc = machine.frames[frame_index]
                .locals
                .get(usize::from(id == NativeId::MidletCheckPermission))
                .copied()
                .flatten()
                .unwrap_or(Value::Null);
            if enc == Value::Null {
                if id == NativeId::MidletCheckPermission {
                    return Ok(Some(Value::Int(0)));
                }
                return Err(NativeFault::Guest(ClassId::NullPointerException));
            }
            let text = machine.string_value(enc).map_err(|error| match error {
                strings::StringFault::Guest(class) => NativeFault::Guest(class),
                strings::StringFault::Host(reason) => NativeFault::Host(reason),
            })?;
            let units = text.as_units();
            let value = match id {
                NativeId::ResolveInputStreamEncoding => legacy_charset::reader_encoding_code(units),
                NativeId::ResolveLegacyEncoding => legacy_charset::code(units).unwrap_or(-1),
                _ => services.map_or(0, |service| service.check_permission(units)),
            };
            Ok(Some(Value::Int(value)))
        }
        NativeId::DecodeLegacyStep | NativeId::EncodeLegacyChar => {
            let locals = &machine.frames[frame_index].locals;
            let [Some(Value::Int(code)), Some(Value::Int(value)), ..] = locals.as_slice() else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            if id == NativeId::EncodeLegacyChar {
                let encoding =
                    legacy_charset::encoding(*code).ok_or(ExecutionError::InvalidHeapState)?;
                return Ok(Some(Value::Int(legacy_charset::encode_char(
                    *value as u16,
                    encoding,
                ))));
            }
            let Some(Some(Value::Int(next))) = locals.get(2) else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            let result = legacy_charset::reader_step(*code, *value, *next)
                .ok_or(ExecutionError::InvalidHeapState)?;
            Ok(Some(Value::Long(result)))
        }
        NativeId::FloatParse => {
            let input = machine.frames[frame_index].locals[0].unwrap_or(Value::Null);
            let text = machine.string_value(input).map_err(|error| match error {
                strings::StringFault::Guest(class) => NativeFault::Guest(class),
                strings::StringFault::Host(reason) => NativeFault::Host(reason),
            })?;
            let bits = double_text::parse_float(text.as_units())?
                .ok_or(NativeFault::Guest(ClassId::NumberFormatException))?;
            Ok(Some(Value::Float(bits)))
        }
        NativeId::M3gBindTarget => m3g::bind_target(machine, frame_index),
        NativeId::M3gReleaseTarget => m3g::release_target(machine, frame_index),
        NativeId::M3gClear => m3g::clear(machine, frame_index),
        NativeId::M3gDrawBatch => m3g::draw_batch(machine, frame_index),
        NativeId::M3gZlibInflate => m3g::zlib_inflate(machine, frame_index),
        NativeId::MediaToneSetSequence => invoke_tone_set_sequence(machine, frame_index),
        NativeId::MediaSetRate
        | NativeId::MediaGetRate
        | NativeId::MediaSetTempo
        | NativeId::MediaGetTempo
        | NativeId::MediaSetPitch
        | NativeId::MediaGetPitch
        | NativeId::MediaMidiGetProgram
        | NativeId::MediaMidiGetChannelVolume
        | NativeId::MediaMidiSetProgram
        | NativeId::MediaMidiShortEvent
        | NativeId::MediaMidiLongEvent
        | NativeId::MediaMidiSetChannelVolume
        | NativeId::MediaSetStopTime
        | NativeId::MediaGetStopTime
        | NativeId::MediaMetaDataKeys
        | NativeId::MediaMetaDataValue => {
            media::invoke_control_native(id, machine, frame_index, services)
        }
        NativeId::NokiaSoundCreateFreq => invoke_nokia_sound_freq(machine, frame_index),
        NativeId::NokiaSoundCreateData => invoke_nokia_sound_data(machine, frame_index, services),
        NativeId::RmsRecordIds | NativeId::RmsStoreVersion | NativeId::RmsStoreListeners => {
            rms::invoke_native(id, machine, frame_index, services)
        }
        NativeId::LcduiItemNotifyDirty => {
            let arg = machine
                .frames
                .get(frame_index)
                .and_then(|frame| frame.locals.first().copied().flatten());
            form_items::notify_item_dirty(machine, arg);
            Ok(None)
        }
        NativeId::LcduiScreenNotifyDirty
        | NativeId::LcduiSnapshotImage
        | NativeId::LcduiEffectiveAlertTimeout
        | NativeId::LcduiAlertPlaySound => alert::invoke_native(id, machine, frame_index, services),
        NativeId::VfsIsSupported
        | NativeId::VfsListRoots
        | NativeId::VfsOpenCheck
        | NativeId::VfsValidateStream
        | NativeId::VfsStatLong
        | NativeId::VfsDirectorySize
        | NativeId::VfsList
        | NativeId::VfsCreateFile
        | NativeId::VfsMkdir
        | NativeId::VfsDelete
        | NativeId::VfsRename
        | NativeId::VfsTruncate
        | NativeId::VfsSetAttr
        | NativeId::VfsSetFileConnection
        | NativeId::VfsPathPart
        | NativeId::VfsReadAt
        | NativeId::VfsWriteAt
        | NativeId::VfsSync => Err(ExecutionError::InvalidHeapState.into()),
    }
}

fn map_media_fault(fault: strings::StringFault) -> NativeFault {
    match fault {
        strings::StringFault::Guest(class) => NativeFault::Guest(class),
        strings::StringFault::Host(reason) => NativeFault::Host(reason),
    }
}

fn invoke_tone_set_sequence(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let locals = &machine.frames[frame_index].locals;
    let Some(Value::Object(player_id)) = locals.first().copied().flatten() else {
        return Err(NativeFault::Guest(ClassId::IllegalStateException));
    };
    let Some(Value::Object(seq_id)) = locals.get(1).copied().flatten() else {
        return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
    };
    let sequence = machine
        .byte_array(seq_id)
        .ok_or(ExecutionError::InvalidHeapState)?
        .to_vec();
    machine
        .set_tone_sequence(player_id, &sequence)
        .map_err(map_media_fault)?;
    Ok(None)
}

fn invoke_nokia_sound_freq(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let locals = &machine.frames[frame_index].locals;
    let Some(Value::Int(freq)) = locals.first().copied().flatten() else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    let Some(Value::Long(duration)) = locals.get(1).copied().flatten() else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    let player = machine
        .create_nokia_freq_player(freq, duration)
        .map_err(map_media_fault)?;
    Ok(Some(player))
}

fn invoke_nokia_sound_data(
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let locals = &machine.frames[frame_index].locals;
    let Some(Value::Object(data_id)) = locals.first().copied().flatten() else {
        return Err(NativeFault::Guest(ClassId::NullPointerException));
    };
    let Some(Value::Int(format_type)) = locals.get(1).copied().flatten() else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    let player = machine
        .create_nokia_data_player(data_id, format_type, services)
        .map_err(map_media_fault)?;
    Ok(Some(player))
}

pub(in crate::execution) fn device_backlight_level(
    program: &IntProgram,
    statics: &[Value],
) -> Option<u8> {
    nokia::device_backlight_level(program, statics)
}

pub(in crate::execution) fn record_user_activity(machine: &mut IntMachine, now_nanos: u64) {
    nokia::record_user_activity(machine, now_nanos);
}
