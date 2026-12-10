// SPDX-License-Identifier: GPL-3.0-only

use crate::execution::cldc::{double_text, legacy_charset, strings};
use crate::execution::midp_media as media;
use crate::execution::midp_net_rms::rms;
use crate::execution::midp_ui::{alert, form_items};
use crate::execution::vm::{
    out_of_memory, ClassId, ExecutionError, IntMachine, IntProgram, NativeFault,
    SessionServiceHandler, Value,
};

use super::NativeId;

pub(in crate::execution) fn invoke(
    id: NativeId,
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&mut dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    if matches!(
        id,
        NativeId::NokiaCreateImage
            | NativeId::NokiaSetArgbColor
            | NativeId::NokiaGetAlphaComponent
            | NativeId::NokiaDrawImage
            | NativeId::NokiaDrawTriangle
            | NativeId::NokiaFillPolygon
            | NativeId::NokiaDrawIntPixels
            | NativeId::NokiaDrawShortPixels
            | NativeId::NokiaGetIntPixels
            | NativeId::NokiaGetShortPixels
            | NativeId::NokiaDeviceSetLights
            | NativeId::NokiaDeviceStartVibra
            | NativeId::NokiaDeviceStopVibra
            | NativeId::NokiaDeviceFlashLights
            | NativeId::NokiaDeviceGetUserInactivityTime
            | NativeId::NokiaDeviceResetUserInactivityTime
            | NativeId::NokiaClipboardCopy
            | NativeId::NokiaTouchIsSupported
            | NativeId::M3gBindTarget
            | NativeId::M3gReleaseTarget
            | NativeId::M3gClear
            | NativeId::M3gDrawBatch
            | NativeId::M3gZlibInflate
            | NativeId::GlesTargetInfo
            | NativeId::GlesMaxPixels
            | NativeId::GlesSameTarget
            | NativeId::GlesCanDraw
            | NativeId::GlesCopy
            | NativeId::GlesClear
            | NativeId::GlesDraw
            | NativeId::GlesRead
            | NativeId::GlesDownsample
            | NativeId::MascotTargetPixels
            | NativeId::MascotValidBitmap
            | NativeId::MascotDraw
            | NativeId::MascotLoadFigure
            | NativeId::MascotLoadActionTable
            | NativeId::MascotDrawFigure
            | NativeId::VfsIsSupported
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
        let bindings = machine
            .program
            .class_environment
            .profile_factory
            .native_bindings()
            .ok_or(ExecutionError::UnsupportedClassOperation)?;
        return (bindings.dispatch)(id, machine, frame_index, services);
    }
    let services = services.as_deref();
    match id {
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
        NativeId::NokiaCreateImage
        | NativeId::NokiaSetArgbColor
        | NativeId::NokiaGetAlphaComponent
        | NativeId::NokiaDrawImage
        | NativeId::NokiaDrawTriangle
        | NativeId::NokiaFillPolygon
        | NativeId::NokiaDrawIntPixels
        | NativeId::NokiaDrawShortPixels
        | NativeId::NokiaGetIntPixels
        | NativeId::NokiaGetShortPixels
        | NativeId::NokiaDeviceSetLights
        | NativeId::NokiaDeviceStartVibra
        | NativeId::NokiaDeviceStopVibra
        | NativeId::NokiaDeviceFlashLights
        | NativeId::NokiaDeviceGetUserInactivityTime
        | NativeId::NokiaDeviceResetUserInactivityTime
        | NativeId::NokiaClipboardCopy
        | NativeId::NokiaTouchIsSupported
        | NativeId::M3gBindTarget
        | NativeId::M3gReleaseTarget
        | NativeId::M3gClear
        | NativeId::M3gDrawBatch
        | NativeId::M3gZlibInflate
        | NativeId::GlesTargetInfo
        | NativeId::GlesMaxPixels
        | NativeId::GlesSameTarget
        | NativeId::GlesCanDraw
        | NativeId::GlesCopy
        | NativeId::GlesClear
        | NativeId::GlesDraw
        | NativeId::GlesRead
        | NativeId::GlesDownsample
        | NativeId::MascotTargetPixels
        | NativeId::MascotValidBitmap
        | NativeId::MascotDraw
        | NativeId::MascotLoadFigure
        | NativeId::MascotLoadActionTable
        | NativeId::MascotDrawFigure
        | NativeId::VfsIsSupported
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
    let bindings = program
        .class_environment
        .profile_factory
        .native_bindings()?;
    (bindings.backlight_level)(program, statics)
}

pub(in crate::execution) fn record_user_activity(machine: &mut IntMachine, now_nanos: u64) {
    if let Some(bindings) = machine
        .program
        .class_environment
        .profile_factory
        .native_bindings()
    {
        (bindings.record_activity)(machine, now_nanos);
    }
}
