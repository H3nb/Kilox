// SPDX-License-Identifier: GPL-3.0-only

use crate::execution::vm::MidpClass;
use crate::execution::vm::{
    parameter_local_slots, ClassEnvironment, ClassId, Instruction, MethodDeclaration,
    MethodProgram, Op, ReturnType, ValueType,
};

use super::vfs;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum NativeId {
    RuntimeFreeMemory,
    RuntimeTotalMemory,
    ByteArrayOutputCapacity,
    ByteArrayOutputClosed,
    NokiaCreateImage,
    NokiaSetArgbColor,
    NokiaGetAlphaComponent,
    NokiaDrawImage,
    NokiaDrawTriangle,
    NokiaFillPolygon,
    NokiaDrawIntPixels,
    NokiaDrawShortPixels,
    NokiaGetIntPixels,
    NokiaGetShortPixels,
    NokiaDeviceSetLights,
    NokiaDeviceStartVibra,
    NokiaDeviceStopVibra,
    NokiaDeviceFlashLights,
    NokiaDeviceGetUserInactivityTime,
    NokiaDeviceResetUserInactivityTime,
    NokiaClipboardCopy,
    NokiaTouchIsSupported,
    ResolveInputStreamEncoding,
    ResolveLegacyEncoding,
    DecodeLegacyStep,
    EncodeLegacyChar,
    MidletCheckPermission,
    FloatParse,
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
}

