// SPDX-License-Identifier: GPL-3.0-only

use kilox_vm::execution::natives::NativeId as VmNativeId;
use kilox_vm::execution::profile_native::ProfileNativeId;

macro_rules! native_ids {
    ($($name:ident),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u16)]
        pub(crate) enum NativeId {
            $($name),+
        }

        impl NativeId {
            pub(super) fn from_index(index: ProfileNativeId) -> Option<Self> {
                const ALL: &[NativeId] = &[$(NativeId::$name),+];
                ALL.get(usize::from(index.0)).copied()
            }
        }
    };
}

native_ids! {
    NokiaCreateImage,
    NokiaCreateImageFromBytes,
    NokiaDirectUtilsGetFont,
    NokiaSetArgbColor,
    NokiaGetAlphaComponent,
    NokiaDrawImage,
    NokiaDrawTriangle,
    NokiaDrawPolygon,
    NokiaFillPolygon,
    NokiaDrawIntPixels,
    NokiaDrawShortPixels,
    NokiaDrawBytePixels,
    NokiaGetIntPixels,
    NokiaGetShortPixels,
    NokiaGetBytePixels,
    NokiaDeviceSetLights,
    NokiaDeviceStartVibra,
    NokiaDeviceStopVibra,
    NokiaDeviceFlashLights,
    NokiaDeviceGetUserInactivityTime,
    NokiaDeviceResetUserInactivityTime,
    NokiaClipboardCopy,
    NokiaTouchIsSupported,
    NokiaTouchScheduleGestureTimer,
    NokiaLcduiIsDisplayActive,
    NokiaLcduiIsForegroundAvailable,
    NokiaOrientationGetDisplay,
    NokiaOrientationSetApp,
    NokiaFrameAnimatorNowMillis,
    NokiaFrameAnimatorScheduleTick,
    NokiaOverlaySetActive,
    NokiaOverlayRequestRepaint,
    NokiaOverlayIsParentShown,
    NokiaOverlayGetParentViewport,
    NokiaOverlayGetScreenSize,
    NokiaTactileIsSupported,
    NokiaTactileDirectFeedback,
    MidletCheckPermission,
    M3gBindTarget,
    M3gReleaseTarget,
    M3gClear,
    M3gDrawBatch,
    M3gZlibInflate,
    GlesTargetInfo,
    GlesMaxPixels,
    GlesSameTarget,
    GlesCanDraw,
    GlesCopy,
    GlesClear,
    GlesDraw,
    GlesRead,
    GlesDownsample,
    MascotTargetPixels,
    MascotValidBitmap,
    MascotDraw,
    MascotLoadFigure,
    MascotLoadActionTable,
    MascotDrawFigure,
    MediaToneSetSequence,
    MediaSetRate,
    MediaGetRate,
    MediaSetTempo,
    MediaGetTempo,
    MediaSetPitch,
    MediaGetPitch,
    MediaMidiGetProgram,
    MediaMidiGetChannelVolume,
    MediaMidiSetProgram,
    MediaMidiShortEvent,
    MediaMidiLongEvent,
    MediaMidiSetChannelVolume,
    MediaSetStopTime,
    MediaGetStopTime,
    MediaMetaDataKeys,
    MediaMetaDataValue,
    NokiaSoundCreateFreq,
    NokiaSoundCreateData,
    RmsRecordIds,
    RmsStoreVersion,
    RmsStoreListeners,
    LcduiItemNotifyDirty,
    LcduiScreenNotifyDirty,
    LcduiSnapshotImage,
    LcduiEffectiveAlertTimeout,
    LcduiAlertPlaySound,
    VfsIsSupported,
    VfsListRoots,
    VfsOpenCheck,
    VfsValidateStream,
    VfsStatLong,
    VfsDirectorySize,
    VfsList,
    VfsCreateFile,
    VfsMkdir,
    VfsDelete,
    VfsRename,
    VfsTruncate,
    VfsSetAttr,
    VfsSetFileConnection,
    VfsPathPart,
    VfsReadAt,
    VfsWriteAt,
    VfsSync,
    HttpOutputWriteByte,
    HttpOutputWriteBytes,
    HttpOutputFlush,
    HttpOutputClose,
    SocketOpen,
    SocketPollOpen,
    SocketRead,
    SocketWrite,
    SocketFlush,
    SocketAvailable,
    SocketShutdownInput,
    SocketShutdownOutput,
    SocketClose,
    SocketSetOption,
    SocketGetOption,
    SocketGetAddress,
    SocketGetPort,
    SocketGetLocalAddress,
    SocketGetLocalPort,
    SocketGetSecurityInfo,
    HttpsCheckOpen,
    HttpsPerform,
    HttpsStart,
    HttpsPoll,
    HttpsCancel,
}

impl NativeId {
    pub(super) fn index(self) -> ProfileNativeId {
        ProfileNativeId(self as u16)
    }

    pub(crate) fn in_vm(self) -> VmNativeId {
        VmNativeId::Profile(self.index())
    }
}
