// SPDX-License-Identifier: GPL-3.0-only

use super::NativeId;
use crate::profile::vm::{ClassEnvironment, ClassId, ValueType};

pub(super) fn resolve(owner: &[u8], name: &[u8], descriptor: &[u8]) -> Option<NativeId> {
    const DIRECT_IMPL: &[u8] = b"com/nokia/mid/ui/DirectGraphicsImpl";
    const DEVICE_CONTROL: &[u8] = b"com/nokia/mid/ui/DeviceControl";
    const M3G_G3D: &[u8] = b"javax/microedition/m3g/Graphics3D";
    const EGL: &[u8] = b"javax/microedition/khronos/egl/KiloxEGL";
    const GLES: &[u8] = b"javax/microedition/khronos/opengles/KiloxGL";
    const MASCOT: &[u8] = b"com/mascotcapsule/micro3d/v3/Graphics3D";
    const MASCOT_TEXTURE: &[u8] = b"com/mascotcapsule/micro3d/v3/Texture";
    const MASCOT_FIGURE: &[u8] = b"com/mascotcapsule/micro3d/v3/Figure";
    const MASCOT_ACTION: &[u8] = b"com/mascotcapsule/micro3d/v3/ActionTable";
    match (owner, name, descriptor) {
        (
            b"com/nokia/mid/ui/DirectUtils",
            b"nativeCreateImage",
            b"(III)Ljavax/microedition/lcdui/Image;",
        ) => Some(NativeId::NokiaCreateImage),
        (
            b"com/nokia/mid/ui/DirectUtils",
            b"nativeCreateImageFromBytes",
            b"([BII)Ljavax/microedition/lcdui/Image;",
        ) => Some(NativeId::NokiaCreateImageFromBytes),
        (
            b"com/nokia/mid/ui/DirectUtils",
            b"nativeGetFont",
            b"(III)Ljavax/microedition/lcdui/Font;",
        ) => Some(NativeId::NokiaDirectUtilsGetFont),
        (DIRECT_IMPL, b"nativeSetARGBColor", b"(Ljavax/microedition/lcdui/Graphics;I)V") => {
            Some(NativeId::NokiaSetArgbColor)
        }
        (DIRECT_IMPL, b"nativeGetAlphaComponent", b"(Ljavax/microedition/lcdui/Graphics;)I") => {
            Some(NativeId::NokiaGetAlphaComponent)
        }
        (
            DIRECT_IMPL,
            b"nativeDrawImage",
            b"(Ljavax/microedition/lcdui/Graphics;Ljavax/microedition/lcdui/Image;IIII)V",
        ) => Some(NativeId::NokiaDrawImage),
        (DIRECT_IMPL, b"nativeDrawTriangle", b"(Ljavax/microedition/lcdui/Graphics;IIIIIIIZ)V") => {
            Some(NativeId::NokiaDrawTriangle)
        }
        (DIRECT_IMPL, b"nativeDrawPolygon", b"(Ljavax/microedition/lcdui/Graphics;[II[IIII)V") => {
            Some(NativeId::NokiaDrawPolygon)
        }
        (DIRECT_IMPL, b"nativeFillPolygon", b"(Ljavax/microedition/lcdui/Graphics;[II[IIII)V") => {
            Some(NativeId::NokiaFillPolygon)
        }
        (
            DIRECT_IMPL,
            b"nativeDrawIntPixels",
            b"(Ljavax/microedition/lcdui/Graphics;[IZIIIIIIII)V",
        ) => Some(NativeId::NokiaDrawIntPixels),
        (
            DIRECT_IMPL,
            b"nativeDrawShortPixels",
            b"(Ljavax/microedition/lcdui/Graphics;[SZIIIIIIII)V",
        ) => Some(NativeId::NokiaDrawShortPixels),
        (
            DIRECT_IMPL,
            b"nativeDrawBytePixels",
            b"(Ljavax/microedition/lcdui/Graphics;[B[BIIIIIIII)V",
        ) => Some(NativeId::NokiaDrawBytePixels),
        (
            DIRECT_IMPL,
            b"nativeGetIntPixels",
            b"(Ljavax/microedition/lcdui/Graphics;[IIIIIIII)V",
        ) => Some(NativeId::NokiaGetIntPixels),
        (
            DIRECT_IMPL,
            b"nativeGetShortPixels",
            b"(Ljavax/microedition/lcdui/Graphics;[SIIIIIII)V",
        ) => Some(NativeId::NokiaGetShortPixels),
        (
            DIRECT_IMPL,
            b"nativeGetBytePixels",
            b"(Ljavax/microedition/lcdui/Graphics;[B[BIIIIIII)V",
        ) => Some(NativeId::NokiaGetBytePixels),
        (DEVICE_CONTROL, b"setLights", b"(II)V") => Some(NativeId::NokiaDeviceSetLights),
        (DEVICE_CONTROL, b"startVibra", b"(IJ)V") => Some(NativeId::NokiaDeviceStartVibra),
        (DEVICE_CONTROL, b"stopVibra", b"()V") => Some(NativeId::NokiaDeviceStopVibra),
        (DEVICE_CONTROL, b"flashLights", b"(J)V") => Some(NativeId::NokiaDeviceFlashLights),
        (DEVICE_CONTROL, b"getUserInactivityTime", b"()I") => {
            Some(NativeId::NokiaDeviceGetUserInactivityTime)
        }
        (DEVICE_CONTROL, b"resetUserInactivityTime", b"()V") => {
            Some(NativeId::NokiaDeviceResetUserInactivityTime)
        }
        (b"com/nokia/mid/ui/Clipboard", b"copyToClipboard", b"(Ljava/lang/String;)V") => {
            Some(NativeId::NokiaClipboardCopy)
        }
        (b"com/nokia/mid/ui/NokiaTouchDispatcher", b"nativeIsMultitouchSupported", b"()Z") => {
            Some(NativeId::NokiaTouchIsSupported)
        }
        (b"com/nokia/mid/ui/NokiaTouchDispatcher", b"nativeScheduleGestureTimer", b"(J)V") => {
            Some(NativeId::NokiaTouchScheduleGestureTimer)
        }
        (
            b"com/nokia/mid/ui/lcdui/LCDUIUtils",
            b"nativeIsDisplayActive",
            b"(Ljavax/microedition/lcdui/Display;)Z",
        ) => Some(NativeId::NokiaLcduiIsDisplayActive),
        (
            b"com/nokia/mid/ui/lcdui/LCDUIUtils",
            b"nativeIsForegroundAvailable",
            b"(Ljavax/microedition/lcdui/Display;)Z",
        ) => Some(NativeId::NokiaLcduiIsForegroundAvailable),
        (b"com/nokia/mid/ui/orientation/Orientation", b"nativeGetDisplayOrientation", b"()I") => {
            Some(NativeId::NokiaOrientationGetDisplay)
        }
        (b"com/nokia/mid/ui/orientation/Orientation", b"nativeSetAppOrientation", b"(I)V") => {
            Some(NativeId::NokiaOrientationSetApp)
        }
        (b"com/nokia/mid/ui/frameanimator/FrameAnimator", b"nativeNowMillis", b"()J") => {
            Some(NativeId::NokiaFrameAnimatorNowMillis)
        }
        (b"com/nokia/mid/ui/frameanimator/FrameAnimator", b"nativeScheduleTick", b"(J)V") => {
            Some(NativeId::NokiaFrameAnimatorScheduleTick)
        }
        (b"com/nokia/mid/ui/CanvasItemRegistry", b"nativeSetOverlayActive", b"(Z)V") => {
            Some(NativeId::NokiaOverlaySetActive)
        }
        (
            b"com/nokia/mid/ui/CanvasItemRegistry",
            b"nativeRequestRepaint",
            b"(Ljava/lang/Object;)V",
        ) => Some(NativeId::NokiaOverlayRequestRepaint),
        (
            b"com/nokia/mid/ui/CanvasItemRegistry",
            b"nativeIsParentShown",
            b"(Ljava/lang/Object;)Z",
        ) => Some(NativeId::NokiaOverlayIsParentShown),
        (
            b"com/nokia/mid/ui/CanvasItemRegistry",
            b"nativeGetParentViewport",
            b"(Ljava/lang/Object;[I)V",
        ) => Some(NativeId::NokiaOverlayGetParentViewport),
        (b"com/nokia/mid/ui/CanvasItemRegistry", b"nativeGetScreenSize", b"()I") => {
            Some(NativeId::NokiaOverlayGetScreenSize)
        }
        (b"com/nokia/mid/ui/TactileFeedback", b"nativeIsTouchFeedbackSupported", b"()Z") => {
            Some(NativeId::NokiaTactileIsSupported)
        }
        (b"com/nokia/mid/ui/TactileFeedback", b"nativeDirectFeedback", b"(I)V") => {
            Some(NativeId::NokiaTactileDirectFeedback)
        }
        (M3G_G3D, b"nativeBindTarget", b"(Ljavax/microedition/lcdui/Graphics;III[BZI[I)V") => {
            Some(NativeId::M3gBindTarget)
        }
        (M3G_G3D, b"nativeReleaseTarget", b"(Ljavax/microedition/lcdui/Graphics;I[B)V") => {
            Some(NativeId::M3gReleaseTarget)
        }
        (M3G_G3D, b"nativeClear", b"(IIIIZIZIII[BIIIIII)V") => Some(NativeId::M3gClear),
        (M3G_G3D, b"nativeDrawBatch", b"([I[F[B[S[B[S[B[B[S[B[S[I[B[B)V") => {
            Some(NativeId::M3gDrawBatch)
        }
        (b"javax/microedition/m3g/Loader", b"nativeZlibInflate", b"([BIII)[B") => {
            Some(NativeId::M3gZlibInflate)
        }
        (EGL, b"nativeTargetInfo", b"(Ljavax/microedition/lcdui/Graphics;[I)I") => {
            Some(NativeId::GlesTargetInfo)
        }
        (EGL, b"nativeMaxPixels", b"()I") => Some(NativeId::GlesMaxPixels),
        (EGL, b"nativeSameTarget", b"(Ljava/lang/Object;Ljavax/microedition/lcdui/Graphics;)Z") => {
            Some(NativeId::GlesSameTarget)
        }
        (EGL, b"nativeCanDraw", b"(Ljava/lang/Object;)Z") => Some(NativeId::GlesCanDraw),
        (EGL, b"nativeCopy", b"(Ljava/lang/Object;Ljava/lang/Object;II)Z") => {
            Some(NativeId::GlesCopy)
        }
        (GLES, b"nativeClear", b"(Ljava/lang/Object;[F[IIIF)Z") => Some(NativeId::GlesClear),
        (GLES, b"nativeDraw", b"(Ljava/lang/Object;[F[I[F[FII[F[F[B[SI[[Ljava/lang/Object;)Z") => {
            Some(NativeId::GlesDraw)
        }
        (GLES, b"downsample", b"([B[BIII)V") => Some(NativeId::GlesDownsample),
        (GLES, b"nativeRead", b"(Ljava/lang/Object;IIII[I)Z") => Some(NativeId::GlesRead),
        (MASCOT, b"targetPixels", b"(Ljavax/microedition/lcdui/Graphics;)I") => {
            Some(NativeId::MascotTargetPixels)
        }
        (MASCOT_TEXTURE, b"validBitmap", b"([B)Z") => Some(NativeId::MascotValidBitmap),
        (MASCOT_FIGURE, b"load", b"([B)[I") => Some(NativeId::MascotLoadFigure),
        (MASCOT_ACTION, b"load", b"([B)[I") => Some(NativeId::MascotLoadActionTable),
        (
            MASCOT,
            b"drawModel",
            b"(Ljavax/microedition/lcdui/Graphics;[F[I[I[IIILjava/lang/Object;[BZ)Z",
        ) => Some(NativeId::MascotDrawFigure),
        (MASCOT, b"drawBatch", b"(Ljavax/microedition/lcdui/Graphics;[F[I[I[I[I[I[B[BZ)Z") => {
            Some(NativeId::MascotDraw)
        }
        (
            b"javax/microedition/media/control/KiloxToneControl",
            b"nativeSetSequence",
            b"(Ljavax/microedition/media/Player;[B)V",
        ) => Some(NativeId::MediaToneSetSequence),
        (
            b"javax/microedition/media/control/KiloxRateControl"
            | b"javax/microedition/media/control/KiloxTempoControl",
            b"nativeSetRate",
            b"(Ljavax/microedition/media/Player;I)I",
        ) => Some(NativeId::MediaSetRate),
        (
            b"javax/microedition/media/control/KiloxRateControl"
            | b"javax/microedition/media/control/KiloxTempoControl",
            b"nativeGetRate",
            b"(Ljavax/microedition/media/Player;)I",
        ) => Some(NativeId::MediaGetRate),
        (
            b"javax/microedition/media/control/KiloxTempoControl",
            b"nativeSetTempo",
            b"(Ljavax/microedition/media/Player;I)I",
        ) => Some(NativeId::MediaSetTempo),
        (
            b"javax/microedition/media/control/KiloxTempoControl",
            b"nativeGetTempo",
            b"(Ljavax/microedition/media/Player;)I",
        ) => Some(NativeId::MediaGetTempo),
        (
            b"javax/microedition/media/control/KiloxPitchControl",
            b"nativeSetPitch",
            b"(Ljavax/microedition/media/Player;I)I",
        ) => Some(NativeId::MediaSetPitch),
        (
            b"javax/microedition/media/control/KiloxPitchControl",
            b"nativeGetPitch",
            b"(Ljavax/microedition/media/Player;)I",
        ) => Some(NativeId::MediaGetPitch),
        (
            b"javax/microedition/media/control/KiloxMidiControl",
            b"nativeGetProgram",
            b"(Ljavax/microedition/media/Player;I)I",
        ) => Some(NativeId::MediaMidiGetProgram),
        (
            b"javax/microedition/media/control/KiloxMidiControl",
            b"nativeGetChannelVolume",
            b"(Ljavax/microedition/media/Player;I)I",
        ) => Some(NativeId::MediaMidiGetChannelVolume),
        (
            b"javax/microedition/media/control/KiloxMidiControl",
            b"nativeSetProgram",
            b"(Ljavax/microedition/media/Player;III)V",
        ) => Some(NativeId::MediaMidiSetProgram),
        (
            b"javax/microedition/media/control/KiloxMidiControl",
            b"nativeShortMidiEvent",
            b"(Ljavax/microedition/media/Player;III)V",
        ) => Some(NativeId::MediaMidiShortEvent),
        (
            b"javax/microedition/media/control/KiloxMidiControl",
            b"nativeLongMidiEvent",
            b"(Ljavax/microedition/media/Player;[BII)I",
        ) => Some(NativeId::MediaMidiLongEvent),
        (
            b"javax/microedition/media/control/KiloxMidiControl",
            b"nativeSetChannelVolume",
            b"(Ljavax/microedition/media/Player;II)V",
        ) => Some(NativeId::MediaMidiSetChannelVolume),
        (
            b"javax/microedition/media/control/KiloxStopTimeControl",
            b"nativeSetStopTime",
            b"(Ljavax/microedition/media/Player;J)V",
        ) => Some(NativeId::MediaSetStopTime),
        (
            b"javax/microedition/media/control/KiloxStopTimeControl",
            b"nativeGetStopTime",
            b"(Ljavax/microedition/media/Player;)J",
        ) => Some(NativeId::MediaGetStopTime),
        (
            b"javax/microedition/media/control/KiloxMetaDataControl",
            b"nativeGetKeys",
            b"(Ljavax/microedition/media/Player;)[Ljava/lang/String;",
        ) => Some(NativeId::MediaMetaDataKeys),
        (
            b"javax/microedition/media/control/KiloxMetaDataControl",
            b"nativeGetKeyValue",
            b"(Ljavax/microedition/media/Player;Ljava/lang/String;)Ljava/lang/String;",
        ) => Some(NativeId::MediaMetaDataValue),
        (
            b"com/nokia/mid/sound/Sound" | b"com/siemens/mp/game/Sound",
            b"nativeCreateFreqPlayer",
            b"(IJ)Ljavax/microedition/media/Player;",
        ) => Some(NativeId::NokiaSoundCreateFreq),
        (
            b"com/nokia/mid/sound/Sound",
            b"nativeCreateDataPlayer",
            b"([BI)Ljavax/microedition/media/Player;",
        ) => Some(NativeId::NokiaSoundCreateData),
        (
            b"javax/microedition/rms/RecordEnumerationImpl",
            b"recordIds",
            b"(Ljavax/microedition/rms/RecordStore;)[I",
        ) => Some(NativeId::RmsRecordIds),
        (
            b"javax/microedition/rms/RecordEnumerationImpl",
            b"storeVersion",
            b"(Ljavax/microedition/rms/RecordStore;Z)J",
        ) => Some(NativeId::RmsStoreVersion),
        (
            b"javax/microedition/rms/RecordStoreEvents",
            b"listeners",
            b"(Ljavax/microedition/rms/RecordStore;)[Ljavax/microedition/rms/RecordListener;",
        ) => Some(NativeId::RmsStoreListeners),
        (
            b"javax/microedition/lcdui/LcduiBridge",
            b"notifyItemDirty",
            b"(Ljavax/microedition/lcdui/Item;)V",
        ) => Some(NativeId::LcduiItemNotifyDirty),
        (
            b"javax/microedition/lcdui/LcduiBridge",
            b"notifyScreenDirty",
            b"(Ljavax/microedition/lcdui/Screen;ZZ)V",
        ) => Some(NativeId::LcduiScreenNotifyDirty),
        (
            b"javax/microedition/lcdui/LcduiBridge",
            b"snapshotImage",
            b"(Ljavax/microedition/lcdui/Image;)Ljavax/microedition/lcdui/Image;",
        ) => Some(NativeId::LcduiSnapshotImage),
        (
            b"javax/microedition/lcdui/LcduiBridge",
            b"effectiveAlertTimeout",
            b"(Ljavax/microedition/lcdui/Alert;I)I",
        ) => Some(NativeId::LcduiEffectiveAlertTimeout),
        (
            b"javax/microedition/lcdui/LcduiBridge",
            b"playAlertSound",
            b"(Ljavax/microedition/lcdui/Display;I)Z",
        ) => Some(NativeId::LcduiAlertPlaySound),
        _ => super::vfs::resolve(owner, name, descriptor)
            .or_else(|| {
                crate::profile::midp_net_rms::http_connection::output::resolve_native(
                    owner, name, descriptor,
                )
            })
            .or_else(|| super::socket::resolve(owner, name, descriptor))
            .or_else(|| super::https::resolve(owner, name, descriptor)),
    }
}