impl NativeId {
    pub(in crate::execution) fn resolve(
        owner: &[u8],
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<Self> {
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
            (b"java/io/InputStreamReader", b"encodingCode", b"(Ljava/lang/String;)I") => {
                Some(Self::ResolveInputStreamEncoding)
            }
            (b"java/io/InputStreamReader", b"decodeStep", b"(III)J") => {
                Some(Self::DecodeLegacyStep)
            }
            (b"java/io/ByteArrayOutputStream", b"boundedCapacity", b"(IJ)I") => {
                Some(Self::ByteArrayOutputCapacity)
            }
            (b"java/io/ByteArrayOutputStream", b"closedWrite", b"()V") => {
                Some(Self::ByteArrayOutputClosed)
            }
            (b"java/io/OutputStreamWriter", b"legacyEncoding", b"(Ljava/lang/String;)I") => {
                Some(Self::ResolveLegacyEncoding)
            }
            (b"java/io/OutputStreamWriter", b"encodeLegacyChar", b"(IC)I") => {
                Some(Self::EncodeLegacyChar)
            }
            (b"java/lang/Runtime", b"freeMemory", b"()J") => Some(Self::RuntimeFreeMemory),
            (b"java/lang/Runtime", b"totalMemory", b"()J") => Some(Self::RuntimeTotalMemory),
            (
                b"com/nokia/mid/ui/DirectUtils",
                b"nativeCreateImage",
                b"(III)Ljavax/microedition/lcdui/Image;",
            ) => Some(Self::NokiaCreateImage),
            (DIRECT_IMPL, b"nativeSetARGBColor", b"(Ljavax/microedition/lcdui/Graphics;I)V") => {
                Some(Self::NokiaSetArgbColor)
            }
            (
                DIRECT_IMPL,
                b"nativeGetAlphaComponent",
                b"(Ljavax/microedition/lcdui/Graphics;)I",
            ) => Some(Self::NokiaGetAlphaComponent),
            (
                DIRECT_IMPL,
                b"nativeDrawImage",
                b"(Ljavax/microedition/lcdui/Graphics;Ljavax/microedition/lcdui/Image;IIII)V",
            ) => Some(Self::NokiaDrawImage),
            (
                DIRECT_IMPL,
                b"nativeDrawTriangle",
                b"(Ljavax/microedition/lcdui/Graphics;IIIIIIIZ)V",
            ) => Some(Self::NokiaDrawTriangle),
            (
                DIRECT_IMPL,
                b"nativeFillPolygon",
                b"(Ljavax/microedition/lcdui/Graphics;[II[IIII)V",
            ) => Some(Self::NokiaFillPolygon),
            (
                DIRECT_IMPL,
                b"nativeDrawIntPixels",
                b"(Ljavax/microedition/lcdui/Graphics;[IZIIIIIIII)V",
            ) => Some(Self::NokiaDrawIntPixels),
            (
                DIRECT_IMPL,
                b"nativeDrawShortPixels",
                b"(Ljavax/microedition/lcdui/Graphics;[SZIIIIIIII)V",
            ) => Some(Self::NokiaDrawShortPixels),
            (
                DIRECT_IMPL,
                b"nativeGetIntPixels",
                b"(Ljavax/microedition/lcdui/Graphics;[IIIIIIII)V",
            ) => Some(Self::NokiaGetIntPixels),
            (
                DIRECT_IMPL,
                b"nativeGetShortPixels",
                b"(Ljavax/microedition/lcdui/Graphics;[SIIIIIII)V",
            ) => Some(Self::NokiaGetShortPixels),
            (DEVICE_CONTROL, b"setLights", b"(II)V") => Some(Self::NokiaDeviceSetLights),
            (DEVICE_CONTROL, b"startVibra", b"(IJ)V") => Some(Self::NokiaDeviceStartVibra),
            (DEVICE_CONTROL, b"stopVibra", b"()V") => Some(Self::NokiaDeviceStopVibra),
            (DEVICE_CONTROL, b"flashLights", b"(J)V") => Some(Self::NokiaDeviceFlashLights),
            (DEVICE_CONTROL, b"getUserInactivityTime", b"()I") => {
                Some(Self::NokiaDeviceGetUserInactivityTime)
            }
            (DEVICE_CONTROL, b"resetUserInactivityTime", b"()V") => {
                Some(Self::NokiaDeviceResetUserInactivityTime)
            }
            (b"com/nokia/mid/ui/Clipboard", b"copyToClipboard", b"(Ljava/lang/String;)V") => {
                Some(Self::NokiaClipboardCopy)
            }
            (b"com/nokia/mid/ui/NokiaTouchDispatcher", b"nativeIsMultitouchSupported", b"()Z") => {
                Some(Self::NokiaTouchIsSupported)
            }
            (M3G_G3D, b"nativeBindTarget", b"(Ljavax/microedition/lcdui/Graphics;III[BZI[I)V") => {
                Some(Self::M3gBindTarget)
            }
            (M3G_G3D, b"nativeReleaseTarget", b"(Ljavax/microedition/lcdui/Graphics;I[B)V") => {
                Some(Self::M3gReleaseTarget)
            }
            (M3G_G3D, b"nativeClear", b"(IIIIZIZIII[BIIIIII)V") => Some(Self::M3gClear),
            (M3G_G3D, b"nativeDrawBatch", b"([I[F[B[S[B[S[B[B[S[B[S[I[B[B)V") => {
                Some(Self::M3gDrawBatch)
            }
            (b"javax/microedition/m3g/Loader", b"nativeZlibInflate", b"([BIII)[B") => {
                Some(Self::M3gZlibInflate)
            }
            (b"java/lang/Float", b"nativeParseFloat", b"(Ljava/lang/String;)F") => {
                Some(Self::FloatParse)
            }
            (EGL, b"nativeTargetInfo", b"(Ljavax/microedition/lcdui/Graphics;[I)I") => {
                Some(Self::GlesTargetInfo)
            }
            (EGL, b"nativeMaxPixels", b"()I") => Some(Self::GlesMaxPixels),
            (
                EGL,
                b"nativeSameTarget",
                b"(Ljava/lang/Object;Ljavax/microedition/lcdui/Graphics;)Z",
            ) => Some(Self::GlesSameTarget),
            (EGL, b"nativeCanDraw", b"(Ljava/lang/Object;)Z") => Some(Self::GlesCanDraw),
            (EGL, b"nativeCopy", b"(Ljava/lang/Object;Ljava/lang/Object;II)Z") => {
                Some(Self::GlesCopy)
            }
            (GLES, b"nativeClear", b"(Ljava/lang/Object;[F[IIIF)Z") => Some(Self::GlesClear),
            (
                GLES,
                b"nativeDraw",
                b"(Ljava/lang/Object;[F[I[F[FII[F[F[B[SI[[Ljava/lang/Object;)Z",
            ) => Some(Self::GlesDraw),
            (GLES, b"downsample", b"([B[BIII)V") => Some(Self::GlesDownsample),
            (GLES, b"nativeRead", b"(Ljava/lang/Object;IIII[I)Z") => Some(Self::GlesRead),
            (MASCOT, b"targetPixels", b"(Ljavax/microedition/lcdui/Graphics;)I") => {
                Some(Self::MascotTargetPixels)
            }
            (MASCOT_TEXTURE, b"validBitmap", b"([B)Z") => Some(Self::MascotValidBitmap),
            (MASCOT_FIGURE, b"load", b"([B)[I") => Some(Self::MascotLoadFigure),
            (MASCOT_ACTION, b"load", b"([B)[I") => Some(Self::MascotLoadActionTable),
            (
                MASCOT,
                b"drawModel",
                b"(Ljavax/microedition/lcdui/Graphics;[F[I[I[IIILjava/lang/Object;[BZ)Z",
            ) => Some(Self::MascotDrawFigure),
            (MASCOT, b"drawBatch", b"(Ljavax/microedition/lcdui/Graphics;[F[I[I[I[I[I[B[BZ)Z") => {
                Some(Self::MascotDraw)
            }
            (
                b"javax/microedition/media/control/KiloxToneControl",
                b"nativeSetSequence",
                b"(Ljavax/microedition/media/Player;[B)V",
            ) => Some(Self::MediaToneSetSequence),
            (
                b"javax/microedition/media/control/KiloxRateControl"
                | b"javax/microedition/media/control/KiloxTempoControl",
                b"nativeSetRate",
                b"(Ljavax/microedition/media/Player;I)I",
            ) => Some(Self::MediaSetRate),
            (
                b"javax/microedition/media/control/KiloxRateControl"
                | b"javax/microedition/media/control/KiloxTempoControl",
                b"nativeGetRate",
                b"(Ljavax/microedition/media/Player;)I",
            ) => Some(Self::MediaGetRate),
            (
                b"javax/microedition/media/control/KiloxTempoControl",
                b"nativeSetTempo",
                b"(Ljavax/microedition/media/Player;I)I",
            ) => Some(Self::MediaSetTempo),
            (
                b"javax/microedition/media/control/KiloxTempoControl",
                b"nativeGetTempo",
                b"(Ljavax/microedition/media/Player;)I",
            ) => Some(Self::MediaGetTempo),
            (
                b"javax/microedition/media/control/KiloxPitchControl",
                b"nativeSetPitch",
                b"(Ljavax/microedition/media/Player;I)I",
            ) => Some(Self::MediaSetPitch),
            (
                b"javax/microedition/media/control/KiloxPitchControl",
                b"nativeGetPitch",
                b"(Ljavax/microedition/media/Player;)I",
            ) => Some(Self::MediaGetPitch),
            (
                b"javax/microedition/media/control/KiloxMidiControl",
                b"nativeGetProgram",
                b"(Ljavax/microedition/media/Player;I)I",
            ) => Some(Self::MediaMidiGetProgram),
            (
                b"javax/microedition/media/control/KiloxMidiControl",
                b"nativeGetChannelVolume",
                b"(Ljavax/microedition/media/Player;I)I",
            ) => Some(Self::MediaMidiGetChannelVolume),
            (
                b"javax/microedition/media/control/KiloxMidiControl",
                b"nativeSetProgram",
                b"(Ljavax/microedition/media/Player;III)V",
            ) => Some(Self::MediaMidiSetProgram),
            (
                b"javax/microedition/media/control/KiloxMidiControl",
                b"nativeShortMidiEvent",
                b"(Ljavax/microedition/media/Player;III)V",
            ) => Some(Self::MediaMidiShortEvent),
            (
                b"javax/microedition/media/control/KiloxMidiControl",
                b"nativeLongMidiEvent",
                b"(Ljavax/microedition/media/Player;[BII)I",
            ) => Some(Self::MediaMidiLongEvent),
            (
                b"javax/microedition/media/control/KiloxMidiControl",
                b"nativeSetChannelVolume",
                b"(Ljavax/microedition/media/Player;II)V",
            ) => Some(Self::MediaMidiSetChannelVolume),
            (
                b"javax/microedition/media/control/KiloxStopTimeControl",
                b"nativeSetStopTime",
                b"(Ljavax/microedition/media/Player;J)V",
            ) => Some(Self::MediaSetStopTime),
            (
                b"javax/microedition/media/control/KiloxStopTimeControl",
                b"nativeGetStopTime",
                b"(Ljavax/microedition/media/Player;)J",
            ) => Some(Self::MediaGetStopTime),
            (
                b"javax/microedition/media/control/KiloxMetaDataControl",
                b"nativeGetKeys",
                b"(Ljavax/microedition/media/Player;)[Ljava/lang/String;",
            ) => Some(Self::MediaMetaDataKeys),
            (
                b"javax/microedition/media/control/KiloxMetaDataControl",
                b"nativeGetKeyValue",
                b"(Ljavax/microedition/media/Player;Ljava/lang/String;)Ljava/lang/String;",
            ) => Some(Self::MediaMetaDataValue),
            (
                b"com/nokia/mid/sound/Sound" | b"com/siemens/mp/game/Sound",
                b"nativeCreateFreqPlayer",
                b"(IJ)Ljavax/microedition/media/Player;",
            ) => Some(Self::NokiaSoundCreateFreq),
            (
                b"com/nokia/mid/sound/Sound",
                b"nativeCreateDataPlayer",
                b"([BI)Ljavax/microedition/media/Player;",
            ) => Some(Self::NokiaSoundCreateData),
            (
                b"javax/microedition/rms/RecordEnumerationImpl",
                b"recordIds",
                b"(Ljavax/microedition/rms/RecordStore;)[I",
            ) => Some(Self::RmsRecordIds),
            (
                b"javax/microedition/rms/RecordEnumerationImpl",
                b"storeVersion",
                b"(Ljavax/microedition/rms/RecordStore;Z)J",
            ) => Some(Self::RmsStoreVersion),
            (
                b"javax/microedition/rms/RecordStoreEvents",
                b"listeners",
                b"(Ljavax/microedition/rms/RecordStore;)[Ljavax/microedition/rms/RecordListener;",
            ) => Some(Self::RmsStoreListeners),
            (
                b"javax/microedition/lcdui/LcduiBridge",
                b"notifyItemDirty",
                b"(Ljavax/microedition/lcdui/Item;)V",
            ) => Some(Self::LcduiItemNotifyDirty),
            (
                b"javax/microedition/lcdui/LcduiBridge",
                b"notifyScreenDirty",
                b"(Ljavax/microedition/lcdui/Screen;ZZ)V",
            ) => Some(Self::LcduiScreenNotifyDirty),
            (
                b"javax/microedition/lcdui/LcduiBridge",
                b"snapshotImage",
                b"(Ljavax/microedition/lcdui/Image;)Ljavax/microedition/lcdui/Image;",
            ) => Some(Self::LcduiSnapshotImage),
            (
                b"javax/microedition/lcdui/LcduiBridge",
                b"effectiveAlertTimeout",
                b"(Ljavax/microedition/lcdui/Alert;I)I",
            ) => Some(Self::LcduiEffectiveAlertTimeout),
            (
                b"javax/microedition/lcdui/LcduiBridge",
                b"playAlertSound",
                b"(Ljavax/microedition/lcdui/Display;I)Z",
            ) => Some(Self::LcduiAlertPlaySound),
            _ => vfs::resolve(owner, name, descriptor),
        }
    }

