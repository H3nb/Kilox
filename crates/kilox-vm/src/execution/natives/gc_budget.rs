// SPDX-License-Identifier: GPL-3.0-only
//! Exhaustive pre-flight GC allocation budgets for every `NativeId`.
//!
//! Keeping this `match` exhaustive (no `_ =>` wildcard) guarantees at compile
//! time that every newly added `NativeId` explicitly declares its allocation
//! budget before execution.

use super::NativeId;
use crate::execution::midp_media as media;
use crate::execution::midp_net_rms::rms;
use crate::execution::midp_ui::alert;
use crate::execution::vm::gc::AllocationNeed;
use crate::execution::vm::{
    heap_object, ArrayKind, IntFrame, IntMachine, ObjectBody, SessionServiceHandler, Value,
};

pub(in crate::execution) fn allocation_need(
    id: NativeId,
    machine: &IntMachine,
    frame: &IntFrame,
    services: Option<&dyn SessionServiceHandler>,
) -> Option<AllocationNeed> {
    let objects = &machine.objects;
    match id {
        NativeId::M3gZlibInflate => {
            let expected = match frame.locals.get(3).copied().flatten() {
                Some(Value::Int(length)) => usize::try_from(length).ok(),
                _ => None,
            };
            Some(expected.map_or(AllocationNeed::Object, AllocationNeed::Array))
        }
        NativeId::NokiaCreateImage => match (
            frame.locals.first().copied().flatten(),
            frame.locals.get(1).copied().flatten(),
        ) {
            (Some(Value::Int(width)), Some(Value::Int(height))) if width > 0 && height > 0 => {
                Some(AllocationNeed::Image(
                    (width as usize)
                        .saturating_mul(height as usize)
                        .saturating_mul(4),
                ))
            }
            _ => Some(AllocationNeed::Object),
        },
        NativeId::MascotLoadFigure => {
            let bytes = match frame.locals.first().copied().flatten() {
                Some(Value::Object(id)) => match heap_object(objects, id).map(|obj| &obj.body) {
                    Some(ObjectBody::ByteArray(data)) => {
                        kilox_3d::mascot::Mbac::parse(data).map(|model| {
                            model
                                .decoded_words()
                                .saturating_mul(ArrayKind::Int.element_bytes())
                        })
                    }
                    _ => None,
                },
                _ => None,
            };
            Some(bytes.map_or(AllocationNeed::Object, AllocationNeed::Array))
        }
        NativeId::MascotLoadActionTable => {
            let bytes = match frame.locals.first().copied().flatten() {
                Some(Value::Object(id)) => match heap_object(objects, id).map(|obj| &obj.body) {
                    Some(ObjectBody::ByteArray(data)) => {
                        kilox_3d::mascot::Mtra::parse(data).map(|table| {
                            table
                                .decoded_words()
                                .saturating_mul(ArrayKind::Int.element_bytes())
                        })
                    }
                    _ => None,
                },
                _ => None,
            };
            Some(bytes.map_or(AllocationNeed::Object, AllocationNeed::Array))
        }
        NativeId::MediaToneSetSequence => Some(AllocationNeed::Audio(16_000 * 8 * 2)),
        NativeId::MediaMetaDataKeys => Some(media::metadata_keys_allocation(
            frame,
            objects,
            machine.profile.arena(),
        )),
        NativeId::MediaMetaDataValue => Some(AllocationNeed::String(
            kilox_host::audio::MAX_METADATA_VALUE_BYTES * 2,
        )),
        NativeId::NokiaSoundCreateFreq => {
            let ms = match frame.locals.get(1).copied().flatten() {
                Some(Value::Long(duration)) if duration > 0 => duration.min(4_000) as usize,
                _ => 0,
            };
            let samples = ((ms * 16_000) / 1_000).max(usize::from(ms > 0));
            Some(AllocationNeed::Audio(samples.saturating_mul(2)))
        }
        NativeId::NokiaSoundCreateData => {
            let bytes = match frame.locals.first().copied().flatten() {
                Some(Value::Object(id)) => machine
                    .byte_array(id)
                    .map_or(0, |data| data.len().saturating_mul(4)),
                _ => 0,
            };
            Some(AllocationNeed::Audio(bytes))
        }
        NativeId::RmsRecordIds => Some(rms::record_ids_allocation(
            frame,
            objects,
            machine.profile.arena(),
            services.and_then(SessionServiceHandler::rms_records),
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
            machine.midp_id(crate::execution::vm::MidpClass::Image),
        )),
        NativeId::LcduiAlertPlaySound => Some(alert::play_sound_allocation()),
        NativeId::VfsListRoots | NativeId::VfsList => Some(super::vfs::list_allocation_need(
            id, machine, frame, services,
        )),
        NativeId::VfsOpenCheck
        | NativeId::VfsRename
        | NativeId::VfsSetFileConnection
        | NativeId::VfsPathPart => Some(super::vfs::string_allocation_need()),

        // Pure query / state / host hooks that never allocate guest heap objects or exceptions.
        NativeId::RuntimeFreeMemory
        | NativeId::RuntimeTotalMemory
        | NativeId::DecodeLegacyStep
        | NativeId::EncodeLegacyChar
        | NativeId::MidletCheckPermission
        | NativeId::NokiaDeviceGetUserInactivityTime
        | NativeId::NokiaDeviceResetUserInactivityTime
        | NativeId::NokiaClipboardCopy
        | NativeId::NokiaTouchIsSupported
        | NativeId::LcduiItemNotifyDirty
        | NativeId::LcduiScreenNotifyDirty
        | NativeId::LcduiEffectiveAlertTimeout
        | NativeId::VfsIsSupported => None,

        // Hooks that may throw a guest exception (1 Throwable object) or allocate at most one object.
        NativeId::ByteArrayOutputCapacity
        | NativeId::ByteArrayOutputClosed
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
        | NativeId::ResolveInputStreamEncoding
        | NativeId::ResolveLegacyEncoding
        | NativeId::FloatParse
        | NativeId::M3gBindTarget
        | NativeId::M3gReleaseTarget
        | NativeId::M3gClear
        | NativeId::M3gDrawBatch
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
        | NativeId::MascotDrawFigure
        | NativeId::MediaSetRate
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
        | NativeId::RmsStoreVersion
        | NativeId::VfsValidateStream
        | NativeId::VfsStatLong
        | NativeId::VfsDirectorySize
        | NativeId::VfsCreateFile
        | NativeId::VfsMkdir
        | NativeId::VfsDelete
        | NativeId::VfsTruncate
        | NativeId::VfsSetAttr
        | NativeId::VfsReadAt
        | NativeId::VfsWriteAt
        | NativeId::VfsSync => Some(AllocationNeed::Object),
    }
}
