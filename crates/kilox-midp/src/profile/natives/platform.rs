// SPDX-License-Identifier: MPL-2.0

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
            let permission = machine.frame_local(frame_index, 1).unwrap_or(Value::Null);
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
            let arg = machine.frame_local(frame_index, 0);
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
    let Some(Value::Object(player_id)) = machine.frame_local(frame_index, 0) else {
        return Err(NativeFault::Guest(ClassId::IllegalStateException));
    };
    let Some(Value::Object(seq_id)) = machine.frame_local(frame_index, 1) else {
        return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
    };
    let raw = machine
        .byte_array(seq_id)
        .ok_or(ExecutionError::InvalidHeapState)?;
    if raw.len() > 64 * 1024 {
        return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
    }
    let mut sequence = Vec::new();
    sequence
        .try_reserve_exact(raw.len())
        .map_err(|_| ExecutionError::AllocationFailed)?;
    sequence.extend_from_slice(raw);
    machine
        .set_tone_sequence(player_id, &sequence)
        .map_err(map_media_fault)?;
    Ok(None)
}

fn invoke_nokia_sound_freq(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, NativeFault> {
    let Some(Value::Int(freq)) = machine.frame_local(frame_index, 0) else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    let Some(Value::Long(duration)) = machine.frame_local(frame_index, 1) else {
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
    let Some(Value::Object(data_id)) = machine.frame_local(frame_index, 0) else {
        return Err(NativeFault::Guest(ClassId::NullPointerException));
    };
    let Some(Value::Int(format_type)) = machine.frame_local(frame_index, 1) else {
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
    stack: &kilox_vm::execution::ThreadStack,
    frame: &kilox_vm::execution::IntFrame,
    services: Option<&dyn SessionServiceHandler>,
) -> Option<crate::profile::vm::gc::AllocationNeed> {
    let objects = &machine.objects;
    match id {
        NativeId::MediaMetaDataKeys => Some(media::metadata_keys_allocation(
            stack,
            frame,
            objects,
            machine.profile.arena(),
        )),
        NativeId::RmsRecordIds => Some(rms::record_ids_allocation(
            stack,
            frame,
            objects,
            machine.profile.arena(),
            services.and_then(rms::session_records),
        )),
        NativeId::RmsStoreListeners => Some(rms::store_listeners_allocation(
            stack,
            frame,
            objects,
            machine.profile.arena(),
        )),
        NativeId::LcduiSnapshotImage => Some(alert::snapshot_image_allocation(
            stack,
            frame,
            objects,
            machine.profile.arena(),
            machine.midp_id(crate::profile::vm::MidpClass::Image),
        )),
        NativeId::LcduiAlertPlaySound => Some(alert::play_sound_allocation()),
        _ => None,
    }
}