    pub(in crate::execution) fn result_in(
        self,
        environment: &ClassEnvironment,
    ) -> Option<ValueType> {
        match self {
            Self::NokiaSetArgbColor
            | Self::ByteArrayOutputClosed
            | Self::NokiaDrawImage
            | Self::NokiaDrawTriangle
            | Self::NokiaFillPolygon
            | Self::NokiaDrawIntPixels
            | Self::NokiaDrawShortPixels
            | Self::NokiaGetIntPixels
            | Self::NokiaGetShortPixels
            | Self::NokiaDeviceSetLights
            | Self::NokiaDeviceStartVibra
            | Self::NokiaDeviceStopVibra
            | Self::NokiaDeviceFlashLights
            | Self::NokiaDeviceResetUserInactivityTime
            | Self::NokiaClipboardCopy
            | Self::M3gBindTarget
            | Self::M3gReleaseTarget
            | Self::M3gClear
            | Self::M3gDrawBatch
            | Self::GlesDownsample
            | Self::MediaToneSetSequence
            | Self::MediaMidiSetProgram
            | Self::MediaMidiShortEvent
            | Self::MediaMidiSetChannelVolume
            | Self::MediaSetStopTime => None,
            Self::RuntimeFreeMemory
            | Self::RuntimeTotalMemory
            | Self::DecodeLegacyStep
            | Self::RmsStoreVersion
            | Self::MediaGetStopTime => Some(ValueType::Long),
            Self::MediaMetaDataKeys => environment
                .reference_array_of(ClassId::String)
                .map(ValueType::Reference),
            Self::MediaMetaDataValue => Some(ValueType::Reference(ClassId::String)),
            Self::NokiaCreateImage => {
                Some(ValueType::Reference(environment.midp_id(MidpClass::Image)))
            }
            Self::NokiaSoundCreateFreq | Self::NokiaSoundCreateData => {
                Some(ValueType::Reference(environment.midp_id(MidpClass::Player)))
            }
            Self::M3gZlibInflate => Some(ValueType::Reference(ClassId::ByteArray)),
            Self::MascotLoadFigure | Self::MascotLoadActionTable | Self::RmsRecordIds => {
                Some(ValueType::Reference(ClassId::IntArray))
            }
            Self::RmsStoreListeners => environment
                .id_for_name(b"[Ljavax/microedition/rms/RecordListener;")
                .map(ValueType::Reference),
            Self::FloatParse => Some(ValueType::Float),
            Self::NokiaGetAlphaComponent
            | Self::NokiaDeviceGetUserInactivityTime
            | Self::NokiaTouchIsSupported
            | Self::ByteArrayOutputCapacity
            | Self::ResolveInputStreamEncoding
            | Self::ResolveLegacyEncoding
            | Self::EncodeLegacyChar
            | Self::MidletCheckPermission
            | Self::GlesTargetInfo
            | Self::GlesMaxPixels
            | Self::GlesSameTarget
            | Self::GlesCanDraw
            | Self::GlesCopy
            | Self::GlesClear
            | Self::GlesDraw
            | Self::GlesRead
            | Self::MascotTargetPixels
            | Self::MascotValidBitmap
            | Self::MascotDraw
            | Self::MascotDrawFigure
            | Self::MediaSetRate
            | Self::MediaGetRate
            | Self::MediaSetTempo
            | Self::MediaGetTempo
            | Self::MediaSetPitch
            | Self::MediaGetPitch
            | Self::MediaMidiGetProgram
            | Self::MediaMidiGetChannelVolume
            | Self::MediaMidiLongEvent
            | Self::LcduiEffectiveAlertTimeout
            | Self::LcduiAlertPlaySound => Some(ValueType::Int),
            Self::LcduiSnapshotImage => {
                Some(ValueType::Reference(environment.midp_id(MidpClass::Image)))
            }
            Self::LcduiItemNotifyDirty
            | Self::LcduiScreenNotifyDirty
            | Self::VfsCreateFile
            | Self::VfsMkdir
            | Self::VfsDelete
            | Self::VfsTruncate
            | Self::VfsSetAttr
            | Self::VfsSync => None,
            Self::VfsIsSupported | Self::VfsReadAt | Self::VfsWriteAt => Some(ValueType::Int),
            Self::VfsValidateStream | Self::VfsStatLong | Self::VfsDirectorySize => {
                Some(ValueType::Long)
            }
            Self::VfsOpenCheck
            | Self::VfsRename
            | Self::VfsSetFileConnection
            | Self::VfsPathPart => Some(ValueType::Reference(ClassId::String)),
            Self::VfsListRoots | Self::VfsList => environment
                .reference_array_of(ClassId::String)
                .map(ValueType::Reference),
        }
    }
}

