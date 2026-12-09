// SPDX-License-Identifier: GPL-3.0-only
//! MIDP audio Player bindings and guest-owned playback state.

mod controls;
mod events;
mod midi_device;
mod playback_failure;
mod player;
mod stream;
mod tone;

use kilox_host::audio::{
    AudioDecodeError, AudioFormat, DecodedAudio, PcmClip, MAX_DECODED_AUDIO_BYTES,
    MAX_ENCODED_AUDIO_BYTES,
};

use crate::class_library::string::JavaString;
use crate::classfile::{ClassFile, Constant};
use crate::execution::cldc::{
    byte_io::{self, integer},
    strings::StringFault,
};
use crate::execution::midp_ui::form;
use crate::execution::vm::{
    enqueue_bundle_method, error, gc, heap_object, heap_object_mut, parse_reference_descriptor_in,
    ArrayKind, BundleMethodQueue, ClassEnvironment, ClassId, ClassInfo, ExceptionHandlerProgram,
    ExecutionError, HostObjectHandle, Instruction, IntFrame, IntMachine, IntProgram,
    MachineOutcome, MethodDeclaration, MethodProgram, ObjectBody, ObjectId, ObjectRecord, Op,
    PrepareError, PrepareErrorKind, ReturnType, SchedulerMachine, SessionServiceHandler, Step,
    TraceCategory, Value, ValueType,
};
pub(super) use controls::{invoke_control_native, metadata_keys_allocation};
use events::Kind;
pub(super) use events::{Delivery as EventDelivery, Events as PlayerEvents, Kind as EventKind};
pub use midi_device::LiveMidiEvent;
pub(super) use midi_device::MidiDeviceState;
pub(super) use playback_failure::{prepare_stream_cleanup, SourceCleanup};
use player::Phase;
pub(super) use player::{MediaClip, Phase as PlayerPhase, Player};

const MANAGER: ClassId = ClassId::MediaManager;
const INPUT: ClassId = ClassId::InputStream;
const PLAYER: ClassId = ClassId::Player;
const PCM: ClassId = ClassId::PcmPlayer;
const CONTROL: ClassId = ClassId::MediaControl;
const LISTENER: ClassId = ClassId::PlayerListener;
pub(super) const UPDATE: (&[u8], &[u8]) = (
    b"playerUpdate",
    b"(Ljavax/microedition/media/Player;Ljava/lang/String;Ljava/lang/Object;)V",
);
const LISTENER_PARAMETER: &[u8] = b"(Ljavax/microedition/media/PlayerListener;)V";
const VOLUME: ClassId = ClassId::VolumeControl;
const MEDIA_ERROR: ClassId = ClassId::MediaException;
const WAV: &str = "audio/x-wav";
const MIDI: &str = "audio/midi";
const AMR: &str = "audio/amr";
const MP3: &str = "audio/mpeg";
const AAC: &str = "audio/aac";
const TONE_SEQ: &str = "audio/x-tone-seq";
const IMELODY: &str = "audio/imelody";
const SMAF: &str = "application/vnd.smaf";
const MP4_AUDIO: &str = "audio/mp4";
const THREE_GPP_AUDIO: &str = "audio/3gpp";
// The device-only tone sequence is first and the host-gated AAC type is last,
// so discovery can share the list without allocating a second collection.
const CONTENT_TYPES: &[&str] = &[
    TONE_SEQ,
    WAV,
    MIDI,
    AMR,
    MP3,
    IMELODY,
    SMAF,
    MP4_AUDIO,
    THREE_GPP_AUDIO,
    AAC,
];
pub(super) const AUDIO_HEAP_BUDGET: usize = MAX_DECODED_AUDIO_BYTES;
const LOCATOR: &str = "resource";
const DEVICE_LOCATOR: &str = "device";
const TONE_DEVICE_LOCATOR: &str = "device://tone";
const MIDI_DEVICE_LOCATOR: &str = "device://midi";
const KILOX_TONE_CONTROL: &[u8] = b"javax/microedition/media/control/KiloxToneControl";
const KILOX_RATE_CONTROL: &[u8] = b"javax/microedition/media/control/KiloxRateControl";
const KILOX_TEMPO_CONTROL: &[u8] = b"javax/microedition/media/control/KiloxTempoControl";
const KILOX_PITCH_CONTROL: &[u8] = b"javax/microedition/media/control/KiloxPitchControl";
const KILOX_MIDI_CONTROL: &[u8] = b"javax/microedition/media/control/KiloxMidiControl";
const KILOX_STOP_TIME_CONTROL: &[u8] = b"javax/microedition/media/control/KiloxStopTimeControl";
const KILOX_METADATA_CONTROL: &[u8] = b"javax/microedition/media/control/KiloxMetaDataControl";
const KILOX_TIME_BASE: &[u8] = b"javax/microedition/media/KiloxTimeBase";
const KILOX_DATA_SOURCE_HELPER: &[u8] = b"javax/microedition/media/protocol/KiloxDataSourceHelper";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Call {
    CheckStream,
    GrowStreamBuffer,
    Accumulate,
    CheckEnd,
    CreateStream,
    CreateLocator,
    CreateDataSource,
    PlayTone,
    ContentTypes,
    Protocols,
    Realize,
    Prefetch,
    Start,
    Stop,
    Deallocate,
    Close,
    State,
    Seek,
    Position,
    Duration,
    ContentType,
    GetControl,
    GetControls,
    SetLevel,
    GetLevel,
    SetMute,
    IsMuted,
    SetLoops,
    SetTimeBase,
    GetTimeBase,
    AddListener,
    RemoveListener,
}

const FACTORIES: &[Call] = &[
    Call::CreateStream,
    Call::CreateLocator,
    Call::CreateDataSource,
    Call::PlayTone,
    Call::ContentTypes,
    Call::Protocols,
];
const OPERATIONS: &[Call] = &[
    Call::Realize,
    Call::Prefetch,
    Call::Start,
    Call::Stop,
    Call::Deallocate,
    Call::Close,
    Call::State,
    Call::Seek,
    Call::Position,
    Call::Duration,
    Call::ContentType,
    Call::SetLoops,
    Call::SetTimeBase,
    Call::GetTimeBase,
];
const CONTROLS: &[Call] = &[Call::GetControl, Call::GetControls];
const VOLUME_OPS: &[Call] = &[Call::SetLevel, Call::GetLevel, Call::SetMute, Call::IsMuted];

