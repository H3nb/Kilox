// SPDX-License-Identifier: GPL-3.0-only
//! Generic native method registry for clean-room Java `classlib/` classes.
//!
//! Pure-Java standard library classes in `classlib/` declare `native` hooks for
//! low-level VM or host operations. All such hooks resolve through this single
//! registry and execute through `Op::NativeCall(NativeId)` instead of adding
//! per-class `Op` or `ClassId` enum variants.

mod gles;
pub(super) mod m3g;
mod mascot;
mod nokia;
mod render_target;

use super::lcdui::LcduiFault;
use super::*;
use std::ops::{Deref, DerefMut};

/// Single unified 3D execution backend owned by `IntMachine` and shared across
/// JSR-184 M3G, JSR-239 OpenGL ES 1.1, and Mascot Capsule v3.
pub(in crate::execution) struct Renderer3dSlot(Box<dyn kilox_host::Renderer3d + Send>);

impl Renderer3dSlot {
    pub(in crate::execution) fn new(renderer: Box<dyn kilox_host::Renderer3d + Send>) -> Self {
        Self(renderer)
    }

    /// Default CPU backend factory; the sole concrete `SoftwareRenderer3d` reference in `kilox-vm`.
    pub(in crate::execution) fn default_software() -> Self {
        Self(Box::new(kilox_3d::SoftwareRenderer3d::new()))
    }
}

impl std::fmt::Debug for Renderer3dSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Renderer3dSlot(..)")
    }
}

impl Deref for Renderer3dSlot {
    type Target = dyn kilox_host::Renderer3d + Send;

    fn deref(&self) -> &Self::Target {
        &*self.0
    }
}

impl DerefMut for Renderer3dSlot {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut *self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NativeId {
    RuntimeFreeMemory,
    RuntimeTotalMemory,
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
    ResolveInputStreamEncoding,
    FloatParse,
    M3gBindTarget,
    M3gReleaseTarget,
    M3gClear,
    M3gSyncTexture,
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
    NokiaSoundCreateFreq,
    NokiaSoundCreateData,
}

impl NativeId {
    pub(super) fn resolve(owner: &[u8], name: &[u8], descriptor: &[u8]) -> Option<Self> {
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
            (M3G_G3D, b"nativeBindTarget", b"(Ljavax/microedition/lcdui/Graphics;III[BZI[I)V") => {
                Some(Self::M3gBindTarget)
            }
            (M3G_G3D, b"nativeReleaseTarget", b"(Ljavax/microedition/lcdui/Graphics;I[B)V") => {
                Some(Self::M3gReleaseTarget)
            }
            (M3G_G3D, b"nativeClear", b"(IIIIZIZIII[BIIIIII)V") => Some(Self::M3gClear),
            (M3G_G3D, b"nativeSyncTexture", b"(IIIII[BZ)V") => Some(Self::M3gSyncTexture),
            (M3G_G3D, b"nativeDrawBatch", b"([I[F[B[S[B[S[B[B[S[B[S[I)V") => {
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
            (MASCOT, b"drawModel", b"(Ljavax/microedition/lcdui/Graphics;[F[I[I[III[B[BZ)Z") => {
                Some(Self::MascotDrawFigure)
            }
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
                b"com/nokia/mid/sound/Sound",
                b"nativeCreateFreqPlayer",
                b"(IJ)Ljavax/microedition/media/Player;",
            ) => Some(Self::NokiaSoundCreateFreq),
            (
                b"com/nokia/mid/sound/Sound",
                b"nativeCreateDataPlayer",
                b"([BI)Ljavax/microedition/media/Player;",
            ) => Some(Self::NokiaSoundCreateData),
            _ => None,
        }
    }