pub(super) fn result(id: NativeId, environment: &ClassEnvironment) -> Option<ValueType> {
    match id {
        NativeId::NokiaSetArgbColor
        | NativeId::NokiaDrawImage
        | NativeId::NokiaDrawTriangle
        | NativeId::NokiaDrawPolygon
        | NativeId::NokiaFillPolygon
        | NativeId::NokiaDrawIntPixels
        | NativeId::NokiaDrawShortPixels
        | NativeId::NokiaDrawBytePixels
        | NativeId::NokiaGetIntPixels
        | NativeId::NokiaGetShortPixels
        | NativeId::NokiaGetBytePixels
        | NativeId::NokiaDeviceSetLights
        | NativeId::NokiaDeviceStartVibra
        | NativeId::NokiaDeviceStopVibra
        | NativeId::NokiaDeviceFlashLights
        | NativeId::NokiaDeviceResetUserInactivityTime
        | NativeId::NokiaClipboardCopy
        | NativeId::M3gBindTarget
        | NativeId::M3gReleaseTarget
        | NativeId::M3gClear
        | NativeId::M3gDrawBatch
        | NativeId::GlesDownsample
        | NativeId::MediaToneSetSequence
        | NativeId::MediaMidiSetProgram
        | NativeId::MediaMidiShortEvent
        | NativeId::MediaMidiSetChannelVolume
        | NativeId::MediaSetStopTime => None,
        NativeId::RmsStoreVersion
        | NativeId::MediaGetStopTime
        | NativeId::NokiaFrameAnimatorNowMillis => Some(ValueType::Long),
        NativeId::MediaMetaDataKeys => environment
            .reference_array_of(ClassId::String)
            .map(ValueType::Reference),
        NativeId::MediaMetaDataValue => Some(ValueType::Reference(ClassId::String)),
        NativeId::NokiaCreateImage | NativeId::NokiaCreateImageFromBytes => environment
            .id_for_name(b"javax/microedition/lcdui/Image")
            .map(ValueType::Reference),
        NativeId::NokiaDirectUtilsGetFont => environment
            .id_for_name(b"javax/microedition/lcdui/Font")
            .map(ValueType::Reference),
        NativeId::NokiaSoundCreateFreq | NativeId::NokiaSoundCreateData => environment
            .id_for_name(b"javax/microedition/media/Player")
            .map(ValueType::Reference),
        NativeId::M3gZlibInflate => Some(ValueType::Reference(ClassId::ByteArray)),
        NativeId::MascotLoadFigure | NativeId::MascotLoadActionTable | NativeId::RmsRecordIds => {
            Some(ValueType::Reference(ClassId::IntArray))
        }
        NativeId::RmsStoreListeners => environment
            .id_for_name(b"[Ljavax/microedition/rms/RecordListener;")
            .map(ValueType::Reference),
        NativeId::NokiaGetAlphaComponent
        | NativeId::NokiaDeviceGetUserInactivityTime
        | NativeId::NokiaTouchIsSupported
        | NativeId::NokiaLcduiIsDisplayActive
        | NativeId::NokiaLcduiIsForegroundAvailable
        | NativeId::NokiaOrientationGetDisplay
        | NativeId::NokiaOverlayIsParentShown
        | NativeId::NokiaOverlayGetScreenSize
        | NativeId::NokiaTactileIsSupported
        | NativeId::MidletCheckPermission
        | NativeId::GlesTargetInfo
        | NativeId::GlesMaxPixels
        | NativeId::GlesSameTarget
        | NativeId::GlesCanDraw
        | NativeId::GlesCopy
        | NativeId::GlesClear
        | NativeId::GlesDraw
        | NativeId::GlesRead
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
        | NativeId::MediaMidiLongEvent
        | NativeId::LcduiEffectiveAlertTimeout
        | NativeId::LcduiAlertPlaySound => Some(ValueType::Int),
        NativeId::LcduiSnapshotImage => environment
            .id_for_name(b"javax/microedition/lcdui/Image")
            .map(ValueType::Reference),
        NativeId::LcduiItemNotifyDirty
        | NativeId::LcduiScreenNotifyDirty
        | NativeId::NokiaTouchScheduleGestureTimer
        | NativeId::NokiaOrientationSetApp
        | NativeId::NokiaFrameAnimatorScheduleTick
        | NativeId::NokiaOverlaySetActive
        | NativeId::NokiaOverlayRequestRepaint
        | NativeId::NokiaOverlayGetParentViewport
        | NativeId::NokiaTactileDirectFeedback
        | NativeId::VfsCreateFile
        | NativeId::VfsMkdir
        | NativeId::VfsDelete
        | NativeId::VfsTruncate
        | NativeId::VfsSetAttr
        | NativeId::VfsSync => None,
        NativeId::VfsIsSupported | NativeId::VfsReadAt | NativeId::VfsWriteAt => {
            Some(ValueType::Int)
        }
        NativeId::VfsValidateStream | NativeId::VfsStatLong | NativeId::VfsDirectorySize => {
            Some(ValueType::Long)
        }
        NativeId::VfsOpenCheck
        | NativeId::VfsRename
        | NativeId::VfsSetFileConnection
        | NativeId::VfsPathPart => Some(ValueType::Reference(ClassId::String)),
        NativeId::VfsListRoots | NativeId::VfsList => environment
            .reference_array_of(ClassId::String)
            .map(ValueType::Reference),
        NativeId::HttpOutputWriteByte
        | NativeId::HttpOutputWriteBytes
        | NativeId::HttpOutputFlush
        | NativeId::SocketShutdownInput
        | NativeId::SocketShutdownOutput
        | NativeId::SocketClose
        | NativeId::SocketSetOption
        | NativeId::HttpsCheckOpen
        | NativeId::HttpsCancel => None,
        NativeId::HttpsPerform | NativeId::HttpsPoll => {
            Some(ValueType::Reference(ClassId::ByteArray))
        }
        NativeId::SocketOpen | NativeId::HttpsStart => Some(ValueType::Long),
        NativeId::HttpOutputClose
        | NativeId::SocketPollOpen
        | NativeId::SocketRead
        | NativeId::SocketWrite
        | NativeId::SocketFlush
        | NativeId::SocketAvailable
        | NativeId::SocketGetOption
        | NativeId::SocketGetPort
        | NativeId::SocketGetLocalPort => Some(ValueType::Int),
        NativeId::SocketGetAddress
        | NativeId::SocketGetLocalAddress
        | NativeId::SocketGetSecurityInfo => Some(ValueType::Reference(ClassId::String)),
    }
}