impl Call {
    fn signature(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::CreateStream => (
                b"createPlayer",
                b"(Ljava/io/InputStream;Ljava/lang/String;)Ljavax/microedition/media/Player;",
            ),
            Self::CreateLocator => (
                b"createPlayer",
                b"(Ljava/lang/String;)Ljavax/microedition/media/Player;",
            ),
            Self::CreateDataSource => (
                b"createPlayer",
                b"(Ljavax/microedition/media/protocol/DataSource;)Ljavax/microedition/media/Player;",
            ),
            Self::PlayTone => (b"playTone", b"(III)V"),
            Self::ContentTypes => (
                b"getSupportedContentTypes",
                b"(Ljava/lang/String;)[Ljava/lang/String;",
            ),
            Self::Protocols => (
                b"getSupportedProtocols",
                b"(Ljava/lang/String;)[Ljava/lang/String;",
            ),
            Self::Realize => (b"realize", b"()V"),
            Self::Prefetch => (b"prefetch", b"()V"),
            Self::Start => (b"start", b"()V"),
            Self::Stop => (b"stop", b"()V"),
            Self::Deallocate => (b"deallocate", b"()V"),
            Self::Close => (b"close", b"()V"),
            Self::State => (b"getState", b"()I"),
            Self::Seek => (b"setMediaTime", b"(J)J"),
            Self::Position => (b"getMediaTime", b"()J"),
            Self::Duration => (b"getDuration", b"()J"),
            Self::ContentType => (b"getContentType", b"()Ljava/lang/String;"),
            Self::GetControl => (
                b"getControl",
                b"(Ljava/lang/String;)Ljavax/microedition/media/Control;",
            ),
            Self::GetControls => (b"getControls", b"()[Ljavax/microedition/media/Control;"),
            Self::SetLevel => (b"setLevel", b"(I)I"),
            Self::GetLevel => (b"getLevel", b"()I"),
            Self::SetMute => (b"setMute", b"(Z)V"),
            Self::IsMuted => (b"isMuted", b"()Z"),
            Self::SetLoops => (b"setLoopCount", b"(I)V"),
            Self::SetTimeBase => (b"setTimeBase", b"(Ljavax/microedition/media/TimeBase;)V"),
            Self::GetTimeBase => (b"getTimeBase", b"()Ljavax/microedition/media/TimeBase;"),
            Self::AddListener => (b"addPlayerListener", LISTENER_PARAMETER),
            Self::RemoveListener => (b"removePlayerListener", LISTENER_PARAMETER),
            Self::CheckStream | Self::GrowStreamBuffer | Self::Accumulate | Self::CheckEnd => {
                unreachable!("internal media instruction")
            }
        }
    }

    pub(super) fn operands(self) -> &'static [ValueType] {
        use ValueType::{Int, Long, Reference};
        match self {
            Self::CheckStream => &[Reference(INPUT), Reference(ClassId::String)],
            Self::GrowStreamBuffer => &[Reference(ClassId::ByteArray)],
            Self::Accumulate => &[Int, Int, Int],
            Self::CheckEnd => &[Int],
            Self::CreateStream => &[
                Reference(INPUT),
                Reference(ClassId::String),
                Reference(ClassId::ByteArray),
                Int,
            ],
            Self::PlayTone => &[Int, Int, Int],
            Self::CreateLocator | Self::ContentTypes | Self::Protocols => {
                &[Reference(ClassId::String)]
            }
            Self::CreateDataSource => &[Reference(ClassId::Object)],
            Self::GetControl => &[Reference(PCM), Reference(ClassId::String)],
            Self::Seek => &[Reference(PCM), Long],
            Self::SetLevel | Self::SetMute | Self::SetLoops => &[Reference(PCM), Int],
            Self::SetTimeBase => &[Reference(PCM), Reference(ClassId::Object)],
            Self::AddListener | Self::RemoveListener => &[Reference(PCM), Reference(LISTENER)],
            _ => &[Reference(PCM)],
        }
    }

    pub(super) fn operands_in(self, env: &ClassEnvironment) -> Vec<ValueType> {
        if self == Self::SetTimeBase {
            let tb = env
                .id_for_name(b"javax/microedition/media/TimeBase")
                .unwrap_or(ClassId::Object);
            return vec![ValueType::Reference(PCM), ValueType::Reference(tb)];
        }
        if self == Self::CreateDataSource {
            let ds = env
                .id_for_name(b"javax/microedition/media/protocol/DataSource")
                .unwrap_or(ClassId::Object);
            return vec![ValueType::Reference(ds)];
        }
        self.operands().to_vec()
    }

    pub(super) fn result(self, env: &ClassEnvironment) -> Option<ValueType> {
        use ValueType::{Int, Long, Reference};
        match self {
            Self::CreateStream | Self::CreateLocator | Self::CreateDataSource => {
                Some(Reference(PLAYER))
            }
            Self::GrowStreamBuffer => Some(Reference(ClassId::ByteArray)),
            Self::Close => Some(Reference(INPUT)),
            Self::ContentType => Some(Reference(ClassId::String)),
            Self::GetControl => Some(Reference(CONTROL)),
            Self::GetTimeBase => Some(Reference(
                env.id_for_name(b"javax/microedition/media/TimeBase")
                    .unwrap_or(ClassId::Object),
            )),
            Self::GetControls => env.reference_array_of(CONTROL).map(Reference),
            Self::ContentTypes | Self::Protocols => {
                env.reference_array_of(ClassId::String).map(Reference)
            }
            Self::State | Self::GetLevel | Self::SetLevel | Self::IsMuted | Self::Accumulate => {
                Some(Int)
            }
            Self::Seek | Self::Position | Self::Duration => Some(Long),
            _ => None,
        }
    }
}