    pub(super) fn result(self) -> Option<ValueType> {
        match self {
            Self::NokiaSetArgbColor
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
            | Self::M3gBindTarget
            | Self::M3gReleaseTarget
            | Self::M3gClear
            | Self::M3gSyncTexture
            | Self::M3gDrawBatch
            | Self::GlesDownsample
            | Self::MediaToneSetSequence
            | Self::MediaMidiSetProgram
            | Self::MediaMidiShortEvent
            | Self::MediaMidiSetChannelVolume => None,
            Self::RuntimeFreeMemory | Self::RuntimeTotalMemory => Some(ValueType::Long),
            Self::NokiaCreateImage => Some(ValueType::Reference(ClassId::Image)),
            Self::NokiaSoundCreateFreq | Self::NokiaSoundCreateData => {
                Some(ValueType::Reference(ClassId::Player))
            }
            Self::M3gZlibInflate => Some(ValueType::Reference(ClassId::ByteArray)),
            Self::MascotLoadFigure | Self::MascotLoadActionTable => {
                Some(ValueType::Reference(ClassId::IntArray))
            }
            Self::FloatParse => Some(ValueType::Float),
            Self::NokiaGetAlphaComponent
            | Self::ResolveInputStreamEncoding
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
            | Self::MediaMidiLongEvent => Some(ValueType::Int),
        }
    }
}

pub(super) fn inline_static_target(
    id: NativeId,
    name: &[u8],
    descriptor: &[u8],
    environment: &ClassEnvironment,
    methods: &mut Vec<Option<MethodProgram>>,
    pc: usize,
) -> Result<usize, PrepareError> {
    if let Some(existing) = methods.iter().position(|method| {
        method.as_ref().is_some_and(|m| {
            m.instructions
                .first()
                .is_some_and(|i| i.op == Op::NativeCall(id))
        })
    }) {
        return Ok(existing);
    }
    let (parameters, return_type) = parse_reference_descriptor_in(descriptor, environment)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidMethodReference))?;
    let decl = MethodDeclaration {
        name: name.to_vec(),
        descriptor: descriptor.to_vec(),
        access_flags: 0x0009,
        program_method: None,
    };
    methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let method_id = methods.len();
    methods.push(Some(build_method_program(
        id,
        ClassId::Midlet,
        &decl,
        parameters,
        return_type,
        true,
    )));
    Ok(method_id)
}