pub(in crate::execution) fn build_method_program(
    id: NativeId,
    owner: ClassId,
    declaration: &MethodDeclaration,
    parameters: Vec<ValueType>,
    return_type: ReturnType,
    is_static: bool,
) -> MethodProgram {
    let return_op = match return_type {
        ReturnType::Void => Op::ReturnVoid,
        ReturnType::Int => Op::ReturnInt,
        ReturnType::Long => Op::ReturnLong,
        ReturnType::Float => Op::ReturnFloat,
        ReturnType::Double => Op::ReturnDouble,
        ReturnType::Reference(_) => Op::ReturnReference,
    };
    let max_stack = match return_type {
        ReturnType::Void => 0,
        ReturnType::Long | ReturnType::Double => 2,
        _ => 1,
    };
    let max_locals = parameter_local_slots(&parameters, !is_static);
    MethodProgram {
        instructions: vec![
            Instruction {
                pc: 0,
                op: Op::NativeCall(id),
            },
            Instruction {
                pc: 1,
                op: return_op,
            },
        ],
        code_len: 2,
        max_stack,
        max_locals,
        parameters,
        return_type,
        owner,
        access_flags: declaration.access_flags,
        is_static,
        constructor: false,
        name: declaration.name.clone(),
        descriptor: declaration.descriptor.clone(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    }
}