pub(super) fn referenced(classes: &[ClassFile<'_>]) -> bool {
    form::references(
        classes,
        &[
            b"javax/microedition/media/Manager",
            b"javax/microedition/media/Player",
            b"javax/microedition/media/PlayerListener",
            b"javax/microedition/media/Control",
            b"javax/microedition/media/MediaException",
            b"javax/microedition/media/Controllable",
            b"javax/microedition/media/control/VolumeControl",
            b"javax/microedition/media/control/ToneControl",
            b"javax/microedition/media/control/RateControl",
            b"javax/microedition/media/control/TempoControl",
            b"javax/microedition/media/control/PitchControl",
            b"javax/microedition/media/control/MIDIControl",
            b"javax/microedition/media/control/StopTimeControl",
            b"javax/microedition/media/control/MetaDataControl",
            b"javax/microedition/media/protocol/DataSource",
            b"javax/microedition/media/protocol/SourceStream",
        ],
    ) || alert_play_sound_referenced(classes)
}

fn alert_play_sound_referenced(classes: &[ClassFile<'_>]) -> bool {
    classes.iter().any(|class| {
        class.constant_pool.iter().any(|constant| match constant {
            Constant::NameAndType {
                name_index,
                descriptor_index,
            } => {
                class.utf8_bytes(*name_index) == Some(b"playSound")
                    && class.utf8_bytes(*descriptor_index)
                        == Some(b"(Ljavax/microedition/lcdui/Display;)Z")
            }
            _ => false,
        })
    })
}

pub(super) fn uses(program: &IntProgram) -> bool {
    program.class_environment.class(PCM).is_some()
}

pub(super) fn listeners_referenced(classes: &[ClassFile<'_>]) -> bool {
    classes.iter().any(|class| {
        class.constant_pool.iter().any(|constant| match constant {
            Constant::NameAndType {
                name_index,
                descriptor_index,
            } => {
                matches!(
                    class.utf8_bytes(*name_index),
                    Some(b"addPlayerListener" | b"removePlayerListener")
                ) && class.utf8_bytes(*descriptor_index) == Some(LISTENER_PARAMETER)
            }
            _ => false,
        })
    })
}

pub(super) fn register(env: &mut ClassEnvironment, listeners: bool) {
    for (id, name, flags, superclass, interfaces, calls) in [
        (
            MANAGER,
            b"javax/microedition/media/Manager".as_slice(),
            0x0011,
            ClassId::Object,
            &[][..],
            FACTORIES,
        ),
        (
            PLAYER,
            b"javax/microedition/media/Player".as_slice(),
            0x0601,
            ClassId::Object,
            &[ClassId::Controllable][..],
            OPERATIONS,
        ),
        (
            LISTENER,
            b"javax/microedition/media/PlayerListener".as_slice(),
            0x0601,
            ClassId::Object,
            &[][..],
            &[][..],
        ),
        (
            MEDIA_ERROR,
            b"javax/microedition/media/MediaException".as_slice(),
            1,
            ClassId::Exception,
            &[][..],
            &[][..],
        ),
        (
            ClassId::Controllable,
            b"javax/microedition/media/Controllable".as_slice(),
            0x0601,
            ClassId::Object,
            &[][..],
            CONTROLS,
        ),
        (
            CONTROL,
            b"javax/microedition/media/Control".as_slice(),
            0x0601,
            ClassId::Object,
            &[][..],
            &[][..],
        ),
        (
            VOLUME,
            b"javax/microedition/media/control/VolumeControl".as_slice(),
            0x0601,
            ClassId::Object,
            &[CONTROL][..],
            VOLUME_OPS,
        ),
        (
            PCM,
            b"kilox/internal/PcmPlayer".as_slice(),
            0x0010,
            ClassId::Object,
            &[PLAYER, VOLUME][..],
            &[][..],
        ),
    ] {
        let is_interface = flags & 0x0200 != 0;
        let methods = calls
            .iter()
            .map(|call| declaration(*call, if id == MANAGER { 9 } else { 0x0401 }))
            .collect();
        env.by_name.insert(name.to_vec(), id);
        env.bootstrap.push(ClassInfo {
            id,
            name: name.to_vec(),
            access_flags: flags,
            superclass: Some(superclass),
            interfaces: interfaces.to_vec(),
            is_interface,
            is_abstract: is_interface,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods,
        });
    }
    env.class_mut(PCM).expect("PCM class").methods.extend(
        OPERATIONS
            .iter()
            .chain(CONTROLS)
            .chain(VOLUME_OPS)
            .map(|&call| declaration(call, 1)),
    );
    env.class_mut(LISTENER)
        .expect("PlayerListener")
        .methods
        .push(MethodDeclaration {
            name: UPDATE.0.to_vec(),
            descriptor: UPDATE.1.to_vec(),
            access_flags: 0x0401,
            program_method: None,
        });
    if listeners {
        for (class, flags) in [(PLAYER, 0x0401), (PCM, 1)] {
            env.class_mut(class).expect("Player").methods.extend(
                [Call::AddListener, Call::RemoveListener]
                    .into_iter()
                    .map(|call| declaration(call, flags)),
            );
        }
    }
}

pub(super) fn uses_listeners(environment: &ClassEnvironment) -> bool {
    environment
        .declared_method(PLAYER, b"addPlayerListener", LISTENER_PARAMETER)
        .is_some()
}

pub(super) fn is_listener_callback(method: &MethodProgram) -> bool {
    (method.name.as_slice(), method.descriptor.as_slice()) == UPDATE
}

fn declaration(call: Call, access_flags: u16) -> MethodDeclaration {
    let (name, descriptor) = call.signature();
    MethodDeclaration {
        name: name.to_vec(),
        descriptor: descriptor.to_vec(),
        access_flags,
        program_method: None,
    }
}

pub(super) fn generated(method: &MethodProgram) -> bool {
    matches!(method.owner, MANAGER | PCM)
}

pub(super) fn enqueue(
    owner: ClassId,
    index: usize,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    let declaration = &queue
        .environment
        .class(owner)
        .expect("media wrapper class")
        .methods[index];
    if let Some(method) = declaration.program_method {
        return Ok(method);
    }
    let name = declaration.name.clone();
    let descriptor = declaration.descriptor.clone();
    let access_flags = declaration.access_flags;
    let call = FACTORIES
        .iter()
        .chain(OPERATIONS)
        .chain(CONTROLS)
        .chain(VOLUME_OPS)
        .chain(&[Call::AddListener, Call::RemoveListener])
        .copied()
        .find(|call| call.signature() == (&name, &descriptor))
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    let (parameters, return_type) =
        parse_reference_descriptor_in(&descriptor, queue.environment)
            .ok_or_else(|| error(pc, PrepareErrorKind::InvalidMethodReference))?;
    let is_static = owner == MANAGER;
    let mut handlers = Vec::new();
    let locals =
        usize::from(!is_static) + parameters.iter().map(|ty| ty.local_slots()).sum::<usize>();
    let (ops, max_locals, max_stack) = match call {
        Call::CreateStream => (stream::factory(queue, pc)?, 5, 5),
        Call::CreateDataSource => {
            let member = queue
                .environment
                .id_for_name(KILOX_DATA_SOURCE_HELPER)
                .and_then(|helper_class| {
                    let index = queue.environment.class(helper_class)?.methods.iter().position(
                        |m| {
                            m.name == b"createPlayer"
                                && m.descriptor
                                    == b"(Ljavax/microedition/media/protocol/DataSource;)Ljavax/microedition/media/Player;"
                        },
                    )?;
                    Some((helper_class, index))
                });
            if let Some((helper_class, member_index)) = member {
                let target = enqueue_bundle_method(helper_class, member_index, queue, pc)?;
                (
                    vec![Op::LoadReference(0), Op::Call(target), Op::ReturnReference],
                    locals,
                    1,
                )
            } else {
                (
                    vec![Op::LoadReference(0), Op::Media(call), Op::ReturnReference],
                    locals,
                    2,
                )
            }
        }
        Call::Close => {
            let close = byte_io::virtual_site(queue, INPUT, b"close", b"()V", pc)?;
            handlers.push(ExceptionHandlerProgram {
                start_pc: 4,
                end_pc: 5,
                handler_index: 6,
                catch_class: Some(ClassId::IoException),
            });
            (
                vec![
                    Op::LoadReference(0),
                    Op::Media(call),
                    Op::Duplicate,
                    Op::NullBranch(true, 6),
                    Op::CallInstance(close),
                    Op::ReturnVoid,
                    Op::Pop,
                    Op::ReturnVoid,
                ],
                locals,
                2,
            )
        }
        _ => {
            let mut ops = Vec::new();
            if !is_static {
                ops.push(Op::LoadReference(0));
            }
            let mut local = usize::from(!is_static);
            for parameter in &parameters {
                ops.push(match parameter {
                    ValueType::Int => Op::LoadInt(local),
                    ValueType::Long => Op::LoadLong(local),
                    ValueType::Reference(_) => Op::LoadReference(local),
                    _ => unreachable!("media parameter"),
                });
                local += parameter.local_slots();
            }
            ops.push(Op::Media(call));
            ops.push(match return_type {
                ReturnType::Int => Op::ReturnInt,
                ReturnType::Long => Op::ReturnLong,
                ReturnType::Reference(_) => Op::ReturnReference,
                ReturnType::Void => Op::ReturnVoid,
                _ => unreachable!("media return"),
            });
            (ops, locals, locals.max(2))
        }
    };
    let method = queue.methods.len();
    queue.methods.push(Some(MethodProgram {
        code_len: ops.len(),
        instructions: ops
            .into_iter()
            .enumerate()
            .map(|(pc, op)| Instruction { pc, op })
            .collect(),
        max_stack,
        max_locals,
        parameters,
        return_type,
        owner,
        access_flags,
        is_static,
        constructor: false,
        name,
        descriptor,
        exception_handlers: handlers,
        native_hook: None,
        switches: Vec::new(),
    }));
    queue
        .environment
        .class_mut(owner)
        .expect("media wrapper class")
        .methods[index]
        .program_method = Some(method);
    Ok(method)
}

enum MediaFormat {
    Encoded(AudioFormat),
    ToneSequence,
}

fn mime_base_units(text: &JavaString) -> &[u16] {
    let units = text.as_units();
    let end = units
        .iter()
        .position(|&u| u == u16::from(b';'))
        .unwrap_or(units.len());
    let mut slice = &units[..end];
    while let Some((&first, rest)) = slice.split_first() {
        if u8::try_from(first).is_ok_and(|b| b.is_ascii_whitespace()) {
            slice = rest;
        } else {
            break;
        }
    }
    while let Some((&last, rest)) = slice.split_last() {
        if u8::try_from(last).is_ok_and(|b| b.is_ascii_whitespace()) {
            slice = rest;
        } else {
            break;
        }
    }
    slice
}

fn units_match_ascii_case(units: &[u16], ascii: &str) -> bool {
    units.len() == ascii.len()
        && units.iter().zip(ascii.bytes()).all(|(&unit, byte)| {
            u8::try_from(unit).is_ok_and(|unit| unit.eq_ignore_ascii_case(&byte))
        })
}

fn midi_type(text: &JavaString) -> bool {
    let base = mime_base_units(text);
    units_match_ascii_case(base, MIDI)
        || units_match_ascii_case(base, "audio/x-midi")
        || units_match_ascii_case(base, "audio/sp-midi")
        || units_match_ascii_case(base, "audio/mid")
        || units_match_ascii_case(base, "audio/x-mid")
}

fn wav_type(text: &JavaString) -> bool {
    let base = mime_base_units(text);
    units_match_ascii_case(base, WAV)
        || units_match_ascii_case(base, "audio/wav")
        || units_match_ascii_case(base, "audio/wave")
        || units_match_ascii_case(base, "audio/x-pn-wav")
        || units_match_ascii_case(base, "audio/vnd.wave")
}

fn amr_type(text: &JavaString) -> bool {
    let base = mime_base_units(text);
    units_match_ascii_case(base, AMR)
        || units_match_ascii_case(base, "audio/amr-nb")
        || units_match_ascii_case(base, "audio/x-amr")
}

fn mp3_type(text: &JavaString) -> bool {
    let base = mime_base_units(text);
    units_match_ascii_case(base, MP3)
        || units_match_ascii_case(base, "audio/mp3")
        || units_match_ascii_case(base, "audio/x-mp3")
        || units_match_ascii_case(base, "audio/x-mpeg")
}

fn tone_seq_type(text: &JavaString) -> bool {
    units_match_ascii_case(mime_base_units(text), TONE_SEQ)
}

fn imelody_type(text: &JavaString) -> bool {
    let base = mime_base_units(text);
    units_match_ascii_case(base, IMELODY)
        || units_match_ascii_case(base, "audio/x-imelody")
        || units_match_ascii_case(base, "text/x-imelody")
}

fn smaf_type(text: &JavaString) -> bool {
    let base = mime_base_units(text);
    units_match_ascii_case(base, "application/x-smaf")
        || units_match_ascii_case(base, SMAF)
        || units_match_ascii_case(base, "audio/mmf")
        || units_match_ascii_case(base, "audio/x-mmf")
        || units_match_ascii_case(base, "audio/smaf")
        || units_match_ascii_case(base, "audio/x-smaf")
}

fn aac_type(text: &JavaString) -> bool {
    let base = mime_base_units(text);
    units_match_ascii_case(base, AAC) || units_match_ascii_case(base, "audio/mp4a-latm")
}

fn iso_audio_container_type(text: &JavaString) -> bool {
    let base = mime_base_units(text);
    units_match_ascii_case(base, MP4_AUDIO)
        || units_match_ascii_case(base, "audio/m4a")
        || units_match_ascii_case(base, "audio/x-m4a")
        || units_match_ascii_case(base, THREE_GPP_AUDIO)
}

const INVALID: StringFault = StringFault::Guest(ClassId::IllegalArgumentException);
const WRONG_STATE: StringFault = StringFault::Guest(ClassId::IllegalStateException);
const UNSUPPORTED: StringFault = StringFault::Guest(MEDIA_ERROR);

fn text_matches(text: &JavaString, ascii: &str) -> bool {
    text.as_units().iter().copied().eq(ascii.encode_utf16())
}

fn get(objects: &[ObjectRecord], id: ObjectId) -> Option<&Player> {
    match &heap_object(objects, id)?.body {
        ObjectBody::Player(state) => Some(state),
        _ => None,
    }
}

pub(super) fn player_deadlines<'a>(
    objects: &'a [ObjectRecord],
    player_objects: &'a [ObjectId],
) -> impl Iterator<Item = u64> + 'a {
    player_objects.iter().filter_map(move |&id| {
        let ObjectBody::Player(player) = &heap_object(objects, id)?.body else {
            return None;
        };
        player.deadline()
    })
}

fn finish_due(
    objects: &mut [ObjectRecord],
    player_objects: &[ObjectId],
    now: u64,
) -> Result<(), ExecutionError> {
    for &id in player_objects {
        if let Some(ObjectRecord {
            body: ObjectBody::Player(player),
            ..
        }) = heap_object_mut(objects, id)
        {
            if player.deadline().is_some_and(|deadline| deadline <= now) {
                player.sync_due(now)?;
            }
        }
    }
    Ok(())
}

pub(super) fn has_playing(objects: &[ObjectRecord], player_objects: &[ObjectId]) -> bool {
    player_objects.iter().any(|&id| {
        heap_object(objects, id)
            .is_some_and(|object| matches!(&object.body, ObjectBody::Player(player) if player.phase == Phase::Started))
    })
}

/// Interleaved PCM and the current playback offset on the session clock.
pub struct PlayingAudio<'a> {
    pub player: HostObjectHandle,
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub samples: &'a [i16],
    pub frame: usize,
    /// Remaining passes, including the current one. -1 means looping indefinitely.
    pub remaining_passes: i32,
    /// Effective output gain, from 0 through 100.
    pub volume: i32,
    /// Effective playback speed in milli-percentage (`100_000` = 1.0x).
    pub speed_milli: u32,
    /// Pitch shift in milli-semitones (`0` = normal, `-12_000..=12_000`).
    pub pitch_milli: i32,
}