pub(super) fn build_method_program(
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

pub(super) fn invoke(
    id: NativeId,
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, LcduiFault> {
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
        NativeId::RuntimeTotalMemory => Ok(Some(Value::Long(total_memory_bytes(machine)))),
        NativeId::RuntimeFreeMemory => Ok(Some(Value::Long(free_memory_bytes(machine)))),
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
        NativeId::NokiaDeviceSetLights => invoke_nokia_set_lights(machine, frame_index),
        NativeId::NokiaDeviceStartVibra => {
            let locals = &machine.frames[frame_index].locals;
            let Some(Value::Int(freq)) = locals.first().copied().flatten() else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            let Some(Value::Long(duration)) = locals.get(1).copied().flatten() else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            if !(0..=100).contains(&freq) || duration < 0 {
                return Err(LcduiFault::Guest(ClassId::IllegalArgumentException));
            }
            Ok(None)
        }
        NativeId::NokiaDeviceStopVibra => Ok(None),
        NativeId::NokiaDeviceFlashLights => {
            let locals = &machine.frames[frame_index].locals;
            let Some(Value::Long(duration)) = locals.first().copied().flatten() else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            if duration < 0 {
                return Err(LcduiFault::Guest(ClassId::IllegalArgumentException));
            }
            Ok(None)
        }
        NativeId::ResolveInputStreamEncoding => {
            let enc = machine.frames[frame_index]
                .locals
                .first()
                .copied()
                .flatten()
                .unwrap_or(Value::Null);
            if enc == Value::Null {
                return Err(LcduiFault::Guest(ClassId::NullPointerException));
            }
            let text = machine.string_value(enc).map_err(|error| match error {
                strings::StringFault::Guest(class) => LcduiFault::Guest(class),
                strings::StringFault::Host(reason) => LcduiFault::Host(reason),
            })?;
            Ok(Some(Value::Int(input_stream_reader::encoding_code(
                text.as_units(),
            ))))
        }
        NativeId::FloatParse => {
            let input = machine.frames[frame_index].locals[0].unwrap_or(Value::Null);
            let text = machine.string_value(input).map_err(|error| match error {
                strings::StringFault::Guest(class) => LcduiFault::Guest(class),
                strings::StringFault::Host(reason) => LcduiFault::Host(reason),
            })?;
            let bits = double_text::parse_float(text.as_units())?
                .ok_or(LcduiFault::Guest(ClassId::NumberFormatException))?;
            Ok(Some(Value::Float(bits)))
        }
        NativeId::M3gBindTarget => m3g::bind_target(machine, frame_index),
        NativeId::M3gReleaseTarget => m3g::release_target(machine, frame_index),
        NativeId::M3gClear => m3g::clear(machine, frame_index),
        NativeId::M3gSyncTexture => m3g::sync_texture(machine, frame_index),
        NativeId::M3gDrawBatch => m3g::draw_batch(machine, frame_index),
        NativeId::M3gZlibInflate => m3g::zlib_inflate(machine, frame_index),
        NativeId::MediaToneSetSequence => invoke_tone_set_sequence(machine, frame_index),
        NativeId::MediaSetRate => invoke_media_set_rate(machine, frame_index, services),
        NativeId::MediaGetRate => {
            invoke_media_get_i32(machine, frame_index, |m, p| m.media_get_rate(p))
        }
        NativeId::MediaSetTempo => invoke_media_set_tempo(machine, frame_index, services),
        NativeId::MediaGetTempo => {
            invoke_media_get_i32(machine, frame_index, |m, p| m.media_get_tempo(p))
        }
        NativeId::MediaSetPitch => invoke_media_set_pitch(machine, frame_index),
        NativeId::MediaGetPitch => {
            invoke_media_get_i32(machine, frame_index, |m, p| m.media_get_pitch(p))
        }
        NativeId::MediaMidiGetProgram => {
            invoke_media_midi_ch_get(machine, frame_index, |m, p, ch| {
                m.media_midi_get_program(p, ch)
            })
        }
        NativeId::MediaMidiGetChannelVolume => {
            invoke_media_midi_ch_get(machine, frame_index, |m, p, ch| {
                m.media_midi_get_channel_volume(p, ch)
            })
        }
        NativeId::MediaMidiSetProgram => invoke_media_midi_set_program(machine, frame_index),
        NativeId::MediaMidiShortEvent => invoke_media_midi_short_event(machine, frame_index),
        NativeId::MediaMidiLongEvent => invoke_media_midi_long_event(machine, frame_index),
        NativeId::MediaMidiSetChannelVolume => {
            invoke_media_midi_set_channel_volume(machine, frame_index)
        }
        NativeId::NokiaSoundCreateFreq => invoke_nokia_sound_freq(machine, frame_index),
        NativeId::NokiaSoundCreateData => invoke_nokia_sound_data(machine, frame_index),
    }
}

fn local_player_id(machine: &IntMachine, frame_index: usize) -> Result<ObjectId, LcduiFault> {
    match machine.frames[frame_index]
        .locals
        .first()
        .copied()
        .flatten()
    {
        Some(Value::Object(id)) => Ok(id),
        _ => Err(LcduiFault::Guest(ClassId::IllegalStateException)),
    }
}

fn local_native_int(
    machine: &IntMachine,
    frame_index: usize,
    slot: usize,
) -> Result<i32, LcduiFault> {
    match machine.frames[frame_index]
        .locals
        .get(slot)
        .copied()
        .flatten()
    {
        Some(Value::Int(v)) => Ok(v),
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}

fn invoke_media_get_i32(
    machine: &IntMachine,
    frame_index: usize,
    f: impl FnOnce(&IntMachine, ObjectId) -> Result<i32, strings::StringFault>,
) -> Result<Option<Value>, LcduiFault> {
    let player_id = local_player_id(machine, frame_index)?;
    let value = f(machine, player_id).map_err(map_media_fault)?;
    Ok(Some(Value::Int(value)))
}

fn invoke_media_set_rate(
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, LcduiFault> {
    let player_id = local_player_id(machine, frame_index)?;
    let millirate = local_native_int(machine, frame_index, 1)?;
    let now = services.map(SessionServiceHandler::now_nanos);
    let actual = machine
        .media_set_rate(player_id, millirate, now)
        .map_err(map_media_fault)?;
    Ok(Some(Value::Int(actual)))
}

fn invoke_media_set_tempo(
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, LcduiFault> {
    let player_id = local_player_id(machine, frame_index)?;
    let millitempo = local_native_int(machine, frame_index, 1)?;
    let now = services.map(SessionServiceHandler::now_nanos);
    let actual = machine
        .media_set_tempo(player_id, millitempo, now)
        .map_err(map_media_fault)?;
    Ok(Some(Value::Int(actual)))
}

fn invoke_media_set_pitch(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, LcduiFault> {
    let player_id = local_player_id(machine, frame_index)?;
    let pitch = local_native_int(machine, frame_index, 1)?;
    let actual = machine
        .media_set_pitch(player_id, pitch)
        .map_err(map_media_fault)?;
    Ok(Some(Value::Int(actual)))
}

fn invoke_media_midi_ch_get(
    machine: &IntMachine,
    frame_index: usize,
    f: impl FnOnce(&IntMachine, ObjectId, i32) -> Result<i32, strings::StringFault>,
) -> Result<Option<Value>, LcduiFault> {
    let player_id = local_player_id(machine, frame_index)?;
    let channel = local_native_int(machine, frame_index, 1)?;
    let value = f(machine, player_id, channel).map_err(map_media_fault)?;
    Ok(Some(Value::Int(value)))
}

fn invoke_media_midi_set_program(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, LcduiFault> {
    let player_id = local_player_id(machine, frame_index)?;
    let channel = local_native_int(machine, frame_index, 1)?;
    let bank = local_native_int(machine, frame_index, 2)?;
    let program = local_native_int(machine, frame_index, 3)?;
    machine
        .media_midi_set_program(player_id, channel, bank, program)
        .map_err(map_media_fault)?;
    Ok(None)
}

fn invoke_media_midi_short_event(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, LcduiFault> {
    let player_id = local_player_id(machine, frame_index)?;
    let status = local_native_int(machine, frame_index, 1)?;
    let data1 = local_native_int(machine, frame_index, 2)?;
    let data2 = local_native_int(machine, frame_index, 3)?;
    machine
        .media_midi_short_event(player_id, status, data1, data2)
        .map_err(map_media_fault)?;
    Ok(None)
}

fn invoke_media_midi_long_event(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, LcduiFault> {
    let player_id = local_player_id(machine, frame_index)?;
    let Some(Value::Object(arr_id)) = machine.frames[frame_index].locals.get(1).copied().flatten()
    else {
        return Err(LcduiFault::Guest(ClassId::IllegalArgumentException));
    };
    let offset = local_native_int(machine, frame_index, 2)?;
    let length = local_native_int(machine, frame_index, 3)?;
    let raw = machine
        .byte_array(arr_id)
        .ok_or(ExecutionError::InvalidHeapState)?;
    let Ok(start) = usize::try_from(offset) else {
        return Err(LcduiFault::Guest(ClassId::IllegalArgumentException));
    };
    let Ok(len) = usize::try_from(length) else {
        return Err(LcduiFault::Guest(ClassId::IllegalArgumentException));
    };
    let Some(slice) = start.checked_add(len).and_then(|end| raw.get(start..end)) else {
        return Err(LcduiFault::Guest(ClassId::IllegalArgumentException));
    };
    let bytes: Vec<u8> = slice.iter().map(|&b| b as u8).collect();
    let consumed = machine
        .media_midi_long_event(player_id, &bytes)
        .map_err(map_media_fault)?;
    Ok(Some(Value::Int(consumed)))
}

fn invoke_media_midi_set_channel_volume(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, LcduiFault> {
    let player_id = local_player_id(machine, frame_index)?;
    let channel = local_native_int(machine, frame_index, 1)?;
    let volume = local_native_int(machine, frame_index, 2)?;
    machine
        .media_midi_set_channel_volume(player_id, channel, volume)
        .map_err(map_media_fault)?;
    Ok(None)
}

fn map_media_fault(fault: strings::StringFault) -> LcduiFault {
    match fault {
        strings::StringFault::Guest(class) => LcduiFault::Guest(class),
        strings::StringFault::Host(reason) => LcduiFault::Host(reason),
    }
}

fn invoke_tone_set_sequence(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, LcduiFault> {
    let locals = &machine.frames[frame_index].locals;
    let Some(Value::Object(player_id)) = locals.first().copied().flatten() else {
        return Err(LcduiFault::Guest(ClassId::IllegalStateException));
    };
    let Some(Value::Object(seq_id)) = locals.get(1).copied().flatten() else {
        return Err(LcduiFault::Guest(ClassId::IllegalArgumentException));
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
) -> Result<Option<Value>, LcduiFault> {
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
) -> Result<Option<Value>, LcduiFault> {
    let locals = &machine.frames[frame_index].locals;
    let Some(Value::Object(data_id)) = locals.first().copied().flatten() else {
        return Err(LcduiFault::Guest(ClassId::NullPointerException));
    };
    let Some(Value::Int(format_type)) = locals.get(1).copied().flatten() else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    let bytes: Vec<u8> = machine
        .byte_array(data_id)
        .ok_or(ExecutionError::InvalidHeapState)?
        .iter()
        .map(|&b| b as u8)
        .collect();
    let player = machine
        .create_nokia_data_player(&bytes, format_type)
        .map_err(map_media_fault)?;
    Ok(Some(player))
}

fn invoke_nokia_set_lights(
    machine: &mut IntMachine,
    frame_index: usize,
) -> Result<Option<Value>, LcduiFault> {
    let locals = &machine.frames[frame_index].locals;
    let Some(Value::Int(light)) = locals.first().copied().flatten() else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    let Some(Value::Int(level)) = locals.get(1).copied().flatten() else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    if light != 0 || !(0..=100).contains(&level) {
        return Err(LcduiFault::Guest(ClassId::IllegalArgumentException));
    }
    if let Some(slot) = device_backlight_slot(&machine.program) {
        if let Some(target) = machine.static_fields.get_mut(slot) {
            *target = Value::Int(level + 1);
        }
    }
    Ok(None)
}

const DEVICE_CONTROL_CLASS: &[u8] = b"com/nokia/mid/ui/DeviceControl";
const DEVICE_BACKLIGHT_FIELD: &[u8] = b"backlightLevelPlusOne";

fn is_device_backlight_field(program: &IntProgram, field: &FieldProgram) -> bool {
    field.is_static
        && field.name == DEVICE_BACKLIGHT_FIELD
        && program.class_environment.id_for_name(DEVICE_CONTROL_CLASS) == Some(field.owner)
}

fn device_backlight_slot(program: &IntProgram) -> Option<usize> {
    program
        .fields
        .iter()
        .find(|field| is_device_backlight_field(program, field))
        .map(|field| field.slot)
}

pub(super) fn uses_device_lights(program: &IntProgram) -> bool {
    device_backlight_slot(program).is_some()
}

pub(super) fn valid_device_lights_static(
    program: &IntProgram,
    field: &FieldProgram,
    value: Value,
) -> bool {
    !is_device_backlight_field(program, field)
        || matches!(value, Value::Int(encoded) if (0..=101).contains(&encoded))
}

pub(super) fn device_backlight_level(program: &IntProgram, statics: &[Value]) -> Option<u8> {
    let slot = device_backlight_slot(program)?;
    match statics.get(slot)? {
        Value::Int(encoded) if (1..=101).contains(encoded) => Some((*encoded - 1) as u8),
        _ => None,
    }
}

fn total_memory_bytes(machine: &IntMachine) -> i64 {
    machine
        .heap_limits
        .array_bytes
        .max(machine.heap_limits.image_bytes)
        .min(i64::MAX as usize) as i64
}

fn free_memory_bytes(machine: &IntMachine) -> i64 {
    let total = total_memory_bytes(machine);
    let mut used: i64 = 0;
    for object in &machine.objects {
        let array_bytes = object.array_bytes().unwrap_or(0) as i64;
        let field_bytes = object
            .instance_fields()
            .map_or(0, |fields| (fields.len() * 8) as i64);
        let image_bytes = match &object.body {
            ObjectBody::Image(img) => (img.surface().pixels().len() * 4) as i64,
            _ => 0,
        };
        used = used
            .saturating_add(32)
            .saturating_add(array_bytes)
            .saturating_add(field_bytes)
            .saturating_add(image_bytes);
    }
    (total - used).max(0)
}
