// SPDX-License-Identifier: GPL-3.0-only

use super::NativeId;
use crate::profile::extensions::*;
use crate::profile::midp_media as media;
use crate::profile::midp_net_rms::rms;
use crate::profile::midp_ui::{alert, form_items};
use crate::profile::vm::{
    ClassId, ExecutionError, IntMachine, NativeFault, SessionServiceHandler, Value,
};
use kilox_vm::execution::cldc::strings;

pub(super) fn invoke(
    id: NativeId,
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    match id {
        NativeId::MidletCheckPermission => {
            let permission = machine.frames[frame_index]
                .locals
                .get(1)
                .copied()
                .flatten()
                .unwrap_or(Value::Null);
            if permission == Value::Null {
                return Ok(Some(Value::Int(0)));
            }
            let text = machine
                .string_value(permission)
                .map_err(|error| match error {
                    strings::StringFault::Guest(class) => NativeFault::Guest(class),
                    strings::StringFault::Host(reason) => NativeFault::Host(reason),
                })?;
            Ok(Some(Value::Int(services.map_or(0, |service| {
                service.check_permission(text.as_units())
            }))))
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
        _ => Err(ExecutionError::UnsupportedClassOperation.into()),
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

pub(super) fn allocation_need(
    id: NativeId,
    machine: &IntMachine,
    frame: &kilox_vm::execution::IntFrame,
    services: Option<&dyn SessionServiceHandler>,
) -> Option<crate::profile::vm::gc::AllocationNeed> {
    let objects = &machine.objects;
    match id {
        NativeId::MediaMetaDataKeys => Some(media::metadata_keys_allocation(
            frame,
            objects,
            machine.profile.arena(),
        )),
        NativeId::RmsRecordIds => Some(rms::record_ids_allocation(
            frame,
            objects,
            machine.profile.arena(),
            services.and_then(rms::session_records),
        )),
        NativeId::RmsStoreListeners => Some(rms::store_listeners_allocation(
            frame,
            objects,
            machine.profile.arena(),
        )),
        NativeId::LcduiSnapshotImage => Some(alert::snapshot_image_allocation(
            frame,
            objects,
            machine.profile.arena(),
            machine.midp_id(crate::profile::vm::MidpClass::Image),
        )),
        NativeId::LcduiAlertPlaySound => Some(alert::play_sound_allocation()),
        _ => None,
    }
}