/// Active Standard MIDI File (SMF) stream and clock position on the session clock.
pub struct PlayingMidi<'a> {
    pub player: HostObjectHandle,
    pub smf_bytes: &'a [u8],
    pub content_hash: u64,
    pub position_nanos: u64,
    pub duration_nanos: u64,
    /// Remaining passes, including the current one. -1 means looping indefinitely.
    pub remaining_passes: i32,
    /// Effective output gain, from 0 through 100.
    pub volume: i32,
    /// Effective playback speed in milli-percentage (`100_000` = 1.0x).
    pub speed_milli: u32,
    /// Pitch shift in milli-semitones (`0` = normal, `-12_000..=12_000`).
    pub pitch_milli: i32,
    /// Real-time `MIDIControl` messages targeting this SMF synthesizer.
    pub live_events: &'a [LiveMidiEvent],
}

/// Active compressed MPEG audio (MP3/MP2/MP1) stream and clock position on the session clock.
pub struct PlayingMp3<'a> {
    pub player: HostObjectHandle,
    pub mp3_bytes: &'a [u8],
    pub content_hash: u64,
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub position_nanos: u64,
    pub duration_nanos: u64,
    /// Remaining passes, including the current one. -1 means looping indefinitely.
    pub remaining_passes: i32,
    /// Effective output gain, from 0 through 100.
    pub volume: i32,
    /// Effective playback speed in milli-percentage (`100_000` = 1.0x).
    pub speed_milli: u32,
    /// Pitch shift in milli-semitones (`0` = normal, `-12_000..=12_000`).
    pub pitch_milli: i32,
}

/// Active compressed AAC (MP4/M4A/3GPP/ADTS) stream and clock position on the session clock.
pub struct PlayingAac<'a> {
    pub player: HostObjectHandle,
    pub aac_bytes: &'a [u8],
    pub content_hash: u64,
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub is_isobmff: bool,
    pub position_nanos: u64,
    pub duration_nanos: u64,
    /// Remaining passes, including the current one. -1 means looping indefinitely.
    pub remaining_passes: i32,
    /// Effective output gain, from 0 through 100.
    pub volume: i32,
    /// Effective playback speed in milli-percentage (`100_000` = 1.0x).
    pub speed_milli: u32,
    /// Pitch shift in milli-semitones (`0` = normal, `-12_000..=12_000`).
    pub pitch_milli: i32,
}

/// Active real-time MIDIControl / `device://midi` synthesizer event stream.
pub struct PlayingLiveMidi<'a> {
    pub player: HostObjectHandle,
    pub events: &'a [LiveMidiEvent],
    /// Effective output gain, from 0 through 100.
    pub volume: i32,
    /// Pitch shift in milli-semitones (`0` = normal, `-12_000..=12_000`).
    pub pitch_milli: i32,
}

impl PlayingAudio<'_> {
    /// Copies whole frames from the current offset, applying gain and loop count.
    /// Returns the number of interleaved samples copied into `output`.
    pub fn write_interleaved(&self, output: &mut [i16]) -> usize {
        let channels = usize::from(self.channels);
        if channels == 0 || self.samples.is_empty() || !self.samples.len().is_multiple_of(channels)
        {
            return 0;
        }
        let start = self.frame.saturating_mul(channels).min(self.samples.len());
        let whole_samples = output.len() / channels * channels;
        let available = if self.remaining_passes == -1 {
            usize::MAX
        } else if self.remaining_passes > 0 {
            self.samples
                .len()
                .saturating_mul(self.remaining_passes as usize)
                .saturating_sub(start)
        } else {
            0
        };
        let count = whole_samples.min(available);
        let gain = self.volume.clamp(0, 100);
        let samples = self.samples[start..]
            .iter()
            .chain(self.samples.iter().cycle());
        for (slot, &sample) in output[..count].iter_mut().zip(samples) {
            *slot = (i32::from(sample) * gain / 100) as i16;
        }
        count
    }
}

impl SchedulerMachine {
    pub fn playing_audio(&self, now: u64) -> impl Iterator<Item = PlayingAudio<'_>> {
        self.engine.player_objects.iter().filter_map(move |&id| {
            let object = heap_object(&self.engine.objects, id)?;
            let ObjectBody::Player(player) = &object.body else {
                return None;
            };
            let (position, remaining_passes, active) = player.project(now);
            let clip = player
                .clip
                .as_ref()
                .filter(|_| active)
                .and_then(MediaClip::pcm_clip)?;
            Some(PlayingAudio {
                player: self.engine.host_handle(id),
                sample_rate_hz: clip.rate,
                channels: clip.channels,
                samples: &clip.samples,
                frame: clip.frame_at(position),
                remaining_passes,
                volume: if player.muted { 0 } else { player.volume },
                speed_milli: player.effective_speed_milli(),
                pitch_milli: player.pitch_milli,
            })
        })
    }

    pub fn playing_midi(&self, now: u64) -> impl Iterator<Item = PlayingMidi<'_>> {
        self.engine.player_objects.iter().filter_map(move |&id| {
            let object = heap_object(&self.engine.objects, id)?;
            let ObjectBody::Player(player) = &object.body else {
                return None;
            };
            let (position_nanos, remaining_passes, active) = player.project(now);
            let Some(MediaClip::Midi(midi)) = player.clip.as_ref().filter(|_| active) else {
                return None;
            };
            Some(PlayingMidi {
                player: self.engine.host_handle(id),
                smf_bytes: &midi.bytes,
                content_hash: midi.fnv64,
                position_nanos,
                duration_nanos: midi.duration_nanos,
                remaining_passes,
                volume: if player.muted { 0 } else { player.volume },
                speed_milli: player.effective_speed_milli(),
                pitch_milli: player.pitch_milli,
                live_events: player
                    .midi_state
                    .as_deref()
                    .map_or(&[], midi_device::MidiDeviceState::events),
            })
        })
    }

    pub fn playing_mp3(&self, now: u64) -> impl Iterator<Item = PlayingMp3<'_>> {
        self.engine.player_objects.iter().filter_map(move |&id| {
            let object = heap_object(&self.engine.objects, id)?;
            let ObjectBody::Player(player) = &object.body else {
                return None;
            };
            let (position_nanos, remaining_passes, active) = player.project(now);
            let Some(MediaClip::Mp3(mp3)) = player.clip.as_ref().filter(|_| active) else {
                return None;
            };
            Some(PlayingMp3 {
                player: self.engine.host_handle(id),
                mp3_bytes: &mp3.bytes,
                content_hash: mp3.fnv64,
                sample_rate_hz: mp3.sample_rate_hz,
                channels: mp3.channels,
                position_nanos,
                duration_nanos: mp3.duration_nanos,
                remaining_passes,
                volume: if player.muted { 0 } else { player.volume },
                speed_milli: player.effective_speed_milli(),
                pitch_milli: player.pitch_milli,
            })
        })
    }

    pub fn playing_aac(&self, now: u64) -> impl Iterator<Item = PlayingAac<'_>> {
        self.engine.player_objects.iter().filter_map(move |&id| {
            let object = heap_object(&self.engine.objects, id)?;
            let ObjectBody::Player(player) = &object.body else {
                return None;
            };
            let (position_nanos, remaining_passes, active) = player.project(now);
            let Some(MediaClip::Aac(aac)) = player.clip.as_ref().filter(|_| active) else {
                return None;
            };
            Some(PlayingAac {
                player: self.engine.host_handle(id),
                aac_bytes: &aac.bytes,
                content_hash: aac.fnv64,
                sample_rate_hz: aac.sample_rate_hz,
                channels: aac.channels,
                is_isobmff: aac.is_isobmff,
                position_nanos,
                duration_nanos: aac.duration_nanos,
                remaining_passes,
                volume: if player.muted { 0 } else { player.volume },
                speed_milli: player.effective_speed_milli(),
                pitch_milli: player.pitch_milli,
            })
        })
    }

    pub fn playing_live_midi(&self, now: u64) -> impl Iterator<Item = PlayingLiveMidi<'_>> {
        self.engine.player_objects.iter().filter_map(move |&id| {
            let object = heap_object(&self.engine.objects, id)?;
            let ObjectBody::Player(player) = &object.body else {
                return None;
            };
            let (_, _, active) = player.project(now);
            if !active || !player.is_midi_device() {
                return None;
            }
            let midi_state = player.midi_state.as_deref()?;
            Some(PlayingLiveMidi {
                player: self.engine.host_handle(id),
                events: midi_state.events(),
                volume: if player.muted { 0 } else { player.volume },
                pitch_milli: player.pitch_milli,
            })
        })
    }

    /// Reclaims only messages the host synthesizer has processed.
    pub fn acknowledge_midi_delivery(
        &mut self,
        mut delivered: impl FnMut(HostObjectHandle) -> u64,
    ) {
        for &id in &self.engine.player_objects {
            let handle = self.engine.host_handle(id);
            if let Some(ObjectRecord {
                body: ObjectBody::Player(player),
                ..
            }) = heap_object_mut(&mut self.engine.objects, id)
            {
                if let Some(midi) = &mut player.midi_state {
                    midi.acknowledge(delivered(handle));
                }
            }
        }
    }

    pub fn stop_audio(&mut self, now: u64) {
        for &id in &self.engine.player_objects {
            if let Some(ObjectRecord {
                body: ObjectBody::Player(player),
                ..
            }) = heap_object_mut(&mut self.engine.objects, id)
            {
                player.stop(now);
            }
        }
    }
}

