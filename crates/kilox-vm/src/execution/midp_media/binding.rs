// SPDX-License-Identifier: GPL-3.0-only

use crate::classfile::{ClassFile, Constant};
use crate::execution::cldc::byte_io::{self};
use crate::execution::midp_profile::MidpOperand;
use crate::execution::vm::MidpClass;
use crate::execution::vm::{
    enqueue_bundle_method, error, parse_reference_descriptor_in, BundleMethodQueue,
    ClassEnvironment, ClassId, ClassInfo, ExceptionHandlerProgram, Instruction, IntProgram,
    MethodDeclaration, MethodProgram, Op, PrepareError, PrepareErrorKind, ProfileCall, ReturnType,
    ValueType,
};

use super::stream;
use super::{INPUT, KILOX_DATA_SOURCE_HELPER, LISTENER_PARAMETER, UPDATE};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum Call {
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
    pub(super) fn signature(self) -> (&'static [u8], &'static [u8]) {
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

    pub(in crate::execution) fn operands(self) -> &'static [MidpOperand] {
        use MidpOperand::{Int, Long, Reference};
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
            Self::GetControl => &[
                MidpOperand::ProfileReference(MidpClass::PcmPlayer),
                Reference(ClassId::String),
            ],
            Self::Seek => &[MidpOperand::ProfileReference(MidpClass::PcmPlayer), Long],
            Self::SetLevel | Self::SetMute | Self::SetLoops => {
                &[MidpOperand::ProfileReference(MidpClass::PcmPlayer), Int]
            }
            Self::SetTimeBase => &[
                MidpOperand::ProfileReference(MidpClass::PcmPlayer),
                Reference(ClassId::Object),
            ],
            Self::AddListener | Self::RemoveListener => &[
                MidpOperand::ProfileReference(MidpClass::PcmPlayer),
                MidpOperand::ProfileReference(MidpClass::PlayerListener),
            ],
            _ => &[MidpOperand::ProfileReference(MidpClass::PcmPlayer)],
        }
    }

    pub(in crate::execution) fn operands_in(self, env: &ClassEnvironment) -> Vec<ValueType> {
        if self == Self::SetTimeBase {
            let tb = env
                .id_for_name(b"javax/microedition/media/TimeBase")
                .unwrap_or(ClassId::Object);
            return vec![
                ValueType::Reference(env.midp_id(MidpClass::PcmPlayer)),
                ValueType::Reference(tb),
            ];
        }
        if self == Self::CreateDataSource {
            let ds = env
                .id_for_name(b"javax/microedition/media/protocol/DataSource")
                .unwrap_or(ClassId::Object);
            return vec![ValueType::Reference(ds)];
        }
        self.operands()
            .iter()
            .map(|operand| operand.resolve(env))
            .collect()
    }

    pub(in crate::execution) fn result(self, env: &ClassEnvironment) -> Option<ValueType> {
        use ValueType::{Int, Long, Reference};
        match self {
            Self::CreateStream | Self::CreateLocator | Self::CreateDataSource => {
                Some(Reference(env.midp_id(MidpClass::Player)))
            }
            Self::GrowStreamBuffer => Some(Reference(ClassId::ByteArray)),
            Self::Close => Some(Reference(INPUT)),
            Self::ContentType => Some(Reference(ClassId::String)),
            Self::GetControl => Some(Reference(env.midp_id(MidpClass::MediaControl))),
            Self::GetTimeBase => Some(Reference(
                env.id_for_name(b"javax/microedition/media/TimeBase")
                    .unwrap_or(ClassId::Object),
            )),
            Self::GetControls => env
                .reference_array_of(env.midp_id(MidpClass::MediaControl))
                .map(Reference),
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

pub(in crate::execution) fn referenced(classes: &[ClassFile<'_>]) -> bool {
    crate::execution::vm::references(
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

pub(in crate::execution) fn uses(program: &IntProgram) -> bool {
    program
        .class_environment
        .class(program.class_environment.midp_id(MidpClass::PcmPlayer))
        .is_some()
}

pub(in crate::execution) fn listeners_referenced(classes: &[ClassFile<'_>]) -> bool {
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

pub(in crate::execution) fn register(env: &mut ClassEnvironment, listeners: bool) {
    for (id, name, flags, superclass, interfaces, calls) in [
        (
            MidpClass::Controllable,
            b"javax/microedition/media/Controllable".as_slice(),
            0x0601,
            ClassId::Object,
            &[][..],
            CONTROLS,
        ),
        (
            MidpClass::MediaManager,
            b"javax/microedition/media/Manager".as_slice(),
            0x0011,
            ClassId::Object,
            &[][..],
            FACTORIES,
        ),
        (
            MidpClass::Player,
            b"javax/microedition/media/Player".as_slice(),
            0x0601,
            ClassId::Object,
            &[MidpClass::Controllable][..],
            OPERATIONS,
        ),
        (
            MidpClass::PlayerListener,
            b"javax/microedition/media/PlayerListener".as_slice(),
            0x0601,
            ClassId::Object,
            &[][..],
            &[][..],
        ),
        (
            MidpClass::MediaException,
            b"javax/microedition/media/MediaException".as_slice(),
            1,
            ClassId::Exception,
            &[][..],
            &[][..],
        ),
        (
            MidpClass::MediaControl,
            b"javax/microedition/media/Control".as_slice(),
            0x0601,
            ClassId::Object,
            &[][..],
            &[][..],
        ),
        (
            MidpClass::VolumeControl,
            b"javax/microedition/media/control/VolumeControl".as_slice(),
            0x0601,
            ClassId::Object,
            &[MidpClass::MediaControl][..],
            VOLUME_OPS,
        ),
        (
            MidpClass::PcmPlayer,
            b"kilox/internal/PcmPlayer".as_slice(),
            0x0010,
            ClassId::Object,
            &[MidpClass::Player, MidpClass::VolumeControl][..],
            &[][..],
        ),
    ] {
        let is_interface = flags & 0x0200 != 0;
        let methods = calls
            .iter()
            .map(|call| {
                declaration(
                    *call,
                    if id == MidpClass::MediaManager {
                        9
                    } else {
                        0x0401
                    },
                )
            })
            .collect();
        env.register_midp_class(
            id,
            ClassInfo {
                id: ClassId::Object,
                name: name.to_vec(),
                access_flags: flags,
                superclass: Some(superclass),
                interfaces: interfaces
                    .iter()
                    .filter_map(|&class| env.midp_classes.get(class))
                    .collect(),
                is_interface,
                is_abstract: is_interface,
                profile_backed_fields: false,
                instance_field_count: 0,
                instance_layout: Vec::new(),
                declared_fields: Vec::new(),
                methods,
            },
        );
    }
    let Some(pcm) = env.class_mut(env.midp_id(MidpClass::PcmPlayer)) else {
        return;
    };
    pcm.methods.extend(
        OPERATIONS
            .iter()
            .chain(CONTROLS)
            .chain(VOLUME_OPS)
            .map(|&call| declaration(call, 1)),
    );
    env.class_mut(env.midp_id(MidpClass::PlayerListener))
        .expect("PlayerListener")
        .methods
        .push(MethodDeclaration {
            name: UPDATE.0.to_vec(),
            descriptor: UPDATE.1.to_vec(),
            access_flags: 0x0401,
            program_method: None,
        });
    if listeners {
        for (class, flags) in [
            (env.midp_id(MidpClass::Player), 0x0401),
            (env.midp_id(MidpClass::PcmPlayer), 1),
        ] {
            env.class_mut(class).expect("Player").methods.extend(
                [Call::AddListener, Call::RemoveListener]
                    .into_iter()
                    .map(|call| declaration(call, flags)),
            );
        }
    }
}

pub(in crate::execution) fn uses_listeners(environment: &ClassEnvironment) -> bool {
    environment
        .declared_method(
            environment.midp_id(MidpClass::Player),
            b"addPlayerListener",
            LISTENER_PARAMETER,
        )
        .is_some()
}

pub(in crate::execution) fn is_listener_callback(method: &MethodProgram) -> bool {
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

pub(in crate::execution) fn generated(
    method: &MethodProgram,
    environment: &ClassEnvironment,
) -> bool {
    [
        environment.midp_id(MidpClass::MediaManager),
        environment.midp_id(MidpClass::PcmPlayer),
    ]
    .contains(&method.owner)
}

pub(in crate::execution) fn enqueue(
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
    let is_static = owner == queue.environment.midp_id(MidpClass::MediaManager);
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
                    vec![
                        Op::LoadReference(0),
                        Op::ProfileCall(ProfileCall::Media(call)),
                        Op::ReturnReference,
                    ],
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
                    Op::ProfileCall(ProfileCall::Media(call)),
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
            ops.push(Op::ProfileCall(ProfileCall::Media(call)));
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
