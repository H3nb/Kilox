// SPDX-License-Identifier: GPL-3.0-only
//! Pre-flight allocation policy for the MIDP native registry.

use super::{mascot, platform, socket, vfs, NativeId};
use crate::profile::vm::{gc::AllocationNeed, IntFrame, IntMachine, SessionServiceHandler, Value};

pub(super) fn allocation_need(
    id: NativeId,
    machine: &IntMachine,
    frame: &IntFrame,
    services: Option<&dyn SessionServiceHandler>,
) -> Option<AllocationNeed> {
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
        NativeId::LcduiAlertPlaySound
        | NativeId::LcduiSnapshotImage
        | NativeId::MediaMetaDataKeys
        | NativeId::RmsRecordIds
        | NativeId::RmsStoreListeners
        | NativeId::MascotLoadFigure
        | NativeId::MascotLoadActionTable
        | NativeId::VfsListRoots
        | NativeId::VfsList
        | NativeId::VfsOpenCheck
        | NativeId::VfsRename
        | NativeId::VfsSetFileConnection
        | NativeId::VfsPathPart
        | NativeId::HttpOutputWriteByte
        | NativeId::HttpOutputWriteBytes
        | NativeId::HttpOutputFlush
        | NativeId::HttpOutputClose
        | NativeId::SocketGetAddress
        | NativeId::SocketGetLocalAddress => delegated_need(id, machine, frame, services),
        NativeId::MediaToneSetSequence => Some(AllocationNeed::Audio(16_000 * 8 * 2)),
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
        NativeId::MidletCheckPermission
        | NativeId::NokiaDeviceGetUserInactivityTime
        | NativeId::NokiaDeviceResetUserInactivityTime
        | NativeId::NokiaClipboardCopy
        | NativeId::NokiaTouchIsSupported
        | NativeId::LcduiItemNotifyDirty
        | NativeId::LcduiScreenNotifyDirty
        | NativeId::LcduiEffectiveAlertTimeout
        | NativeId::VfsIsSupported => None,
        NativeId::NokiaSetArgbColor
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
        | NativeId::VfsSync
        | NativeId::SocketOpen
        | NativeId::SocketRead
        | NativeId::SocketWrite
        | NativeId::SocketFlush
        | NativeId::SocketAvailable
        | NativeId::SocketShutdownInput
        | NativeId::SocketShutdownOutput
        | NativeId::SocketClose
        | NativeId::SocketSetOption
        | NativeId::SocketGetOption
        | NativeId::SocketGetPort
        | NativeId::SocketGetLocalPort => Some(AllocationNeed::Object),
    }
}

fn delegated_need(
    id: NativeId,
    machine: &IntMachine,
    frame: &IntFrame,
    services: Option<&dyn SessionServiceHandler>,
) -> Option<AllocationNeed> {
    match id {
        NativeId::VfsListRoots | NativeId::VfsList => {
            Some(vfs::list_allocation_need(id, machine, frame, services))
        }
        NativeId::VfsOpenCheck
        | NativeId::VfsRename
        | NativeId::VfsSetFileConnection
        | NativeId::VfsPathPart => Some(vfs::string_allocation_need()),
        NativeId::HttpOutputWriteByte
        | NativeId::HttpOutputWriteBytes
        | NativeId::HttpOutputFlush
        | NativeId::HttpOutputClose => {
            crate::profile::midp_net_rms::http_connection::output::native_allocation_need(
                id, machine, frame,
            )
        }
        NativeId::SocketGetAddress | NativeId::SocketGetLocalAddress => {
            Some(socket::address_allocation_need())
        }
        _ => mascot::allocation_need(id, machine, frame)
            .or_else(|| platform::allocation_need(id, machine, frame, services)),
    }
}