fn player_mut(objects: &mut [ObjectRecord], id: ObjectId) -> &mut Player {
    let ObjectBody::Player(player) = &mut heap_object_mut(objects, id).expect("Player record").body
    else {
        unreachable!("Player record")
    };
    player
}

pub(super) fn audio_bytes_for_players(
    objects: &[ObjectRecord],
    player_objects: &[ObjectId],
) -> usize {
    player_objects
        .iter()
        .filter_map(|&id| {
            let ObjectBody::Player(player) = &heap_object(objects, id)?.body else {
                return None;
            };
            Some(player.clip.as_ref()?.audio_bytes())
        })
        .sum()
}

pub(super) fn audio_bytes(objects: &[ObjectRecord]) -> usize {
    objects
        .iter()
        .filter_map(|object| {
            let ObjectBody::Player(player) = &object.body else {
                return None;
            };
            Some(player.clip.as_ref()?.audio_bytes())
        })
        .sum()
}

pub(super) fn allocation_need(
    call: Call,
    frame: &IntFrame,
    services: Option<&dyn SessionServiceHandler>,
    machine: &IntMachine,
) -> gc::AllocationNeed {
    match call {
        Call::GrowStreamBuffer => {
            let bytes = match frame.stack.last() {
                Some(Value::Object(id)) => machine.byte_array(*id).map_or(0, <[i8]>::len),
                _ => 0,
            };
            gc::AllocationNeed::Array(stream::capacity_after_growth(bytes))
        }
        Call::CreateStream => {
            let len = frame.stack.last().copied().map_or(0, integer).max(0) as usize;
            gc::AllocationNeed::Audio(len.saturating_mul(2))
        }
        Call::PlayTone => {
            let duration = frame
                .stack
                .len()
                .checked_sub(2)
                .and_then(|idx| frame.stack.get(idx))
                .copied()
                .map_or(0, integer);
            gc::AllocationNeed::Audio(tone::tone_sample_count(duration).saturating_mul(2))
        }
        Call::CreateLocator => {
            let size = frame
                .stack
                .last()
                .and_then(|value| match machine.parse_locator(*value).ok()? {
                    ParsedLocator::Resource(path) => services?.resource_size(&path),
                    ParsedLocator::ToneDevice => Some(16),
                    ParsedLocator::MidiDevice => Some(0),
                })
                .unwrap_or(0);
            gc::AllocationNeed::Audio(size.saturating_mul(2))
        }
        Call::ContentType => gc::AllocationNeed::String(TONE_SEQ.len() * 2),
        Call::ContentTypes => gc::AllocationNeed::ArrayBatch {
            objects: CONTENT_TYPES.len() + 1,
            bytes: ArrayKind::Reference.element_bytes() * CONTENT_TYPES.len(),
        },
        Call::Protocols => gc::AllocationNeed::ArrayBatch {
            objects: 3,
            bytes: ArrayKind::Reference.element_bytes() * 2,
        },
        Call::GetControls => gc::AllocationNeed::ArrayBatch {
            objects: 8,
            bytes: ArrayKind::Reference.element_bytes() * 7,
        },
        _ => gc::AllocationNeed::Object,
    }
}

enum ParsedLocator {
    Resource(String),
    ToneDevice,
    MidiDevice,
}

fn media_decode_fault(error: AudioDecodeError, invalid: ClassId) -> StringFault {
    match error {
        AudioDecodeError::AllocationFailed => ExecutionError::AllocationFailed.into(),
        _ => StringFault::Guest(invalid),
    }
}

fn decode_audio(
    services: Option<&dyn SessionServiceHandler>,
    bytes: &[u8],
    hint: Option<AudioFormat>,
    invalid: ClassId,
) -> Result<MediaClip, StringFault> {
    let decoder = services
        .and_then(SessionServiceHandler::audio_decoder)
        .ok_or(StringFault::Guest(invalid))?;
    match decoder
        .decode(bytes, hint)
        .map_err(|err| media_decode_fault(err, invalid))?
    {
        DecodedAudio::Wave(clip) => Ok(MediaClip::Wave(clip)),
        DecodedAudio::Amr(clip) => Ok(MediaClip::Amr(clip)),
        DecodedAudio::ToneSequence(clip) => Ok(MediaClip::ToneSequence(clip)),
        DecodedAudio::Midi(clip) => Ok(MediaClip::Midi(clip)),
        DecodedAudio::Mp3(clip) => Ok(MediaClip::Mp3(clip)),
        DecodedAudio::Aac(clip) => Ok(MediaClip::Aac(clip)),
        _ => Err(StringFault::Guest(invalid)),
    }
}

impl IntMachine {
    fn install_clip(
        &mut self,
        clip: MediaClip,
        source: Option<ObjectId>,
    ) -> Result<Value, StringFault> {
        self.install_clip_with_metadata(clip, source, Box::new([]))
    }

    fn install_clip_with_metadata(
        &mut self,
        clip: MediaClip,
        source: Option<ObjectId>,
        metadata: Box<[(Box<str>, Box<str>)]>,
    ) -> Result<Value, StringFault> {
        if self.objects.len() >= self.heap_limits.object_records {
            return Err(ExecutionError::ObjectLimitExceeded.into());
        }
        if audio_bytes_for_players(&self.objects, &self.player_objects)
            .saturating_add(clip.audio_bytes())
            > MAX_DECODED_AUDIO_BYTES
        {
            return Err(UNSUPPORTED);
        }
        self.objects
            .try_reserve(1)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        let id = self.available_object_id()?;
        self.push_non_user_object(ObjectRecord {
            id,
            class: PCM,
            construction_complete: true,
            throwable_trace: None,
            body: ObjectBody::Player(Player::new(clip, source, metadata)),
        });
        self.player_objects.push(id);
        Ok(Value::Object(id))
    }

    fn install_player(
        &mut self,
        bytes: &[u8],
        expected: Option<MediaFormat>,
        source: Option<ObjectId>,
        services: Option<&dyn SessionServiceHandler>,
    ) -> Result<Value, StringFault> {
        let map_error = |error| media_decode_fault(error, MEDIA_ERROR);
        let (clip, metadata) = match expected {
            Some(MediaFormat::ToneSequence) => {
                let mut signed = Vec::new();
                signed
                    .try_reserve_exact(bytes.len())
                    .map_err(|_| ExecutionError::AllocationFailed)?;
                signed.extend(bytes.iter().map(|&byte| byte as i8));
                (
                    MediaClip::ToneSequence(tone::decode_sequence(&signed).map_err(map_error)?),
                    Box::new([]) as Box<[(Box<str>, Box<str>)]>,
                )
            }
            format => {
                let hint = match format {
                    Some(MediaFormat::Encoded(format)) => Some(format),
                    _ => None,
                };
                let clip = decode_audio(services, bytes, hint, MEDIA_ERROR)?;
                let metadata = controls::extract_player_metadata(services, bytes, hint);
                (clip, metadata)
            }
        };
        if services.and_then(SessionServiceHandler::aac_playback_supported) == Some(false)
            && matches!(clip, MediaClip::Aac(_))
        {
            return Err(UNSUPPORTED);
        }
        self.install_clip_with_metadata(clip, source, metadata)
    }

    pub(super) fn play_tone(
        &mut self,
        note: i32,
        duration_ms: i32,
        volume: i32,
        now: u64,
    ) -> Result<(), StringFault> {
        if !(0..=127).contains(&note) || duration_ms <= 0 {
            return Err(INVALID);
        }
        let clamped_volume = volume.clamp(0, 100);
        if clamped_volume == 0 {
            return Ok(());
        }
        let clip = tone::synthesize_midi_note(note, duration_ms)
            .map_err(|reason| media_decode_fault(reason, ClassId::IllegalArgumentException))?;
        let Value::Object(id) = self.install_clip(MediaClip::Wave(clip), None)? else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        let player = player_mut(&mut self.objects, id);
        player.volume = clamped_volume;
        player.start(now);
        Ok(())
    }

    pub(super) fn create_nokia_freq_player(
        &mut self,
        freq_hz: i32,
        duration_ms: i64,
    ) -> Result<Value, StringFault> {
        let clip = tone::synthesize_frequency_tone(freq_hz, duration_ms)
            .map_err(|reason| media_decode_fault(reason, ClassId::IllegalArgumentException))?;
        self.install_clip(MediaClip::Wave(clip), None)
    }

    pub(super) fn create_nokia_data_player(
        &mut self,
        data: ObjectId,
        format_type: i32,
        services: Option<&dyn SessionServiceHandler>,
    ) -> Result<Value, StringFault> {
        let format = match format_type {
            1 => AudioFormat::NokiaOta,
            5 => AudioFormat::Wave,
            _ => return Err(INVALID),
        };
        let bytes = self
            .byte_array(data)
            .ok_or(ExecutionError::InvalidHeapState)?;
        if bytes.len() > MAX_ENCODED_AUDIO_BYTES {
            return Err(INVALID);
        }
        let mut owned = Vec::new();
        owned
            .try_reserve_exact(bytes.len())
            .map_err(|_| ExecutionError::AllocationFailed)?;
        owned.extend(bytes.iter().map(|&byte| byte as u8));
        let clip = decode_audio(
            services,
            &owned,
            Some(format),
            ClassId::IllegalArgumentException,
        )?;
        let metadata = controls::extract_player_metadata(services, &owned, Some(format));
        self.install_clip_with_metadata(clip, None, metadata)
    }

    pub(super) fn set_tone_sequence(
        &mut self,
        player_id: ObjectId,
        sequence: &[i8],
    ) -> Result<(), StringFault> {
        let state = get(&self.objects, player_id).ok_or(ExecutionError::InvalidHeapState)?;
        if !matches!(state.phase, Phase::Unrealized | Phase::Realized) {
            return Err(WRONG_STATE);
        }
        if !state.clip.as_ref().is_some_and(MediaClip::is_tone_sequence) {
            return Err(WRONG_STATE);
        }
        let old_bytes = state.clip.as_ref().map_or(0, MediaClip::audio_bytes);
        let clip = tone::decode_sequence(sequence)
            .map_err(|reason| media_decode_fault(reason, ClassId::IllegalArgumentException))?;
        let next_clip = MediaClip::ToneSequence(clip);
        let total_after = audio_bytes_for_players(&self.objects, &self.player_objects)
            .saturating_sub(old_bytes)
            .saturating_add(next_clip.audio_bytes());
        if total_after > MAX_DECODED_AUDIO_BYTES {
            return Err(INVALID);
        }
        let player = player_mut(&mut self.objects, player_id);
        player.clip = Some(next_clip);
        player.position = 0;
        Ok(())
    }

    fn allocate_companion_instance(
        &mut self,
        class_name: &[u8],
        fields: Vec<Value>,
    ) -> Result<Option<ObjectId>, StringFault> {
        let Some(class_id) = self.program.class_environment.id_for_name(class_name) else {
            return Ok(None);
        };
        let id = self.allocate_object(class_id)?;
        let Some(record) = heap_object_mut(&mut self.objects, id) else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        let ObjectBody::Instance(ref mut slots) = record.body else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        if slots.len() != fields.len() {
            return Err(ExecutionError::InvalidHeapState.into());
        }
        slots.copy_from_slice(&fields);
        record.construction_complete = true;
        self.advance_incomplete_scan_after_complete(id);
        Ok(Some(id))
    }

    fn parse_locator(&self, value: Value) -> Result<ParsedLocator, StringFault> {
        if value == Value::Null {
            return Err(INVALID);
        }
        let locator =
            String::from_utf16(self.string_value(value)?.as_units()).map_err(|_| UNSUPPORTED)?;
        if locator.eq_ignore_ascii_case(TONE_DEVICE_LOCATOR) {
            return Ok(ParsedLocator::ToneDevice);
        }
        if locator.eq_ignore_ascii_case(MIDI_DEVICE_LOCATOR) {
            return Ok(ParsedLocator::MidiDevice);
        }
        let raw_path = locator
            .strip_prefix("resource:/")
            .ok_or(UNSUPPORTED)?
            .trim_start_matches('/');
        if raw_path.is_empty()
            || raw_path.ends_with(".class")
            || raw_path.len() > crate::archive::MAX_NAME_BYTES
        {
            return Err(UNSUPPORTED);
        }
        Ok(ParsedLocator::Resource(raw_path.to_owned()))
    }

    fn query_media(
        &mut self,
        call: Call,
        value: Value,
        aac_supported: Option<bool>,
    ) -> Result<Value, StringFault> {
        let argument = if value == Value::Null {
            None
        } else {
            Some(self.string_value(value)?)
        };
        let aac_discoverable = aac_supported == Some(true);
        let formats = &CONTENT_TYPES[..CONTENT_TYPES.len() - usize::from(!aac_discoverable)];
        let results: &[&str] = match call {
            Call::ContentTypes if argument.is_none() => formats,
            Call::ContentTypes if argument.is_some_and(|arg| text_matches(arg, LOCATOR)) => {
                &formats[1..]
            }
            Call::ContentTypes if argument.is_some_and(|arg| text_matches(arg, DEVICE_LOCATOR)) => {
                &[TONE_SEQ, MIDI]
            }
            Call::Protocols if argument.is_none() => &[LOCATOR, DEVICE_LOCATOR],
            Call::Protocols if argument.is_some_and(midi_type) => &[LOCATOR, DEVICE_LOCATOR],
            Call::Protocols if argument.is_some_and(tone_seq_type) => &[DEVICE_LOCATOR],
            Call::Protocols
                if argument.is_some_and(|arg| {
                    wav_type(arg)
                        || amr_type(arg)
                        || mp3_type(arg)
                        // A media container can still carry supported AMR without AAC.
                        || iso_audio_container_type(arg)
                        || (aac_discoverable && units_match_ascii_case(mime_base_units(arg), AAC))
                        || imelody_type(arg)
                        || smaf_type(arg)
                }) =>
            {
                &[LOCATOR]
            }
            Call::ContentTypes | Call::Protocols => &[],
            _ => unreachable!("capability query"),
        };
        let class = self
            .program
            .class_environment
            .reference_array_of(ClassId::String)
            .expect("String[]");
        let id = self.allocate_array(class, results.len())?;
        for (slot, result) in results.iter().enumerate() {
            let text = self.media_string(result)?;
            let ObjectBody::ReferenceArray(values) = &mut heap_object_mut(&mut self.objects, id)
                .expect("String[]")
                .body
            else {
                unreachable!("reference array");
            };
            values[slot] = text;
        }
        Ok(Value::Object(id))
    }

    fn media_string(&mut self, text: &str) -> Result<ObjectId, StringFault> {
        let java = JavaString::from_modified_utf8(text.as_bytes())?;
        self.allocate_string(java, false)
    }

    fn media_player_call(
        &mut self,
        call: Call,
        receiver: ObjectId,
        argument: Value,
        now: u64,
    ) -> Result<Option<Value>, StringFault> {
        let state = get(&self.objects, receiver).ok_or(ExecutionError::InvalidHeapState)?;
        if state.phase == Phase::Closed {
            return match call {
                Call::State => Ok(Some(Value::Int(Phase::Closed.guest_code()))),
                Call::Close => Ok(Some(Value::Null)),
                _ => Err(WRONG_STATE),
            };
        }
        if state.phase == Phase::Unrealized
            && matches!(
                call,
                Call::Seek | Call::ContentType | Call::GetControl | Call::GetControls
            )
        {
            return Err(WRONG_STATE);
        }
        match call {
            Call::ContentType => {
                let mime = state
                    .clip
                    .as_ref()
                    .expect("realized player clip")
                    .content_type();
                return Ok(Some(Value::Object(self.media_string(mime)?)));
            }
            Call::GetControl => {
                if argument == Value::Null {
                    return Err(INVALID);
                }
                let is_tone = state.clip.as_ref().is_some_and(MediaClip::is_tone_sequence);
                let supports_tempo = state.clip.as_ref().is_some_and(MediaClip::supports_tempo);
                let supports_midi = state
                    .clip
                    .as_ref()
                    .is_some_and(MediaClip::supports_midi_control);
                let has_metadata = !state.metadata.is_empty();
                let name = self.string_value(argument)?;
                let is_volume = text_matches(name, "VolumeControl")
                    || text_matches(name, "javax.microedition.media.control.VolumeControl");
                if is_volume {
                    return Ok(Some(Value::Object(receiver)));
                }
                let target_class: Option<&[u8]> = if is_tone
                    && (text_matches(name, "ToneControl")
                        || text_matches(name, "javax.microedition.media.control.ToneControl"))
                {
                    Some(KILOX_TONE_CONTROL)
                } else if supports_tempo
                    && (text_matches(name, "TempoControl")
                        || text_matches(name, "javax.microedition.media.control.TempoControl"))
                {
                    Some(KILOX_TEMPO_CONTROL)
                } else if text_matches(name, "RateControl")
                    || text_matches(name, "javax.microedition.media.control.RateControl")
                {
                    if supports_tempo
                        && self
                            .program
                            .class_environment
                            .id_for_name(KILOX_TEMPO_CONTROL)
                            .is_some()
                    {
                        Some(KILOX_TEMPO_CONTROL)
                    } else {
                        Some(KILOX_RATE_CONTROL)
                    }
                } else if text_matches(name, "PitchControl")
                    || text_matches(name, "javax.microedition.media.control.PitchControl")
                {
                    Some(KILOX_PITCH_CONTROL)
                } else if supports_midi
                    && (text_matches(name, "MIDIControl")
                        || text_matches(name, "javax.microedition.media.control.MIDIControl"))
                {
                    Some(KILOX_MIDI_CONTROL)
                } else if text_matches(name, "StopTimeControl")
                    || text_matches(name, "javax.microedition.media.control.StopTimeControl")
                {
                    Some(KILOX_STOP_TIME_CONTROL)
                } else if has_metadata
                    && (text_matches(name, "MetaDataControl")
                        || text_matches(name, "javax.microedition.media.control.MetaDataControl"))
                {
                    Some(KILOX_METADATA_CONTROL)
                } else {
                    None
                };
                if let Some(class_name) = target_class {
                    let ctrl = self
                        .allocate_companion_instance(class_name, vec![Value::Object(receiver)])?;
                    return Ok(Some(ctrl.map_or(Value::Null, Value::Object)));
                }
                return Ok(Some(Value::Null));
            }
            Call::GetControls => {
                let is_tone = state.clip.as_ref().is_some_and(MediaClip::is_tone_sequence);
                let supports_tempo = state.clip.as_ref().is_some_and(MediaClip::supports_tempo);
                let supports_midi = state
                    .clip
                    .as_ref()
                    .is_some_and(MediaClip::supports_midi_control);
                let has_metadata = !state.metadata.is_empty();
                let mut extras: [Option<ObjectId>; 6] = [None; 6];
                let mut extra_count = 0usize;
                if is_tone {
                    if let Some(id) = self.allocate_companion_instance(
                        KILOX_TONE_CONTROL,
                        vec![Value::Object(receiver)],
                    )? {
                        extras[extra_count] = Some(id);
                        extra_count += 1;
                    }
                }
                if supports_tempo {
                    if let Some(id) = self.allocate_companion_instance(
                        KILOX_TEMPO_CONTROL,
                        vec![Value::Object(receiver)],
                    )? {
                        extras[extra_count] = Some(id);
                        extra_count += 1;
                    } else if let Some(id) = self.allocate_companion_instance(
                        KILOX_RATE_CONTROL,
                        vec![Value::Object(receiver)],
                    )? {
                        extras[extra_count] = Some(id);
                        extra_count += 1;
                    }
                } else if let Some(id) = self.allocate_companion_instance(
                    KILOX_RATE_CONTROL,
                    vec![Value::Object(receiver)],
                )? {
                    extras[extra_count] = Some(id);
                    extra_count += 1;
                }
                if let Some(id) = self.allocate_companion_instance(
                    KILOX_PITCH_CONTROL,
                    vec![Value::Object(receiver)],
                )? {
                    extras[extra_count] = Some(id);
                    extra_count += 1;
                }
                if supports_midi {
                    if let Some(id) = self.allocate_companion_instance(
                        KILOX_MIDI_CONTROL,
                        vec![Value::Object(receiver)],
                    )? {
                        extras[extra_count] = Some(id);
                        extra_count += 1;
                    }
                }
                if let Some(id) = self.allocate_companion_instance(
                    KILOX_STOP_TIME_CONTROL,
                    vec![Value::Object(receiver)],
                )? {
                    extras[extra_count] = Some(id);
                    extra_count += 1;
                }
                if has_metadata {
                    if let Some(id) = self.allocate_companion_instance(
                        KILOX_METADATA_CONTROL,
                        vec![Value::Object(receiver)],
                    )? {
                        extras[extra_count] = Some(id);
                        extra_count += 1;
                    }
                }
                let class = self
                    .program
                    .class_environment
                    .reference_array_of(CONTROL)
                    .expect("Control[]");
                let count = 1 + extra_count;
                let id = self.allocate_array(class, count)?;
                let ObjectBody::ReferenceArray(values) =
                    &mut heap_object_mut(&mut self.objects, id)
                        .expect("Control[]")
                        .body
                else {
                    unreachable!("reference array");
                };
                values[0] = receiver;
                for (slot, ctrl) in values[1..].iter_mut().zip(extras[..extra_count].iter()) {
                    if let Some(ctrl_id) = ctrl {
                        *slot = *ctrl_id;
                    }
                }
                return Ok(Some(Value::Object(id)));
            }
            Call::GetTimeBase => {
                let tb = self.allocate_companion_instance(KILOX_TIME_BASE, Vec::new())?;
                return Ok(Some(tb.map_or(Value::Null, Value::Object)));
            }
            _ => {}
        }
        let ObjectBody::Player(state) = &mut heap_object_mut(&mut self.objects, receiver)
            .expect("validated Player")
            .body
        else {
            unreachable!("PCM Player record");
        };
        if call != Call::Close && state.deadline().is_some_and(|deadline| deadline <= now) {
            state.sync_due(now)?;
        } else {
            state.sync(now);
        }
        let value = match call {
            Call::Realize => {
                if state.phase == Phase::Unrealized {
                    state.phase = Phase::Realized;
                }
                None
            }
            Call::Prefetch => {
                if matches!(state.phase, Phase::Unrealized | Phase::Realized) {
                    state.phase = Phase::Prefetched;
                }
                None
            }
            Call::Start => {
                if state.phase != Phase::Started {
                    let start_position =
                        if !state.is_midi_device() && state.position == state.duration() {
                            0
                        } else {
                            state.position
                        };
                    let immediate_stop = state
                        .stop_time
                        .is_some_and(|target| start_position >= target);
                    let empty = !immediate_stop && !state.is_midi_device() && state.duration() == 0;
                    state
                        .events
                        .reserve(1 + u128::from(immediate_stop || empty))?;
                    state.start(now);
                    state.events.emit(Kind::Started, start_position);
                    if immediate_stop {
                        state.events.emit(Kind::StoppedAtTime, state.position);
                    } else if empty {
                        state.events.emit(Kind::End, 0);
                    }
                }
                None
            }
            Call::Stop | Call::Deallocate => {
                if state.phase == Phase::Started {
                    state.events.reserve(1)?;
                    state.stop(now);
                    state.events.emit(Kind::Stopped, state.position);
                }
                if call == Call::Deallocate && state.phase == Phase::Prefetched {
                    state.phase = Phase::Realized;
                }
                None
            }
            Call::Close => Some(
                state
                    .close_with_event(Kind::Closed)?
                    .map_or(Value::Null, Value::Object),
            ),
            Call::AddListener => {
                if let Value::Object(listener) = argument {
                    state.events.add(listener)?;
                }
                None
            }
            Call::RemoveListener => {
                if let Value::Object(listener) = argument {
                    state.events.listeners.retain(|id| *id != listener);
                }
                None
            }
            Call::State => Some(Value::Int(state.phase.guest_code())),
            Call::Seek => {
                let Value::Long(micros) = argument else {
                    unreachable!("verified media time");
                };
                Some(Value::Long(state.seek(micros)))
            }
            Call::Position => Some(Value::Long((state.position / 1_000) as i64)),
            Call::Duration => Some(Value::Long(if state.is_midi_device() {
                -1
            } else {
                (state.duration() / 1_000) as i64
            })),
            Call::SetLoops => {
                let loops = integer(argument);
                if state.phase == Phase::Started {
                    return Err(WRONG_STATE);
                }
                if loops == 0 || loops < -1 {
                    return Err(INVALID);
                }
                state.loops = loops;
                state.remaining = loops;
                None
            }
            Call::SetTimeBase => {
                if state.phase == Phase::Started || state.phase == Phase::Unrealized {
                    return Err(WRONG_STATE);
                }
                None
            }
            Call::SetLevel => {
                let volume = integer(argument).clamp(0, 100);
                if state.volume != volume {
                    state.events.reserve(1)?;
                    state.volume = volume;
                    state.events.emit(Kind::Volume, 0);
                }
                Some(Value::Int(state.volume))
            }
            Call::GetLevel => Some(Value::Int(state.volume)),
            Call::SetMute => {
                let muted = integer(argument) & 1 != 0;
                if state.muted != muted {
                    state.events.reserve(1)?;
                    state.muted = muted;
                    state.events.emit(Kind::Volume, 0);
                }
                None
            }
            Call::IsMuted => Some(Value::Int(i32::from(state.muted))),
            _ => unreachable!("instance media operation"),
        };
        Ok(value)
    }

    fn parse_media_mime(&self, value: Value) -> Result<Option<MediaFormat>, StringFault> {
        if value == Value::Null {
            return Ok(None);
        }
        let text = self.string_value(value)?;
        let base = mime_base_units(text);
        if base.is_empty() {
            return Ok(None);
        }
        if wav_type(text) {
            Ok(Some(MediaFormat::Encoded(AudioFormat::Wave)))
        } else if midi_type(text) {
            Ok(Some(MediaFormat::Encoded(AudioFormat::Midi)))
        } else if amr_type(text) {
            Ok(Some(MediaFormat::Encoded(AudioFormat::Amr)))
        } else if mp3_type(text) {
            Ok(Some(MediaFormat::Encoded(AudioFormat::Mp3)))
        // Accept audio tracks from containers labeled with a video MIME type.
        } else if aac_type(text)
            || iso_audio_container_type(text)
            || units_match_ascii_case(base, "video/3gpp")
            || units_match_ascii_case(base, "video/mp4")
        {
            Ok(Some(MediaFormat::Encoded(AudioFormat::AacOrContainer)))
        } else if tone_seq_type(text) {
            Ok(Some(MediaFormat::ToneSequence))
        } else if imelody_type(text) {
            Ok(Some(MediaFormat::Encoded(AudioFormat::Imelody)))
        } else if smaf_type(text) {
            Ok(Some(MediaFormat::Encoded(AudioFormat::Smaf)))
        } else {
            Err(UNSUPPORTED)
        }
    }

    fn call_media(
        &mut self,
        call: Call,
        args: [Value; 4],
        services: Option<&dyn SessionServiceHandler>,
    ) -> Result<Option<Value>, StringFault> {
        let aac_supported = || services.and_then(SessionServiceHandler::aac_playback_supported);
        let result = match call {
            Call::CheckStream => {
                if args[0] == Value::Null {
                    return Err(INVALID);
                }
                self.parse_media_mime(args[1])?;
                None
            }
            Call::GrowStreamBuffer => Some(self.grow_media_stream_buffer(args[0])?),
            Call::Accumulate => {
                let count = integer(args[0]);
                let offset = integer(args[1]);
                let capacity = integer(args[2]);
                let next = offset
                    .checked_add(count)
                    .filter(|&n| count > 0 && offset >= 0 && n <= capacity)
                    .ok_or(StringFault::Guest(ClassId::IoException))?;
                Some(Value::Int(next))
            }
            Call::CheckEnd => {
                if args[0] != Value::Int(-1) {
                    return Err(UNSUPPORTED);
                }
                None
            }
            Call::CreateStream => {
                let (Value::Object(source), mime_value, Value::Object(buffer), Value::Int(len)) =
                    (args[0], args[1], args[2], args[3])
                else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                let expected = self.parse_media_mime(mime_value)?;
                let bytes = self
                    .byte_array(buffer)
                    .and_then(|bytes| bytes.get(..usize::try_from(len).ok()?))
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let mut owned = Vec::new();
                owned
                    .try_reserve_exact(bytes.len())
                    .map_err(|_| ExecutionError::AllocationFailed)?;
                owned.extend(bytes.iter().map(|&byte| byte as u8));
                Some(self.install_player(&owned, expected, Some(source), services)?)
            }
            Call::CreateLocator => match self.parse_locator(args[0])? {
                ParsedLocator::ToneDevice => {
                    let clip = MediaClip::ToneSequence(PcmClip {
                        rate: tone::TONE_SAMPLE_RATE,
                        channels: 1,
                        samples: Box::new([0]),
                    });
                    Some(self.install_clip(clip, None)?)
                }
                ParsedLocator::MidiDevice => Some(self.install_clip(MediaClip::MidiDevice, None)?),
                ParsedLocator::Resource(path) => {
                    let services = services.ok_or(ExecutionError::SessionServiceUnavailable)?;
                    let bytes = services
                        .read_resource(&path, MAX_ENCODED_AUDIO_BYTES)
                        .map_err(|error| match error {
                            ExecutionError::ArrayLimitExceeded => UNSUPPORTED,
                            ExecutionError::SessionServiceRejected => {
                                StringFault::Guest(ClassId::IoException)
                            }
                            _ => error.into(),
                        })?
                        .ok_or(StringFault::Guest(ClassId::IoException))?;
                    Some(self.install_player(&bytes, None, None, Some(services))?)
                }
            },
            Call::CreateDataSource => {
                return Err(if args[0] == Value::Null {
                    INVALID
                } else {
                    UNSUPPORTED
                });
            }
            Call::PlayTone => {
                let now = services
                    .ok_or(ExecutionError::SessionServiceUnavailable)?
                    .now_nanos();
                self.play_tone(integer(args[0]), integer(args[1]), integer(args[2]), now)?;
                None
            }
            Call::ContentTypes | Call::Protocols => {
                Some(self.query_media(call, args[0], aac_supported())?)
            }
            _ => {
                let Value::Object(receiver) = args[0] else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                let now = services
                    .ok_or(ExecutionError::SessionServiceUnavailable)?
                    .now_nanos();
                self.media_player_call(call, receiver, args[1], now)?
            }
        };
        Ok(result)
    }

    pub(super) fn step_media(
        &mut self,
        current: usize,
        call: Call,
        pc: usize,
        owns_monitor: bool,
        services: Option<&dyn SessionServiceHandler>,
    ) -> Step {
        let stack = &self.frames[current].stack;
        let start = stack.len() - call.operands().len();
        let mut arguments = [Value::Null; 4];
        arguments[..call.operands().len()].copy_from_slice(&stack[start..]);
        let outcome = self.call_media(call, arguments, services);
        if self.trace_enabled(TraceCategory::Media)
            && matches!(
                call,
                Call::CreateLocator | Call::CreateStream | Call::CreateDataSource
            )
        {
            let desc = match call {
                Call::CreateLocator => {
                    let loc = self
                        .trace_value_string_preview(arguments[0])
                        .unwrap_or_else(|| "null".to_owned());
                    format!("Manager.createPlayer(\"{loc}\")")
                }
                Call::CreateStream => {
                    let mime = self
                        .trace_value_string_preview(arguments[1])
                        .unwrap_or_else(|| "null".to_owned());
                    let len = match arguments[3] {
                        Value::Int(n) => n,
                        _ => -1,
                    };
                    format!("Manager.createPlayer(stream, \"{mime}\", {len}B)")
                }
                Call::CreateDataSource => "Manager.createPlayer(DataSource)".to_owned(),
                _ => String::new(),
            };
            let result_str = match &outcome {
                Ok(Some(Value::Object(id))) => format!("ok(#{})", id.logical_id()),
                Ok(_) => "ok".to_owned(),
                Err(StringFault::Guest(class)) => self.trace_class_name(*class),
                Err(StringFault::Host(err)) => format!("host error: {err:?}"),
            };
            self.record_trace_at_frame(
                TraceCategory::Media,
                current,
                Some(pc),
                format!("{desc} -> {result_str}"),
            );
        }
        match outcome {
            Ok(result) => {
                let frame = &mut self.frames[current];
                frame.stack.truncate(start);
                frame.stack.extend(result);
                frame.position += 1;
                Step::Advanced { next_pc: self.pc() }
            }
            Err(StringFault::Guest(class)) => {
                self.throw_implicit_exception(class, pc, owns_monitor)
            }
            Err(StringFault::Host(reason)) => {
                self.outcome = MachineOutcome::Failed(reason);
                Step::Failed(reason)
            }
        }
    }
}

pub(super) fn active_player(object: &ObjectRecord) -> bool {
    matches!(&object.body, ObjectBody::Player(player)
        if player.phase == Phase::Started || !player.events.pending.is_empty()
            || player.events.source_cleanup.is_some())
}

pub(super) fn owns_context(objects: &[ObjectRecord], id: u64) -> bool {
    objects.iter().any(|object| {
        matches!(&object.body, ObjectBody::Player(player) if player.events.active == Some(id)
            || player.events.source_cleanup.is_some_and(|cleanup| cleanup.context == Some(id)))
    })
}

pub(super) fn player_references(player: &Player) -> impl Iterator<Item = ObjectId> + '_ {
    player
        .source
        .into_iter()
        .chain(player.events.source_cleanup.map(|cleanup| cleanup.source))
        .chain(player.events.listeners.iter().copied())
        .chain(
            player
                .events
                .pending
                .iter()
                .map(|delivery| delivery.listener),
        )
}

pub(super) fn audio_under_pressure_for_players(
    objects: &[ObjectRecord],
    player_objects: &[ObjectId],
    requested: usize,
) -> bool {
    audio_bytes_for_players(objects, player_objects).saturating_add(requested)
        > MAX_DECODED_AUDIO_BYTES
}
