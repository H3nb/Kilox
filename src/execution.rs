// SPDX-License-Identifier: GPL-3.0-only
//! Bounded typed execution experiments, not a CLDC verifier or class loader.
//! JVMS Second Edition Â§Â§3.6, 3.6.5, 3.9, 3.10, 4.7.3, 4.9.2, 4.9.4,
//! 5.5 and chapter 6.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};

mod alert;
mod alert_constants;
mod boxed_integral;
mod byte_input;
mod byte_io;
mod checked_exception;
mod choice;
mod class_init;
mod class_reflection;
mod command;
mod data_input;
mod data_output;
mod double_text;
mod font;
mod form;
mod form_binding;
mod form_render;
mod game_canvas;
mod game_canvas_binding;
mod gc;
mod image_stream;
mod java_thread;
mod lcdui;
mod list;
mod math;
mod media;
mod multi_array;
mod package_input;
mod print_stream;
mod random;
mod reader;
mod rms;
mod rms_binding;
mod stack_map;
mod string_buffer;
mod strings;
mod switch;
mod text_field_value;
mod thread_scheduler;
mod timer;
mod ui;
use crate::class_library::string::JavaString;
use crate::graphics::{image::RasterImage, GraphicsState};
use byte_io::{IoCall, IoFault, IoMethod};
pub use choice::ChoiceGroupKind;
use class_reflection::ClassCall;
use command::{CommandCall, CommandConstructor};
use game_canvas_binding::GameCanvasCall;
use java_thread::{ThreadCall, ThreadConstructor};
use lcdui::{is_lcdui_class, is_lcdui_object_class, LcduiCall, LcduiFault};
use math::MathCall;
pub use media::PlayingAudio;
pub(crate) use rms::{RmsMutation, RmsServiceError};
use rms_binding::RmsCall;
use strings::{StringCall, StringConstructor, StringFault};
use switch::SwitchProgram;
pub use ui::{
    DisplayChoiceElement, DisplayChoiceGroup, DisplayCommand, DisplayList, DisplayListKind,
    DisplayTextField,
};

use crate::archive::{ArchiveError, PackageArchive};
use crate::classfile::{
    is_supported_version, parse_class, ClassFile, Code, Constant, Member, ParseError,
};

const MAX_CODE: usize = 4096;
const MAX_STACK: usize = 64;
const MAX_LEGACY_LOCALS: usize = 64;
const MAX_TYPED_LOCALS: usize = 512;
const MAX_ARGUMENT_SLOTS: usize = 64;
// Host policy: one run call cannot monopolize the caller indefinitely.
pub(crate) const MAX_RUN_STEPS: usize = 65_536;
const MAX_FRAMES: usize = 64;
const MAX_METHODS: usize = 64;
// Per-component and per-operation ceiling; live heap records use the profile below.
const MAX_OBJECTS: usize = DEFAULT_HEAP_OBJECT_RECORDS;
pub(crate) const DEFAULT_HEAP_OBJECT_RECORDS: usize = 64;
pub(crate) const EXPANDED_MIDLET_HEAP_OBJECT_RECORDS: usize = 256;
const MAX_ARRAY_ELEMENTS: usize = 1_048_576;
const MAX_ARRAY_PAYLOAD_BYTES: usize = 4 * 1024 * 1024;
pub(crate) const MAX_ARRAY_CHECKPOINT_BYTES: usize = 8 * 1024 * 1024;
const ARRAY_CHECKPOINT_FORMAT_VERSION: u16 = 8;
const ARRAY_CHECKPOINT_RUNTIME_VERSION: u16 = 8;
const SCHEDULER_ARRAY_RUNTIME_VERSION: u16 = 19;
const ARRAYCOPY_CHECKPOINT_RUNTIME_VERSION: u16 = 9;
const SCHEDULER_ARRAYCOPY_RUNTIME_VERSION: u16 = 20;
const LCDUI_CHECKPOINT_FORMAT_VERSION: u16 = 9;
const LCDUI_CHECKPOINT_RUNTIME_VERSION: u16 = 10;
const SCHEDULER_LCDUI_RUNTIME_VERSION: u16 = 21;
const UI_CHECKPOINT_FORMAT_VERSION: u16 = 10;
const UI_CHECKPOINT_RUNTIME_VERSION: u16 = 12;
const SCHEDULER_UI_RUNTIME_VERSION: u16 = 23;
const COMMAND_CHECKPOINT_RUNTIME_VERSION: u16 = 19;
const THREAD_CHECKPOINT_RUNTIME_VERSION: u16 = 20;
const FLOAT_CHECKPOINT_RUNTIME_VERSION: u16 = 21;
const TYPED_ARRAY_CHECKPOINT_RUNTIME_VERSION: u16 = 22;
const FORM_CHECKPOINT_RUNTIME_VERSION: u16 = 23;
const TEXT_FIELD_CHECKPOINT_RUNTIME_VERSION: u16 = 24;
const BOOLEAN_ARRAY_CHECKPOINT_RUNTIME_VERSION: u16 = 25;
const CHOICE_CHECKPOINT_RUNTIME_VERSION: u16 = 26;
const ALERT_CHECKPOINT_RUNTIME_VERSION: u16 = 27;
const DOUBLE_CHECKPOINT_RUNTIME_VERSION: u16 = 28;
const NUMBER_FORMAT_EXCEPTION_CHECKPOINT_RUNTIME_VERSION: u16 = 29;
const NUMBER_FORMAT_EXCEPTION_CONSTRUCTOR_METHOD_ALLOWANCE: usize = 2;
const STRING_BUFFER_CHECKPOINT_RUNTIME_VERSION: u16 = 30;
const SHORT_ARRAY_CHECKPOINT_RUNTIME_VERSION: u16 = 31;
const WIDE_ARRAY_CHECKPOINT_RUNTIME_VERSION: u16 = 32;
const FONT_CHECKPOINT_RUNTIME_VERSION: u16 = 33;
const CLASS_INITIALIZATION_CHECKPOINT_RUNTIME_VERSION: u16 = 34;
const RANDOM_CHECKPOINT_RUNTIME_VERSION: u16 = 35;
pub(crate) const MAX_UI_CHECKPOINT_BYTES: usize = 16 * 1024 * 1024;
const ARITHMETIC_CHECKPOINT_RUNTIME_VERSION: u16 = 11;
const SCHEDULER_ARITHMETIC_RUNTIME_VERSION: u16 = 22;
const STRING_RUNTIME_VERSION: u16 = 16;
const SCHEDULER_STRING_RUNTIME_VERSION: u16 = 27;
const BYTE_IO_RUNTIME_VERSION: u16 = 18;
const SCHEDULER_BYTE_IO_RUNTIME_VERSION: u16 = 29;
const SCHEDULER_COMMAND_RUNTIME_VERSION: u16 = 30;
const SCHEDULER_THREAD_RUNTIME_VERSION: u16 = 31;
const SCHEDULER_RMS_RUNTIME_VERSION: u16 = 32;
const SCHEDULER_GAME_CANVAS_RUNTIME_VERSION: u16 = 33;
const SCHEDULER_FLOAT_RUNTIME_VERSION: u16 = 34;
const SCHEDULER_TYPED_ARRAY_RUNTIME_VERSION: u16 = 35;
const SCHEDULER_FORM_RUNTIME_VERSION: u16 = 36;
const SCHEDULER_TEXT_FIELD_RUNTIME_VERSION: u16 = 37;
const SCHEDULER_BOOLEAN_ARRAY_RUNTIME_VERSION: u16 = 38;
const SCHEDULER_CHOICE_RUNTIME_VERSION: u16 = 39;
const SCHEDULER_ALERT_RUNTIME_VERSION: u16 = 40;
const SCHEDULER_DOUBLE_RUNTIME_VERSION: u16 = 41;
const SCHEDULER_NUMBER_FORMAT_EXCEPTION_RUNTIME_VERSION: u16 = 42;
const SCHEDULER_STRING_BUFFER_RUNTIME_VERSION: u16 = 43;
const SCHEDULER_SHORT_ARRAY_RUNTIME_VERSION: u16 = 44;
const SCHEDULER_WIDE_ARRAY_RUNTIME_VERSION: u16 = 45;
const SCHEDULER_FONT_RUNTIME_VERSION: u16 = 46;
const SCHEDULER_CLASS_INITIALIZATION_RUNTIME_VERSION: u16 = 47;
const SCHEDULER_CANVAS_VIEWPORT_RUNTIME_VERSION: u16 = 48;
const SCHEDULER_RANDOM_RUNTIME_VERSION: u16 = 49;
const SCHEDULER_PACKAGE_INPUT_RUNTIME_VERSION: u16 = 50;
const SCHEDULER_PACKAGE_INPUT_VIEWPORT_RUNTIME_VERSION: u16 = 52;
const OBJECT_ARRAY_RUNTIME_VERSION: u16 = 17;
const SCHEDULER_OBJECT_ARRAY_RUNTIME_VERSION: u16 = 28;
const CHAR_ARRAY_RUNTIME_VERSION: u16 = 15;
const SCHEDULER_CHAR_ARRAY_RUNTIME_VERSION: u16 = 26;
const EXPLICIT_HEAP_FORMAT_VERSION: u16 = 11;
const EXPLICIT_HEAP_RUNTIME_VERSION: u16 = 14;
const SCHEDULER_EXPLICIT_HEAP_RUNTIME_VERSION: u16 = 25;
const REFERENCE_CHECK_RUNTIME_VERSION: u16 = 13;
const SCHEDULER_REFERENCE_CHECK_RUNTIME_VERSION: u16 = 24;
pub(crate) const MAX_LCDUI_CHECKPOINT_BYTES: usize = 12 * 1024 * 1024;
const SYSTEM_CLASS_NAME: &[u8] = b"java/lang/System";
const SYSTEM_ARRAYCOPY_DESCRIPTOR: &[u8] = b"(Ljava/lang/Object;ILjava/lang/Object;II)V";
const MAX_THREADS: usize = 64;
const MAX_CALLBACK_ENTRIES: usize = 64;
const MAX_CLASSES: usize = 64;
const MAX_FIELDS: usize = 64;
const MAX_EXCEPTION_HANDLERS: usize = 32;
const MAX_CHECKPOINT_CLASS_BYTES: usize = 512 * 1024;
const DOUBLE_CLASS_NAME: &[u8] = b"java/lang/Double";
const FLOAT_CLASS_NAME: &[u8] = b"java/lang/Float";
pub(crate) const MAX_CHECKPOINT_BYTES: usize = 1024 * 1024;
const CHECKPOINT_FORMAT_VERSION: u16 = 7;
const CHECKPOINT_RUNTIME_SEMANTICS_VERSION: u16 = 7;
const CHECKPOINT_REFERENCE_PREPARATION_MODE: u8 = 1;
const CHECKPOINT_SCHEDULER_PREPARATION_MODE: u8 = 2;
const CHECKPOINT_MIDLET_PREPARATION_MODE: u8 = 3;
const SCHEDULER_CHECKPOINT_LEGACY_RUNTIME_VERSION: u16 = 7;
const SCHEDULER_CHECKPOINT_REACTIVATION_RUNTIME_VERSION: u16 = 8;
const SCHEDULER_CHECKPOINT_RUNTIME_SEMANTICS_VERSION: u16 = 9;
const SCHEDULER_CHECKPOINT_EXPLICIT_CALLBACK_RUNTIME_VERSION: u16 = 10;
const SCHEDULER_CHECKPOINT_CONSTRUCTOR_RUNTIME_VERSION: u16 = 11;
const SCHEDULER_CHECKPOINT_TIMER_RUNTIME_VERSION: u16 = 12;
const SCHEDULER_CHECKPOINT_HOST_RUNTIME_VERSION: u16 = 13;
const SCHEDULER_CHECKPOINT_HOST_TERMINATION_RUNTIME_VERSION: u16 = 14;
const SCHEDULER_CHECKPOINT_DYNAMIC_CALLBACK_RUNTIME_VERSION: u16 = 15;
const SCHEDULER_CHECKPOINT_MIDLET_RUNTIME_VERSION: u16 = 16;
const SCHEDULER_CHECKPOINT_MIDLET_REFUSAL_RUNTIME_VERSION: u16 = 17;
const SCHEDULER_CHECKPOINT_MIDLET_NOTIFICATION_RUNTIME_VERSION: u16 = 18;
const SCHEDULER_CHECKPOINT_EXPANDED_MIDLET_HEAP_RUNTIME_VERSION: u16 = 51;
const MIDLET_STATE_CHANGE_EXCEPTION: &[u8] =
    b"javax/microedition/midlet/MIDletStateChangeException";
pub(crate) const MAX_VIRTUAL_NANOS: u64 = i64::MAX as u64;
const SCHEDULER_QUANTUM: u8 = 32;
const CHECKPOINT_MAGIC: &[u8; 8] = b"J2MECP\0\0";
const CHECKPOINT_HEADER_LEN: usize = 20;

static NEXT_HOST_OBJECT_SCOPE: AtomicU64 = AtomicU64::new(1);

fn next_host_object_scope() -> u64 {
    NEXT_HOST_OBJECT_SCOPE
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
            current.checked_add(1)
        })
        .expect("host object scope space exhausted")
}

fn is_system_arraycopy(owner: &[u8], name: &[u8], descriptor: &[u8]) -> bool {
    owner == SYSTEM_CLASS_NAME && name == b"arraycopy" && descriptor == SYSTEM_ARRAYCOPY_DESCRIPTOR
}

fn is_system_gc(owner: &[u8], name: &[u8], descriptor: &[u8]) -> bool {
    (owner, name, descriptor) == (b"java/lang/System".as_slice(), b"gc", b"()V")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BundleMode {
    Singleton,
    Scheduler,
    Session,
    ConstructorSession,
    MidletSession,
}

#[derive(Clone, Copy)]
struct BundleLimits {
    classes: usize,
    class_bytes: usize,
    fields: usize,
    methods: usize,
}

impl BundleLimits {
    fn for_midlet(midlet: bool) -> Self {
        if midlet {
            Self {
                classes: 2_048,
                class_bytes: 4 * 1024 * 1024,
                fields: 8_192,
                methods: 16_384,
            }
        } else {
            Self {
                classes: MAX_CLASSES,
                class_bytes: MAX_CHECKPOINT_CLASS_BYTES,
                fields: MAX_FIELDS,
                methods: MAX_METHODS,
            }
        }
    }
}

/// A host callback resolved against the named concrete receiver class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CallbackEntry<'a> {
    pub receiver_class: &'a [u8],
    pub name: &'a [u8],
    pub descriptor: &'a [u8],
}

/// Selects an exact admitted callback descriptor and its guest arguments.
/// Boolean arguments enter the frame as integer 0 or 1. Graphics arguments
/// must be a scoped handle to a completed Graphics object in the target
/// timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallbackArgument {
    None,
    Int(i32),
    Boolean(bool),
    IntPair(i32, i32),
    Graphics(HostObjectHandle),
}

impl CallbackArgument {
    fn into_owned(self, scope: u64) -> Result<OwnedCallbackArgument, SchedulerActivationError> {
        Ok(match self {
            Self::None => OwnedCallbackArgument::None,
            Self::Int(value) => OwnedCallbackArgument::Int(value),
            Self::Boolean(value) => OwnedCallbackArgument::Boolean(value),
            Self::IntPair(first, second) => OwnedCallbackArgument::IntPair(first, second),
            Self::Graphics(handle) if handle.scope == scope => {
                OwnedCallbackArgument::Graphics(handle.object_id)
            }
            Self::Graphics(_) => return Err(SchedulerActivationError::InvalidArgument),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OwnedCallbackArgument {
    None,
    Int(i32),
    Boolean(bool),
    IntPair(i32, i32),
    Graphics(ObjectId),
    Command(ObjectId, ObjectId),
    Item(ObjectId),
}

impl OwnedCallbackArgument {
    fn into_frame_arguments(self) -> (&'static [u8], [Value; 2], usize) {
        match self {
            Self::None => (b"()V", [Value::Null; 2], 0),
            Self::Int(value) => (b"(I)V", [Value::Int(value), Value::Null], 1),
            Self::Boolean(value) => (b"(Z)V", [Value::Int(i32::from(value)), Value::Null], 1),
            Self::IntPair(first, second) => (b"(II)V", [Value::Int(first), Value::Int(second)], 2),
            Self::Graphics(id) => (
                b"(Ljavax/microedition/lcdui/Graphics;)V",
                [Value::Object(id), Value::Null],
                1,
            ),
            Self::Item(id) => (
                form_binding::ITEM_STATE_CHANGED.1,
                [Value::Object(id), Value::Null],
                1,
            ),
            Self::Command(command, canvas) => (
                command::ACTION.1,
                [Value::Object(command), Value::Object(canvas)],
                2,
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SessionService {
    SetPixel,
    PutRecordInt,
    GetRecordInt,
    ReadResourceByte,
    CloseResource,
    DelayNanos,
    HostEcho,
}

impl SessionService {
    fn resolve(class: &[u8], name: &[u8], descriptor: &[u8]) -> Option<Self> {
        const SERVICES: &[u8] = b"org/j2mevm/probe/SessionServices";
        const STREAMS: &[u8] = b"org/j2mevm/probe/PackageStreams";
        const CLOCK: &[u8] = b"org/j2mevm/probe/SessionClock";
        const HOST: &[u8] = b"org/j2mevm/probe/SessionHost";
        match (class, name, descriptor) {
            (SERVICES, b"setPixel", b"(III)I") => Some(Self::SetPixel),
            (SERVICES, b"putRecordInt", b"(II)I") => Some(Self::PutRecordInt),
            (SERVICES, b"getRecordInt", b"(I)I") => Some(Self::GetRecordInt),
            (STREAMS, b"readByte", b"(I)I") => Some(Self::ReadResourceByte),
            (STREAMS, b"close", b"(I)I") => Some(Self::CloseResource),
            (CLOCK, b"delayNanos", b"(I)I") => Some(Self::DelayNanos),
            (HOST, b"echo", b"(I)I") => Some(Self::HostEcho),
            _ => None,
        }
    }

    fn argument_count(self) -> usize {
        match self {
            Self::SetPixel => 3,
            Self::PutRecordInt => 2,
            Self::GetRecordInt
            | Self::ReadResourceByte
            | Self::CloseResource
            | Self::DelayNanos
            | Self::HostEcho => 1,
        }
    }
}

pub(crate) trait SessionServiceHandler {
    fn now_nanos(&self) -> u64;
    fn current_time_millis(&self) -> Option<i64> {
        None
    }
    fn ui_input(&self) -> Option<crate::session::InputEvent> {
        None
    }
    fn consume_ui_input(&mut self) {}
    fn resource_size(&self, _path: &str) -> Option<usize> {
        None
    }
    fn read_resource(
        &self,
        _path: &str,
        _limit: usize,
    ) -> Result<Option<std::borrow::Cow<'_, [u8]>>, ExecutionError> {
        Err(ExecutionError::SessionServiceUnavailable)
    }
    fn rms_records(&self) -> Option<&crate::session::SessionRecords> {
        None
    }
    fn rms_mutate(&mut self, _mutation: RmsMutation<'_>) -> Result<Option<u32>, RmsServiceError> {
        Err(RmsServiceError::Unavailable)
    }
    fn call(
        &mut self,
        service: SessionService,
        arguments: [i32; 3],
    ) -> Result<SessionCallOutcome, ExecutionError>;

    fn notify_midlet(&mut self, _notification: MidletNotification) -> Result<(), ExecutionError> {
        Err(ExecutionError::SessionServiceUnavailable)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MidletNotification {
    Paused,
    Destroyed,
    ResumeRequested,
}

impl MidletNotification {
    fn resolve(name: &[u8], descriptor: &[u8]) -> Option<Self> {
        if descriptor != b"()V" {
            return None;
        }
        match name {
            b"notifyPaused" => Some(Self::Paused),
            b"notifyDestroyed" => Some(Self::Destroyed),
            b"resumeRequest" => Some(Self::ResumeRequested),
            _ => None,
        }
    }
}

pub(crate) enum SessionCallOutcome {
    Returned(i32),
    DelayUntil(u64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrepareError {
    pub pc: usize,
    pub kind: PrepareErrorKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrepareErrorKind {
    MethodNotFound,
    AmbiguousMethod,
    UnsupportedMethod(&'static str),
    UnsupportedOpcode(u8),
    AllocationFailed,
    TruncatedOperand,
    InvalidLocal,
    UninitializedLocal,
    InvalidBranchTarget,
    InvalidSwitch,
    InvalidStackMap,
    StackMapTypeMismatch,
    InconsistentStackJoin,
    UnreachableInstruction,
    StackUnderflow,
    StackOverflow,
    InvalidReturnStack,
    MissingReturn,
    InstructionsAfterReturn,
    InvalidMethodReference,
    InvalidConstantReference,
    UnresolvedMethod,
    InvalidMethodName,
    InvalidClassAccessFlags,
    InvalidMethodAccessFlags,
    TypeMismatch,
    InvalidConstructor,
    InvalidClassReference,
    InvalidFieldName,
    InvalidFieldAccessFlags,
    DuplicateField,
    InvalidFieldReference,
    UnresolvedField,
    InvalidExceptionHandler,
    UnsupportedExceptionHandler(&'static str),
    InvalidNativeMethod,
    UnsupportedNativeMethod(&'static str),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReferenceProgramError {
    InputTooLarge,
    AllocationFailed,
    ClassFile(ParseError),
    Prepare(PrepareError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackageProgramError {
    Archive(ArchiveError),
    Program(ReferenceProgramError),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckpointError {
    BusyTarget,
    TargetRetired,
    UnboundProgram,
    UnsupportedState,
    UnsupportedWhileActive,
    InputTooLarge,
    InvalidHeader,
    UnsupportedFormatVersion,
    UnsupportedRuntimeVersion,
    InvalidLength,
    ChecksumMismatch,
    ProgramMismatch,
    InvalidEncoding,
    InvalidFrame,
    InvalidObjectGraph,
    AllocationFailed,
    IdentityReservationRequired,
    IdentityUnavailable,
    IdentityCollision,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostIdentity([u8; 16]);

impl HostIdentity {
    pub const fn new(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostIdentityError {
    Unavailable,
}

/// The embedding must supply identities that are fresh and not reused while
/// callbacks carrying them can still arrive.
pub trait HostIdentityProvider {
    fn reserve_owner(&mut self) -> Result<HostIdentity, HostIdentityError>;
    fn reserve_activation(
        &mut self,
        owner: HostIdentity,
    ) -> Result<HostIdentity, HostIdentityError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostOperation {
    Echo,
    UnsupportedResource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostToken {
    owner: HostIdentity,
    activation: HostIdentity,
    sequence: u64,
}

impl HostToken {
    pub const fn owner(&self) -> HostIdentity {
        self.owner
    }

    pub const fn activation(&self) -> HostIdentity {
        self.activation
    }

    pub const fn sequence(&self) -> u64 {
        self.sequence
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostRequest {
    pub token: HostToken,
    pub operation: HostOperation,
    pub argument: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostPreconditionFailure {
    ActivationRequired,
    ActivationRetired,
    RequestSequenceExhausted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostBindingError {
    AlreadyBound,
    Retired,
    UnsupportedPendingResource,
    IdentityUnavailable,
    IdentityCollision,
    MachineNotRunning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostEventError {
    NoPendingRequest,
    NoCallbackAuthority,
    StaleToken,
    MismatchedEchoResult,
    AllocationFailed,
    MachineNotRunning,
    Paused,
    ActiveMonitor,
    UnfinishedConstruction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostTerminalOutcome {
    Failed(u16),
    Cancelled,
}

type QualifiedMethod = (Vec<u8>, Vec<u8>, Vec<u8>);

#[derive(Debug, Clone, PartialEq, Eq)]
struct ProgramIdentity {
    preparation_mode: u8,
    entry_class: Vec<u8>,
    entry_name: Vec<u8>,
    entry_descriptor: Vec<u8>,
    launch_entries: Vec<QualifiedMethod>,
    callback_entries: Vec<QualifiedMethod>,
    class_files: Vec<Vec<u8>>,
}

impl ProgramIdentity {
    fn is_midlet(&self) -> bool {
        self.preparation_mode == CHECKPOINT_MIDLET_PREPARATION_MODE
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Comparison {
    Equal,
    NotEqual,
    Less,
    GreaterOrEqual,
    Greater,
    LessOrEqual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DoubleTextCall {
    ParseDouble,
    ToString,
}

impl DoubleTextCall {
    fn resolve(owner: &[u8], name: &[u8], descriptor: &[u8]) -> Option<Self> {
        if owner != DOUBLE_CLASS_NAME {
            return None;
        }
        match (name, descriptor) {
            (b"parseDouble", b"(Ljava/lang/String;)D") => Some(Self::ParseDouble),
            (b"toString", b"(D)Ljava/lang/String;") => Some(Self::ToString),
            _ => None,
        }
    }

    fn parameters(self) -> &'static [ValueType] {
        match self {
            Self::ParseDouble => &[ValueType::Reference(ClassId::String)],
            Self::ToString => &[ValueType::Double],
        }
    }

    fn result(self) -> ValueType {
        match self {
            Self::ParseDouble => ValueType::Double,
            Self::ToString => ValueType::Reference(ClassId::String),
        }
    }

    fn can_throw(self, class: ClassId) -> bool {
        match self {
            Self::ParseDouble => matches!(
                class,
                ClassId::NullPointerException | ClassId::NumberFormatException
            ),
            Self::ToString => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScalarBitsCall {
    FloatToIntBits,
    IntBitsToFloat,
    DoubleToLongBits,
    LongBitsToDouble,
}

impl ScalarBitsCall {
    fn resolve(owner: &[u8], name: &[u8], descriptor: &[u8]) -> Option<Self> {
        match (owner, name, descriptor) {
            (FLOAT_CLASS_NAME, b"floatToIntBits", b"(F)I") => Some(Self::FloatToIntBits),
            (FLOAT_CLASS_NAME, b"intBitsToFloat", b"(I)F") => Some(Self::IntBitsToFloat),
            (DOUBLE_CLASS_NAME, b"doubleToLongBits", b"(D)J") => Some(Self::DoubleToLongBits),
            (DOUBLE_CLASS_NAME, b"longBitsToDouble", b"(J)D") => Some(Self::LongBitsToDouble),
            _ => None,
        }
    }

    fn parameter(self) -> ValueType {
        match self {
            Self::FloatToIntBits => ValueType::Float,
            Self::IntBitsToFloat => ValueType::Int,
            Self::DoubleToLongBits => ValueType::Double,
            Self::LongBitsToDouble => ValueType::Long,
        }
    }

    fn result(self) -> ValueType {
        match self {
            Self::FloatToIntBits => ValueType::Int,
            Self::IntBitsToFloat => ValueType::Float,
            Self::DoubleToLongBits => ValueType::Long,
            Self::LongBitsToDouble => ValueType::Double,
        }
    }

    fn uses_float(self) -> bool {
        matches!(self, Self::FloatToIntBits | Self::IntBitsToFloat)
    }

    fn uses_double(self) -> bool {
        matches!(self, Self::DoubleToLongBits | Self::LongBitsToDouble)
    }
}

impl Comparison {
    fn test(self, lhs: i32, rhs: i32) -> bool {
        match self {
            Self::Equal => lhs == rhs,
            Self::NotEqual => lhs != rhs,
            Self::Less => lhs < rhs,
            Self::GreaterOrEqual => lhs >= rhs,
            Self::Greater => lhs > rhs,
            Self::LessOrEqual => lhs <= rhs,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Push(i32),
    PushLong(i64),
    PushFloat(u32),
    PushDouble(u64),
    WideConstant(u16),
    LoadConstant(u16),
    StringLiteral(usize),
    StringCall(StringCall),
    StringBuffer(string_buffer::Call),
    Random(random::Primitive),
    RandomBoundCheck,
    DoubleText(DoubleTextCall),
    ScalarBits(ScalarBitsCall),
    BoxedIntegral(boxed_integral::Call),
    Math(MathCall),
    CurrentTimeMillis,
    SystemGc,
    StringInit(StringConstructor),
    StringBufferInit(string_buffer::Constructor),
    CommandCall(CommandCall),
    CommandInit(CommandConstructor),
    ByteIo(IoCall),
    ByteIoInit(IoMethod),
    ByteInputInit(byte_input::Constructor),
    DataInputDecode(data_input::Decode),
    DataOutputEncode(data_output::Encode),
    PrintEncode(print_stream::Encoding),
    JavaThread(ThreadCall),
    ThreadInit(ThreadConstructor),
    GameCanvas(GameCanvasCall),
    GameCanvasInit,
    Form(form_binding::Call),
    LoadInt(usize),
    StoreInt(usize),
    LoadLong(usize),
    StoreLong(usize),
    LoadDouble(usize),
    StoreDouble(usize),
    LoadFloat(usize),
    StoreFloat(usize),
    LoadReference(usize),
    StoreReference(usize),
    Increment(usize, i32),
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Negate,
    And,
    Or,
    Xor,
    ShiftLeft,
    ShiftRight,
    UnsignedShiftRight,
    IntToByte,
    IntToChar,
    IntToShort,
    NewArray(ArrayKind),
    NewReferenceArrayConstant(u16),
    NewTypedArray(ClassId),
    NewMultiArrayConstant { index: u16, dimensions: u8 },
    NewMultiArray { class: ClassId, dimensions: u8 },
    ArrayLength,
    ArrayLoad(ArrayKind),
    ArrayStore(ArrayKind),
    ArrayCopy,
    Lcdui(LcduiCall),
    RmsCall(RmsCall),
    ClassCall(ClassCall),
    TimerCall(timer::Call),
    Media(media::Call),
    TimerPoll,
    TimerFinish,
    AddLong,
    SubtractLong,
    MultiplyLong,
    DivideLong,
    RemainderLong,
    AndLong,
    OrLong,
    XorLong,
    ShiftLeftLong,
    ShiftRightLong,
    UnsignedShiftRightLong,
    NegateLong,
    IntToLong,
    LongToInt,
    CompareLong,
    AddFloat,
    SubtractFloat,
    MultiplyFloat,
    DivideFloat,
    RemainderFloat,
    NegateFloat,
    IntToFloat,
    LongToFloat,
    FloatToInt,
    FloatToLong,
    CompareFloat { nan_result: i32 },
    AddDouble,
    SubtractDouble,
    MultiplyDouble,
    DivideDouble,
    RemainderDouble,
    NegateDouble,
    IntToDouble,
    LongToDouble,
    FloatToDouble,
    DoubleToInt,
    DoubleToLong,
    DoubleToFloat,
    CompareDouble { nan_result: i32 },
    CompareBranch(Comparison, usize),
    ZeroBranch(Comparison, usize),
    ReferenceCompareBranch(Comparison, usize),
    NullBranch(bool, usize),
    Goto(usize),
    Switch(usize),
    ReturnInt,
    ReturnLong,
    ReturnFloat,
    ReturnDouble,
    ReturnReference,
    ReturnVoid,
    Invoke(u16),
    InvokeSpecial(u16),
    InvokeVirtual(u16),
    InvokeInterface { index: u16, count: u8, reserved: u8 },
    New(u16),
    GetField(usize, ClassId),
    PutField(usize, ClassId),
    GetStatic(usize),
    PutStatic(usize),
    MonitorEnter,
    MonitorExit,
    Throw,
    AllocateObject(ClassId),
    Pop,
    Duplicate,
    Duplicate2,
    DuplicateUnder { words: u8, beneath: u8 },
    Swap,
    Pop2,
    PushNull,
    Call(usize),
    SessionCall(SessionService),
    MidletNotify(MidletNotification, ClassId),
    CallInstance(usize),
    InitializeClass(ClassId),
    InitializeConstants(ClassId),
    CheckCastConstant(u16),
    InstanceOfConstant(u16),
    CheckCast(ClassId),
    InstanceOf(ClassId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum ClassId {
    BoxedLong,
    Object,
    Runnable,
    Class,
    ClassNotFoundException,
    Math,
    InstantiationException,
    IllegalAccessException,
    Timer,
    TimerTask,
    MediaManager,
    Player,
    PcmPlayer,
    PlayerListener,
    MediaException,
    Controllable,
    MediaControl,
    VolumeControl,
    Thread,
    String,
    Throwable,
    Exception,
    RuntimeException,
    Error,
    NoClassDefFoundError,
    NullPointerException,
    IllegalMonitorStateException,
    IllegalThreadStateException,
    InterruptedException,
    Midlet,
    MidletStateChangeException,
    IntArray,
    ByteArray,
    BooleanArray,
    CharArray,
    ShortArray,
    LongArray,
    FloatArray,
    DoubleArray,
    ObjectArray,
    IndexOutOfBoundsException,
    ArrayIndexOutOfBoundsException,
    StringIndexOutOfBoundsException,
    NegativeArraySizeException,
    ArrayStoreException,
    Image,
    Graphics,
    Font,
    IllegalArgumentException,
    IllegalStateException,
    ArithmeticException,
    ClassCastException,
    NumberFormatException,
    IoException,
    EofException,
    UtfDataFormatException,
    Display,
    Displayable,
    Canvas,
    GameCanvas,
    Screen,
    Form,
    Item,
    StringItem,
    TextField,
    ChoiceGroup,
    List,
    Choice,
    Alert,
    AlertType,
    ItemStateListener,
    Command,
    CommandListener,
    OutputStream,
    ByteArrayOutputStream,
    InputStream,
    ByteArrayInputStream,
    PackageInputStream,
    Reader,
    DataInput,
    DataInputStream,
    DataOutput,
    DataOutputStream,
    RecordStore,
    RecordStoreException,
    RecordStoreNotFoundException,
    RecordStoreNotOpenException,
    RecordStoreFullException,
    InvalidRecordIdException,
    User(u16),
    TypedArray(u16),
    StringBuffer,
    BoxedInteger,
    PrintStream,
    System,
    Random,
    Enumeration,
    NoSuchElementException,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ArrayKind {
    Int,
    Byte,
    Boolean,
    Char,
    Short,
    Long,
    Float,
    Double,
    Reference,
}

impl ArrayKind {
    fn of_class(class: ClassId) -> Option<Self> {
        Some(match class {
            ClassId::IntArray => Self::Int,
            ClassId::ByteArray => Self::Byte,
            ClassId::BooleanArray => Self::Boolean,
            ClassId::CharArray => Self::Char,
            ClassId::ShortArray => Self::Short,
            ClassId::LongArray => Self::Long,
            ClassId::FloatArray => Self::Float,
            ClassId::DoubleArray => Self::Double,
            ClassId::ObjectArray | ClassId::TypedArray(_) => Self::Reference,
            _ => return None,
        })
    }

    fn class(self) -> ClassId {
        match self {
            Self::Int => ClassId::IntArray,
            Self::Byte => ClassId::ByteArray,
            Self::Boolean => ClassId::BooleanArray,
            Self::Char => ClassId::CharArray,
            Self::Short => ClassId::ShortArray,
            Self::Long => ClassId::LongArray,
            Self::Float => ClassId::FloatArray,
            Self::Double => ClassId::DoubleArray,
            Self::Reference => ClassId::ObjectArray,
        }
    }
    fn stack_type(self) -> ValueType {
        match self {
            Self::Long => ValueType::Long,
            Self::Float => ValueType::Float,
            Self::Double => ValueType::Double,
            Self::Reference => ValueType::Reference(ClassId::Object),
            _ => ValueType::Int,
        }
    }

    fn element_bytes(self) -> usize {
        match self {
            Self::Int | Self::Float => 4,
            Self::Byte | Self::Boolean => 1,
            Self::Char | Self::Short => 2,
            Self::Long | Self::Double | Self::Reference => 8,
        }
    }

    fn element_limit(self, object_record_limit: usize) -> usize {
        if self == Self::Byte && object_record_limit == EXPANDED_MIDLET_HEAP_OBJECT_RECORDS {
            MAX_ARRAY_PAYLOAD_BYTES
        } else {
            MAX_ARRAY_ELEMENTS
        }
    }
}

fn is_array_class(class: ClassId) -> bool {
    matches!(
        class,
        ClassId::IntArray
            | ClassId::ByteArray
            | ClassId::BooleanArray
            | ClassId::CharArray
            | ClassId::ShortArray
            | ClassId::LongArray
            | ClassId::FloatArray
            | ClassId::DoubleArray
            | ClassId::ObjectArray
            | ClassId::TypedArray(_)
    )
}

fn is_reference_array_class(class: ClassId) -> bool {
    matches!(class, ClassId::ObjectArray | ClassId::TypedArray(_))
}

fn is_array_exception(class: ClassId) -> bool {
    matches!(
        class,
        ClassId::IndexOutOfBoundsException
            | ClassId::ArrayIndexOutOfBoundsException
            | ClassId::NegativeArraySizeException
            | ClassId::ArrayStoreException
    )
}

// The closed bundle has one application definition context, distinct from
// VM library definitions (JVMS Second Edition Â§Â§5.3, 5.4.4).
fn same_runtime_package(environment: &ClassEnvironment, left: ClassId, right: ClassId) -> bool {
    if matches!(left, ClassId::User(_)) != matches!(right, ClassId::User(_)) {
        return false;
    }
    let package = |class| {
        environment.class(class).map(|info| {
            info.name
                .iter()
                .rposition(|byte| *byte == b'/')
                .map_or(&[][..], |end| &info.name[..end])
        })
    };
    package(left)
        .zip(package(right))
        .is_some_and(|(left, right)| left == right)
}

fn class_is_accessible_from(
    environment: &ClassEnvironment,
    mut target: ClassId,
    caller: ClassId,
) -> bool {
    while let Some(component) = environment.reference_component(target) {
        target = component;
    }
    environment.class(target).is_some_and(|class| {
        class.access_flags & 0x0001 != 0 || same_runtime_package(environment, target, caller)
    })
}

fn member_is_accessible_from(
    environment: &ClassEnvironment,
    owner: ClassId,
    access_flags: u16,
    caller: ClassId,
) -> bool {
    match access_flags & 0x0007 {
        0x0001 => true,
        0x0002 => owner == caller,
        0x0004 => {
            same_runtime_package(environment, owner, caller)
                || environment.is_class_assignable(caller, owner)
        }
        0 => same_runtime_package(environment, owner, caller),
        _ => false,
    }
}

fn protected_field_receiver(
    environment: &ClassEnvironment,
    field: &FieldProgram,
    caller: ClassId,
    receiver: ClassId,
) -> bool {
    field.access_flags & 4 == 0
        || same_runtime_package(environment, field.owner, caller)
        || environment.is_class_assignable(caller, field.owner)
            && environment.is_class_assignable(receiver, caller)
}

fn is_protected_method(flags: u16) -> bool {
    flags & 0x0007 == 0x0004
}

fn is_package_private_method(flags: u16) -> bool {
    flags & 0x0007 == 0
}

fn check_guest_method_access(
    environment: &ClassEnvironment,
    declaring_owner: ClassId,
    declaration: &MethodDeclaration,
    caller: ClassId,
    pc: usize,
) -> Result<bool, PrepareError> {
    let flags = declaration.access_flags;
    let pointer_callback = declaring_owner == ClassId::Canvas
        && ui::is_pointer_callback((&declaration.name, &declaration.descriptor));
    if !matches!(declaring_owner, ClassId::User(_) | ClassId::PrintStream) && !pointer_callback {
        reject_protected_guest_call(flags, pc)?;
    }
    if !member_is_accessible_from(environment, declaring_owner, flags, caller) {
        return Err(error(pc, PrepareErrorKind::InvalidMethodReference));
    }
    Ok(is_protected_method(flags))
}

fn protected_receiver_owner(
    environment: &ClassEnvironment,
    declaring_owner: ClassId,
    symbolic_owner: ClassId,
    caller: ClassId,
) -> Option<ClassId> {
    if same_runtime_package(environment, declaring_owner, caller) {
        return Some(symbolic_owner);
    }
    if !environment.is_class_assignable(caller, declaring_owner) {
        return None;
    }

    // A cross-package protected invocation must satisfy both the symbolic
    // receiver type and the caller-subclass restriction. The hierarchy makes
    // legal intersections comparable, so the more specific class expresses
    // both checks in the call site's existing receiver constraint.
    if environment.is_class_assignable(symbolic_owner, caller) {
        Some(symbolic_owner)
    } else if environment.is_class_assignable(caller, symbolic_owner) {
        Some(caller)
    } else {
        None
    }
}

const BOOTSTRAP_CLASS_COUNT: usize = 29;

#[derive(Debug, Clone, PartialEq, Eq)]
struct ClassInfo {
    id: ClassId,
    name: Vec<u8>,
    access_flags: u16,
    superclass: Option<ClassId>,
    interfaces: Vec<ClassId>,
    is_interface: bool,
    is_abstract: bool,
    instance_field_count: usize,
    instance_layout: Vec<usize>,
    declared_fields: Vec<usize>,
    methods: Vec<MethodDeclaration>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct MethodDeclaration {
    name: Vec<u8>,
    descriptor: Vec<u8>,
    access_flags: u16,
    program_method: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ClassEnvironment {
    bootstrap: Vec<ClassInfo>,
    users: Vec<ClassInfo>,
    typed_arrays: Vec<(ClassInfo, ClassId)>,
    arrays_by_component: BTreeMap<ClassId, ClassId>,
    nested_array_name_bytes: usize,
    by_name: BTreeMap<Vec<u8>, ClassId>,
    initializers: BTreeMap<ClassId, usize>,
    reflection_factories: BTreeMap<ClassId, usize>,
}

impl ClassEnvironment {
    fn bundle_limits(&self) -> BundleLimits {
        BundleLimits::for_midlet(self.class(ClassId::Midlet).is_some())
    }

    fn bootstrap() -> Self {
        let names = [
            (ClassId::Object, b"java/lang/Object".as_slice(), None),
            (ClassId::Math, math::CLASS_NAME, Some(ClassId::Object)),
            (ClassId::Runnable, b"java/lang/Runnable".as_slice(), None),
            (
                ClassId::String,
                b"java/lang/String".as_slice(),
                Some(ClassId::Object),
            ),
            (
                ClassId::Throwable,
                b"java/lang/Throwable".as_slice(),
                Some(ClassId::Object),
            ),
            (
                ClassId::Error,
                b"java/lang/Error".as_slice(),
                Some(ClassId::Throwable),
            ),
            (
                ClassId::NoClassDefFoundError,
                b"java/lang/NoClassDefFoundError".as_slice(),
                Some(ClassId::Error),
            ),
            (
                ClassId::Exception,
                b"java/lang/Exception".as_slice(),
                Some(ClassId::Throwable),
            ),
            (
                ClassId::RuntimeException,
                b"java/lang/RuntimeException".as_slice(),
                Some(ClassId::Exception),
            ),
            (
                ClassId::NullPointerException,
                b"java/lang/NullPointerException".as_slice(),
                Some(ClassId::RuntimeException),
            ),
            (
                ClassId::IllegalMonitorStateException,
                b"java/lang/IllegalMonitorStateException".as_slice(),
                Some(ClassId::RuntimeException),
            ),
            (
                ClassId::IllegalThreadStateException,
                b"java/lang/IllegalThreadStateException".as_slice(),
                Some(ClassId::IllegalArgumentException),
            ),
            (
                ClassId::InterruptedException,
                b"java/lang/InterruptedException".as_slice(),
                Some(ClassId::Exception),
            ),
            (ClassId::IntArray, b"[I".as_slice(), Some(ClassId::Object)),
            (ClassId::ByteArray, b"[B".as_slice(), Some(ClassId::Object)),
            (
                ClassId::BooleanArray,
                b"[Z".as_slice(),
                Some(ClassId::Object),
            ),
            (ClassId::CharArray, b"[C".as_slice(), Some(ClassId::Object)),
            (ClassId::ShortArray, b"[S".as_slice(), Some(ClassId::Object)),
            (ClassId::LongArray, b"[J".as_slice(), Some(ClassId::Object)),
            (ClassId::FloatArray, b"[F".as_slice(), Some(ClassId::Object)),
            (
                ClassId::DoubleArray,
                b"[D".as_slice(),
                Some(ClassId::Object),
            ),
            (
                ClassId::ObjectArray,
                b"[Ljava/lang/Object;".as_slice(),
                Some(ClassId::Object),
            ),
            (
                ClassId::IndexOutOfBoundsException,
                b"java/lang/IndexOutOfBoundsException".as_slice(),
                Some(ClassId::RuntimeException),
            ),
            (
                ClassId::ArrayIndexOutOfBoundsException,
                b"java/lang/ArrayIndexOutOfBoundsException".as_slice(),
                Some(ClassId::IndexOutOfBoundsException),
            ),
            (
                ClassId::StringIndexOutOfBoundsException,
                b"java/lang/StringIndexOutOfBoundsException".as_slice(),
                Some(ClassId::IndexOutOfBoundsException),
            ),
            (
                ClassId::NegativeArraySizeException,
                b"java/lang/NegativeArraySizeException".as_slice(),
                Some(ClassId::RuntimeException),
            ),
            (
                ClassId::ArrayStoreException,
                b"java/lang/ArrayStoreException".as_slice(),
                Some(ClassId::RuntimeException),
            ),
            (
                ClassId::Image,
                b"javax/microedition/lcdui/Image".as_slice(),
                Some(ClassId::Object),
            ),
            (
                ClassId::Graphics,
                b"javax/microedition/lcdui/Graphics".as_slice(),
                Some(ClassId::Object),
            ),
            (
                ClassId::Font,
                b"javax/microedition/lcdui/Font".as_slice(),
                Some(ClassId::Object),
            ),
            (
                ClassId::IllegalArgumentException,
                b"java/lang/IllegalArgumentException".as_slice(),
                Some(ClassId::RuntimeException),
            ),
            (
                ClassId::IllegalStateException,
                b"java/lang/IllegalStateException".as_slice(),
                Some(ClassId::RuntimeException),
            ),
            (
                ClassId::ArithmeticException,
                b"java/lang/ArithmeticException".as_slice(),
                Some(ClassId::RuntimeException),
            ),
            (
                ClassId::ClassCastException,
                b"java/lang/ClassCastException".as_slice(),
                Some(ClassId::RuntimeException),
            ),
            (
                ClassId::NumberFormatException,
                b"java/lang/NumberFormatException".as_slice(),
                Some(ClassId::IllegalArgumentException),
            ),
            (
                ClassId::StringBuffer,
                b"java/lang/StringBuffer".as_slice(),
                Some(ClassId::Object),
            ),
        ];
        let mut bootstrap = Vec::with_capacity(BOOTSTRAP_CLASS_COUNT);
        let mut by_name = BTreeMap::new();
        for (id, name, superclass) in names {
            bootstrap.push(ClassInfo {
                id,
                name: name.to_vec(),
                access_flags: if id == ClassId::Runnable {
                    0x0601
                } else if is_array_class(id)
                    || matches!(
                        id,
                        ClassId::String | ClassId::StringBuffer | ClassId::Font | ClassId::Math
                    )
                {
                    0x0011
                } else {
                    0x0001
                },
                superclass,
                interfaces: Vec::new(),
                is_interface: id == ClassId::Runnable,
                is_abstract: id == ClassId::Runnable,
                instance_field_count: 0,
                instance_layout: Vec::new(),
                declared_fields: Vec::new(),
                methods: if id == ClassId::Runnable {
                    vec![MethodDeclaration {
                        name: b"run".to_vec(),
                        descriptor: b"()V".to_vec(),
                        access_flags: 0x0401,
                        program_method: None,
                    }]
                } else {
                    Vec::new()
                },
            });
            by_name.insert(name.to_vec(), id);
        }
        let mut environment = Self {
            bootstrap,
            users: Vec::new(),
            typed_arrays: Vec::new(),
            arrays_by_component: BTreeMap::new(),
            nested_array_name_bytes: 0,
            by_name,
            initializers: BTreeMap::new(),
            reflection_factories: BTreeMap::new(),
        };
        java_thread::register_classes(&mut environment);
        string_buffer::register_methods(&mut environment);
        environment
    }

    fn enable_enumeration(&mut self) {
        let name = b"java/util/Enumeration".to_vec();
        self.by_name.insert(name.clone(), ClassId::Enumeration);
        self.bootstrap.push(ClassInfo {
            id: ClassId::Enumeration,
            name,
            access_flags: 0x0601,
            superclass: None,
            interfaces: Vec::new(),
            is_interface: true,
            is_abstract: true,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods: [
                (b"hasMoreElements".as_slice(), b"()Z".as_slice()),
                (
                    b"nextElement".as_slice(),
                    b"()Ljava/lang/Object;".as_slice(),
                ),
            ]
            .into_iter()
            .map(|(name, descriptor)| MethodDeclaration {
                name: name.to_vec(),
                descriptor: descriptor.to_vec(),
                access_flags: 0x0401,
                program_method: None,
            })
            .collect(),
        });
    }

    fn one_user_class(name: &[u8]) -> Self {
        let mut environment = Self::bootstrap();
        environment.users.push(ClassInfo {
            id: ClassId::User(0),
            name: name.to_vec(),
            access_flags: 0x0001,
            superclass: Some(ClassId::Object),
            interfaces: Vec::new(),
            is_interface: false,
            is_abstract: false,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods: Vec::new(),
        });
        environment.by_name.insert(name.to_vec(), ClassId::User(0));
        environment
    }

    fn enable_midlet(&mut self) {
        let name = b"javax/microedition/midlet/MIDlet".to_vec();
        self.by_name.insert(name.clone(), ClassId::Midlet);
        self.bootstrap.push(ClassInfo {
            id: ClassId::Midlet,
            name,
            access_flags: 0x0401,
            superclass: Some(ClassId::Object),
            interfaces: Vec::new(),
            is_interface: false,
            is_abstract: true,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods: [
                (b"startApp".as_slice(), b"()V".as_slice(), 0x0404),
                (b"pauseApp", b"()V", 0x0404),
                (b"destroyApp", b"(Z)V", 0x0404),
                (b"notifyPaused", b"()V", 0x0011),
                (b"notifyDestroyed", b"()V", 0x0011),
                (b"resumeRequest", b"()V", 0x0011),
            ]
            .into_iter()
            .map(|(name, descriptor, access_flags)| MethodDeclaration {
                name: name.to_vec(),
                descriptor: descriptor.to_vec(),
                access_flags,
                program_method: None,
            })
            .collect(),
        });
    }

    fn enable_random(&mut self) {
        if self.class(ClassId::Random).is_some() {
            return;
        }
        let name = b"java/util/Random".to_vec();
        self.by_name.insert(name.clone(), ClassId::Random);
        self.bootstrap.push(ClassInfo {
            id: ClassId::Random,
            name,
            access_flags: 0x0001,
            superclass: Some(ClassId::Object),
            interfaces: Vec::new(),
            is_interface: false,
            is_abstract: false,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods: Vec::new(),
        });
        random::register_class(self);
    }

    fn enable_midlet_state_change_exception(&mut self) {
        self.by_name.insert(
            MIDLET_STATE_CHANGE_EXCEPTION.to_vec(),
            ClassId::MidletStateChangeException,
        );
        self.bootstrap.push(ClassInfo {
            id: ClassId::MidletStateChangeException,
            name: MIDLET_STATE_CHANGE_EXCEPTION.to_vec(),
            access_flags: 0x0001,
            superclass: Some(ClassId::Exception),
            interfaces: Vec::new(),
            is_interface: false,
            is_abstract: false,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods: Vec::new(),
        });
    }

    #[cfg(test)]
    fn test_environment() -> Self {
        Self::one_user_class(b"TestGuest")
    }

    fn class(&self, id: ClassId) -> Option<&ClassInfo> {
        match id {
            ClassId::User(index) => self.users.get(usize::from(index)),
            ClassId::TypedArray(index) => self
                .typed_arrays
                .get(usize::from(index))
                .map(|(info, _)| info),
            _ => self.bootstrap.iter().find(|class| class.id == id),
        }
    }

    fn class_mut(&mut self, id: ClassId) -> Option<&mut ClassInfo> {
        match id {
            ClassId::User(index) => self.users.get_mut(usize::from(index)),
            ClassId::TypedArray(index) => self
                .typed_arrays
                .get_mut(usize::from(index))
                .map(|(info, _)| info),
            _ => self.bootstrap.iter_mut().find(|class| class.id == id),
        }
    }

    fn id_for_name(&self, name: &[u8]) -> Option<ClassId> {
        self.by_name.get(name).copied()
    }

    fn enable_typed_arrays(&mut self) {
        let number_format_exception = self
            .bootstrap
            .iter()
            .find(|component| component.id == ClassId::NumberFormatException);
        let string_buffer = self
            .bootstrap
            .iter()
            .find(|component| component.id == ClassId::StringBuffer);
        let io_exceptions = self
            .bootstrap
            .iter()
            .filter(|class| matches!(class.id, ClassId::IoException | ClassId::EofException));
        let input_streams = self
            .bootstrap
            .iter()
            .filter(|class| byte_input::is_class(class.id));
        let data_input_types = self.bootstrap.iter().filter(|class| {
            data_input::is_class(class.id) || class.id == ClassId::UtfDataFormatException
        });
        let data_output_types = self
            .bootstrap
            .iter()
            .filter(|class| data_output::is_class(class.id));
        // Append new platform components to preserve existing typed-array tags.
        // Math starts with descriptor-driven arrays to preserve nested tags too.
        for component in
            self.bootstrap
                .iter()
                .chain(&self.users)
                .filter(|component| {
                    !checked_exception::is_class(component.id)
                        && !byte_input::is_class(component.id)
                        && !data_input::is_class(component.id)
                        && !data_output::is_class(component.id)
                        && !class_reflection::is_class(component.id)
                        && !timer::is_class(component.id)
                        && !font::is_class(component.id)
                        && !matches!(component.id, ClassId::Error | ClassId::NoClassDefFoundError)
                        && !matches!(
                            component.id,
                            ClassId::NumberFormatException
                                | ClassId::StringBuffer
                                | ClassId::Random
                                | ClassId::Math
                                | ClassId::Reader
                                | ClassId::BoxedLong
                                | ClassId::BoxedInteger
                                | ClassId::PrintStream
                                | ClassId::System
                        )
                })
                .chain(number_format_exception)
                .chain(string_buffer)
                .chain(io_exceptions)
                .chain(input_streams)
                .chain(data_input_types)
                .chain(data_output_types)
                .chain(
                    self.bootstrap
                        .iter()
                        .filter(|class| class_reflection::is_class(class.id)),
                )
                .chain(
                    self.bootstrap
                        .iter()
                        .filter(|class| timer::is_class(class.id)),
                )
                .chain(
                    self.bootstrap
                        .iter()
                        .filter(|class| font::is_class(class.id)),
                )
                .chain(self.bootstrap.iter().filter(|class| {
                    matches!(class.id, ClassId::Error | ClassId::NoClassDefFoundError)
                }))
                .chain(
                    self.bootstrap
                        .iter()
                        .filter(|class| checked_exception::is_reflection_class(class.id)),
                )
                .chain(
                    self.bootstrap
                        .iter()
                        .filter(|class| boxed_integral::Kind::of_class(class.id).is_some()),
                )
                .chain(
                    self.bootstrap
                        .iter()
                        .filter(|class| matches!(class.id, ClassId::PrintStream | ClassId::System)),
                )
        {
            if component.id == ClassId::Object || is_array_class(component.id) {
                continue;
            }
            let index = u16::try_from(self.typed_arrays.len()).expect("bounded component classes");
            let id = ClassId::TypedArray(index);
            let info = multi_array::reference_array_info(id, component);
            self.by_name.insert(info.name.clone(), id);
            self.arrays_by_component.insert(component.id, id);
            self.typed_arrays.push((info, component.id));
        }
    }

    fn reference_component(&self, array: ClassId) -> Option<ClassId> {
        match array {
            ClassId::ObjectArray => Some(ClassId::Object),
            ClassId::TypedArray(index) => {
                self.typed_arrays.get(usize::from(index)).map(|(_, id)| *id)
            }
            _ => None,
        }
    }

    fn reference_array_of(&self, component: ClassId) -> Option<ClassId> {
        if component == ClassId::Object {
            Some(ClassId::ObjectArray)
        } else {
            self.arrays_by_component.get(&component).copied()
        }
    }

    fn is_assignable(&self, actual: ClassId, expected: ClassId) -> bool {
        if actual == expected
            || expected == ClassId::Object
                && self.class(actual).is_some_and(|info| info.is_interface)
        {
            return true;
        }
        if let Some(expected_component) = self.reference_component(expected) {
            return self
                .reference_component(actual)
                .is_some_and(|actual_component| {
                    self.is_assignable(actual_component, expected_component)
                });
        }
        if !self.class(expected).is_some_and(|info| info.is_interface) {
            return self.is_class_assignable(actual, expected);
        }
        let mut pending = vec![actual];
        let mut visited = Vec::new();
        while let Some(class) = pending.pop() {
            if class == expected {
                return true;
            }
            if visited.contains(&class) {
                continue;
            }
            visited.push(class);
            let Some(info) = self.class(class) else {
                continue;
            };
            pending.extend(info.interfaces.iter().copied());
            if let Some(superclass) = info.superclass {
                pending.push(superclass);
            }
        }
        false
    }

    fn is_constructor_delegation(&self, owner: ClassId, target: ClassId) -> bool {
        owner == target || self.class(owner).and_then(|class| class.superclass) == Some(target)
    }

    fn common_superclass(&self, left: ClassId, right: ClassId) -> ClassId {
        if let (Some(left), Some(right)) = (
            self.reference_component(left),
            self.reference_component(right),
        ) {
            let component = self.common_superclass(left, right);
            return self
                .reference_array_of(component)
                .unwrap_or(ClassId::ObjectArray);
        }
        let mut current = Some(left);
        while let Some(class) = current {
            if self.is_class_assignable(right, class) {
                return class;
            }
            current = self.class(class).and_then(|info| info.superclass);
        }
        ClassId::Object
    }

    fn is_class_assignable(&self, actual: ClassId, expected: ClassId) -> bool {
        let mut current = Some(actual);
        while let Some(class) = current {
            if class == expected {
                return true;
            }
            current = self.class(class).and_then(|info| info.superclass);
        }
        false
    }

    fn is_throwable(&self, class: ClassId) -> bool {
        self.is_assignable(class, ClassId::Throwable)
    }

    fn class_name(&self, id: ClassId) -> Option<&[u8]> {
        self.class(id).map(|info| info.name.as_slice())
    }

    fn declared_method(
        &self,
        owner: ClassId,
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<&MethodDeclaration> {
        self.class(owner)?
            .methods
            .iter()
            .find(|method| method.name == name && method.descriptor == descriptor)
    }

    fn resolve_field(
        &self,
        fields: &[FieldProgram],
        owner: ClassId,
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<usize> {
        let info = self.class(owner)?;
        if let Some(field) = info.declared_fields.iter().find(|field_id| {
            fields
                .get(**field_id)
                .is_some_and(|field| field.name == name && field.descriptor == descriptor)
        }) {
            return Some(*field);
        }
        let mut pending = Vec::new();
        if !info.is_interface {
            pending.extend(info.superclass);
        }
        pending.extend(info.interfaces.iter().rev().copied());
        let mut visited = std::collections::BTreeSet::new();
        while let Some(class) = pending.pop() {
            if !visited.insert(class) {
                continue;
            }
            let info = self.class(class)?;
            if let Some(field) = info.declared_fields.iter().find(|&&id| {
                fields
                    .get(id)
                    .is_some_and(|field| field.name == name && field.descriptor == descriptor)
            }) {
                return Some(*field);
            }
            if !info.is_interface {
                pending.extend(info.superclass);
            }
            pending.extend(info.interfaces.iter().rev().copied());
        }
        None
    }
}

fn resolve_symbolic_method(
    environment: &ClassEnvironment,
    owner: ClassId,
    name: &[u8],
    descriptor: &[u8],
) -> Option<(ClassId, usize)> {
    if name == b"<clinit>" {
        return None;
    }
    fn visit(
        environment: &ClassEnvironment,
        class: ClassId,
        name: &[u8],
        descriptor: &[u8],
        visited: &mut Vec<ClassId>,
    ) -> Option<(ClassId, usize)> {
        if visited.contains(&class) {
            return None;
        }
        visited.push(class);
        let info = environment.class(class)?;
        if let Some(index) = info
            .methods
            .iter()
            .position(|method| method.name == name && method.descriptor == descriptor)
        {
            return Some((class, index));
        }
        if let Some(parent) = info.superclass {
            if let Some(found) = visit(environment, parent, name, descriptor, visited) {
                return Some(found);
            }
        }
        for interface in &info.interfaces {
            if let Some(found) = visit(environment, *interface, name, descriptor, visited) {
                return Some(found);
            }
        }
        None
    }
    visit(environment, owner, name, descriptor, &mut Vec::new())
}

fn select_class_implementation(
    environment: &ClassEnvironment,
    receiver_class: ClassId,
    name: &[u8],
    descriptor: &[u8],
) -> Option<(ClassId, usize)> {
    select_instance_method(environment, receiver_class, name, descriptor, None)
}

fn select_instance_method(
    environment: &ClassEnvironment,
    receiver_class: ClassId,
    name: &[u8],
    descriptor: &[u8],
    required_package: Option<ClassId>,
) -> Option<(ClassId, usize)> {
    let mut current = Some(receiver_class);
    while let Some(class) = current {
        let info = environment.class(class)?;
        current = info.superclass;
        if required_package.is_some_and(|owner| !same_runtime_package(environment, owner, class)) {
            continue;
        }
        if let Some(index) = info.methods.iter().position(|method| {
            method.name == name
                && method.descriptor == descriptor
                && method.access_flags & (0x0008 | 0x0002) == 0
        }) {
            return Some((class, index));
        }
    }
    None
}

fn is_callback_descriptor(descriptor: &[u8]) -> bool {
    matches!(
        descriptor,
        b"()V" | b"(I)V" | b"(Z)V" | b"(II)V" | b"(Ljavax/microedition/lcdui/Graphics;)V"
    )
}

fn callback_member(
    environment: &ClassEnvironment,
    callback: &CallbackEntry<'_>,
) -> Result<(ClassId, usize), PrepareError> {
    let receiver = environment
        .id_for_name(callback.receiver_class)
        .and_then(|id| environment.class(id))
        .ok_or_else(|| error(0, PrepareErrorKind::InvalidClassReference))?;
    if !matches!(receiver.id, ClassId::User(_))
        || receiver.access_flags & 0x0001 == 0
        || receiver.is_interface
        || receiver.is_abstract
    {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("callback receiver must be a concrete guest class"),
        ));
    }
    if !is_callback_descriptor(callback.descriptor)
        || method_name_kind(callback.name, 0)? != MethodNameKind::Ordinary
    {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod(
                "callback descriptor outside the admitted argument shapes",
            ),
        ));
    }
    let (owner, index) =
        select_class_implementation(environment, receiver.id, callback.name, callback.descriptor)
            .ok_or_else(|| error(0, PrepareErrorKind::MethodNotFound))?;
    let declaration = &environment.class(owner).expect("selected owner").methods[index];
    if !is_host_callback_access(declaration.access_flags) {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod(
                "callback must be public or protected, concrete and unsynchronized",
            ),
        ));
    }
    Ok((owner, index))
}

fn is_host_callback_access(flags: u16) -> bool {
    const ACC_FINAL: u16 = 0x0010;
    matches!(flags & !ACC_FINAL, 0x0001 | 0x0004)
}

fn reject_protected_guest_call(flags: u16, pc: usize) -> Result<(), PrepareError> {
    if is_protected_method(flags) {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("protected guest invocation unsupported"),
        ));
    }
    Ok(())
}

type ReferenceMethodShape = (Vec<ValueType>, ReturnType, Vec<Option<ClassId>>);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ValueType {
    Int,
    Long,
    Float,
    Double,
    Reference(ClassId),
}

impl ValueType {
    fn local_slots(self) -> usize {
        if matches!(self, Self::Long | Self::Double) {
            2
        } else {
            1
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VerificationValue {
    Int,
    Long,
    Float,
    Double,
    WideTail,
    Reference(ClassId),
    Null,
    Uninitialized { site: usize, class: ClassId },
    UninitializedThis(ClassId),
}

impl VerificationValue {
    fn is_wide(self) -> bool {
        matches!(self, Self::Long | Self::Double)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReturnType {
    Int,
    Long,
    Float,
    Double,
    Reference(ClassId),
    Void,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Instruction {
    pc: usize,
    op: Op,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ExceptionHandlerProgram {
    start_pc: usize,
    end_pc: usize,
    handler_index: usize,
    catch_class: Option<ClassId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct MethodProgram {
    instructions: Vec<Instruction>,
    code_len: usize,
    max_stack: usize,
    max_locals: usize,
    parameters: Vec<ValueType>,
    return_type: ReturnType,
    owner: ClassId,
    access_flags: u16,
    is_static: bool,
    constructor: bool,
    name: Vec<u8>,
    descriptor: Vec<u8>,
    exception_handlers: Vec<ExceptionHandlerProgram>,
    native_hook: Option<HostOperation>,
    switches: Vec<SwitchProgram>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CallKind {
    Virtual,
    Interface,
    Special,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CallSiteProgram {
    owner: ClassId,
    kind: CallKind,
    name: Vec<u8>,
    descriptor: Vec<u8>,
    parameters: Vec<ValueType>,
    return_type: ReturnType,
    targets: Vec<(ClassId, usize)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FieldProgram {
    owner: ClassId,
    name: Vec<u8>,
    descriptor: Vec<u8>,
    value_type: ValueType,
    constant_value: Option<Value>,
    access_flags: u16,
    is_static: bool,
    slot: usize,
}

impl FieldProgram {
    fn initial_value(&self) -> Value {
        self.constant_value
            .map(|value| self.normalize_store_value(value))
            .unwrap_or_else(|| default_value(self.value_type))
    }

    fn normalize_store_value(&self, value: Value) -> Value {
        match (self.descriptor.as_slice(), value) {
            (b"Z", Value::Int(raw)) => Value::Int(raw & 1),
            (b"B", Value::Int(raw)) => Value::Int(i32::from(raw as i8)),
            (b"C", Value::Int(raw)) => Value::Int(i32::from(raw as u16)),
            (b"S", Value::Int(raw)) => Value::Int(i32::from(raw as i16)),
            _ => value,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntProgram {
    methods: Vec<MethodProgram>,
    entry: usize,
    entries: Vec<usize>,
    fields: Vec<FieldProgram>,
    call_sites: Vec<CallSiteProgram>,
    class_environment: ClassEnvironment,
    string_literals: Vec<JavaString>,
    checkpoint_identity: Option<ProgramIdentity>,
}

#[derive(Clone, PartialEq, Eq)]
struct FrameShape {
    stack: Vec<VerificationValue>,
    locals: Vec<Option<VerificationValue>>,
    constructor_super_initialized: bool,
}

#[derive(Clone, Copy)]
struct OpcodeAdmission {
    calls: bool,
    references: bool,
    monitors: bool,
}

fn error(pc: usize, kind: PrepareErrorKind) -> PrepareError {
    PrepareError { pc, kind }
}

fn parameter_local_slots(parameters: &[ValueType], has_receiver: bool) -> usize {
    parameters
        .iter()
        .map(|parameter| parameter.local_slots())
        .sum::<usize>()
        + usize::from(has_receiver)
}

fn verification_stack_words(stack: &[VerificationValue]) -> usize {
    stack
        .iter()
        .map(|value| usize::from(value.is_wide()) + 1)
        .sum()
}

fn runtime_stack_words(stack: &[Value]) -> usize {
    stack
        .iter()
        .map(|value| usize::from(value.is_wide()) + 1)
        .sum()
}

fn stack_group_start<T>(
    stack: &[T],
    mut words: u8,
    is_wide: impl Fn(&T) -> bool,
) -> Result<usize, PrepareErrorKind> {
    let mut start = stack.len();
    while words != 0 {
        start = start
            .checked_sub(1)
            .ok_or(PrepareErrorKind::StackUnderflow)?;
        let width = 1 + u8::from(is_wide(&stack[start]));
        words = words
            .checked_sub(width)
            .ok_or(PrepareErrorKind::TypeMismatch)?;
    }
    Ok(start)
}

fn apply_stack_operation<T: Copy>(
    op: Op,
    stack: &mut Vec<T>,
    is_wide: impl Fn(&T) -> bool,
) -> Result<(), PrepareErrorKind> {
    // JVM stack instructions address one- or two-word groups. A group boundary
    // may fall between values but may never split a long or double.
    let (words, beneath) = match op {
        Op::Pop | Op::Duplicate => (1, 0),
        Op::Pop2 | Op::Duplicate2 => (2, 0),
        Op::DuplicateUnder { words, beneath } => (words, beneath),
        Op::Swap => (1, 1),
        _ => unreachable!("typed stack operation"),
    };
    let top = stack_group_start(stack, words, &is_wide)?;
    let base = stack_group_start(&stack[..top], beneath, is_wide)?;
    match op {
        Op::Pop | Op::Pop2 => stack.truncate(top),
        Op::Swap => stack.swap(base, top),
        _ => {
            let copied = stack.len() - top;
            stack.extend_from_within(top..);
            if base != top {
                stack[base..].rotate_right(copied);
            }
        }
    }
    Ok(())
}

fn operand(bytes: &[u8], at: usize, offset: usize) -> Result<u8, PrepareError> {
    bytes
        .get(offset)
        .copied()
        .ok_or_else(|| error(at, PrepareErrorKind::TruncatedOperand))
}

fn branch_target(bytes: &[u8], at: usize) -> Result<usize, PrepareError> {
    let hi = operand(bytes, at, at + 1)?;
    let lo = operand(bytes, at, at + 2)?;
    let offset = i16::from_be_bytes([hi, lo]) as i32;
    let target = at as i32 + offset;
    if target < 0 || target >= bytes.len() as i32 {
        return Err(error(at, PrepareErrorKind::InvalidBranchTarget));
    }
    Ok(target as usize)
}

impl MethodProgram {
    fn decode(code: &Code<'_>, arguments: usize, allow_calls: bool) -> Result<Self, PrepareError> {
        Self::decode_typed(
            code,
            vec![ValueType::Int; arguments],
            ReturnType::Int,
            ClassId::User(0),
            false,
            allow_calls,
            false,
        )
    }

    fn decode_typed(
        code: &Code<'_>,
        parameters: Vec<ValueType>,
        return_type: ReturnType,
        owner: ClassId,
        constructor: bool,
        allow_calls: bool,
        allow_reference_ops: bool,
    ) -> Result<Self, PrepareError> {
        Self::decode_typed_with_admission(
            code,
            parameters,
            return_type,
            owner,
            constructor,
            OpcodeAdmission {
                calls: allow_calls,
                references: allow_reference_ops,
                monitors: false,
            },
            !constructor,
        )
    }

    fn decode_typed_with_admission(
        code: &Code<'_>,
        parameters: Vec<ValueType>,
        return_type: ReturnType,
        owner: ClassId,
        constructor: bool,
        admission: OpcodeAdmission,
        is_static: bool,
    ) -> Result<Self, PrepareError> {
        let OpcodeAdmission {
            calls: allow_calls,
            references: allow_reference_ops,
            monitors: allow_monitor_ops,
        } = admission;
        let bytes = code.instructions;
        let max_stack = code.max_stack as usize;
        let max_locals = code.max_locals as usize;
        let local_limit = if allow_reference_ops {
            MAX_TYPED_LOCALS
        } else {
            MAX_LEGACY_LOCALS
        };
        if bytes.len() > MAX_CODE || max_stack > MAX_STACK || max_locals > local_limit {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("resource budget exceeded"),
            ));
        }
        if code.exceptions.len() > MAX_EXCEPTION_HANDLERS {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedExceptionHandler("handler count limit"),
            ));
        }
        let local_arguments = parameter_local_slots(&parameters, !is_static);
        if max_locals < local_arguments {
            return Err(error(0, PrepareErrorKind::InvalidLocal));
        }

        // Decode every byte, including unreachable regions, and record only
        // opcode boundaries. Branch operands are PC-relative to their opcodes.
        let mut instructions = Vec::new();
        let mut switches = Vec::new();
        let mut pc_to_index = vec![None; bytes.len()];
        let mut pc = 0;
        while pc < bytes.len() {
            let at = pc;
            pc_to_index[at] = Some(instructions.len());
            let opcode = bytes[pc];
            pc += 1;
            let op = match opcode {
                0x02..=0x08 => Op::Push(opcode as i32 - 3),
                0x09..=0x0a if allow_reference_ops => Op::PushLong(i64::from(opcode - 0x09)),
                0x0b..=0x0d if allow_reference_ops => {
                    Op::PushFloat(f32::from(opcode - 0x0b).to_bits())
                }
                0x0e..=0x0f if allow_reference_ops => {
                    Op::PushDouble(f64::from(opcode - 0x0e).to_bits())
                }
                0x12 if allow_reference_ops => {
                    let index = operand(bytes, at, pc)?;
                    pc += 1;
                    Op::LoadConstant(u16::from(index))
                }
                0x13 if allow_reference_ops => {
                    let hi = operand(bytes, at, pc)?;
                    let lo = operand(bytes, at, pc + 1)?;
                    pc += 2;
                    Op::LoadConstant(u16::from_be_bytes([hi, lo]))
                }
                0x14 if allow_reference_ops => {
                    let hi = operand(bytes, at, pc)?;
                    let lo = operand(bytes, at, pc + 1)?;
                    pc += 2;
                    Op::WideConstant(u16::from_be_bytes([hi, lo]))
                }
                0x10 => {
                    let value = operand(bytes, at, pc)? as i8 as i32;
                    pc += 1;
                    Op::Push(value)
                }
                0x11 => {
                    let hi = operand(bytes, at, pc)?;
                    let lo = operand(bytes, at, pc + 1)?;
                    pc += 2;
                    Op::Push(i16::from_be_bytes([hi, lo]) as i32)
                }
                0x15..=0x19 | 0x36..=0x3a | 0x84 | 0xc4
                    if allow_reference_ops || matches!(opcode, 0x15 | 0x36 | 0x84) =>
                {
                    let wide = opcode == 0xc4;
                    let local_opcode = if wide {
                        let modified = operand(bytes, at, pc)?;
                        pc += 1;
                        // JVMS Second Edition, wide. CLDC subroutines require
                        // inlining, so the ret form remains outside admission.
                        if !matches!(modified, 0x15..=0x19 | 0x36..=0x3a | 0x84) {
                            return Err(error(at, PrepareErrorKind::UnsupportedOpcode(opcode)));
                        }
                        modified
                    } else {
                        opcode
                    };
                    let first = operand(bytes, at, pc)?;
                    pc += 1;
                    let index = if wide {
                        let second = operand(bytes, at, pc)?;
                        pc += 1;
                        usize::from(u16::from_be_bytes([first, second]))
                    } else {
                        usize::from(first)
                    };
                    match local_opcode {
                        0x15 => Op::LoadInt(index),
                        0x16 => Op::LoadLong(index),
                        0x17 => Op::LoadFloat(index),
                        0x18 => Op::LoadDouble(index),
                        0x19 => Op::LoadReference(index),
                        0x36 => Op::StoreInt(index),
                        0x37 => Op::StoreLong(index),
                        0x38 => Op::StoreFloat(index),
                        0x39 => Op::StoreDouble(index),
                        0x3a => Op::StoreReference(index),
                        0x84 => {
                            let first = operand(bytes, at, pc)?;
                            pc += 1;
                            let change = if wide {
                                let second = operand(bytes, at, pc)?;
                                pc += 1;
                                i32::from(i16::from_be_bytes([first, second]))
                            } else {
                                i32::from(first as i8)
                            };
                            Op::Increment(index, change)
                        }
                        _ => unreachable!("admitted local opcode"),
                    }
                }
                0x1a..=0x1d => Op::LoadInt((opcode - 0x1a) as usize),
                0x1e..=0x21 if allow_reference_ops => Op::LoadLong((opcode - 0x1e) as usize),
                0x22..=0x25 if allow_reference_ops => Op::LoadFloat((opcode - 0x22) as usize),
                0x26..=0x29 if allow_reference_ops => Op::LoadDouble((opcode - 0x26) as usize),
                0x2a..=0x2d if allow_reference_ops => Op::LoadReference((opcode - 0x2a) as usize),
                0x3b..=0x3e => Op::StoreInt((opcode - 0x3b) as usize),
                0x3f..=0x42 if allow_reference_ops => Op::StoreLong((opcode - 0x3f) as usize),
                0x43..=0x46 if allow_reference_ops => Op::StoreFloat((opcode - 0x43) as usize),
                0x47..=0x4a if allow_reference_ops => Op::StoreDouble((opcode - 0x47) as usize),
                0x4b..=0x4e if allow_reference_ops => Op::StoreReference((opcode - 0x4b) as usize),
                0x2e if allow_reference_ops => Op::ArrayLoad(ArrayKind::Int),
                0x2f if allow_reference_ops => Op::ArrayLoad(ArrayKind::Long),
                0x30 if allow_reference_ops => Op::ArrayLoad(ArrayKind::Float),
                0x31 if allow_reference_ops => Op::ArrayLoad(ArrayKind::Double),
                0x32 if allow_reference_ops => Op::ArrayLoad(ArrayKind::Reference),
                0x33 if allow_reference_ops => Op::ArrayLoad(ArrayKind::Byte),
                0x34 if allow_reference_ops => Op::ArrayLoad(ArrayKind::Char),
                0x35 if allow_reference_ops => Op::ArrayLoad(ArrayKind::Short),
                0x4f if allow_reference_ops => Op::ArrayStore(ArrayKind::Int),
                0x50 if allow_reference_ops => Op::ArrayStore(ArrayKind::Long),
                0x51 if allow_reference_ops => Op::ArrayStore(ArrayKind::Float),
                0x52 if allow_reference_ops => Op::ArrayStore(ArrayKind::Double),
                0x53 if allow_reference_ops => Op::ArrayStore(ArrayKind::Reference),
                0x54 if allow_reference_ops => Op::ArrayStore(ArrayKind::Byte),
                0x55 if allow_reference_ops => Op::ArrayStore(ArrayKind::Char),
                0x56 if allow_reference_ops => Op::ArrayStore(ArrayKind::Short),
                0x91 if allow_reference_ops => Op::IntToByte,
                0x92 if allow_reference_ops => Op::IntToChar,
                0x93 if allow_reference_ops => Op::IntToShort,
                0xbc if allow_reference_ops => {
                    let atype = operand(bytes, at, pc)?;
                    pc += 1;
                    Op::NewArray(match atype {
                        4 => ArrayKind::Boolean,
                        5 => ArrayKind::Char,
                        8 => ArrayKind::Byte,
                        9 => ArrayKind::Short,
                        10 => ArrayKind::Int,
                        11 => ArrayKind::Long,
                        6 => ArrayKind::Float,
                        7 => ArrayKind::Double,
                        _ => {
                            return Err(error(
                                at,
                                PrepareErrorKind::UnsupportedMethod(
                                    "unsupported newarray element type",
                                ),
                            ))
                        }
                    })
                }
                0xbe if allow_reference_ops => Op::ArrayLength,
                0x60 => Op::Add,
                0x64 => Op::Subtract,
                0x68 => Op::Multiply,
                0x6c if allow_reference_ops => Op::Divide,
                0x70 if allow_reference_ops => Op::Remainder,
                0x74 if allow_reference_ops => Op::Negate,
                0x61 if allow_reference_ops => Op::AddLong,
                0x65 if allow_reference_ops => Op::SubtractLong,
                0x69 if allow_reference_ops => Op::MultiplyLong,
                0x6d if allow_reference_ops => Op::DivideLong,
                0x71 if allow_reference_ops => Op::RemainderLong,
                0x75 if allow_reference_ops => Op::NegateLong,
                0x62 if allow_reference_ops => Op::AddFloat,
                0x66 if allow_reference_ops => Op::SubtractFloat,
                0x6a if allow_reference_ops => Op::MultiplyFloat,
                0x6e if allow_reference_ops => Op::DivideFloat,
                0x72 if allow_reference_ops => Op::RemainderFloat,
                0x76 if allow_reference_ops => Op::NegateFloat,
                0x63 if allow_reference_ops => Op::AddDouble,
                0x67 if allow_reference_ops => Op::SubtractDouble,
                0x6b if allow_reference_ops => Op::MultiplyDouble,
                0x6f if allow_reference_ops => Op::DivideDouble,
                0x73 if allow_reference_ops => Op::RemainderDouble,
                0x77 if allow_reference_ops => Op::NegateDouble,
                0x78 if allow_reference_ops => Op::ShiftLeft,
                0x79 if allow_reference_ops => Op::ShiftLeftLong,
                0x7a if allow_reference_ops => Op::ShiftRight,
                0x7b if allow_reference_ops => Op::ShiftRightLong,
                0x7c if allow_reference_ops => Op::UnsignedShiftRight,
                0x7d if allow_reference_ops => Op::UnsignedShiftRightLong,
                0x7e if allow_reference_ops => Op::And,
                0x7f if allow_reference_ops => Op::AndLong,
                0x80 if allow_reference_ops => Op::Or,
                0x81 if allow_reference_ops => Op::OrLong,
                0x82 if allow_reference_ops => Op::Xor,
                0x83 if allow_reference_ops => Op::XorLong,
                0x85 if allow_reference_ops => Op::IntToLong,
                0x86 if allow_reference_ops => Op::IntToFloat,
                0x88 if allow_reference_ops => Op::LongToInt,
                0x89 if allow_reference_ops => Op::LongToFloat,
                0x8b if allow_reference_ops => Op::FloatToInt,
                0x8c if allow_reference_ops => Op::FloatToLong,
                0x87 if allow_reference_ops => Op::IntToDouble,
                0x8a if allow_reference_ops => Op::LongToDouble,
                0x8d if allow_reference_ops => Op::FloatToDouble,
                0x8e if allow_reference_ops => Op::DoubleToInt,
                0x8f if allow_reference_ops => Op::DoubleToLong,
                0x90 if allow_reference_ops => Op::DoubleToFloat,
                0x94 if allow_reference_ops => Op::CompareLong,
                0x95 if allow_reference_ops => Op::CompareFloat { nan_result: -1 },
                0x96 if allow_reference_ops => Op::CompareFloat { nan_result: 1 },
                0x97 if allow_reference_ops => Op::CompareDouble { nan_result: -1 },
                0x98 if allow_reference_ops => Op::CompareDouble { nan_result: 1 },
                0x99..=0x9e if allow_reference_ops => {
                    let condition = match opcode {
                        0x99 => Comparison::Equal,
                        0x9a => Comparison::NotEqual,
                        0x9b => Comparison::Less,
                        0x9c => Comparison::GreaterOrEqual,
                        0x9d => Comparison::Greater,
                        _ => Comparison::LessOrEqual,
                    };
                    pc += 2;
                    Op::ZeroBranch(condition, branch_target(bytes, at)?)
                }
                0x9f..=0xa4 => {
                    let condition = match opcode {
                        0x9f => Comparison::Equal,
                        0xa0 => Comparison::NotEqual,
                        0xa1 => Comparison::Less,
                        0xa2 => Comparison::GreaterOrEqual,
                        0xa3 => Comparison::Greater,
                        _ => Comparison::LessOrEqual,
                    };
                    pc += 2;
                    Op::CompareBranch(condition, branch_target(bytes, at)?)
                }
                0xa5..=0xa6 if allow_reference_ops => {
                    let condition = if opcode == 0xa5 {
                        Comparison::Equal
                    } else {
                        Comparison::NotEqual
                    };
                    pc += 2;
                    Op::ReferenceCompareBranch(condition, branch_target(bytes, at)?)
                }
                0xa7 => {
                    pc += 2;
                    Op::Goto(branch_target(bytes, at)?)
                }
                0xaa | 0xab if allow_reference_ops => {
                    let (table, end) = SwitchProgram::decode(bytes, at, opcode)?;
                    pc = end;
                    let id = switches.len();
                    switches.push(table);
                    Op::Switch(id)
                }
                0xac => Op::ReturnInt,
                0xae if allow_reference_ops => Op::ReturnFloat,
                0xaf if allow_reference_ops => Op::ReturnDouble,
                0xad if allow_reference_ops => Op::ReturnLong,
                0xb0 if allow_reference_ops => Op::ReturnReference,
                0xb1 if allow_reference_ops => Op::ReturnVoid,
                0xb2..=0xb5 if allow_reference_ops => {
                    let hi = operand(bytes, at, pc)?;
                    let lo = operand(bytes, at, pc + 1)?;
                    pc += 2;
                    let index = u16::from_be_bytes([hi, lo]);
                    match opcode {
                        0xb2 => Op::GetStatic(index as usize),
                        0xb3 => Op::PutStatic(index as usize),
                        0xb4 => Op::GetField(index as usize, owner),
                        _ => Op::PutField(index as usize, owner),
                    }
                }
                0xb8 if allow_calls => {
                    let hi = operand(bytes, at, pc)?;
                    let lo = operand(bytes, at, pc + 1)?;
                    pc += 2;
                    Op::Invoke(u16::from_be_bytes([hi, lo]))
                }
                0xb7 if allow_reference_ops => {
                    let hi = operand(bytes, at, pc)?;
                    let lo = operand(bytes, at, pc + 1)?;
                    pc += 2;
                    Op::InvokeSpecial(u16::from_be_bytes([hi, lo]))
                }
                0xb6 if allow_reference_ops => {
                    let hi = operand(bytes, at, pc)?;
                    let lo = operand(bytes, at, pc + 1)?;
                    pc += 2;
                    Op::InvokeVirtual(u16::from_be_bytes([hi, lo]))
                }
                0xb9 if allow_reference_ops => {
                    let hi = operand(bytes, at, pc)?;
                    let lo = operand(bytes, at, pc + 1)?;
                    let count = operand(bytes, at, pc + 2)?;
                    let reserved = operand(bytes, at, pc + 3)?;
                    pc += 4;
                    Op::InvokeInterface {
                        index: u16::from_be_bytes([hi, lo]),
                        count,
                        reserved,
                    }
                }
                0xbd if allow_reference_ops => {
                    let hi = operand(bytes, at, pc)?;
                    let lo = operand(bytes, at, pc + 1)?;
                    pc += 2;
                    Op::NewReferenceArrayConstant(u16::from_be_bytes([hi, lo]))
                }
                0xc5 if allow_reference_ops => {
                    let hi = operand(bytes, at, pc)?;
                    let lo = operand(bytes, at, pc + 1)?;
                    let dimensions = operand(bytes, at, pc + 2)?;
                    pc += 3;
                    Op::NewMultiArrayConstant {
                        index: u16::from_be_bytes([hi, lo]),
                        dimensions,
                    }
                }
                0xbb if allow_reference_ops => {
                    let hi = operand(bytes, at, pc)?;
                    let lo = operand(bytes, at, pc + 1)?;
                    pc += 2;
                    Op::New(u16::from_be_bytes([hi, lo]))
                }
                0xc0..=0xc1 if allow_reference_ops => {
                    let hi = operand(bytes, at, pc)?;
                    let lo = operand(bytes, at, pc + 1)?;
                    pc += 2;
                    let index = u16::from_be_bytes([hi, lo]);
                    if opcode == 0xc0 {
                        Op::CheckCastConstant(index)
                    } else {
                        Op::InstanceOfConstant(index)
                    }
                }
                0xc2 if allow_monitor_ops => Op::MonitorEnter,
                0xc3 if allow_monitor_ops => Op::MonitorExit,
                0xbf if allow_reference_ops => Op::Throw,
                0x57 if allow_reference_ops => Op::Pop,
                0x58 if allow_reference_ops => Op::Pop2,
                0x59 if allow_reference_ops => Op::Duplicate,
                0x5a if allow_reference_ops => Op::DuplicateUnder {
                    words: 1,
                    beneath: 1,
                },
                0x5b if allow_reference_ops => Op::DuplicateUnder {
                    words: 1,
                    beneath: 2,
                },
                0x5c if allow_reference_ops => Op::Duplicate2,
                0x5d if allow_reference_ops => Op::DuplicateUnder {
                    words: 2,
                    beneath: 1,
                },
                0x5e if allow_reference_ops => Op::DuplicateUnder {
                    words: 2,
                    beneath: 2,
                },
                0x5f if allow_reference_ops => Op::Swap,
                0x01 if allow_reference_ops => Op::PushNull,
                0xc6..=0xc7 if allow_reference_ops => {
                    pc += 2;
                    Op::NullBranch(opcode == 0xc6, branch_target(bytes, at)?)
                }
                _ => return Err(error(at, PrepareErrorKind::UnsupportedOpcode(opcode))),
            };
            if matches!(
                op,
                Op::LoadInt(i)
                    | Op::StoreInt(i)
                    | Op::LoadFloat(i)
                    | Op::StoreFloat(i)
                    | Op::LoadReference(i)
                    | Op::StoreReference(i)
                    | Op::Increment(i, _)
                    if i >= max_locals
            ) {
                return Err(error(at, PrepareErrorKind::InvalidLocal));
            }
            if matches!(op, Op::LoadLong(i) | Op::StoreLong(i) | Op::LoadDouble(i) | Op::StoreDouble(i)
                if i.checked_add(1).is_none_or(|tail| tail >= max_locals))
            {
                return Err(error(at, PrepareErrorKind::InvalidLocal));
            }
            instructions.push(Instruction { pc: at, op });
        }

        // Replace bytecode targets with indices only after all boundaries are known.
        for instruction in &mut instructions {
            if let Op::Switch(id) = instruction.op {
                switches[id].resolve_targets(&pc_to_index, instruction.pc)?;
                continue;
            }
            let target = match &mut instruction.op {
                Op::CompareBranch(_, target)
                | Op::ZeroBranch(_, target)
                | Op::ReferenceCompareBranch(_, target)
                | Op::NullBranch(_, target)
                | Op::Goto(target) => target,
                _ => continue,
            };
            *target = pc_to_index[*target]
                .ok_or_else(|| error(instruction.pc, PrepareErrorKind::InvalidBranchTarget))?;
        }

        let mut exception_handlers = Vec::with_capacity(code.exceptions.len());
        for handler in &code.exceptions {
            let start_pc = handler.start_pc as usize;
            let end_pc = handler.end_pc as usize;
            let handler_pc = handler.handler_pc as usize;
            if start_pc >= end_pc || end_pc > bytes.len() {
                return Err(error(start_pc, PrepareErrorKind::InvalidExceptionHandler));
            }
            pc_to_index
                .get(start_pc)
                .copied()
                .flatten()
                .ok_or_else(|| error(start_pc, PrepareErrorKind::InvalidExceptionHandler))?;
            if end_pc != bytes.len() {
                pc_to_index
                    .get(end_pc)
                    .copied()
                    .flatten()
                    .ok_or_else(|| error(end_pc, PrepareErrorKind::InvalidExceptionHandler))?;
            }
            let handler_index = pc_to_index
                .get(handler_pc)
                .copied()
                .flatten()
                .ok_or_else(|| error(handler_pc, PrepareErrorKind::InvalidExceptionHandler))?;
            if max_stack == 0 {
                return Err(error(handler_pc, PrepareErrorKind::StackOverflow));
            }
            exception_handlers.push(ExceptionHandlerProgram {
                start_pc,
                end_pc,
                handler_index,
                catch_class: (handler.catch_type != 0).then_some(ClassId::Throwable),
            });
        }

        if instructions.is_empty() {
            return Err(error(0, PrepareErrorKind::MissingReturn));
        }

        Ok(Self {
            instructions,
            code_len: bytes.len(),
            max_stack,
            max_locals,
            parameters,
            return_type,
            owner,
            access_flags: if is_static { 0x0009 } else { 0x0001 },
            is_static,
            constructor,
            name: Vec::new(),
            descriptor: Vec::new(),
            exception_handlers,
            native_hook: None,
            switches,
        })
    }

    #[cfg(test)]
    fn validate(
        &self,
        methods: &[MethodProgram],
        fields: &[FieldProgram],
    ) -> Result<(), PrepareError> {
        self.validate_with_environment(
            methods,
            fields,
            &ClassEnvironment::test_environment(),
            &[],
            &[],
        )
    }

    fn validate_with_environment(
        &self,
        methods: &[MethodProgram],
        fields: &[FieldProgram],
        environment: &ClassEnvironment,
        call_sites: &[CallSiteProgram],
        stack_map: &[stack_map::Frame],
    ) -> Result<(), PrepareError> {
        for handler in &self.exception_handlers {
            let start = self
                .instructions
                .partition_point(|instruction| instruction.pc < handler.start_pc);
            let end = self
                .instructions
                .partition_point(|instruction| instruction.pc < handler.end_pc);
            // Guest constructors and the supported bootstrap constructors can
            // unwind into these ranges. Uninitialized local aliases are still
            // rejected by the data-flow pass.
            if self.instructions[start..end].iter().any(|instruction| {
                matches!(instruction.op, Op::Call(id) if methods.get(id).is_some_and(|method| {
                    method.constructor
                        && !matches!(
                            method.owner,
                            ClassId::User(_)
                                | ClassId::String
                                | ClassId::StringBuffer
                                | ClassId::BoxedLong
                                | ClassId::BoxedInteger
                                | ClassId::TextField
                                | ClassId::ChoiceGroup
                                | ClassId::NumberFormatException
                        )
                        && !checked_exception::is_class(method.owner)
                        && !byte_io::is_class(method.owner)
                        && !byte_input::is_class(method.owner)
                        && method.owner != ClassId::DataInputStream
                        && method.owner != ClassId::DataOutputStream
                        && method.owner != ClassId::PrintStream
                }))
            }) {
                return Err(error(
                    handler.start_pc,
                    PrepareErrorKind::UnsupportedExceptionHandler(
                        "protected constructor invocation unsupported",
                    ),
                ));
            }
        }
        let positions: Vec<_> = stack_map.iter().map(|frame| frame.position).collect();
        let inferred = self.validate_at_positions_with_environment(
            methods,
            fields,
            &positions,
            environment,
            call_sites,
        )?;
        stack_map::check(self, stack_map, &inferred)
    }

    /// Validate the method with the same data-flow analysis used at prepare
    /// time, returning only requested instruction-entry facts. Checkpoint
    /// validation uses this to avoid retaining dense verifier state per method.
    #[cfg(test)]
    fn validate_at_positions(
        &self,
        methods: &[MethodProgram],
        fields: &[FieldProgram],
        requested_positions: &[usize],
    ) -> Result<Vec<FrameShape>, PrepareError> {
        self.validate_at_positions_with_environment(
            methods,
            fields,
            requested_positions,
            &ClassEnvironment::test_environment(),
            &[],
        )
    }

    fn validate_at_positions_with_environment(
        &self,
        methods: &[MethodProgram],
        fields: &[FieldProgram],
        requested_positions: &[usize],
        environment: &ClassEnvironment,
        call_sites: &[CallSiteProgram],
    ) -> Result<Vec<FrameShape>, PrepareError> {
        let instructions = &self.instructions;
        let mut entry = FrameShape {
            stack: Vec::new(),
            locals: vec![None; self.max_locals],
            constructor_super_initialized: self.constructor
                && environment
                    .class(self.owner)
                    .is_some_and(|class| class.superclass.is_none()),
        };
        let mut first_parameter = 0;
        if !self.is_static {
            entry.locals[0] = Some(if self.constructor {
                VerificationValue::UninitializedThis(self.owner)
            } else {
                VerificationValue::Reference(self.owner)
            });
            first_parameter = 1;
        }
        for parameter in &self.parameters {
            entry.locals[first_parameter] = Some(verification_value_type(*parameter));
            if parameter.local_slots() == 2 {
                entry.locals[first_parameter + 1] = Some(VerificationValue::WideTail);
            }
            first_parameter += parameter.local_slots();
        }

        let mut states = vec![None::<FrameShape>; instructions.len()];
        states[0] = Some(entry);
        let mut pending = VecDeque::from([0]);
        let mut has_return = false;
        let mut has_throw = false;
        while let Some(index) = pending.pop_front() {
            let instruction = &instructions[index];
            let mut out = states[index].as_ref().expect("queued state").clone();
            let successors = match instruction.op {
                Op::Push(_) => {
                    out.stack.push(VerificationValue::Int);
                    vec![index + 1]
                }
                Op::PushLong(_) => {
                    out.stack.push(VerificationValue::Long);
                    vec![index + 1]
                }
                Op::PushFloat(_) => {
                    out.stack.push(VerificationValue::Float);
                    vec![index + 1]
                }
                Op::PushDouble(_) => {
                    out.stack.push(VerificationValue::Double);
                    vec![index + 1]
                }
                Op::PushNull => {
                    out.stack.push(VerificationValue::Null);
                    vec![index + 1]
                }
                Op::LoadInt(local) | Op::LoadFloat(local) => {
                    let value = out.locals[local].ok_or_else(|| {
                        error(instruction.pc, PrepareErrorKind::UninitializedLocal)
                    })?;
                    let expected = match instruction.op {
                        Op::LoadFloat(_) => VerificationValue::Float,
                        _ => VerificationValue::Int,
                    };
                    if value != expected {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(value);
                    vec![index + 1]
                }
                Op::LoadLong(local) | Op::LoadDouble(local) => {
                    let expected = if matches!(instruction.op, Op::LoadLong(_)) {
                        VerificationValue::Long
                    } else {
                        VerificationValue::Double
                    };
                    if out.locals[local] != Some(expected)
                        || out.locals[local + 1] != Some(VerificationValue::WideTail)
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::UninitializedLocal));
                    }
                    out.stack.push(expected);
                    vec![index + 1]
                }
                Op::LoadReference(local) => {
                    let value = out.locals[local].ok_or_else(|| {
                        error(instruction.pc, PrepareErrorKind::UninitializedLocal)
                    })?;
                    if !is_reference_value(value) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(value);
                    vec![index + 1]
                }
                Op::StoreInt(local) | Op::StoreFloat(local) => {
                    let value = pop_type(&mut out.stack, instruction.pc)?;
                    let expected = match instruction.op {
                        Op::StoreFloat(_) => VerificationValue::Float,
                        _ => VerificationValue::Int,
                    };
                    if value != expected {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    store_verifier_local(&mut out.locals, local, value, 1);
                    vec![index + 1]
                }
                Op::StoreLong(local) | Op::StoreDouble(local) => {
                    let expected = if matches!(instruction.op, Op::StoreLong(_)) {
                        VerificationValue::Long
                    } else {
                        VerificationValue::Double
                    };
                    if pop_type(&mut out.stack, instruction.pc)? != expected {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    store_verifier_local(&mut out.locals, local, expected, 2);
                    vec![index + 1]
                }
                Op::StoreReference(local) => {
                    let value = pop_type(&mut out.stack, instruction.pc)?;
                    if !is_reference_value(value) && !is_uninitialized(value) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    store_verifier_local(&mut out.locals, local, value, 1);
                    vec![index + 1]
                }
                Op::Increment(local, _) => {
                    if out.locals[local] != Some(VerificationValue::Int) {
                        return Err(error(instruction.pc, PrepareErrorKind::UninitializedLocal));
                    }
                    vec![index + 1]
                }
                Op::IntToByte | Op::IntToChar | Op::IntToShort | Op::Negate => {
                    if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Int {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(VerificationValue::Int);
                    vec![index + 1]
                }
                Op::CheckCast(target) | Op::InstanceOf(target) => {
                    if environment.class(target).is_none()
                        || !is_initialized_reference(pop_type(&mut out.stack, instruction.pc)?)
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack
                        .push(if matches!(instruction.op, Op::CheckCast(_)) {
                            VerificationValue::Reference(target)
                        } else {
                            VerificationValue::Int
                        });
                    vec![index + 1]
                }
                Op::NewArray(_) | Op::NewTypedArray(_) => {
                    if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Int {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    let array = match instruction.op {
                        Op::NewArray(kind) => kind.class(),
                        Op::NewTypedArray(array) => array,
                        _ => unreachable!(),
                    };
                    out.stack.push(VerificationValue::Reference(array));
                    vec![index + 1]
                }
                Op::NewMultiArray { class, dimensions } => {
                    for _ in 0..dimensions {
                        if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Int {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    out.stack.push(VerificationValue::Reference(class));
                    vec![index + 1]
                }
                Op::InitializeClass(_) | Op::InitializeConstants(_) => vec![index + 1],
                Op::StringLiteral(_) => {
                    out.stack
                        .push(VerificationValue::Reference(ClassId::String));
                    vec![index + 1]
                }
                Op::StringInit(_) => {
                    if !self.constructor
                        || self.owner != ClassId::String
                        || !out.constructor_super_initialized
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::InvalidConstructor));
                    }
                    vec![index + 1]
                }
                Op::StringBufferInit(constructor) => {
                    if !self.constructor
                        || self.owner != ClassId::StringBuffer
                        || self.name != b"<init>"
                        || self.descriptor != constructor.descriptor()
                        || !out.constructor_super_initialized
                        || !out.stack.is_empty()
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::InvalidConstructor));
                    }
                    vec![index + 1]
                }
                Op::ByteIoInit(kind) => {
                    if !self.constructor
                        || self.owner != ClassId::ByteArrayOutputStream
                        || !out.constructor_super_initialized
                        || !matches!(kind, IoMethod::Constructor | IoMethod::SizedConstructor)
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::InvalidConstructor));
                    }
                    vec![index + 1]
                }
                Op::ByteInputInit(kind) => {
                    if !self.constructor
                        || self.owner != ClassId::ByteArrayInputStream
                        || !out.constructor_super_initialized
                        || self.parameters != kind.parameters()
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::InvalidConstructor));
                    }
                    vec![index + 1]
                }
                Op::ThreadInit(kind) => {
                    if !self.constructor
                        || self.owner != ClassId::Thread
                        || !out.constructor_super_initialized
                        || java_thread::ThreadConstructor::resolve(&self.name, &self.descriptor)
                            != Some(kind)
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::InvalidConstructor));
                    }
                    vec![index + 1]
                }
                Op::CommandInit(_) => {
                    if !self.constructor
                        || self.owner != ClassId::Command
                        || !out.constructor_super_initialized
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::InvalidConstructor));
                    }
                    vec![index + 1]
                }
                Op::GameCanvasInit => {
                    if !self.constructor
                        || self.owner != ClassId::GameCanvas
                        || self.name != b"<init>"
                        || self.descriptor != b"(Z)V"
                        || !out.constructor_super_initialized
                        || !out.stack.is_empty()
                        || out.locals.get(1).copied().flatten() != Some(VerificationValue::Int)
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::InvalidConstructor));
                    }
                    vec![index + 1]
                }
                Op::GameCanvas(call) => {
                    let (name, descriptor) = call.signature();
                    let result = call.result();
                    if self.owner != ClassId::GameCanvas
                        || self.constructor
                        || self.name != name
                        || self.descriptor != descriptor
                        || self.parameters.as_slice() != call.parameters()
                        || self.return_type
                            != match result {
                                None => ReturnType::Void,
                                Some(ValueType::Int) => ReturnType::Int,
                                Some(ValueType::Reference(class)) => ReturnType::Reference(class),
                                Some(ValueType::Long | ValueType::Float | ValueType::Double) => {
                                    unreachable!("GameCanvas result")
                                }
                            }
                    {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidMethodReference,
                        ));
                    }
                    for parameter in call.parameters().iter().rev() {
                        if !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            *parameter,
                            environment,
                        ) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    if !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        ValueType::Reference(ClassId::GameCanvas),
                        environment,
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    if let Some(result) = result {
                        out.stack.push(verification_value_type(result));
                    }
                    vec![index + 1]
                }
                Op::Form(call) => {
                    let (name, descriptor) = call.signature();
                    let parameters = call.parameters(environment).ok_or_else(|| {
                        error(instruction.pc, PrepareErrorKind::InvalidMethodReference)
                    })?;
                    let result = call.result();
                    let return_type = match result {
                        None => ReturnType::Void,
                        Some(ValueType::Int) => ReturnType::Int,
                        Some(ValueType::Reference(class)) => ReturnType::Reference(class),
                        _ => unreachable!("Form result"),
                    };
                    if !call.belongs_to(self.owner)
                        || self.name != name
                        || self.descriptor != descriptor
                        || self.parameters != parameters
                        || self.return_type != return_type
                        || self.constructor != call.is_constructor()
                        || self.constructor && !out.constructor_super_initialized
                    {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidMethodReference,
                        ));
                    }
                    for parameter in parameters.iter().rev() {
                        if !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            *parameter,
                            environment,
                        ) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    if !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        ValueType::Reference(self.owner),
                        environment,
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    if let Some(result) = result {
                        out.stack.push(verification_value_type(result));
                    }
                    vec![index + 1]
                }
                Op::ByteIo(call) => {
                    for parameter in call.parameters().iter().rev() {
                        if !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            *parameter,
                            environment,
                        ) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    if !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        ValueType::Reference(call.owner()),
                        environment,
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    if let Some(result) = call.result() {
                        out.stack.push(verification_value_type(result));
                    }
                    vec![index + 1]
                }
                Op::DataInputDecode(kind) => {
                    let (input, output) = kind.types();
                    if self.owner != ClassId::DataInputStream
                        || !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            input,
                            environment,
                        )
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(verification_value_type(output));
                    vec![index + 1]
                }
                Op::DataOutputEncode(kind) => {
                    let (input, output) = kind.types();
                    if self.owner != ClassId::DataOutputStream
                        || !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            input,
                            environment,
                        )
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(verification_value_type(output));
                    vec![index + 1]
                }
                Op::PrintEncode(kind) => {
                    if self.owner != ClassId::PrintStream
                        || !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            kind.input(),
                            environment,
                        )
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack
                        .push(VerificationValue::Reference(ClassId::ByteArray));
                    vec![index + 1]
                }
                Op::JavaThread(call) => {
                    let (name, descriptor) = call.signature();
                    if self.owner != ClassId::Thread
                        || self.constructor
                        || self.name != name
                        || self.descriptor != descriptor
                        || self.is_static != call.is_static()
                    {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidMethodReference,
                        ));
                    }
                    for parameter in call.parameters().iter().rev() {
                        if !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            *parameter,
                            environment,
                        ) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    if !call.is_static()
                        && !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            ValueType::Reference(ClassId::Thread),
                            environment,
                        )
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    if let Some(result) = call.result() {
                        out.stack.push(verification_value_type(result));
                    }
                    vec![index + 1]
                }
                Op::StringCall(call) => {
                    for parameter in call.parameters().iter().rev() {
                        if !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            *parameter,
                            environment,
                        ) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    if !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        ValueType::Reference(ClassId::String),
                        environment,
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    if let Some(result) = call.result() {
                        out.stack.push(verification_value_type(result));
                    }
                    vec![index + 1]
                }
                Op::StringBuffer(call) => {
                    for parameter in call.parameters().iter().rev() {
                        if !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            *parameter,
                            environment,
                        ) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    if !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        ValueType::Reference(call.owner()),
                        environment,
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    if let Some(result) = call.result() {
                        out.stack.push(verification_value_type(result));
                    }
                    vec![index + 1]
                }
                Op::Random(primitive) => {
                    let argument = match primitive {
                        random::Primitive::Next => ValueType::Int,
                        random::Primitive::SetSeed => ValueType::Long,
                    };
                    if !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        argument,
                        environment,
                    ) || !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        ValueType::Reference(ClassId::Random),
                        environment,
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    if primitive == random::Primitive::Next {
                        out.stack.push(VerificationValue::Int);
                    }
                    vec![index + 1]
                }
                Op::RandomBoundCheck => {
                    if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Int {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    vec![index + 1]
                }
                Op::DoubleText(call) => {
                    for parameter in call.parameters().iter().rev() {
                        if !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            *parameter,
                            environment,
                        ) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    out.stack.push(verification_value_type(call.result()));
                    vec![index + 1]
                }
                Op::ScalarBits(call) => {
                    if pop_type(&mut out.stack, instruction.pc)?
                        != verification_value_type(call.parameter())
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(verification_value_type(call.result()));
                    vec![index + 1]
                }
                Op::BoxedIntegral(call) => {
                    for argument in call.arguments().iter().rev() {
                        if !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            *argument,
                            environment,
                        ) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    out.stack.push(verification_value_type(call.result()));
                    vec![index + 1]
                }
                Op::Math(call) => {
                    let kind = verification_value_type(call.value_type());
                    for _ in 0..call.arity() {
                        if pop_type(&mut out.stack, instruction.pc)? != kind {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    out.stack.push(kind);
                    vec![index + 1]
                }
                Op::CommandCall(call) => {
                    if !assignable_to(
                        pop_type(&mut out.stack, instruction.pc)?,
                        ValueType::Reference(ClassId::Command),
                        environment,
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(verification_value_type(call.result()));
                    vec![index + 1]
                }
                Op::Media(call) => {
                    if !media::generated(self) {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidMethodReference,
                        ));
                    }
                    for &parameter in call.operands().iter().rev() {
                        if !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            parameter,
                            environment,
                        ) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    if let Some(result) = call.result(environment) {
                        out.stack.push(verification_value_type(result));
                    }
                    vec![index + 1]
                }
                Op::TimerCall(call) => {
                    for parameter in call
                        .parameters()
                        .iter()
                        .rev()
                        .copied()
                        .chain([ValueType::Reference(call.owner())])
                    {
                        if !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            parameter,
                            environment,
                        ) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    match call.result() {
                        ReturnType::Int => out.stack.push(VerificationValue::Int),
                        ReturnType::Long => out.stack.push(VerificationValue::Long),
                        ReturnType::Void => {}
                        _ => unreachable!("timer result type"),
                    }
                    vec![index + 1]
                }
                Op::TimerPoll => {
                    out.stack
                        .push(VerificationValue::Reference(ClassId::TimerTask));
                    vec![index + 1]
                }
                Op::TimerFinish => vec![index + 1],
                Op::ClassCall(call) => {
                    for parameter in call.parameters().iter().rev() {
                        let parameter = match call {
                            ClassCall::GetClass(symbolic_owner) => {
                                ValueType::Reference(symbolic_owner)
                            }
                            _ => *parameter,
                        };
                        if !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            parameter,
                            environment,
                        ) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    out.stack.push(verification_value_type(call.result()));
                    vec![index + 1]
                }
                Op::RmsCall(call) => {
                    for parameter in call.parameters().iter().rev() {
                        if !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            *parameter,
                            environment,
                        ) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    if !call.is_static()
                        && !assignable_to(
                            pop_type(&mut out.stack, instruction.pc)?,
                            ValueType::Reference(ClassId::RecordStore),
                            environment,
                        )
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    if let Some(result) = call.result() {
                        out.stack.push(verification_value_type(result));
                    }
                    vec![index + 1]
                }
                Op::Lcdui(call) => {
                    for parameter in call.parameters().iter().rev() {
                        let value = pop_type(&mut out.stack, instruction.pc)?;
                        if !assignable_to(value, *parameter, environment) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    if !call.is_static() {
                        let receiver = pop_type(&mut out.stack, instruction.pc)?;
                        if !assignable_to(receiver, ValueType::Reference(call.owner()), environment)
                        {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    if let Some(result) = call.result() {
                        out.stack.push(verification_value_type(result));
                    }
                    vec![index + 1]
                }
                Op::ArrayCopy => {
                    for expected in [
                        ValueType::Int,
                        ValueType::Int,
                        ValueType::Reference(ClassId::Object),
                        ValueType::Int,
                        ValueType::Reference(ClassId::Object),
                    ] {
                        let actual = pop_type(&mut out.stack, instruction.pc)?;
                        if !assignable_to(actual, expected, environment) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    vec![index + 1]
                }
                Op::ArrayLength => {
                    let reference = pop_type(&mut out.stack, instruction.pc)?;
                    if reference != VerificationValue::Null
                        && !matches!(reference, VerificationValue::Reference(class) if is_array_class(class))
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(VerificationValue::Int);
                    vec![index + 1]
                }
                Op::ArrayLoad(kind) | Op::ArrayStore(kind) => {
                    if matches!(instruction.op, Op::ArrayStore(_)) {
                        let value = pop_type(&mut out.stack, instruction.pc)?;
                        if !assignable_to(value, kind.stack_type(), environment) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Int {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    let reference = pop_type(&mut out.stack, instruction.pc)?;
                    let loaded = match reference {
                        VerificationValue::Null if kind == ArrayKind::Reference => {
                            VerificationValue::Null
                        }
                        VerificationValue::Null => verification_value_type(kind.stack_type()),
                        VerificationValue::Reference(array) if kind == ArrayKind::Reference => {
                            environment
                                .reference_component(array)
                                .map(VerificationValue::Reference)
                                .ok_or_else(|| {
                                    error(instruction.pc, PrepareErrorKind::TypeMismatch)
                                })?
                        }
                        VerificationValue::Reference(array)
                            if array == kind.class()
                                || (kind == ArrayKind::Byte && array == ClassId::BooleanArray) =>
                        {
                            verification_value_type(kind.stack_type())
                        }
                        _ => return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch)),
                    };
                    if matches!(instruction.op, Op::ArrayLoad(_)) {
                        out.stack.push(loaded);
                    }
                    vec![index + 1]
                }
                Op::Add
                | Op::Subtract
                | Op::Multiply
                | Op::Divide
                | Op::Remainder
                | Op::And
                | Op::Or
                | Op::Xor
                | Op::ShiftLeft
                | Op::ShiftRight
                | Op::UnsignedShiftRight => {
                    let rhs = pop_type(&mut out.stack, instruction.pc)?;
                    let lhs = pop_type(&mut out.stack, instruction.pc)?;
                    if lhs != VerificationValue::Int || rhs != VerificationValue::Int {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(VerificationValue::Int);
                    vec![index + 1]
                }
                Op::AddLong
                | Op::SubtractLong
                | Op::MultiplyLong
                | Op::DivideLong
                | Op::RemainderLong
                | Op::AndLong
                | Op::OrLong
                | Op::XorLong => {
                    let rhs = pop_type(&mut out.stack, instruction.pc)?;
                    let lhs = pop_type(&mut out.stack, instruction.pc)?;
                    if lhs != VerificationValue::Long || rhs != VerificationValue::Long {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(VerificationValue::Long);
                    vec![index + 1]
                }
                Op::ShiftLeftLong | Op::ShiftRightLong | Op::UnsignedShiftRightLong => {
                    let distance = pop_type(&mut out.stack, instruction.pc)?;
                    let value = pop_type(&mut out.stack, instruction.pc)?;
                    if value != VerificationValue::Long || distance != VerificationValue::Int {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(VerificationValue::Long);
                    vec![index + 1]
                }
                Op::NegateLong => {
                    if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Long {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(VerificationValue::Long);
                    vec![index + 1]
                }
                Op::IntToLong => {
                    if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Int {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(VerificationValue::Long);
                    vec![index + 1]
                }
                Op::LongToInt => {
                    if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Long {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(VerificationValue::Int);
                    vec![index + 1]
                }
                Op::CompareLong => {
                    let rhs = pop_type(&mut out.stack, instruction.pc)?;
                    let lhs = pop_type(&mut out.stack, instruction.pc)?;
                    if lhs != VerificationValue::Long || rhs != VerificationValue::Long {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(VerificationValue::Int);
                    vec![index + 1]
                }
                Op::CompareBranch(_, target) => {
                    let rhs = pop_type(&mut out.stack, instruction.pc)?;
                    let lhs = pop_type(&mut out.stack, instruction.pc)?;
                    if lhs != VerificationValue::Int || rhs != VerificationValue::Int {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    check_uninitialized_back_edge(&out, index, target, instruction.pc)?;
                    vec![target, index + 1]
                }
                Op::ZeroBranch(_, target) => {
                    let value = pop_type(&mut out.stack, instruction.pc)?;
                    if value != VerificationValue::Int {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    check_uninitialized_back_edge(&out, index, target, instruction.pc)?;
                    vec![target, index + 1]
                }
                Op::ReferenceCompareBranch(_, target) => {
                    let rhs = pop_type(&mut out.stack, instruction.pc)?;
                    let lhs = pop_type(&mut out.stack, instruction.pc)?;
                    if !is_initialized_reference(lhs) || !is_initialized_reference(rhs) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    check_uninitialized_back_edge(&out, index, target, instruction.pc)?;
                    vec![target, index + 1]
                }
                Op::NullBranch(_, target) => {
                    let value = pop_type(&mut out.stack, instruction.pc)?;
                    if !is_initialized_reference(value) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    check_uninitialized_back_edge(&out, index, target, instruction.pc)?;
                    vec![target, index + 1]
                }
                Op::Goto(target) => {
                    check_uninitialized_back_edge(&out, index, target, instruction.pc)?;
                    vec![target]
                }
                Op::Switch(id) => {
                    if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Int {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    let table = self
                        .switches
                        .get(id)
                        .ok_or_else(|| error(instruction.pc, PrepareErrorKind::InvalidSwitch))?;
                    for target in table.targets() {
                        check_uninitialized_back_edge(&out, index, target, instruction.pc)?;
                    }
                    table.targets().collect()
                }
                Op::AddFloat
                | Op::SubtractFloat
                | Op::MultiplyFloat
                | Op::DivideFloat
                | Op::RemainderFloat
                | Op::CompareFloat { .. } => {
                    let rhs = pop_type(&mut out.stack, instruction.pc)?;
                    let lhs = pop_type(&mut out.stack, instruction.pc)?;
                    if lhs != VerificationValue::Float || rhs != VerificationValue::Float {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    let result = if matches!(instruction.op, Op::CompareFloat { .. }) {
                        VerificationValue::Int
                    } else {
                        VerificationValue::Float
                    };
                    out.stack.push(result);
                    vec![index + 1]
                }
                Op::AddDouble
                | Op::SubtractDouble
                | Op::MultiplyDouble
                | Op::DivideDouble
                | Op::RemainderDouble
                | Op::CompareDouble { .. } => {
                    let rhs = pop_type(&mut out.stack, instruction.pc)?;
                    let lhs = pop_type(&mut out.stack, instruction.pc)?;
                    if lhs != VerificationValue::Double || rhs != VerificationValue::Double {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    let result = if matches!(instruction.op, Op::CompareDouble { .. }) {
                        VerificationValue::Int
                    } else {
                        VerificationValue::Double
                    };
                    out.stack.push(result);
                    vec![index + 1]
                }
                Op::NegateFloat
                | Op::IntToFloat
                | Op::LongToFloat
                | Op::FloatToInt
                | Op::FloatToLong
                | Op::NegateDouble
                | Op::IntToDouble
                | Op::LongToDouble
                | Op::FloatToDouble
                | Op::DoubleToInt
                | Op::DoubleToLong
                | Op::DoubleToFloat => {
                    let (input, result) = match instruction.op {
                        Op::IntToFloat => (VerificationValue::Int, VerificationValue::Float),
                        Op::LongToFloat => (VerificationValue::Long, VerificationValue::Float),
                        Op::FloatToInt => (VerificationValue::Float, VerificationValue::Int),
                        Op::FloatToLong => (VerificationValue::Float, VerificationValue::Long),
                        Op::IntToDouble => (VerificationValue::Int, VerificationValue::Double),
                        Op::LongToDouble => (VerificationValue::Long, VerificationValue::Double),
                        Op::FloatToDouble => (VerificationValue::Float, VerificationValue::Double),
                        Op::DoubleToInt => (VerificationValue::Double, VerificationValue::Int),
                        Op::DoubleToLong => (VerificationValue::Double, VerificationValue::Long),
                        Op::DoubleToFloat => (VerificationValue::Double, VerificationValue::Float),
                        Op::NegateDouble => (VerificationValue::Double, VerificationValue::Double),
                        _ => (VerificationValue::Float, VerificationValue::Float),
                    };
                    if pop_type(&mut out.stack, instruction.pc)? != input {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(result);
                    vec![index + 1]
                }
                Op::GetStatic(field_id) => {
                    let field = fields.get(field_id).ok_or_else(|| {
                        error(instruction.pc, PrepareErrorKind::InvalidFieldReference)
                    })?;
                    if !field.is_static {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidFieldReference,
                        ));
                    }
                    out.stack.push(verification_value_type(field.value_type));
                    vec![index + 1]
                }
                Op::PutStatic(field_id) => {
                    let field = fields.get(field_id).ok_or_else(|| {
                        error(instruction.pc, PrepareErrorKind::InvalidFieldReference)
                    })?;
                    if !field.is_static {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidFieldReference,
                        ));
                    }
                    let value = pop_type(&mut out.stack, instruction.pc)?;
                    if !assignable_to(value, field.value_type, environment) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    vec![index + 1]
                }
                Op::GetField(field_id, symbolic_owner) => {
                    let field = fields.get(field_id).ok_or_else(|| {
                        error(instruction.pc, PrepareErrorKind::InvalidFieldReference)
                    })?;
                    if field.is_static {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidFieldReference,
                        ));
                    }
                    let receiver = pop_type(&mut out.stack, instruction.pc)?;
                    if !matches!(receiver, VerificationValue::Null)
                        && !matches!(receiver, VerificationValue::Reference(class)
                            if environment.is_assignable(class, symbolic_owner) && protected_field_receiver(environment, field, self.owner, class))
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    out.stack.push(verification_value_type(field.value_type));
                    vec![index + 1]
                }
                Op::PutField(field_id, symbolic_owner) => {
                    let field = fields.get(field_id).ok_or_else(|| {
                        error(instruction.pc, PrepareErrorKind::InvalidFieldReference)
                    })?;
                    if field.is_static {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidFieldReference,
                        ));
                    }
                    let value = pop_type(&mut out.stack, instruction.pc)?;
                    if !assignable_to(value, field.value_type, environment) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    let receiver = pop_type(&mut out.stack, instruction.pc)?;
                    if !matches!(receiver, VerificationValue::Null)
                        && !matches!(receiver, VerificationValue::Reference(class)
                            if environment.is_assignable(class, symbolic_owner) && protected_field_receiver(environment, field, self.owner, class))
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    vec![index + 1]
                }
                Op::MonitorEnter | Op::MonitorExit => {
                    if !matches!(
                        pop_type(&mut out.stack, instruction.pc)?,
                        VerificationValue::Reference(_) | VerificationValue::Null
                    ) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    vec![index + 1]
                }
                Op::AllocateObject(class) => {
                    out.stack.push(VerificationValue::Uninitialized {
                        site: instruction.pc,
                        class,
                    });
                    vec![index + 1]
                }
                Op::Pop
                | Op::Pop2
                | Op::Duplicate
                | Op::Duplicate2
                | Op::DuplicateUnder { .. }
                | Op::Swap => {
                    apply_stack_operation(instruction.op, &mut out.stack, |value| value.is_wide())
                        .map_err(|kind| error(instruction.pc, kind))?;
                    vec![index + 1]
                }
                Op::MidletNotify(_, owner) => {
                    let receiver = pop_type(&mut out.stack, instruction.pc)?;
                    if !assignable_to(receiver, ValueType::Reference(owner), environment) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    vec![index + 1]
                }
                Op::SessionCall(service) => {
                    for _ in 0..service.argument_count() {
                        if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Int {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    out.stack.push(VerificationValue::Int);
                    vec![index + 1]
                }
                Op::CurrentTimeMillis => {
                    out.stack.push(VerificationValue::Long);
                    vec![index + 1]
                }
                Op::SystemGc => vec![index + 1],
                Op::Call(target) => {
                    let callee = &methods[target];
                    if !callee.is_static && !callee.constructor {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidMethodReference,
                        ));
                    }
                    let parameter_count = callee.parameters.len();
                    let receiver_count = usize::from(callee.constructor);
                    let needed = parameter_count + receiver_count;
                    if out.stack.len() < needed {
                        return Err(error(instruction.pc, PrepareErrorKind::StackUnderflow));
                    }
                    let argument_start = out.stack.len() - parameter_count;
                    for (value, parameter) in
                        out.stack[argument_start..].iter().zip(&callee.parameters)
                    {
                        if !assignable_to(*value, *parameter, environment) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    let base = out.stack.len() - needed;
                    let initialized = if callee.constructor {
                        let receiver = out.stack[base];
                        if callee.access_flags & 0x0004 != 0
                            && !matches!(receiver, VerificationValue::UninitializedThis(_))
                        {
                            return Err(error(
                                instruction.pc,
                                PrepareErrorKind::UnsupportedMethod(
                                    "protected constructor requires superclass initialization",
                                ),
                            ));
                        }
                        let initialized_class = match receiver {
                            VerificationValue::Uninitialized { site, class }
                                if class == callee.owner =>
                            {
                                let token = VerificationValue::Uninitialized { site, class };
                                Some((token, VerificationValue::Reference(class)))
                            }
                            VerificationValue::UninitializedThis(class)
                                if self.constructor
                                    && class == self.owner
                                    && environment
                                        .is_constructor_delegation(class, callee.owner) =>
                            {
                                Some((
                                    VerificationValue::UninitializedThis(class),
                                    VerificationValue::Reference(class),
                                ))
                            }
                            _ => None,
                        };
                        Some(initialized_class.ok_or_else(|| {
                            error(instruction.pc, PrepareErrorKind::InvalidConstructor)
                        })?)
                    } else {
                        None
                    };
                    if self.constructor
                        && out.stack.get(base).is_some_and(|receiver| {
                            matches!(receiver, VerificationValue::UninitializedThis(class)
                                if *class == self.owner
                                    && environment.is_constructor_delegation(*class, callee.owner))
                        })
                    {
                        out.constructor_super_initialized = true;
                    }
                    out.stack.truncate(base);
                    if let Some((old, new)) = initialized {
                        for value in &mut out.stack {
                            if *value == old {
                                *value = new;
                            }
                        }
                        for value in out.locals.iter_mut().flatten() {
                            if *value == old {
                                *value = new;
                            }
                        }
                    }
                    match callee.return_type {
                        ReturnType::Int => out.stack.push(VerificationValue::Int),
                        ReturnType::Long => out.stack.push(VerificationValue::Long),
                        ReturnType::Float => out.stack.push(VerificationValue::Float),
                        ReturnType::Double => out.stack.push(VerificationValue::Double),
                        ReturnType::Reference(class) => {
                            out.stack.push(VerificationValue::Reference(class))
                        }
                        ReturnType::Void => {}
                    }
                    vec![index + 1]
                }
                Op::CallInstance(site_id) => {
                    let call_site = call_sites.get(site_id).ok_or_else(|| {
                        error(instruction.pc, PrepareErrorKind::InvalidMethodReference)
                    })?;
                    let needed = call_site.parameters.len() + 1;
                    let base =
                        out.stack.len().checked_sub(needed).ok_or_else(|| {
                            error(instruction.pc, PrepareErrorKind::StackUnderflow)
                        })?;
                    let receiver = out.stack[base];
                    if !is_initialized_reference(receiver)
                        || !assignable_to(
                            receiver,
                            ValueType::Reference(call_site.owner),
                            environment,
                        )
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    for (value, parameter) in
                        out.stack[base + 1..].iter().zip(&call_site.parameters)
                    {
                        if !assignable_to(*value, *parameter, environment) {
                            return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                        }
                    }
                    out.stack.truncate(base);
                    match call_site.return_type {
                        ReturnType::Int => out.stack.push(VerificationValue::Int),
                        ReturnType::Long => out.stack.push(VerificationValue::Long),
                        ReturnType::Float => out.stack.push(VerificationValue::Float),
                        ReturnType::Double => out.stack.push(VerificationValue::Double),
                        ReturnType::Reference(class) => {
                            out.stack.push(VerificationValue::Reference(class))
                        }
                        ReturnType::Void => {}
                    }
                    vec![index + 1]
                }
                Op::ReturnInt | Op::ReturnFloat | Op::ReturnLong | Op::ReturnDouble => {
                    let (return_type, expected) = match instruction.op {
                        Op::ReturnFloat => (ReturnType::Float, VerificationValue::Float),
                        Op::ReturnLong => (ReturnType::Long, VerificationValue::Long),
                        Op::ReturnDouble => (ReturnType::Double, VerificationValue::Double),
                        _ => (ReturnType::Int, VerificationValue::Int),
                    };
                    if self.return_type != return_type || out.stack.len() != 1 {
                        return Err(error(instruction.pc, PrepareErrorKind::InvalidReturnStack));
                    }
                    if out.stack[0] != expected {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    has_return = true;
                    Vec::new()
                }
                Op::ReturnReference => {
                    if !matches!(self.return_type, ReturnType::Reference(_)) || out.stack.len() != 1
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::InvalidReturnStack));
                    }
                    let ReturnType::Reference(class) = self.return_type else {
                        unreachable!();
                    };
                    if !assignable_to(out.stack[0], ValueType::Reference(class), environment) {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    has_return = true;
                    Vec::new()
                }
                Op::ReturnVoid => {
                    if self.return_type != ReturnType::Void || !out.stack.is_empty() {
                        return Err(error(instruction.pc, PrepareErrorKind::InvalidReturnStack));
                    }
                    if self.constructor && !out.constructor_super_initialized {
                        return Err(error(instruction.pc, PrepareErrorKind::InvalidConstructor));
                    }
                    has_return = true;
                    Vec::new()
                }
                Op::Throw => {
                    let thrown = pop_type(&mut out.stack, instruction.pc)?;
                    if !matches!(thrown, VerificationValue::Null)
                        && !matches!(
                            thrown,
                            VerificationValue::Reference(class)
                                if environment.is_throwable(class)
                        )
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                    has_throw = true;
                    Vec::new()
                }
                Op::Invoke(_)
                | Op::InvokeSpecial(_)
                | Op::InvokeVirtual(_)
                | Op::InvokeInterface { .. } => {
                    return Err(error(
                        instruction.pc,
                        PrepareErrorKind::InvalidMethodReference,
                    ));
                }
                Op::WideConstant(_) | Op::LoadConstant(_) => {
                    return Err(error(
                        instruction.pc,
                        PrepareErrorKind::InvalidConstantReference,
                    ));
                }
                Op::New(_)
                | Op::NewReferenceArrayConstant(_)
                | Op::NewMultiArrayConstant { .. }
                | Op::CheckCastConstant(_)
                | Op::InstanceOfConstant(_) => {
                    return Err(error(
                        instruction.pc,
                        PrepareErrorKind::InvalidClassReference,
                    ));
                }
            };
            if verification_stack_words(&out.stack) > self.max_stack {
                return Err(error(instruction.pc, PrepareErrorKind::StackOverflow));
            }
            let covered_handlers: Vec<(usize, ClassId)> = self
                .exception_handlers
                .iter()
                .filter(|handler| {
                    instruction.pc >= handler.start_pc && instruction.pc < handler.end_pc
                })
                .map(|handler| {
                    (
                        handler.handler_index,
                        handler.catch_class.unwrap_or(ClassId::Throwable),
                    )
                })
                .collect();
            if !covered_handlers.is_empty()
                && states[index]
                    .as_ref()
                    .expect("queued state")
                    .locals
                    .iter()
                    .flatten()
                    .chain(out.locals.iter().flatten())
                    .copied()
                    .any(is_uninitialized)
            {
                return Err(error(
                    instruction.pc,
                    PrepareErrorKind::InvalidExceptionHandler,
                ));
            }
            // Freeze the handler's instruction-entry locals before successor
            // merges can update this slot through a back edge or self-handler.
            let mut exception_state = covered_handlers.first().map(|(_, catch_class)| {
                let mut state = states[index].as_ref().expect("queued state").clone();
                state.stack.clear();
                state.stack.push(VerificationValue::Reference(*catch_class));
                state
            });
            for successor in successors {
                if successor >= instructions.len() {
                    return Err(error(instruction.pc, PrepareErrorKind::MissingReturn));
                }
                merge_successor_state(
                    instructions,
                    &mut states,
                    &mut pending,
                    successor,
                    &out,
                    environment,
                )?;
            }
            for (successor, catch_class) in covered_handlers {
                let handler_state = exception_state.as_mut().expect("handler entry state");
                handler_state.stack[0] = VerificationValue::Reference(catch_class);
                merge_successor_state(
                    instructions,
                    &mut states,
                    &mut pending,
                    successor,
                    handler_state,
                    environment,
                )?;
            }
        }
        if !has_return && !has_throw {
            return Err(error(self.code_len, PrepareErrorKind::MissingReturn));
        }
        for (index, state) in states.iter().enumerate() {
            if state.is_none() {
                let kind = if index > 0 && is_return(instructions[index - 1].op) {
                    PrepareErrorKind::InstructionsAfterReturn
                } else {
                    PrepareErrorKind::UnreachableInstruction
                };
                return Err(error(instructions[index].pc, kind));
            }
        }
        let mut requested = Vec::new();
        requested
            .try_reserve_exact(requested_positions.len())
            .map_err(|_| error(self.code_len, PrepareErrorKind::AllocationFailed))?;
        for &position in requested_positions {
            let state = states
                .get(position)
                .and_then(Option::as_ref)
                .ok_or_else(|| error(self.code_len, PrepareErrorKind::UnreachableInstruction))?;
            requested.push(state.clone());
        }
        Ok(requested)
    }
}

fn merge_successor_state(
    instructions: &[Instruction],
    states: &mut [Option<FrameShape>],
    pending: &mut VecDeque<usize>,
    successor: usize,
    incoming: &FrameShape,
    environment: &ClassEnvironment,
) -> Result<(), PrepareError> {
    let pc = instructions[successor].pc;
    match &mut states[successor] {
        None => {
            states[successor] = Some(incoming.clone());
            pending.push_back(successor);
        }
        Some(existing) => {
            if existing.stack.len() != incoming.stack.len() {
                return Err(error(pc, PrepareErrorKind::InconsistentStackJoin));
            }
            let mut changed = false;
            for (current, incoming) in existing.stack.iter_mut().zip(&incoming.stack) {
                let merged = merge_reference(*current, *incoming, environment)
                    .ok_or_else(|| error(pc, PrepareErrorKind::TypeMismatch))?;
                if *current != merged {
                    *current = merged;
                    changed = true;
                }
            }
            for (current, incoming) in existing.locals.iter_mut().zip(&incoming.locals) {
                let merged = match (*current, *incoming) {
                    (Some(left), Some(right)) => merge_reference(left, right, environment),
                    _ => None,
                };
                if *current != merged {
                    *current = merged;
                    changed = true;
                }
            }
            // Joining different wide types can erase the heads of both pairs.
            for slot in 1..existing.locals.len() {
                if existing.locals[slot] == Some(VerificationValue::WideTail)
                    && !existing.locals[slot - 1].is_some_and(VerificationValue::is_wide)
                {
                    existing.locals[slot] = None;
                    changed = true;
                }
            }
            let super_initialized =
                existing.constructor_super_initialized && incoming.constructor_super_initialized;
            if existing.constructor_super_initialized != super_initialized {
                existing.constructor_super_initialized = super_initialized;
                changed = true;
            }
            if changed {
                pending.push_back(successor);
            }
        }
    }
    Ok(())
}

fn pop_type(
    stack: &mut Vec<VerificationValue>,
    pc: usize,
) -> Result<VerificationValue, PrepareError> {
    stack
        .pop()
        .ok_or_else(|| error(pc, PrepareErrorKind::StackUnderflow))
}

fn invalidate_verifier_local_word(locals: &mut [Option<VerificationValue>], index: usize) {
    if index > 0 && locals[index - 1].is_some_and(VerificationValue::is_wide) {
        locals[index - 1] = None;
    }
    if locals[index].is_some_and(VerificationValue::is_wide) && index + 1 < locals.len() {
        locals[index + 1] = None;
    }
    locals[index] = None;
}

fn store_verifier_local(
    locals: &mut [Option<VerificationValue>],
    index: usize,
    value: VerificationValue,
    width: usize,
) {
    invalidate_verifier_local_word(locals, index);
    if width == 2 {
        invalidate_verifier_local_word(locals, index + 1);
        locals[index] = Some(value);
        locals[index + 1] = Some(VerificationValue::WideTail);
    } else {
        locals[index] = Some(value);
    }
}

fn is_reference_value(value: VerificationValue) -> bool {
    matches!(
        value,
        VerificationValue::Reference(_)
            | VerificationValue::Null
            | VerificationValue::Uninitialized { .. }
            | VerificationValue::UninitializedThis(_)
    )
}

fn is_initialized_reference(value: VerificationValue) -> bool {
    matches!(
        value,
        VerificationValue::Reference(_) | VerificationValue::Null
    )
}

fn is_uninitialized(value: VerificationValue) -> bool {
    matches!(
        value,
        VerificationValue::Uninitialized { .. } | VerificationValue::UninitializedThis(_)
    )
}

fn assignable_to(
    value: VerificationValue,
    target: ValueType,
    environment: &ClassEnvironment,
) -> bool {
    match (value, target) {
        (VerificationValue::Int, ValueType::Int) => true,
        (VerificationValue::Long, ValueType::Long) => true,
        (VerificationValue::Float, ValueType::Float) => true,
        (VerificationValue::Double, ValueType::Double) => true,
        (VerificationValue::Null, ValueType::Reference(_)) => true,
        (VerificationValue::Reference(source), ValueType::Reference(target)) => {
            environment.is_assignable(source, target)
                || environment
                    .class(target)
                    .is_some_and(|class| class.is_interface)
        }
        _ => false,
    }
}

fn verification_value_type(value_type: ValueType) -> VerificationValue {
    match value_type {
        ValueType::Int => VerificationValue::Int,
        ValueType::Long => VerificationValue::Long,
        ValueType::Float => VerificationValue::Float,
        ValueType::Double => VerificationValue::Double,
        ValueType::Reference(class) => VerificationValue::Reference(class),
    }
}

fn merge_reference(
    left: VerificationValue,
    right: VerificationValue,
    environment: &ClassEnvironment,
) -> Option<VerificationValue> {
    if left == right {
        return Some(left);
    }
    match (left, right) {
        (VerificationValue::Null, VerificationValue::Reference(class))
        | (VerificationValue::Reference(class), VerificationValue::Null) => {
            Some(VerificationValue::Reference(class))
        }
        (VerificationValue::Reference(left), VerificationValue::Reference(right)) => Some(
            VerificationValue::Reference(environment.common_superclass(left, right)),
        ),
        _ => None,
    }
}

fn superclass(class: ClassId) -> Option<ClassId> {
    match class {
        ClassId::Object
        | ClassId::Runnable
        | ClassId::Enumeration
        | ClassId::DataInput
        | ClassId::DataOutput
        | ClassId::Player
        | ClassId::PlayerListener
        | ClassId::Controllable
        | ClassId::MediaControl
        | ClassId::VolumeControl => None,
        ClassId::Throwable
        | ClassId::Midlet
        | ClassId::IntArray
        | ClassId::ByteArray
        | ClassId::BooleanArray
        | ClassId::CharArray
        | ClassId::ShortArray
        | ClassId::LongArray
        | ClassId::FloatArray
        | ClassId::DoubleArray
        | ClassId::ObjectArray
        | ClassId::TypedArray(_)
        | ClassId::String
        | ClassId::StringBuffer
        | ClassId::Random
        | ClassId::BoxedLong
        | ClassId::BoxedInteger
        | ClassId::Class
        | ClassId::Math
        | ClassId::System
        | ClassId::Timer
        | ClassId::TimerTask
        | ClassId::MediaManager
        | ClassId::PcmPlayer
        | ClassId::Image
        | ClassId::Graphics
        | ClassId::Font
        | ClassId::Thread
        | ClassId::Display
        | ClassId::Displayable
        | ClassId::User(_) => Some(ClassId::Object),
        ClassId::Canvas => Some(ClassId::Displayable),
        ClassId::GameCanvas => Some(ClassId::Canvas),
        ClassId::Screen => Some(ClassId::Displayable),
        ClassId::Form | ClassId::List => Some(ClassId::Screen),
        ClassId::Item => Some(ClassId::Object),
        ClassId::StringItem | ClassId::TextField | ClassId::ChoiceGroup => Some(ClassId::Item),
        ClassId::Alert => Some(ClassId::Screen),
        ClassId::AlertType | ClassId::Choice | ClassId::ItemStateListener => Some(ClassId::Object),
        ClassId::Command | ClassId::CommandListener | ClassId::RecordStore => Some(ClassId::Object),
        ClassId::OutputStream => Some(ClassId::Object),
        ClassId::ByteArrayOutputStream => Some(ClassId::OutputStream),
        ClassId::InputStream | ClassId::Reader => Some(ClassId::Object),
        ClassId::ByteArrayInputStream | ClassId::PackageInputStream => Some(ClassId::InputStream),
        ClassId::DataInputStream => Some(ClassId::InputStream),
        ClassId::DataOutputStream => Some(ClassId::OutputStream),
        ClassId::PrintStream => Some(ClassId::OutputStream),
        ClassId::RecordStoreException => Some(ClassId::Exception),
        ClassId::RecordStoreNotFoundException
        | ClassId::RecordStoreNotOpenException
        | ClassId::RecordStoreFullException
        | ClassId::InvalidRecordIdException => Some(ClassId::RecordStoreException),
        ClassId::ArrayIndexOutOfBoundsException | ClassId::StringIndexOutOfBoundsException => {
            Some(ClassId::IndexOutOfBoundsException)
        }
        ClassId::NumberFormatException => Some(ClassId::IllegalArgumentException),
        ClassId::IllegalThreadStateException => Some(ClassId::IllegalArgumentException),
        ClassId::Exception => Some(ClassId::Throwable),
        ClassId::Error => Some(ClassId::Throwable),
        ClassId::NoClassDefFoundError => Some(ClassId::Error),
        ClassId::IoException | ClassId::MediaException => Some(ClassId::Exception),
        ClassId::EofException | ClassId::UtfDataFormatException => Some(ClassId::IoException),
        ClassId::InterruptedException
        | ClassId::ClassNotFoundException
        | ClassId::InstantiationException
        | ClassId::IllegalAccessException => Some(ClassId::Exception),
        ClassId::RuntimeException | ClassId::MidletStateChangeException => Some(ClassId::Exception),
        ClassId::NullPointerException
        | ClassId::IllegalMonitorStateException
        | ClassId::IndexOutOfBoundsException
        | ClassId::NegativeArraySizeException
        | ClassId::ArrayStoreException
        | ClassId::IllegalArgumentException
        | ClassId::IllegalStateException
        | ClassId::ArithmeticException
        | ClassId::NoSuchElementException
        | ClassId::ClassCastException => Some(ClassId::RuntimeException),
    }
}

fn is_assignable(actual: ClassId, expected: ClassId) -> bool {
    let mut current = Some(actual);
    while let Some(class) = current {
        if class == expected {
            return true;
        }
        current = superclass(class);
    }
    false
}

fn is_throwable_class(class: ClassId) -> bool {
    is_assignable(class, ClassId::Throwable)
}

fn class_id_for_name(name: &[u8], guest_name: &[u8]) -> Option<ClassId> {
    match name {
        b"java/lang/Object" => Some(ClassId::Object),
        math::CLASS_NAME => Some(ClassId::Math),
        b"java/lang/Runnable" => Some(ClassId::Runnable),
        b"java/lang/String" => Some(ClassId::String),
        b"java/lang/StringBuffer" => Some(ClassId::StringBuffer),
        b"java/util/Random" => Some(ClassId::Random),
        b"java/lang/Throwable" => Some(ClassId::Throwable),
        b"java/lang/Exception" => Some(ClassId::Exception),
        b"java/lang/RuntimeException" => Some(ClassId::RuntimeException),
        b"java/lang/Error" => Some(ClassId::Error),
        b"java/lang/NoClassDefFoundError" => Some(ClassId::NoClassDefFoundError),
        b"java/lang/NullPointerException" => Some(ClassId::NullPointerException),
        b"java/lang/IllegalMonitorStateException" => Some(ClassId::IllegalMonitorStateException),
        b"java/lang/IllegalThreadStateException" => Some(ClassId::IllegalThreadStateException),
        b"java/lang/InterruptedException" => Some(ClassId::InterruptedException),
        b"java/lang/Thread" => Some(ClassId::Thread),
        b"[I" => Some(ClassId::IntArray),
        b"[B" => Some(ClassId::ByteArray),
        b"[Z" => Some(ClassId::BooleanArray),
        b"[C" => Some(ClassId::CharArray),
        b"[S" => Some(ClassId::ShortArray),
        b"[J" => Some(ClassId::LongArray),
        b"[F" => Some(ClassId::FloatArray),
        b"[D" => Some(ClassId::DoubleArray),
        b"[Ljava/lang/Object;" => Some(ClassId::ObjectArray),
        b"java/lang/IndexOutOfBoundsException" => Some(ClassId::IndexOutOfBoundsException),
        b"java/lang/ArrayIndexOutOfBoundsException" => {
            Some(ClassId::ArrayIndexOutOfBoundsException)
        }
        b"java/lang/NegativeArraySizeException" => Some(ClassId::NegativeArraySizeException),
        b"java/lang/ArrayStoreException" => Some(ClassId::ArrayStoreException),
        b"javax/microedition/lcdui/Image" => Some(ClassId::Image),
        b"javax/microedition/lcdui/Graphics" => Some(ClassId::Graphics),
        b"javax/microedition/lcdui/Font" => Some(ClassId::Font),
        b"java/lang/StringIndexOutOfBoundsException" => {
            Some(ClassId::StringIndexOutOfBoundsException)
        }
        b"javax/microedition/lcdui/game/GameCanvas" => Some(ClassId::GameCanvas),
        b"javax/microedition/lcdui/Command" => Some(ClassId::Command),
        b"javax/microedition/lcdui/CommandListener" => Some(ClassId::CommandListener),
        b"javax/microedition/rms/RecordStore" => Some(ClassId::RecordStore),
        b"javax/microedition/rms/RecordStoreException" => Some(ClassId::RecordStoreException),
        b"javax/microedition/rms/RecordStoreNotFoundException" => {
            Some(ClassId::RecordStoreNotFoundException)
        }
        b"javax/microedition/rms/RecordStoreNotOpenException" => {
            Some(ClassId::RecordStoreNotOpenException)
        }
        b"javax/microedition/rms/RecordStoreFullException" => {
            Some(ClassId::RecordStoreFullException)
        }
        b"javax/microedition/rms/InvalidRecordIDException" => {
            Some(ClassId::InvalidRecordIdException)
        }
        b"java/lang/IllegalArgumentException" => Some(ClassId::IllegalArgumentException),
        b"java/lang/IllegalStateException" => Some(ClassId::IllegalStateException),
        b"java/lang/ArithmeticException" => Some(ClassId::ArithmeticException),
        b"java/lang/ClassCastException" => Some(ClassId::ClassCastException),
        b"java/lang/NumberFormatException" => Some(ClassId::NumberFormatException),
        name if name == guest_name => Some(ClassId::User(0)),
        _ => None,
    }
}

fn exception_constructor_id(class: ClassId, root_count: usize) -> Option<usize> {
    match class {
        ClassId::Object => Some(1),
        ClassId::Throwable => Some(2),
        ClassId::Exception => root_count.checked_add(2),
        ClassId::RuntimeException => root_count.checked_add(3),
        ClassId::NullPointerException => root_count.checked_add(4),
        ClassId::IllegalMonitorStateException => root_count.checked_add(5),
        ClassId::Midlet
        | ClassId::Runnable
        | ClassId::Enumeration
        | ClassId::MidletStateChangeException
        | ClassId::IllegalThreadStateException
        | ClassId::InterruptedException
        | ClassId::Thread
        | ClassId::User(_)
        | ClassId::IntArray
        | ClassId::ByteArray
        | ClassId::BooleanArray
        | ClassId::CharArray
        | ClassId::ShortArray
        | ClassId::LongArray
        | ClassId::FloatArray
        | ClassId::DoubleArray
        | ClassId::ObjectArray
        | ClassId::TypedArray(_)
        | ClassId::String
        | ClassId::StringBuffer
        | ClassId::Random
        | ClassId::BoxedLong
        | ClassId::BoxedInteger
        | ClassId::IndexOutOfBoundsException
        | ClassId::ArrayIndexOutOfBoundsException
        | ClassId::StringIndexOutOfBoundsException
        | ClassId::NegativeArraySizeException
        | ClassId::ArrayStoreException
        | ClassId::Image
        | ClassId::Graphics
        | ClassId::Font
        | ClassId::IllegalArgumentException
        | ClassId::NumberFormatException
        | ClassId::NoSuchElementException
        | ClassId::IoException
        | ClassId::EofException
        | ClassId::UtfDataFormatException
        | ClassId::IllegalStateException
        | ClassId::ArithmeticException
        | ClassId::ClassCastException
        | ClassId::Error
        | ClassId::NoClassDefFoundError
        | ClassId::Display
        | ClassId::Displayable
        | ClassId::Canvas
        | ClassId::GameCanvas
        | ClassId::Screen
        | ClassId::Form
        | ClassId::Item
        | ClassId::StringItem
        | ClassId::TextField
        | ClassId::ChoiceGroup
        | ClassId::List
        | ClassId::Choice
        | ClassId::Alert
        | ClassId::AlertType
        | ClassId::ItemStateListener
        | ClassId::Command
        | ClassId::CommandListener
        | ClassId::OutputStream
        | ClassId::ByteArrayOutputStream
        | ClassId::InputStream
        | ClassId::ByteArrayInputStream
        | ClassId::PackageInputStream
        | ClassId::Reader
        | ClassId::DataInput
        | ClassId::DataInputStream
        | ClassId::DataOutput
        | ClassId::DataOutputStream
        | ClassId::PrintStream
        | ClassId::System
        | ClassId::Class
        | ClassId::ClassNotFoundException
        | ClassId::InstantiationException
        | ClassId::IllegalAccessException
        | ClassId::Math
        | ClassId::Timer
        | ClassId::TimerTask
        | ClassId::MediaManager
        | ClassId::Player
        | ClassId::PcmPlayer
        | ClassId::PlayerListener
        | ClassId::MediaException
        | ClassId::Controllable
        | ClassId::MediaControl
        | ClassId::VolumeControl
        | ClassId::RecordStore
        | ClassId::RecordStoreException
        | ClassId::RecordStoreNotFoundException
        | ClassId::RecordStoreNotOpenException
        | ClassId::RecordStoreFullException
        | ClassId::InvalidRecordIdException => None,
    }
}

fn register_bootstrap_constructors(environment: &mut ClassEnvironment, root_count: usize) {
    for class in [
        ClassId::Object,
        ClassId::Throwable,
        ClassId::Exception,
        ClassId::RuntimeException,
        ClassId::NullPointerException,
        ClassId::IllegalMonitorStateException,
    ] {
        let Some(program_method) = exception_constructor_id(class, root_count) else {
            continue;
        };
        environment
            .class_mut(class)
            .expect("bootstrap class exists")
            .methods
            .push(MethodDeclaration {
                name: b"<init>".to_vec(),
                descriptor: b"()V".to_vec(),
                access_flags: 0x0001,
                program_method: Some(program_method),
            });
    }
}

fn bootstrap_super_constructor(owner: ClassId, super_constructor: usize) -> MethodProgram {
    MethodProgram {
        instructions: vec![
            Instruction {
                pc: 0,
                op: Op::LoadReference(0),
            },
            Instruction {
                pc: 1,
                op: Op::Call(super_constructor),
            },
            Instruction {
                pc: 4,
                op: Op::ReturnVoid,
            },
        ],
        code_len: 5,
        max_stack: 1,
        max_locals: 1,
        parameters: Vec::new(),
        return_type: ReturnType::Void,
        owner,
        access_flags: 0x0001,
        is_static: false,
        constructor: true,
        name: b"<init>".to_vec(),
        descriptor: b"()V".to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    }
}

fn number_format_exception_constructor_target(
    environment: &mut ClassEnvironment,
    methods: &mut Vec<Option<MethodProgram>>,
    pc: usize,
) -> Result<usize, PrepareError> {
    const NAME: &[u8] = b"<init>";
    const DESCRIPTOR: &[u8] = b"()V";

    if let Some(target) = environment
        .declared_method(ClassId::NumberFormatException, NAME, DESCRIPTOR)
        .and_then(|method| method.program_method)
    {
        return Ok(target);
    }

    let runtime_constructor = methods
        .iter()
        .position(|method| {
            method.as_ref().is_some_and(|method| {
                method.owner == ClassId::RuntimeException
                    && method.constructor
                    && method.name == NAME
                    && method.descriptor == DESCRIPTOR
            })
        })
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    environment
        .class_mut(ClassId::NumberFormatException)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidClassReference))?
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    methods
        .try_reserve(2)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;

    let illegal_argument_constructor = methods.len();
    let number_format_constructor = illegal_argument_constructor + 1;
    methods.push(Some(bootstrap_super_constructor(
        ClassId::IllegalArgumentException,
        runtime_constructor,
    )));
    methods.push(Some(bootstrap_super_constructor(
        ClassId::NumberFormatException,
        illegal_argument_constructor,
    )));
    environment
        .class_mut(ClassId::NumberFormatException)
        .expect("NumberFormatException was checked above")
        .methods
        .push(MethodDeclaration {
            name: NAME.to_vec(),
            descriptor: DESCRIPTOR.to_vec(),
            access_flags: 0x0001,
            program_method: Some(number_format_constructor),
        });
    Ok(number_format_constructor)
}

fn class_name(class: ClassId) -> Option<&'static str> {
    match class {
        ClassId::Object => Some("java.lang.Object"),
        ClassId::Runnable => Some("java.lang.Runnable"),
        ClassId::Enumeration => Some("java.util.Enumeration"),
        ClassId::NoSuchElementException => Some("java.util.NoSuchElementException"),
        ClassId::Class => Some("java.lang.Class"),
        ClassId::ClassNotFoundException => Some("java.lang.ClassNotFoundException"),
        ClassId::Math => Some("java.lang.Math"),
        ClassId::InstantiationException => Some("java.lang.InstantiationException"),
        ClassId::IllegalAccessException => Some("java.lang.IllegalAccessException"),
        ClassId::Timer => Some("java.util.Timer"),
        ClassId::TimerTask => Some("java.util.TimerTask"),
        ClassId::MediaManager => Some("javax.microedition.media.Manager"),
        ClassId::Player => Some("javax.microedition.media.Player"),
        ClassId::PcmPlayer => Some("kilox.internal.PcmPlayer"),
        ClassId::PlayerListener => Some("javax.microedition.media.PlayerListener"),
        ClassId::MediaException => Some("javax.microedition.media.MediaException"),
        ClassId::Controllable => Some("javax.microedition.media.Controllable"),
        ClassId::MediaControl => Some("javax.microedition.media.Control"),
        ClassId::VolumeControl => Some("javax.microedition.media.control.VolumeControl"),
        ClassId::String => Some("java.lang.String"),
        ClassId::StringBuffer => Some("java.lang.StringBuffer"),
        ClassId::Random => Some("java.util.Random"),
        ClassId::BoxedLong => Some("java.lang.Long"),
        ClassId::BoxedInteger => Some("java.lang.Integer"),
        ClassId::Throwable => Some("java.lang.Throwable"),
        ClassId::Exception => Some("java.lang.Exception"),
        ClassId::RuntimeException => Some("java.lang.RuntimeException"),
        ClassId::Error => Some("java.lang.Error"),
        ClassId::NoClassDefFoundError => Some("java.lang.NoClassDefFoundError"),
        ClassId::NullPointerException => Some("java.lang.NullPointerException"),
        ClassId::IllegalMonitorStateException => Some("java.lang.IllegalMonitorStateException"),
        ClassId::IllegalThreadStateException => Some("java.lang.IllegalThreadStateException"),
        ClassId::InterruptedException => Some("java.lang.InterruptedException"),
        ClassId::Thread => Some("java.lang.Thread"),
        ClassId::Midlet => Some("javax.microedition.midlet.MIDlet"),
        ClassId::MidletStateChangeException => {
            Some("javax.microedition.midlet.MIDletStateChangeException")
        }
        ClassId::IntArray => Some("[I"),
        ClassId::ByteArray => Some("[B"),
        ClassId::BooleanArray => Some("[Z"),
        ClassId::CharArray => Some("[C"),
        ClassId::ShortArray => Some("[S"),
        ClassId::LongArray => Some("[J"),
        ClassId::FloatArray => Some("[F"),
        ClassId::DoubleArray => Some("[D"),
        ClassId::ObjectArray => Some("[Ljava/lang/Object;"),
        ClassId::IndexOutOfBoundsException => Some("java.lang.IndexOutOfBoundsException"),
        ClassId::ArrayIndexOutOfBoundsException => Some("java.lang.ArrayIndexOutOfBoundsException"),
        ClassId::StringIndexOutOfBoundsException => {
            Some("java.lang.StringIndexOutOfBoundsException")
        }
        ClassId::NegativeArraySizeException => Some("java.lang.NegativeArraySizeException"),
        ClassId::ArrayStoreException => Some("java.lang.ArrayStoreException"),
        ClassId::Image => Some("javax.microedition.lcdui.Image"),
        ClassId::Graphics => Some("javax.microedition.lcdui.Graphics"),
        ClassId::Font => Some("javax.microedition.lcdui.Font"),
        ClassId::IllegalArgumentException => Some("java.lang.IllegalArgumentException"),
        ClassId::IllegalStateException => Some("java.lang.IllegalStateException"),
        ClassId::ArithmeticException => Some("java.lang.ArithmeticException"),
        ClassId::ClassCastException => Some("java.lang.ClassCastException"),
        ClassId::NumberFormatException => Some("java.lang.NumberFormatException"),
        ClassId::IoException => Some("java.io.IOException"),
        ClassId::EofException => Some("java.io.EOFException"),
        ClassId::UtfDataFormatException => Some("java.io.UTFDataFormatException"),
        ClassId::Display => Some("javax.microedition.lcdui.Display"),
        ClassId::Displayable => Some("javax.microedition.lcdui.Displayable"),
        ClassId::Canvas => Some("javax.microedition.lcdui.Canvas"),
        ClassId::GameCanvas => Some("javax.microedition.lcdui.game.GameCanvas"),
        ClassId::Screen => Some("javax.microedition.lcdui.Screen"),
        ClassId::Form => Some("javax.microedition.lcdui.Form"),
        ClassId::Item => Some("javax.microedition.lcdui.Item"),
        ClassId::StringItem => Some("javax.microedition.lcdui.StringItem"),
        ClassId::TextField => Some("javax.microedition.lcdui.TextField"),
        ClassId::ChoiceGroup => Some("javax.microedition.lcdui.ChoiceGroup"),
        ClassId::List => Some("javax.microedition.lcdui.List"),
        ClassId::Choice => Some("javax.microedition.lcdui.Choice"),
        ClassId::Alert => Some("javax.microedition.lcdui.Alert"),
        ClassId::AlertType => Some("javax.microedition.lcdui.AlertType"),
        ClassId::ItemStateListener => Some("javax.microedition.lcdui.ItemStateListener"),
        ClassId::Command => Some("javax.microedition.lcdui.Command"),
        ClassId::CommandListener => Some("javax.microedition.lcdui.CommandListener"),
        ClassId::OutputStream => Some("java.io.OutputStream"),
        ClassId::ByteArrayOutputStream => Some("java.io.ByteArrayOutputStream"),
        ClassId::InputStream => Some("java.io.InputStream"),
        ClassId::Reader => Some("java.io.Reader"),
        ClassId::ByteArrayInputStream => Some("java.io.ByteArrayInputStream"),
        ClassId::PackageInputStream => Some("org.kilox.internal.PackageInputStream"),
        ClassId::DataInput => Some("java.io.DataInput"),
        ClassId::DataInputStream => Some("java.io.DataInputStream"),
        ClassId::DataOutput => Some("java.io.DataOutput"),
        ClassId::DataOutputStream => Some("java.io.DataOutputStream"),
        ClassId::PrintStream => Some("java.io.PrintStream"),
        ClassId::System => Some("java.lang.System"),
        ClassId::RecordStore => Some("javax.microedition.rms.RecordStore"),
        ClassId::RecordStoreException => Some("javax.microedition.rms.RecordStoreException"),
        ClassId::RecordStoreNotFoundException => {
            Some("javax.microedition.rms.RecordStoreNotFoundException")
        }
        ClassId::RecordStoreNotOpenException => {
            Some("javax.microedition.rms.RecordStoreNotOpenException")
        }
        ClassId::RecordStoreFullException => {
            Some("javax.microedition.rms.RecordStoreFullException")
        }
        ClassId::InvalidRecordIdException => {
            Some("javax.microedition.rms.InvalidRecordIDException")
        }
        ClassId::User(_) | ClassId::TypedArray(_) => None,
    }
}

fn check_uninitialized_back_edge(
    shape: &FrameShape,
    index: usize,
    target: usize,
    pc: usize,
) -> Result<(), PrepareError> {
    if target <= index
        && (shape.stack.iter().copied().any(is_uninitialized)
            || shape.locals.iter().flatten().copied().any(is_uninitialized))
    {
        return Err(error(pc, PrepareErrorKind::InvalidConstructor));
    }
    Ok(())
}

fn is_return(op: Op) -> bool {
    matches!(
        op,
        Op::ReturnInt
            | Op::ReturnLong
            | Op::ReturnFloat
            | Op::ReturnDouble
            | Op::ReturnReference
            | Op::ReturnVoid
    )
}

impl IntProgram {
    /// Prepare one static `()I` root from a closed set of exact class files.
    /// Class inputs are canonically ordered by internal name for image identity.
    pub fn prepare_class_bundle_from_bytes(
        class_files: &[&[u8]],
        entry_class: &[u8],
        entry_name: &[u8],
        entry_descriptor: &[u8],
    ) -> Result<Self, ReferenceProgramError> {
        let roots = [(entry_class, entry_name, entry_descriptor)];
        Self::prepare_class_bundle_inner(
            class_files.iter().map(|bytes| (*bytes, None)),
            &roots,
            &[],
            BundleMode::Singleton,
        )
    }

    /// Prepare ordered static `()I` roots from one shared closed class bundle.
    pub fn prepare_scheduler_bundle_from_bytes(
        class_files: &[&[u8]],
        entries: &[(&[u8], &[u8], &[u8])],
    ) -> Result<Self, ReferenceProgramError> {
        Self::prepare_class_bundle_inner(
            class_files.iter().map(|bytes| (*bytes, None)),
            entries,
            &[],
            BundleMode::Scheduler,
        )
    }

    /// Prepare an explicitly named root from the JAR's closed class bundle.
    ///
    /// Class paths must match their declared internal names byte for byte.
    /// Execution and checkpoint identity use the class bytes and qualified root.
    pub fn prepare_class_bundle_from_jar(
        jar: &[u8],
        entry_class: &[u8],
        entry_name: &[u8],
        entry_descriptor: &[u8],
    ) -> Result<Self, PackageProgramError> {
        let archive = PackageArchive::open(jar).map_err(PackageProgramError::Archive)?;
        Self::prepare_jar_bundle_inner(
            &archive,
            &[(entry_class, entry_name, entry_descriptor)],
            &[],
            BundleMode::Singleton,
        )
    }

    /// Prepare ordered, explicitly named roots sharing one JAR class bundle.
    pub fn prepare_scheduler_bundle_from_jar(
        jar: &[u8],
        entries: &[(&[u8], &[u8], &[u8])],
    ) -> Result<Self, PackageProgramError> {
        let archive = PackageArchive::open(jar).map_err(PackageProgramError::Archive)?;
        Self::prepare_jar_bundle_inner(&archive, entries, &[], BundleMode::Scheduler)
    }

    pub(crate) fn prepare_session_bundle_from_archive(
        archive: &PackageArchive<'_>,
        entries: &[(&[u8], &[u8], &[u8])],
        callbacks: &[CallbackEntry<'_>],
    ) -> Result<Self, PackageProgramError> {
        Self::prepare_jar_bundle_inner(archive, entries, callbacks, BundleMode::Session)
    }

    pub(crate) fn prepare_constructor_bundle_from_archive(
        archive: &PackageArchive<'_>,
        receiver_class: &[u8],
        callbacks: &[CallbackEntry<'_>],
    ) -> Result<Self, PackageProgramError> {
        Self::prepare_jar_bundle_inner(
            archive,
            &[(receiver_class, b"<init>", b"()V")],
            callbacks,
            BundleMode::ConstructorSession,
        )
    }

    pub(crate) fn prepare_midlet_bundle_from_archive(
        archive: &PackageArchive<'_>,
        receiver_class: &[u8],
    ) -> Result<Self, PackageProgramError> {
        let callbacks = [
            (b"startApp".as_slice(), b"()V".as_slice()),
            (b"pauseApp", b"()V"),
            (b"destroyApp", b"(Z)V"),
        ]
        .map(|(name, descriptor)| CallbackEntry {
            receiver_class,
            name,
            descriptor,
        });
        Self::prepare_jar_bundle_inner(
            archive,
            &[(receiver_class, b"<init>", b"()V")],
            &callbacks,
            BundleMode::MidletSession,
        )
    }

    fn prepare_jar_bundle_inner(
        archive: &PackageArchive<'_>,
        roots: &[(&[u8], &[u8], &[u8])],
        callbacks: &[CallbackEntry<'_>],
        mode: BundleMode,
    ) -> Result<Self, PackageProgramError> {
        let mut class_inputs = Vec::new();
        let limits = BundleLimits::for_midlet(mode == BundleMode::MidletSession);
        let mut remaining = limits.class_bytes;
        for path in archive.names() {
            let Some(name) = path.strip_suffix(".class") else {
                continue;
            };
            if class_inputs.len() == limits.classes {
                return Err(PackageProgramError::Program(
                    ReferenceProgramError::InputTooLarge,
                ));
            }
            let bytes = archive
                .read_bounded(path, remaining)
                .map_err(PackageProgramError::Archive)?
                .ok_or(PackageProgramError::Archive(ArchiveError::Malformed))?;
            remaining -= bytes.len();
            class_inputs.push((bytes, name.as_bytes()));
        }
        Self::prepare_class_bundle_inner(
            class_inputs
                .iter()
                .map(|(bytes, name)| (bytes.as_ref(), Some(*name))),
            roots,
            callbacks,
            mode,
        )
        .map_err(PackageProgramError::Program)
    }

    fn prepare_class_bundle_inner<'a>(
        class_bytes: impl ExactSizeIterator<Item = (&'a [u8], Option<&'a [u8]>)> + Clone,
        roots: &[(&[u8], &[u8], &[u8])],
        callbacks: &[CallbackEntry<'_>],
        mode: BundleMode,
    ) -> Result<Self, ReferenceProgramError> {
        let scheduler = mode != BundleMode::Singleton;
        let limits = BundleLimits::for_midlet(mode == BundleMode::MidletSession);
        let root_count = match mode {
            BundleMode::Singleton | BundleMode::ConstructorSession | BundleMode::MidletSession => {
                1..=1
            }
            BundleMode::Scheduler | BundleMode::Session => 2..=MAX_THREADS,
        };
        if class_bytes.len() == 0
            || class_bytes.len() > limits.classes
            || !root_count.contains(&roots.len())
            || callbacks.len() > MAX_CALLBACK_ENTRIES
            || callbacks.iter().any(|callback| {
                callback.receiver_class.len() > usize::from(u16::MAX)
                    || callback.name.len() > usize::from(u16::MAX)
                    || callback.descriptor.len() > usize::from(u16::MAX)
            })
            || roots.iter().any(|(class, name, descriptor)| {
                class.len() > usize::from(u16::MAX)
                    || name.len() > usize::from(u16::MAX)
                    || descriptor.len() > usize::from(u16::MAX)
            })
        {
            return Err(ReferenceProgramError::InputTooLarge);
        }
        let total_source_bytes = class_bytes
            .clone()
            .try_fold(0usize, |total, (bytes, _)| total.checked_add(bytes.len()));
        if total_source_bytes.is_none_or(|total| total > limits.class_bytes) {
            return Err(ReferenceProgramError::InputTooLarge);
        }
        let mut parsed = Vec::new();
        parsed
            .try_reserve_exact(class_bytes.len())
            .map_err(|_| ReferenceProgramError::AllocationFailed)?;
        for (bytes, expected_name) in class_bytes {
            let class = parse_class(bytes).map_err(ReferenceProgramError::ClassFile)?;
            let name = class.class_name_bytes().ok_or_else(|| {
                ReferenceProgramError::Prepare(error(0, PrepareErrorKind::InvalidClassReference))
            })?;
            if expected_name.is_some_and(|expected| expected != name) {
                return Err(ReferenceProgramError::Prepare(error(
                    0,
                    PrepareErrorKind::InvalidClassReference,
                )));
            }
            parsed.push((name, bytes, class));
        }
        parsed.sort_by(|left, right| left.0.cmp(right.0));
        let mut classes = Vec::new();
        let mut canonical_bytes = Vec::new();
        classes
            .try_reserve_exact(parsed.len())
            .map_err(|_| ReferenceProgramError::AllocationFailed)?;
        canonical_bytes
            .try_reserve_exact(parsed.len())
            .map_err(|_| ReferenceProgramError::AllocationFailed)?;
        for (_, bytes, class) in parsed {
            let mut owned = Vec::new();
            owned
                .try_reserve_exact(bytes.len())
                .map_err(|_| ReferenceProgramError::AllocationFailed)?;
            owned.extend_from_slice(bytes);
            canonical_bytes.push(owned);
            classes.push(class);
        }
        let mut callback_order = callbacks.to_vec();
        callback_order.sort_unstable();
        if callback_order.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(ReferenceProgramError::Prepare(error(
                0,
                PrepareErrorKind::UnsupportedMethod("duplicate callback entry"),
            )));
        }
        let mut program = prepare_bundle_program(&classes, roots, &callback_order, mode)
            .map_err(ReferenceProgramError::Prepare)?;
        let mut launch_entries = Vec::new();
        launch_entries
            .try_reserve_exact(roots.len())
            .map_err(|_| ReferenceProgramError::AllocationFailed)?;
        for (class, name, descriptor) in roots {
            launch_entries.push((class.to_vec(), name.to_vec(), descriptor.to_vec()));
        }
        let (entry_class, entry_name, entry_descriptor) = launch_entries[0].clone();
        program.checkpoint_identity = Some(ProgramIdentity {
            preparation_mode: if mode == BundleMode::MidletSession {
                CHECKPOINT_MIDLET_PREPARATION_MODE
            } else if scheduler {
                CHECKPOINT_SCHEDULER_PREPARATION_MODE
            } else {
                CHECKPOINT_REFERENCE_PREPARATION_MODE
            },
            entry_class,
            entry_name,
            entry_descriptor,
            launch_entries,
            callback_entries: callback_order
                .iter()
                .map(|callback| {
                    (
                        callback.receiver_class.to_vec(),
                        callback.name.to_vec(),
                        callback.descriptor.to_vec(),
                    )
                })
                .collect(),
            class_files: canonical_bytes,
        });
        Ok(program)
    }

    fn launch_constructor(&self) -> Option<&MethodProgram> {
        let [entry] = self.entries.as_slice() else {
            return None;
        };
        self.methods.get(*entry).filter(|method| method.constructor)
    }

    /// Prepare exactly one static int-return method with either zero or one
    /// int parameter. This checks only the explicitly supported opcode subset.
    pub fn prepare(class: &ClassFile<'_>, name: &[u8]) -> Result<Self, PrepareError> {
        check_class_admission(class)?;
        let mut selected = None;
        for member in &class.methods {
            if class.utf8_bytes(member.name_index) == Some(name)
                && selected.replace(member).is_some()
            {
                return Err(error(0, PrepareErrorKind::AmbiguousMethod));
            }
        }
        let member = selected.ok_or_else(|| error(0, PrepareErrorKind::MethodNotFound))?;
        let arguments = supported_method_arguments(class, member)?;
        let code = member.code.as_ref().expect("validated Code presence");
        let mut program = Self::verify(code, arguments)?;
        program.methods[0].name = class
            .utf8_bytes(member.name_index)
            .expect("validated method name")
            .to_vec();
        program.methods[0].descriptor = class
            .utf8_bytes(member.descriptor_index)
            .expect("validated method descriptor")
            .to_vec();
        Ok(program)
    }

    // Retain the original single-method admission path, including rejection of
    // invokestatic, so its callers and tests do not silently gain new semantics.
    fn verify(code: &Code<'_>, arguments: usize) -> Result<Self, PrepareError> {
        let method = MethodProgram::decode(code, arguments, false)?;
        method.validate_with_environment(
            std::slice::from_ref(&method),
            &[],
            &ClassEnvironment::bootstrap(),
            &[],
            &[],
        )?;
        Ok(Self {
            methods: vec![method],
            entry: 0,
            entries: vec![0],
            fields: Vec::new(),
            call_sites: Vec::new(),
            class_environment: ClassEnvironment::bootstrap(),
            string_literals: Vec::new(),
            checkpoint_identity: None,
        })
    }

    /// Closed experimental proof: a class without <clinit>, with same-class
    /// static invocations and integer-only ()I or (I)I method descriptors.
    /// This is not general class loading, initialization, or CLDC verification.
    pub fn prepare_with_calls(
        class: &ClassFile<'_>,
        name: &[u8],
        descriptor: &[u8],
    ) -> Result<Self, PrepareError> {
        check_class_admission(class)?;
        // This proof admits only ordinary static methods as entrypoints.
        // Constructor/class-initializer names are not callable as ordinary methods.
        if method_name_kind(name, 0)? != MethodNameKind::Ordinary {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("special method entry unsupported"),
            ));
        }
        if class
            .methods
            .iter()
            .any(|member| class.utf8_bytes(member.name_index) == Some(b"<clinit>".as_slice()))
        {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("class initialization unsupported"),
            ));
        }
        // Build this temporary index once: hostile classes may contain many
        // unused methods and repeated calls. None retains duplicate ambiguity
        // without rejecting unrelated declarations outside the selected proof.
        let mut members_by_signature = BTreeMap::new();
        for (index, member) in class.methods.iter().enumerate() {
            let (Some(method_name), Some(signature)) = (
                class.utf8_bytes(member.name_index),
                class.utf8_bytes(member.descriptor_index),
            ) else {
                continue;
            };
            members_by_signature
                .entry((method_name, signature))
                .and_modify(|member| *member = None)
                .or_insert(Some(index));
        }
        let entry_member = match members_by_signature.get(&(name, descriptor)) {
            Some(Some(index)) => *index,
            Some(None) => return Err(error(0, PrepareErrorKind::AmbiguousMethod)),
            None => return Err(error(0, PrepareErrorKind::MethodNotFound)),
        };
        let mut member_to_id = vec![None; class.methods.len()];
        member_to_id[entry_member] = Some(0usize);
        let mut pending = VecDeque::from([entry_member]);
        let mut compiled: Vec<Option<MethodProgram>> = vec![None];

        while let Some(member_index) = pending.pop_front() {
            let method_id = member_to_id[member_index].expect("queued method id");
            let member = &class.methods[member_index];
            let arguments = supported_method_arguments(class, member)?;
            let code = member.code.as_ref().expect("validated Code presence");
            let mut method = MethodProgram::decode(code, arguments, true)?;
            method.name = class
                .utf8_bytes(member.name_index)
                .expect("validated method name")
                .to_vec();
            method.descriptor = class
                .utf8_bytes(member.descriptor_index)
                .expect("validated method descriptor")
                .to_vec();
            for instruction in &mut method.instructions {
                let Op::Invoke(cp_index) = instruction.op else {
                    continue;
                };
                let at = instruction.pc;
                let (class_index, name_and_type_index) =
                    match class.constant_pool.get(cp_index as usize) {
                        Some(Constant::Methodref {
                            class_index,
                            name_and_type_index,
                        }) => (*class_index, *name_and_type_index),
                        _ => return Err(error(at, PrepareErrorKind::InvalidMethodReference)),
                    };
                let Some(Constant::Class { name_index }) =
                    class.constant_pool.get(class_index as usize)
                else {
                    return Err(error(at, PrepareErrorKind::InvalidMethodReference));
                };
                if class.utf8_bytes(*name_index) != class.class_name_bytes() {
                    return Err(error(
                        at,
                        PrepareErrorKind::UnsupportedMethod("cross-class invocation unsupported"),
                    ));
                }
                let Some(Constant::NameAndType {
                    name_index,
                    descriptor_index,
                }) = class.constant_pool.get(name_and_type_index as usize)
                else {
                    return Err(error(at, PrepareErrorKind::InvalidMethodReference));
                };
                let method_name = class
                    .utf8_bytes(*name_index)
                    .ok_or_else(|| error(at, PrepareErrorKind::InvalidMethodReference))?;
                let signature = class
                    .utf8_bytes(*descriptor_index)
                    .ok_or_else(|| error(at, PrepareErrorKind::InvalidMethodReference))?;
                if method_reference_name_kind(method_name, at)? != MethodNameKind::Ordinary {
                    return Err(error(
                        at,
                        PrepareErrorKind::UnsupportedMethod(
                            "special method invocation unsupported",
                        ),
                    ));
                }
                let resolved = match members_by_signature.get(&(method_name, signature)) {
                    Some(Some(index)) => *index,
                    Some(None) => return Err(error(at, PrepareErrorKind::AmbiguousMethod)),
                    None => return Err(error(at, PrepareErrorKind::UnresolvedMethod)),
                };
                // Callee eligibility and its Code are checked when dequeued.
                let next_id = if let Some(existing) = member_to_id[resolved] {
                    existing
                } else {
                    if compiled.len() >= MAX_METHODS {
                        return Err(error(
                            at,
                            PrepareErrorKind::UnsupportedMethod("method count limit"),
                        ));
                    }
                    let id = compiled.len();
                    member_to_id[resolved] = Some(id);
                    compiled.push(None);
                    pending.push_back(resolved);
                    id
                };
                instruction.op = Op::Call(next_id);
            }
            compiled[method_id] = Some(method);
        }

        let methods: Vec<MethodProgram> = compiled
            .into_iter()
            .map(|method| method.expect("queued methods decoded"))
            .collect();
        for method in &methods {
            method.validate_with_environment(
                &methods,
                &[],
                &ClassEnvironment::bootstrap(),
                &[],
                &[],
            )?;
        }
        Ok(Self {
            methods,
            entry: 0,
            entries: vec![0],
            fields: Vec::new(),
            call_sites: Vec::new(),
            class_environment: ClassEnvironment::bootstrap(),
            string_literals: Vec::new(),
            checkpoint_identity: None,
        })
    }

    /// Prepare one static `()I` entry and its bounded same-class reference
    /// closure. Object and Throwable bootstrap frames are VM-authored and
    /// stepped by this interpreter; this is not general class loading or CLDC
    /// verification.
    pub fn prepare_reference_program(
        class: &ClassFile<'_>,
        entry_name: &[u8],
        entry_descriptor: &[u8],
    ) -> Result<Self, PrepareError> {
        Self::prepare_reference_program_multi(class, &[(entry_name, entry_descriptor)], false)
    }

    /// Prepare one shared method table and state layout for an ordered set of
    /// static `()I` scheduler roots. This backend does not expose Java threads.
    pub fn prepare_scheduler_program(
        class: &ClassFile<'_>,
        entries: &[(&[u8], &[u8])],
    ) -> Result<Self, PrepareError> {
        if !(2..=MAX_THREADS).contains(&entries.len()) {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("scheduler root count limit"),
            ));
        }
        Self::prepare_reference_program_multi(class, entries, true)
    }

    fn prepare_reference_program_multi(
        class: &ClassFile<'_>,
        entries: &[(&[u8], &[u8])],
        scheduler: bool,
    ) -> Result<Self, PrepareError> {
        const OBJECT_NAME: &[u8] = b"java/lang/Object";
        const INIT_NAME: &[u8] = b"<init>";
        const VOID_DESCRIPTOR: &[u8] = b"()V";
        const OBJECT_CONSTRUCTOR_ID: usize = 1;
        const THROWABLE_CONSTRUCTOR_ID: usize = 2;
        const ACC_ABSTRACT: u16 = 0x0400;

        check_class_admission(class)?;
        let guest_name = class
            .class_name_bytes()
            .ok_or_else(|| error(0, PrepareErrorKind::InvalidClassReference))?;
        if class.major_version != 48
            || class.minor_version != 0
            || class_id_for_name(guest_name, b"").is_some()
            || guest_name == DOUBLE_CLASS_NAME
            || guest_name == FLOAT_CLASS_NAME
            || guest_name == SYSTEM_CLASS_NAME
            || !class.interfaces.is_empty()
            || referenced_class_name(class, class.super_class, 0)? != OBJECT_NAME
        {
            return Err(error(0, PrepareErrorKind::InvalidClassReference));
        }
        if entries.is_empty() {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("entry must be an ordinary static ()I method"),
            ));
        }
        for (name, descriptor) in entries {
            if method_name_kind(name, 0)? != MethodNameKind::Ordinary || *descriptor != b"()I" {
                return Err(error(
                    0,
                    PrepareErrorKind::UnsupportedMethod(
                        "entry must be an ordinary static ()I method",
                    ),
                ));
            }
        }
        if class
            .methods
            .iter()
            .any(|member| class.utf8_bytes(member.name_index) == Some(b"<clinit>".as_slice()))
        {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("class initialization unsupported"),
            ));
        }

        if class.fields.len() > MAX_FIELDS {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("field count limit"),
            ));
        }
        let mut fields = Vec::with_capacity(class.fields.len());
        let mut field_by_signature = BTreeMap::new();
        let mut next_static_slot = 0usize;
        let mut next_instance_slot = 0usize;
        for member in &class.fields {
            const ACC_PRIVATE: u16 = 0x0002;
            const ACC_STATIC: u16 = 0x0008;
            const ACC_VOLATILE: u16 = 0x0040;
            let name = class
                .utf8_bytes(member.name_index)
                .ok_or_else(|| error(0, PrepareErrorKind::InvalidFieldName))?;
            validate_field_name(name, 0)?;
            let descriptor = class
                .utf8_bytes(member.descriptor_index)
                .ok_or_else(|| error(0, PrepareErrorKind::InvalidFieldReference))?;
            let value_type =
                parse_guest_field_descriptor(descriptor, guest_name).ok_or_else(|| {
                    error(
                        0,
                        PrepareErrorKind::UnsupportedMethod("field descriptor outside subset"),
                    )
                })?;
            let permitted_field_flags =
                ACC_PRIVATE | ACC_STATIC | if scheduler { ACC_VOLATILE } else { 0 };
            if member.access_flags & !permitted_field_flags != 0
                || member.access_flags & ACC_PRIVATE == 0
            {
                return Err(error(0, PrepareErrorKind::InvalidFieldAccessFlags));
            }
            if member.attributes.iter().any(|attribute| {
                class.utf8_bytes(attribute.name_index) == Some(b"ConstantValue".as_slice())
            }) {
                return Err(error(
                    0,
                    PrepareErrorKind::UnsupportedMethod("ConstantValue unsupported"),
                ));
            }
            let signature = (name, descriptor);
            if field_by_signature.contains_key(&signature) {
                return Err(error(0, PrepareErrorKind::DuplicateField));
            }
            let is_static = member.access_flags & ACC_STATIC != 0;
            let slot = if is_static {
                let slot = next_static_slot;
                next_static_slot += 1;
                slot
            } else {
                let slot = next_instance_slot;
                next_instance_slot += 1;
                slot
            };
            let field_id = fields.len();
            fields.push(FieldProgram {
                owner: ClassId::User(0),
                name: name.to_vec(),
                descriptor: descriptor.to_vec(),
                value_type,
                constant_value: None,
                access_flags: member.access_flags,
                is_static,
                slot,
            });
            field_by_signature.insert(signature, field_id);
        }

        // Index all declared signatures once. Duplicate signatures remain
        // ambiguous, while unrelated unreachable methods are not admitted.
        let mut members_by_signature = BTreeMap::new();
        for (index, member) in class.methods.iter().enumerate() {
            let (Some(name), Some(descriptor)) = (
                class.utf8_bytes(member.name_index),
                class.utf8_bytes(member.descriptor_index),
            ) else {
                continue;
            };
            members_by_signature
                .entry((name, descriptor))
                .and_modify(|member| *member = None)
                .or_insert(Some(index));
        }
        let mut root_members = Vec::new();
        let mut seen_entries = BTreeMap::new();
        root_members
            .try_reserve_exact(entries.len())
            .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
        for (name, descriptor) in entries {
            if seen_entries.insert((*name, *descriptor), ()).is_some() {
                return Err(error(
                    0,
                    PrepareErrorKind::UnsupportedMethod("duplicate scheduler entry"),
                ));
            }
            let member = match members_by_signature.get(&(*name, *descriptor)) {
                Some(Some(index)) => *index,
                Some(None) => return Err(error(0, PrepareErrorKind::AmbiguousMethod)),
                None => return Err(error(0, PrepareErrorKind::MethodNotFound)),
            };
            root_members.push(member);
        }

        // Bootstrap constructor IDs stay fixed. Every root receives its ID
        // before helper discovery, so all roots share one deterministic table.
        let object_constructor = MethodProgram {
            instructions: vec![Instruction {
                pc: 0,
                op: Op::ReturnVoid,
            }],
            code_len: 1,
            max_stack: 0,
            max_locals: 1,
            parameters: Vec::new(),
            return_type: ReturnType::Void,
            owner: ClassId::Object,
            access_flags: 0x0001,
            is_static: false,
            constructor: true,
            name: INIT_NAME.to_vec(),
            descriptor: VOID_DESCRIPTOR.to_vec(),
            exception_handlers: Vec::new(),
            native_hook: None,
            switches: Vec::new(),
        };
        let throwable_constructor = MethodProgram {
            instructions: vec![
                Instruction {
                    pc: 0,
                    op: Op::LoadReference(0),
                },
                Instruction {
                    pc: 1,
                    op: Op::Call(OBJECT_CONSTRUCTOR_ID),
                },
                Instruction {
                    pc: 4,
                    op: Op::ReturnVoid,
                },
            ],
            code_len: 5,
            max_stack: 1,
            max_locals: 1,
            parameters: Vec::new(),
            return_type: ReturnType::Void,
            owner: ClassId::Throwable,
            access_flags: 0x0001,
            is_static: false,
            constructor: true,
            name: INIT_NAME.to_vec(),
            descriptor: VOID_DESCRIPTOR.to_vec(),
            exception_handlers: Vec::new(),
            native_hook: None,
            switches: Vec::new(),
        };
        let mut compiled = vec![None, Some(object_constructor), Some(throwable_constructor)];
        let mut call_sites = Vec::new();
        let mut member_to_id = vec![None; class.methods.len()];
        let mut pending_roots = VecDeque::new();
        pending_roots
            .try_reserve(root_members.len())
            .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
        let mut root_ids = Vec::new();
        root_ids
            .try_reserve_exact(root_members.len())
            .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
        for (root_position, member_index) in root_members.iter().copied().enumerate() {
            let method_id = if root_position == 0 {
                0
            } else {
                compiled.push(None);
                compiled.len() - 1
            };
            member_to_id[member_index] = Some(method_id);
            pending_roots.push_back(member_index);
            root_ids.push(method_id);
        }
        let exception_constructor = compiled.len();
        compiled.push(Some(bootstrap_super_constructor(
            ClassId::Exception,
            THROWABLE_CONSTRUCTOR_ID,
        )));
        compiled.push(Some(bootstrap_super_constructor(
            ClassId::RuntimeException,
            exception_constructor,
        )));
        compiled.push(Some(bootstrap_super_constructor(
            ClassId::NullPointerException,
            exception_constructor + 1,
        )));
        compiled.push(Some(bootstrap_super_constructor(
            ClassId::IllegalMonitorStateException,
            exception_constructor + 1,
        )));
        let mut string_literals = Vec::new();
        let mut pending = pending_roots;
        let mut guest_method_count = root_members.len();

        while let Some(member_index) = pending.pop_front() {
            let method_id = member_to_id[member_index].expect("queued method id");
            let member = &class.methods[member_index];
            let method_name = class
                .utf8_bytes(member.name_index)
                .ok_or_else(|| error(0, PrepareErrorKind::InvalidMethodReference))?;
            let descriptor = class
                .utf8_bytes(member.descriptor_index)
                .ok_or_else(|| error(0, PrepareErrorKind::InvalidMethodReference))?;
            let constructor = method_name == INIT_NAME;
            if member.access_flags & 0x0100 != 0 {
                if scheduler {
                    return Err(error(
                        0,
                        PrepareErrorKind::UnsupportedMethod(
                            "native hooks are unsupported in scheduler closures",
                        ),
                    ));
                }
                let operation = check_native_hook(member, method_name, descriptor)?;
                compiled[method_id] = Some(MethodProgram {
                    instructions: Vec::new(),
                    code_len: 0,
                    max_stack: 0,
                    max_locals: 1,
                    parameters: vec![ValueType::Int],
                    return_type: ReturnType::Int,
                    owner: ClassId::User(0),
                    access_flags: member.access_flags,
                    is_static: true,
                    constructor: false,
                    name: method_name.to_vec(),
                    descriptor: descriptor.to_vec(),
                    exception_handlers: Vec::new(),
                    native_hook: Some(operation),
                    switches: Vec::new(),
                });
                continue;
            }
            let (parameters, return_type, catch_classes) = if constructor {
                check_guest_constructor(class, member)?;
                (Vec::new(), ReturnType::Void, Vec::new())
            } else {
                check_reference_method(class, member, guest_name)?
            };
            let code = member.code.as_ref().expect("validated Code presence");
            let mut method = MethodProgram::decode_typed_with_admission(
                code,
                parameters,
                return_type,
                ClassId::User(0),
                constructor,
                OpcodeAdmission {
                    calls: true,
                    references: true,
                    monitors: scheduler,
                },
                !constructor,
            )?;
            method.name = method_name.to_vec();
            method.descriptor = descriptor.to_vec();
            if method.exception_handlers.len() != catch_classes.len() {
                return Err(error(0, PrepareErrorKind::InvalidExceptionHandler));
            }
            for (handler, catch_class) in method.exception_handlers.iter_mut().zip(catch_classes) {
                handler.catch_class = catch_class;
            }
            if constructor
                && method
                    .instructions
                    .iter()
                    .any(|i| matches!(i.op, Op::Throw))
            {
                return Err(error(
                    method
                        .instructions
                        .iter()
                        .find(|i| matches!(i.op, Op::Throw))
                        .expect("throwing constructor instruction exists")
                        .pc,
                    PrepareErrorKind::UnsupportedMethod(
                        "direct athrow in guest constructor unsupported",
                    ),
                ));
            }
            for instruction in &mut method.instructions {
                match instruction.op {
                    Op::LoadConstant(cp_index) => {
                        instruction.op = match class.constant_pool.get(cp_index as usize) {
                            Some(Constant::Integer(value)) => Op::Push(*value),
                            Some(Constant::String { .. }) => strings::literal(
                                class,
                                cp_index,
                                &mut string_literals,
                                instruction.pc,
                            )?,
                            Some(Constant::Float(bits)) => Op::PushFloat(*bits),
                            _ => {
                                return Err(error(
                                    instruction.pc,
                                    PrepareErrorKind::InvalidConstantReference,
                                ))
                            }
                        };
                    }
                    Op::WideConstant(cp_index) => {
                        instruction.op = match class.constant_pool.get(cp_index as usize) {
                            Some(Constant::Long(value)) => Op::PushLong(*value),
                            Some(Constant::Double(bits)) => Op::PushDouble(*bits),
                            _ => {
                                return Err(error(
                                    instruction.pc,
                                    PrepareErrorKind::InvalidConstantReference,
                                ))
                            }
                        };
                    }
                    Op::CheckCastConstant(cp) | Op::InstanceOfConstant(cp) => {
                        let name = referenced_class_name(class, cp, instruction.pc)?;
                        let target = class_id_for_name(name, guest_name).ok_or_else(|| {
                            error(instruction.pc, PrepareErrorKind::InvalidClassReference)
                        })?;
                        instruction.op = if matches!(instruction.op, Op::CheckCastConstant(_)) {
                            Op::CheckCast(target)
                        } else {
                            Op::InstanceOf(target)
                        };
                    }
                    Op::New(cp_index) => {
                        let class_name = referenced_class_name(class, cp_index, instruction.pc)?;
                        let allocated_class = class_id_for_name(class_name, guest_name)
                            .ok_or_else(|| {
                                error(
                                    instruction.pc,
                                    PrepareErrorKind::UnsupportedMethod(
                                        "allocation outside bootstrap/guest subset",
                                    ),
                                )
                            })?;
                        if allocated_class == ClassId::User(0)
                            && class.access_flags & ACC_ABSTRACT != 0
                        {
                            return Err(error(
                                instruction.pc,
                                PrepareErrorKind::UnsupportedMethod(
                                    "abstract guest allocation unsupported",
                                ),
                            ));
                        }
                        if is_array_class(allocated_class)
                            || is_lcdui_object_class(allocated_class)
                            || allocated_class == ClassId::Math
                        {
                            return Err(error(
                                instruction.pc,
                                PrepareErrorKind::InvalidClassReference,
                            ));
                        }
                        instruction.op = Op::AllocateObject(allocated_class);
                    }
                    Op::NewReferenceArrayConstant(cp_index) => {
                        let component = referenced_class_name(class, cp_index, instruction.pc)?;
                        if component != b"java/lang/Object" {
                            return Err(error(
                                instruction.pc,
                                PrepareErrorKind::UnsupportedMethod(
                                    "anewarray supports only Object components",
                                ),
                            ));
                        }
                        instruction.op = Op::NewArray(ArrayKind::Reference);
                    }
                    Op::GetField(cp_index, _)
                    | Op::PutField(cp_index, _)
                    | Op::GetStatic(cp_index)
                    | Op::PutStatic(cp_index) => {
                        let at = instruction.pc;
                        let (owner, name, field_descriptor) =
                            field_reference(class, cp_index as u16, at)?;
                        if owner == math::CLASS_NAME {
                            instruction.op =
                                math::read_constant(instruction.op, name, field_descriptor, at)?;
                            continue;
                        }
                        if owner != guest_name {
                            return Err(error(at, PrepareErrorKind::InvalidFieldReference));
                        }
                        let field_id =
                            field_by_signature
                                .get(&(name, field_descriptor))
                                .copied()
                                .ok_or_else(|| error(at, PrepareErrorKind::UnresolvedField))?;
                        let field = &fields[field_id];
                        let expects_static =
                            matches!(instruction.op, Op::GetStatic(_) | Op::PutStatic(_));
                        if field.is_static != expects_static {
                            return Err(error(at, PrepareErrorKind::InvalidFieldReference));
                        }
                        instruction.op = match instruction.op {
                            Op::GetField(..) => Op::GetField(field_id, field.owner),
                            Op::PutField(..) => Op::PutField(field_id, field.owner),
                            Op::GetStatic(_) => Op::GetStatic(field_id),
                            Op::PutStatic(_) => Op::PutStatic(field_id),
                            _ => unreachable!(),
                        };
                    }
                    Op::InvokeVirtual(cp) => {
                        let (owner, name, descriptor) =
                            method_reference(class, cp, instruction.pc)?;
                        if let Some(call) = string_buffer::Call::resolve(owner, name, descriptor) {
                            instruction.op = Op::CallInstance(string_buffer::legacy_call_site(
                                call,
                                &mut compiled,
                                &mut call_sites,
                                instruction.pc,
                            )?);
                        } else {
                            let call =
                                StringCall::resolve(owner, name, descriptor).ok_or_else(|| {
                                    error(
                                        instruction.pc,
                                        PrepareErrorKind::UnsupportedMethod(
                                            "virtual call outside String subset",
                                        ),
                                    )
                                })?;
                            instruction.op = Op::StringCall(call);
                        }
                    }
                    Op::Invoke(cp_index) => {
                        let (owner, target_name, descriptor) =
                            method_reference(class, cp_index, instruction.pc)?;
                        if let Some(call) = MathCall::resolve(owner, target_name, descriptor) {
                            instruction.op = Op::Math(call);
                            continue;
                        }
                        if let Some(call) = DoubleTextCall::resolve(owner, target_name, descriptor)
                        {
                            instruction.op = Op::DoubleText(call);
                            continue;
                        }
                        if let Some(call) = ScalarBitsCall::resolve(owner, target_name, descriptor)
                        {
                            instruction.op = Op::ScalarBits(call);
                            continue;
                        }
                        if is_system_arraycopy(owner, target_name, descriptor) {
                            instruction.op = Op::ArrayCopy;
                            continue;
                        }
                        if owner != guest_name && is_system_gc(owner, target_name, descriptor) {
                            instruction.op = Op::SystemGc;
                            continue;
                        }
                        if owner != guest_name {
                            return Err(error(
                                instruction.pc,
                                PrepareErrorKind::UnsupportedMethod(
                                    "only same-class static calls are supported",
                                ),
                            ));
                        }
                        if method_reference_name_kind(target_name, instruction.pc)?
                            != MethodNameKind::Ordinary
                        {
                            return Err(error(
                                instruction.pc,
                                PrepareErrorKind::UnsupportedMethod(
                                    "only ordinary same-class static calls are supported",
                                ),
                            ));
                        }
                        let target_index =
                            match members_by_signature.get(&(target_name, descriptor)) {
                                Some(Some(index)) => *index,
                                Some(None) => {
                                    return Err(error(
                                        instruction.pc,
                                        PrepareErrorKind::AmbiguousMethod,
                                    ))
                                }
                                None => {
                                    return Err(error(
                                        instruction.pc,
                                        PrepareErrorKind::UnresolvedMethod,
                                    ))
                                }
                            };
                        let target_id = if let Some(existing) = member_to_id[target_index] {
                            existing
                        } else {
                            if guest_method_count >= MAX_METHODS {
                                return Err(error(
                                    instruction.pc,
                                    PrepareErrorKind::UnsupportedMethod("method count limit"),
                                ));
                            }
                            let id = compiled.len();
                            member_to_id[target_index] = Some(id);
                            compiled.push(None);
                            pending.push_back(target_index);
                            guest_method_count += 1;
                            id
                        };
                        instruction.op = Op::Call(target_id);
                    }
                    Op::InvokeSpecial(cp_index) => {
                        let (owner, target_name, descriptor) =
                            method_reference(class, cp_index, instruction.pc)?;
                        let name_kind = method_reference_name_kind(target_name, instruction.pc)?;
                        if name_kind != MethodNameKind::Constructor {
                            return Err(error(
                                instruction.pc,
                                PrepareErrorKind::UnsupportedMethod(
                                    "only bootstrap constructor invocation is supported",
                                ),
                            ));
                        }
                        if owner == b"java/lang/String" {
                            instruction.op = Op::Call(strings::constructor_target(
                                descriptor,
                                &mut compiled,
                                instruction.pc,
                            )?);
                            continue;
                        }
                        if owner == b"java/lang/StringBuffer" {
                            instruction.op = Op::Call(string_buffer::constructor_target(
                                descriptor,
                                &mut compiled,
                                instruction.pc,
                            )?);
                            continue;
                        }
                        if descriptor != VOID_DESCRIPTOR {
                            return Err(error(
                                instruction.pc,
                                PrepareErrorKind::UnsupportedMethod(
                                    "only zero-argument bootstrap constructors are supported",
                                ),
                            ));
                        }
                        let owner_class =
                            class_id_for_name(owner, guest_name).ok_or_else(|| {
                                error(
                                    instruction.pc,
                                    PrepareErrorKind::UnsupportedMethod(
                                        "constructor target outside bounded subset",
                                    ),
                                )
                            })?;
                        let target_id = if owner_class == ClassId::User(0) {
                            let target_index =
                                match members_by_signature.get(&(target_name, descriptor)) {
                                    Some(Some(index)) => *index,
                                    Some(None) => {
                                        return Err(error(
                                            instruction.pc,
                                            PrepareErrorKind::AmbiguousMethod,
                                        ))
                                    }
                                    None => {
                                        return Err(error(
                                            instruction.pc,
                                            PrepareErrorKind::UnresolvedMethod,
                                        ))
                                    }
                                };
                            if let Some(existing) = member_to_id[target_index] {
                                existing
                            } else {
                                if guest_method_count >= MAX_METHODS {
                                    return Err(error(
                                        instruction.pc,
                                        PrepareErrorKind::UnsupportedMethod("method count limit"),
                                    ));
                                }
                                let id = compiled.len();
                                member_to_id[target_index] = Some(id);
                                compiled.push(None);
                                pending.push_back(target_index);
                                guest_method_count += 1;
                                id
                            }
                        } else {
                            exception_constructor_id(owner_class, entries.len()).ok_or_else(
                                || {
                                    error(
                                        instruction.pc,
                                        PrepareErrorKind::UnsupportedMethod(
                                            "constructor target outside bounded subset",
                                        ),
                                    )
                                },
                            )?
                        };
                        instruction.op = Op::Call(target_id);
                    }
                    _ => {}
                }
            }
            compiled[method_id] = Some(method);
        }

        let methods: Vec<MethodProgram> = compiled
            .into_iter()
            .map(|method| method.expect("all bootstrap and reachable methods are present"))
            .collect();
        let mut class_environment = ClassEnvironment::one_user_class(guest_name);
        register_bootstrap_constructors(&mut class_environment, entries.len());
        {
            let guest = class_environment
                .class_mut(ClassId::User(0))
                .expect("single guest class exists");
            guest.declared_fields = (0..fields.len()).collect();
            guest.instance_layout = fields
                .iter()
                .enumerate()
                .filter_map(|(field_id, field)| (!field.is_static).then_some(field_id))
                .collect();
            guest.instance_field_count = guest.instance_layout.len();
            for (member_index, member) in class.methods.iter().enumerate() {
                let (Some(name), Some(descriptor)) = (
                    class.utf8_bytes(member.name_index),
                    class.utf8_bytes(member.descriptor_index),
                ) else {
                    return Err(error(0, PrepareErrorKind::InvalidMethodReference));
                };
                guest.methods.push(MethodDeclaration {
                    name: name.to_vec(),
                    descriptor: descriptor.to_vec(),
                    access_flags: member.access_flags,
                    program_method: member_to_id[member_index],
                });
            }
        }
        for method in &methods {
            if method.native_hook.is_none() {
                method.validate_with_environment(
                    &methods,
                    &fields,
                    &class_environment,
                    &call_sites,
                    &[],
                )?;
            }
        }
        Ok(Self {
            methods,
            entry: 0,
            entries: root_ids,
            fields,
            call_sites,
            class_environment,
            string_literals,
            checkpoint_identity: None,
        })
    }

    /// Parse and prepare a bounded reference program while retaining the exact
    /// input bytes and selected entry identity required by checkpoint binding.
    pub fn prepare_reference_program_from_bytes(
        class_bytes: &[u8],
        entry_name: &[u8],
        entry_descriptor: &[u8],
    ) -> Result<Self, ReferenceProgramError> {
        if class_bytes.len() > MAX_CHECKPOINT_CLASS_BYTES
            || entry_name.len() > usize::from(u16::MAX)
            || entry_descriptor.len() > usize::from(u16::MAX)
        {
            return Err(ReferenceProgramError::InputTooLarge);
        }
        let class = parse_class(class_bytes).map_err(ReferenceProgramError::ClassFile)?;
        let mut program = Self::prepare_reference_program(&class, entry_name, entry_descriptor)
            .map_err(ReferenceProgramError::Prepare)?;
        let mut owned_name = Vec::new();
        owned_name
            .try_reserve_exact(entry_name.len())
            .map_err(|_| ReferenceProgramError::AllocationFailed)?;
        owned_name.extend_from_slice(entry_name);
        let mut owned_descriptor = Vec::new();
        owned_descriptor
            .try_reserve_exact(entry_descriptor.len())
            .map_err(|_| ReferenceProgramError::AllocationFailed)?;
        owned_descriptor.extend_from_slice(entry_descriptor);
        let mut owned_class = Vec::new();
        owned_class
            .try_reserve_exact(class_bytes.len())
            .map_err(|_| ReferenceProgramError::AllocationFailed)?;
        owned_class.extend_from_slice(class_bytes);
        let entry_class = class
            .class_name_bytes()
            .ok_or_else(|| {
                ReferenceProgramError::Prepare(error(0, PrepareErrorKind::InvalidClassReference))
            })?
            .to_vec();
        program.checkpoint_identity = Some(ProgramIdentity {
            preparation_mode: CHECKPOINT_REFERENCE_PREPARATION_MODE,
            entry_class: entry_class.clone(),
            entry_name: owned_name,
            entry_descriptor: owned_descriptor,
            launch_entries: vec![(entry_class, entry_name.to_vec(), entry_descriptor.to_vec())],
            callback_entries: Vec::new(),
            class_files: vec![owned_class],
        });
        Ok(program)
    }

    /// Prepare a scheduler launch plan and bind it to the exact class bytes and
    /// ordered roots for version-6 scheduler checkpoints.
    pub fn prepare_scheduler_program_from_bytes(
        class_bytes: &[u8],
        entries: &[(&[u8], &[u8])],
    ) -> Result<Self, ReferenceProgramError> {
        if class_bytes.len() > MAX_CHECKPOINT_CLASS_BYTES
            || !(2..=MAX_THREADS).contains(&entries.len())
            || entries.iter().any(|(name, descriptor)| {
                name.len() > usize::from(u16::MAX) || descriptor.len() > usize::from(u16::MAX)
            })
        {
            return Err(ReferenceProgramError::InputTooLarge);
        }
        let class = parse_class(class_bytes).map_err(ReferenceProgramError::ClassFile)?;
        let mut program = Self::prepare_scheduler_program(&class, entries)
            .map_err(ReferenceProgramError::Prepare)?;
        let mut launch_entries = Vec::new();
        launch_entries
            .try_reserve_exact(entries.len())
            .map_err(|_| ReferenceProgramError::AllocationFailed)?;
        let class_name = class.class_name_bytes().ok_or_else(|| {
            ReferenceProgramError::Prepare(error(0, PrepareErrorKind::InvalidClassReference))
        })?;
        for (name, descriptor) in entries {
            let mut owned_name = Vec::new();
            owned_name
                .try_reserve_exact(name.len())
                .map_err(|_| ReferenceProgramError::AllocationFailed)?;
            owned_name.extend_from_slice(name);
            let mut owned_descriptor = Vec::new();
            owned_descriptor
                .try_reserve_exact(descriptor.len())
                .map_err(|_| ReferenceProgramError::AllocationFailed)?;
            owned_descriptor.extend_from_slice(descriptor);
            launch_entries.push((class_name.to_vec(), owned_name, owned_descriptor));
        }
        let (_, entry_name, entry_descriptor) = launch_entries
            .first()
            .expect("root count validated")
            .clone();
        let mut owned_class = Vec::new();
        owned_class
            .try_reserve_exact(class_bytes.len())
            .map_err(|_| ReferenceProgramError::AllocationFailed)?;
        owned_class.extend_from_slice(class_bytes);
        program.checkpoint_identity = Some(ProgramIdentity {
            preparation_mode: CHECKPOINT_SCHEDULER_PREPARATION_MODE,
            entry_class: class_name.to_vec(),
            entry_name,
            entry_descriptor,
            launch_entries,
            callback_entries: Vec::new(),
            class_files: vec![owned_class],
        });
        Ok(program)
    }

    pub fn code_len(&self) -> usize {
        self.methods[self.entry].code_len
    }
}

fn check_reference_method(
    class: &ClassFile<'_>,
    member: &Member<'_>,
    guest_name: &[u8],
) -> Result<ReferenceMethodShape, PrepareError> {
    const ACC_STATIC: u16 = 0x0008;
    const ACC_SYNCHRONIZED_NATIVE_ABSTRACT: u16 = 0x0020 | 0x0100 | 0x0400;
    if (member.access_flags & 0x0007).count_ones() > 1 {
        return Err(error(0, PrepareErrorKind::InvalidMethodAccessFlags));
    }
    let name = class
        .utf8_bytes(member.name_index)
        .ok_or_else(|| error(0, PrepareErrorKind::InvalidMethodReference))?;
    require_ordinary_method_name(name, 0)?;
    if member.access_flags & ACC_STATIC == 0
        || member.access_flags & ACC_SYNCHRONIZED_NATIVE_ABSTRACT != 0
    {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("requires the selected static method shape"),
        ));
    }
    let descriptor = class.utf8_bytes(member.descriptor_index).ok_or_else(|| {
        error(
            0,
            PrepareErrorKind::UnsupportedMethod("invalid method descriptor"),
        )
    })?;
    let signature = parse_reference_descriptor(descriptor, guest_name).ok_or_else(|| {
        error(
            0,
            PrepareErrorKind::UnsupportedMethod("descriptor outside reference subset"),
        )
    })?;
    let code = member
        .code
        .as_ref()
        .ok_or_else(|| error(0, PrepareErrorKind::UnsupportedMethod("missing Code")))?;
    if code.exceptions.len() > MAX_EXCEPTION_HANDLERS {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedExceptionHandler("handler count limit"),
        ));
    }
    let mut catch_classes = Vec::new();
    catch_classes
        .try_reserve_exact(code.exceptions.len())
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    for handler in &code.exceptions {
        if handler.catch_type == 0 {
            catch_classes.push(None);
            continue;
        }
        let catch_name =
            referenced_class_name(class, handler.catch_type, handler.start_pc as usize)?;
        let catch_class = class_id_for_name(catch_name, guest_name).ok_or_else(|| {
            error(
                handler.start_pc as usize,
                PrepareErrorKind::UnsupportedExceptionHandler(
                    "catch class outside the supported hierarchy",
                ),
            )
        })?;
        if catch_class == ClassId::Object {
            return Err(error(
                handler.start_pc as usize,
                PrepareErrorKind::InvalidExceptionHandler,
            ));
        }
        if !is_throwable_class(catch_class) {
            return Err(error(
                handler.start_pc as usize,
                PrepareErrorKind::UnsupportedExceptionHandler(
                    "catch class outside the supported hierarchy",
                ),
            ));
        }
        catch_classes.push(Some(catch_class));
    }
    if !code.attributes.is_empty() {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("nested Code attributes unsupported"),
        ));
    }
    Ok((signature.0, signature.1, catch_classes))
}
fn check_native_hook(
    member: &Member<'_>,
    name: &[u8],
    descriptor: &[u8],
) -> Result<HostOperation, PrepareError> {
    const ACC_PUBLIC: u16 = 0x0001;
    const ACC_PRIVATE: u16 = 0x0002;
    const ACC_PROTECTED: u16 = 0x0004;
    const ACC_STATIC: u16 = 0x0008;
    const ACC_FINAL: u16 = 0x0010;
    const ACC_SYNCHRONIZED: u16 = 0x0020;
    const ACC_NATIVE: u16 = 0x0100;
    const ACC_ABSTRACT: u16 = 0x0400;
    const ACC_STRICT: u16 = 0x0800;
    const VISIBILITY: u16 = ACC_PUBLIC | ACC_PRIVATE | ACC_PROTECTED;

    if (member.access_flags & VISIBILITY).count_ones() > 1
        || (member.access_flags & ACC_ABSTRACT != 0
            && member.access_flags
                & (ACC_PRIVATE
                    | ACC_STATIC
                    | ACC_FINAL
                    | ACC_SYNCHRONIZED
                    | ACC_NATIVE
                    | ACC_STRICT)
                != 0)
    {
        return Err(error(0, PrepareErrorKind::InvalidMethodAccessFlags));
    }
    if member.code.is_some() {
        return Err(error(0, PrepareErrorKind::InvalidNativeMethod));
    }
    let operation = match name {
        b"hostEcho" => HostOperation::Echo,
        b"unsupportedResource" => HostOperation::UnsupportedResource,
        _ => {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedNativeMethod("native symbol outside host subset"),
            ));
        }
    };
    if descriptor != b"(I)I" {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedNativeMethod("native descriptor outside host subset"),
        ));
    }
    let required = ACC_STATIC | ACC_NATIVE;
    let assigned = VISIBILITY
        | ACC_STATIC
        | ACC_FINAL
        | ACC_SYNCHRONIZED
        | ACC_NATIVE
        | ACC_ABSTRACT
        | ACC_STRICT;
    if member.access_flags & assigned != required {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedNativeMethod("flags outside host-hook subset"),
        ));
    }
    Ok(operation)
}

fn parse_reference_descriptor(
    signature: &[u8],
    guest_name: &[u8],
) -> Option<(Vec<ValueType>, ReturnType)> {
    if signature.first() != Some(&b'(') {
        return None;
    }
    let close = signature.iter().position(|byte| *byte == b')')?;
    let mut parameters = Vec::new();
    let mut at = 1usize;
    while at < close {
        parameters.push(parse_reference_descriptor_type(
            signature, &mut at, close, guest_name,
        )?);
        if parameter_local_slots(&parameters, false) > MAX_ARGUMENT_SLOTS {
            return None;
        }
    }
    if at != close {
        return None;
    }
    let mut return_at = close + 1;
    let return_type = if signature.get(return_at) == Some(&b'V') {
        return_at += 1;
        ReturnType::Void
    } else {
        match parse_reference_descriptor_type(
            signature,
            &mut return_at,
            signature.len(),
            guest_name,
        )? {
            ValueType::Int => ReturnType::Int,
            ValueType::Long => ReturnType::Long,
            ValueType::Float => ReturnType::Float,
            ValueType::Double => ReturnType::Double,
            ValueType::Reference(class) => ReturnType::Reference(class),
        }
    };
    (return_at == signature.len()).then_some((parameters, return_type))
}

fn parse_reference_descriptor_in(
    signature: &[u8],
    environment: &ClassEnvironment,
) -> Option<(Vec<ValueType>, ReturnType)> {
    if signature.first() != Some(&b'(') {
        return None;
    }
    let close = signature.iter().position(|byte| *byte == b')')?;
    let mut parameters = Vec::new();
    let mut at = 1usize;
    while at < close {
        if signature[at] == b'Z' {
            at += 1;
            parameters.push(ValueType::Int);
        } else {
            parameters.push(parse_reference_descriptor_type_in(
                signature,
                &mut at,
                close,
                environment,
            )?);
        }
        if parameter_local_slots(&parameters, false) > MAX_ARGUMENT_SLOTS {
            return None;
        }
    }
    if at != close {
        return None;
    }
    let mut return_at = close + 1;
    let return_type = if signature.get(return_at) == Some(&b'V') {
        return_at += 1;
        ReturnType::Void
    } else {
        match parse_reference_descriptor_type_in(
            signature,
            &mut return_at,
            signature.len(),
            environment,
        )? {
            ValueType::Int => ReturnType::Int,
            ValueType::Long => ReturnType::Long,
            ValueType::Float => ReturnType::Float,
            ValueType::Double => ReturnType::Double,
            ValueType::Reference(class) => ReturnType::Reference(class),
        }
    };
    (return_at == signature.len()).then_some((parameters, return_type))
}

fn parse_reference_descriptor_type_in(
    signature: &[u8],
    at: &mut usize,
    end: usize,
    environment: &ClassEnvironment,
) -> Option<ValueType> {
    match *signature.get(*at)? {
        b'I' | b'Z' | b'B' | b'C' | b'S' => {
            *at += 1;
            Some(ValueType::Int)
        }
        b'J' => {
            *at += 1;
            Some(ValueType::Long)
        }
        b'F' => {
            *at += 1;
            Some(ValueType::Float)
        }
        b'D' => {
            *at += 1;
            Some(ValueType::Double)
        }
        b'[' => {
            let remaining = signature.get(*at..end)?;
            let length = multi_array::descriptor_len(remaining)?;
            let class = environment.id_for_name(remaining.get(..length)?)?;
            *at += length;
            Some(ValueType::Reference(class))
        }
        b'L' => {
            let semicolon = signature[*at + 1..end]
                .iter()
                .position(|byte| *byte == b';')?
                + *at
                + 1;
            let class_name = &signature[*at + 1..semicolon];
            *at = semicolon + 1;
            if class_name.contains(&b'[') {
                return None;
            }
            environment
                .id_for_name(class_name)
                .map(ValueType::Reference)
        }
        _ => None,
    }
}

fn parse_field_descriptor(descriptor: &[u8], environment: &ClassEnvironment) -> Option<ValueType> {
    match descriptor {
        b"I" | b"Z" | b"B" | b"C" | b"S" => Some(ValueType::Int),
        b"J" => Some(ValueType::Long),
        b"F" => Some(ValueType::Float),
        b"D" => Some(ValueType::Double),
        _ if descriptor.starts_with(b"[") => environment
            .id_for_name(descriptor)
            .map(ValueType::Reference),
        _ if !descriptor.contains(&b'[')
            && descriptor.first() == Some(&b'L')
            && descriptor.last() == Some(&b';') =>
        {
            environment
                .id_for_name(&descriptor[1..descriptor.len() - 1])
                .map(ValueType::Reference)
        }
        _ => None,
    }
}

fn parse_reference_descriptor_type(
    signature: &[u8],
    at: &mut usize,
    end: usize,
    guest_name: &[u8],
) -> Option<ValueType> {
    match *signature.get(*at)? {
        b'I' | b'Z' => {
            *at += 1;
            Some(ValueType::Int)
        }
        b'J' => {
            *at += 1;
            Some(ValueType::Long)
        }
        b'F' => {
            *at += 1;
            Some(ValueType::Float)
        }
        b'D' => {
            *at += 1;
            Some(ValueType::Double)
        }
        b'[' => {
            let remaining = signature.get(*at..end)?;
            let (class, length) = if remaining.starts_with(b"[Ljava/lang/Object;") {
                (ClassId::ObjectArray, b"[Ljava/lang/Object;".len())
            } else {
                let class = match remaining.get(1)? {
                    b'I' => ClassId::IntArray,
                    b'B' => ClassId::ByteArray,
                    b'Z' => ClassId::BooleanArray,
                    b'C' => ClassId::CharArray,
                    b'S' => ClassId::ShortArray,
                    b'J' => ClassId::LongArray,
                    b'F' => ClassId::FloatArray,
                    b'D' => ClassId::DoubleArray,
                    _ => return None,
                };
                (class, 2)
            };
            *at += length;
            Some(ValueType::Reference(class))
        }
        b'L' => {
            let semicolon = signature[*at + 1..end]
                .iter()
                .position(|byte| *byte == b';')?
                + *at
                + 1;
            let class_name = &signature[*at + 1..semicolon];
            *at = semicolon + 1;
            if class_name.contains(&b'[') {
                return None;
            }
            class_id_for_name(class_name, guest_name).map(ValueType::Reference)
        }
        _ => None,
    }
}

fn parse_guest_field_descriptor(descriptor: &[u8], guest_name: &[u8]) -> Option<ValueType> {
    match descriptor {
        b"I" | b"Z" | b"B" | b"C" | b"S" => Some(ValueType::Int),
        b"J" => Some(ValueType::Long),
        b"F" => Some(ValueType::Float),
        b"D" => Some(ValueType::Double),
        b"[I" => Some(ValueType::Reference(ClassId::IntArray)),
        b"[B" => Some(ValueType::Reference(ClassId::ByteArray)),
        b"[Z" => Some(ValueType::Reference(ClassId::BooleanArray)),
        b"[C" => Some(ValueType::Reference(ClassId::CharArray)),
        b"[S" => Some(ValueType::Reference(ClassId::ShortArray)),
        b"[J" => Some(ValueType::Reference(ClassId::LongArray)),
        b"[F" => Some(ValueType::Reference(ClassId::FloatArray)),
        b"[D" => Some(ValueType::Reference(ClassId::DoubleArray)),
        b"[Ljava/lang/Object;" => Some(ValueType::Reference(ClassId::ObjectArray)),
        _ if !descriptor.contains(&b'[')
            && descriptor.first() == Some(&b'L')
            && descriptor.last() == Some(&b';') =>
        {
            class_id_for_name(&descriptor[1..descriptor.len() - 1], guest_name)
                .map(ValueType::Reference)
        }
        _ => None,
    }
}

fn referenced_class_name<'bytes>(
    class: &ClassFile<'bytes>,
    cp_index: u16,
    pc: usize,
) -> Result<&'bytes [u8], PrepareError> {
    let Some(Constant::Class { name_index }) = class.constant_pool.get(cp_index as usize) else {
        return Err(error(pc, PrepareErrorKind::InvalidClassReference));
    };
    class
        .utf8_bytes(*name_index)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidClassReference))
}

type MethodReference<'a> = (&'a [u8], &'a [u8], &'a [u8]);
type FieldReference<'a> = (&'a [u8], &'a [u8], &'a [u8]);

fn method_reference<'bytes>(
    class: &ClassFile<'bytes>,
    cp_index: u16,
    pc: usize,
) -> Result<MethodReference<'bytes>, PrepareError> {
    let Some(Constant::Methodref {
        class_index,
        name_and_type_index,
    }) = class.constant_pool.get(cp_index as usize)
    else {
        return Err(error(pc, PrepareErrorKind::InvalidMethodReference));
    };
    let owner = referenced_class_name(class, *class_index, pc)?;
    let Some(Constant::NameAndType {
        name_index,
        descriptor_index,
    }) = class.constant_pool.get(*name_and_type_index as usize)
    else {
        return Err(error(pc, PrepareErrorKind::InvalidMethodReference));
    };
    let name = class
        .utf8_bytes(*name_index)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidMethodReference))?;
    let descriptor = class
        .utf8_bytes(*descriptor_index)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidMethodReference))?;
    Ok((owner, name, descriptor))
}

fn field_reference<'bytes>(
    class: &ClassFile<'bytes>,
    cp_index: u16,
    pc: usize,
) -> Result<FieldReference<'bytes>, PrepareError> {
    let Some(Constant::Fieldref {
        class_index,
        name_and_type_index,
    }) = class.constant_pool.get(cp_index as usize)
    else {
        return Err(error(pc, PrepareErrorKind::InvalidFieldReference));
    };
    let owner = referenced_class_name(class, *class_index, pc)
        .map_err(|_| error(pc, PrepareErrorKind::InvalidFieldReference))?;
    let Some(Constant::NameAndType {
        name_index,
        descriptor_index,
    }) = class.constant_pool.get(*name_and_type_index as usize)
    else {
        return Err(error(pc, PrepareErrorKind::InvalidFieldReference));
    };
    let name = class
        .utf8_bytes(*name_index)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidFieldReference))?;
    let descriptor = class
        .utf8_bytes(*descriptor_index)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidFieldReference))?;
    Ok((owner, name, descriptor))
}

fn validate_field_name(name: &[u8], pc: usize) -> Result<(), PrepareError> {
    match method_name_kind(name, pc) {
        Ok(MethodNameKind::Ordinary) => Ok(()),
        Ok(MethodNameKind::Constructor | MethodNameKind::ClassInitializer) => {
            Err(error(pc, PrepareErrorKind::InvalidFieldName))
        }
        Err(failure) => Err(match failure.kind {
            PrepareErrorKind::InvalidMethodName => error(pc, PrepareErrorKind::InvalidFieldName),
            PrepareErrorKind::UnsupportedMethod(_) => error(
                pc,
                PrepareErrorKind::UnsupportedMethod("field name outside executable subset"),
            ),
            kind => error(pc, kind),
        }),
    }
}

fn check_guest_constructor(class: &ClassFile<'_>, member: &Member<'_>) -> Result<(), PrepareError> {
    if class.utf8_bytes(member.name_index) != Some(b"<init>".as_slice())
        || class.utf8_bytes(member.descriptor_index) != Some(b"()V".as_slice())
    {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("only guest <init>()V is supported"),
        ));
    }
    if member.access_flags != 0x0001 {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("guest constructor must be public and concrete"),
        ));
    }
    let code = member
        .code
        .as_ref()
        .ok_or_else(|| error(0, PrepareErrorKind::UnsupportedMethod("missing Code")))?;
    if !code.exceptions.is_empty() {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedExceptionHandler("guest constructor handlers unsupported"),
        ));
    }
    if !code.attributes.is_empty() {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("nested Code attributes unsupported"),
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MethodNameKind {
    Ordinary,
    Constructor,
    ClassInitializer,
}

// JVMS Second Edition Â§Â§4.4.6 and 4.6 refer method names to Java-language
// identifiers, with <init> and <clinit> as separate method_info special names.
// Keep this execution subset ASCII-only: classfile parsing has already checked
// MUTF-8, and identifier bytes are compared without decoding or normalization.
// Java 2 also ignores certain control chars inside identifiers; this subset
// reports those valid historical names as unsupported rather than malformed.
fn method_name_kind(name: &[u8], pc: usize) -> Result<MethodNameKind, PrepareError> {
    if name == b"<init>" {
        return Ok(MethodNameKind::Constructor);
    }
    if name == b"<clinit>" {
        return Ok(MethodNameKind::ClassInitializer);
    }
    if !name.is_ascii() {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("non-ASCII method names are outside this subset"),
        ));
    }

    let mut bytes = name.iter().copied();
    let Some(first) = bytes.next() else {
        return Err(error(pc, PrepareErrorKind::InvalidMethodName));
    };
    let is_start = |byte: u8| byte.is_ascii_alphabetic() || byte == b'_' || byte == b'$';
    let is_ignorable = is_identifier_ignorable_ascii;
    if !is_start(first)
        || bytes.any(|byte| !is_start(byte) && !byte.is_ascii_digit() && !is_ignorable(byte))
    {
        return Err(error(pc, PrepareErrorKind::InvalidMethodName));
    }
    if name[1..].iter().copied().any(is_ignorable) {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod(
                "identifier-ignorable method names are outside this subset",
            ),
        ));
    }
    if is_java2_keyword_or_literal(name) {
        return Err(error(pc, PrepareErrorKind::InvalidMethodName));
    }
    Ok(MethodNameKind::Ordinary)
}

fn is_identifier_ignorable_ascii(byte: u8) -> bool {
    matches!(byte, 0x01..=0x08 | 0x0e..=0x1b | 0x7f)
}

fn is_java2_keyword_or_literal(name: &[u8]) -> bool {
    const KEYWORDS_AND_LITERALS: &[&[u8]] = &[
        b"abstract",
        b"boolean",
        b"break",
        b"byte",
        b"case",
        b"catch",
        b"char",
        b"class",
        b"const",
        b"continue",
        b"default",
        b"do",
        b"double",
        b"else",
        b"extends",
        b"final",
        b"finally",
        b"float",
        b"for",
        b"goto",
        b"if",
        b"implements",
        b"import",
        b"instanceof",
        b"int",
        b"interface",
        b"long",
        b"native",
        b"new",
        b"null",
        b"package",
        b"private",
        b"protected",
        b"public",
        b"return",
        b"short",
        b"static",
        b"strictfp",
        b"super",
        b"switch",
        b"synchronized",
        b"this",
        b"throw",
        b"throws",
        b"transient",
        b"try",
        b"true",
        b"false",
        b"void",
        b"volatile",
        b"while",
    ];
    KEYWORDS_AND_LITERALS.contains(&name)
}

fn require_ordinary_method_name(name: &[u8], pc: usize) -> Result<(), PrepareError> {
    match method_name_kind(name, pc)? {
        MethodNameKind::Ordinary => Ok(()),
        MethodNameKind::Constructor | MethodNameKind::ClassInitializer => Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("special method is not an executable helper"),
        )),
    }
}

fn method_reference_name_kind(name: &[u8], pc: usize) -> Result<MethodNameKind, PrepareError> {
    match method_name_kind(name, pc)? {
        MethodNameKind::ClassInitializer => Err(error(pc, PrepareErrorKind::InvalidMethodName)),
        kind => Ok(kind),
    }
}

// This is a deliberately narrow executable-admission boundary, not a
// substitute for the class-file verifier or CLDC preverification.
fn check_class_admission(class: &ClassFile<'_>) -> Result<(), PrepareError> {
    const ACC_FINAL: u16 = 0x0010;
    const ACC_INTERFACE: u16 = 0x0200;
    const ACC_ABSTRACT: u16 = 0x0400;
    if class.access_flags & (ACC_FINAL | ACC_ABSTRACT) == (ACC_FINAL | ACC_ABSTRACT) {
        return Err(error(0, PrepareErrorKind::InvalidClassAccessFlags));
    }
    if class.access_flags & ACC_INTERFACE != 0 {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("interface class unsupported"),
        ));
    }
    Ok(())
}

fn primitive_constant_value(
    class: &ClassFile<'_>,
    member: &Member<'_>,
    descriptor: &[u8],
    is_static: bool,
) -> Result<Option<Value>, PrepareError> {
    let mut attributes = member
        .attributes
        .iter()
        .filter(|attribute| class.utf8_bytes(attribute.name_index) == Some(b"ConstantValue"));
    let Some(attribute) = attributes.next() else {
        return Ok(None);
    };
    let invalid = || error(0, PrepareErrorKind::InvalidConstantReference);
    let index = <[u8; 2]>::try_from(attribute.info).map_err(|_| invalid())?;
    if attributes.next().is_some() {
        return Err(invalid());
    }
    if !is_static {
        return Ok(None);
    }
    let constant = class
        .constant_pool
        .get(usize::from(u16::from_be_bytes(index)));
    let value = match (descriptor, constant) {
        (b"I" | b"Z" | b"B" | b"C" | b"S", Some(Constant::Integer(value))) => Value::Int(*value),
        (b"J", Some(Constant::Long(value))) => Value::Long(*value),
        (b"F", Some(Constant::Float(bits))) => Value::Float(*bits),
        (b"D", Some(Constant::Double(bits))) => Value::Double(*bits),
        (b"Ljava/lang/String;", Some(Constant::String { .. })) => {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("String ConstantValue unsupported"),
            ));
        }
        _ => return Err(invalid()),
    };
    Ok(Some(value))
}

fn build_class_environment(
    class_files: &[ClassFile<'_>],
    allow_session_services: bool,
    midlet: bool,
) -> Result<(ClassEnvironment, Vec<FieldProgram>), PrepareError> {
    const ACC_PUBLIC: u16 = 0x0001;
    const ACC_PRIVATE: u16 = 0x0002;
    const ACC_PROTECTED: u16 = 0x0004;
    const ACC_STATIC: u16 = 0x0008;
    const ACC_FINAL: u16 = 0x0010;
    const ACC_VOLATILE: u16 = 0x0040;
    const ACC_NATIVE: u16 = 0x0100;
    const ACC_INTERFACE: u16 = 0x0200;
    const ACC_ABSTRACT: u16 = 0x0400;
    const CLASS_FLAGS: u16 = ACC_PUBLIC | ACC_FINAL | 0x0020 | ACC_INTERFACE | ACC_ABSTRACT;

    let limits = BundleLimits::for_midlet(midlet);
    if class_files.is_empty() || class_files.len() > limits.classes {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("class bundle count limit"),
        ));
    }

    let mut environment = ClassEnvironment::bootstrap();
    if random::referenced(class_files) {
        environment.enable_random();
    }
    byte_io::register_classes(&mut environment);
    byte_input::register_classes(
        &mut environment,
        allow_session_services && class_reflection::resource_referenced(class_files),
    );
    reader::register(&mut environment);
    data_input::register(&mut environment);
    data_output::register(&mut environment);
    print_stream::register(&mut environment, class_files);
    checked_exception::register(&mut environment, class_files);
    if form::references(class_files, &[b"java/util/Enumeration"]) {
        environment.enable_enumeration();
    }
    command::register_classes(&mut environment);
    rms_binding::register_classes(&mut environment);
    class_reflection::register_classes(&mut environment);
    timer::register(&mut environment);
    let media = allow_session_services && media::referenced(class_files);
    let media_listeners = media && media::listeners_referenced(class_files);
    boxed_integral::Kind::Long.register_if_used(&mut environment, class_files, media_listeners);
    boxed_integral::Kind::Int.register_if_used(&mut environment, class_files, false);
    if media {
        media::register(&mut environment, media_listeners);
    }
    let command_referenced = command::referenced_in_bundle(class_files);
    let command_object_referenced = command::command_object_referenced_in_bundle(class_files);
    let lists = midlet && form::references(class_files, &[list::NAME]);
    let (form_referenced, text_fields, choices, alerts) = if midlet {
        form::referenced_in_bundle(class_files)
    } else {
        (false, false, false, false)
    };
    if midlet
        && (command_referenced
            || form_referenced
            || lists
            || class_files.iter().any(|class| {
                class.constant_pool.iter().any(|constant| match constant {
                    Constant::Class { name_index } => {
                        class.utf8_bytes(*name_index).is_some_and(|name| {
                            matches!(
                                name,
                                b"javax/microedition/lcdui/Canvas"
                                    | b"javax/microedition/lcdui/Display"
                                    | b"javax/microedition/lcdui/Displayable"
                                    | b"javax/microedition/lcdui/game/GameCanvas"
                            )
                        })
                    }
                    _ => false,
                })
            }))
    {
        environment.enable_ui();
        if form_referenced || lists {
            form_binding::register_classes(&mut environment, text_fields, choices || lists, alerts);
        }
        if lists {
            list::register_class(&mut environment);
        }
    }
    if midlet {
        environment.enable_midlet();
        // Keep the earlier bootstrap/method identity for bundles that do not
        // reference the optional lifecycle exception.
        if class_files.iter().any(|class| {
            class.constant_pool.iter().any(|constant| match constant {
                Constant::Class { name_index } => {
                    class.utf8_bytes(*name_index) == Some(MIDLET_STATE_CHANGE_EXCEPTION)
                }
                _ => false,
            })
        }) {
            environment.enable_midlet_state_change_exception();
        }
    }
    environment
        .users
        .try_reserve_exact(class_files.len())
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    for (index, class) in class_files.iter().enumerate() {
        let name = class
            .class_name_bytes()
            .ok_or_else(|| error(0, PrepareErrorKind::InvalidClassReference))?;
        if midlet && (name.starts_with(b"java/") || name.starts_with(b"javax/")) {
            return Err(error(0, PrepareErrorKind::InvalidClassReference));
        }
        if !is_supported_version(class.major_version, class.minor_version) {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod(
                    "class bundle requires version 45.x or 46.0 through 48.0",
                ),
            ));
        }
        if class.access_flags & !CLASS_FLAGS != 0
            || class.access_flags & ACC_FINAL != 0 && class.access_flags & ACC_ABSTRACT != 0
        {
            return Err(error(0, PrepareErrorKind::InvalidClassAccessFlags));
        }
        if name.is_empty()
            || name.contains(&b'.')
            || name.contains(&b';')
            || name.contains(&b'[')
            || name.starts_with(b"/")
            || name.ends_with(b"/")
            || name.windows(2).any(|part| part == b"//")
        {
            return Err(error(0, PrepareErrorKind::InvalidClassReference));
        }
        if environment.by_name.contains_key(name)
            || name == DOUBLE_CLASS_NAME
            || name == FLOAT_CLASS_NAME
            || name == SYSTEM_CLASS_NAME
        {
            return Err(error(0, PrepareErrorKind::InvalidClassReference));
        }
        let id = ClassId::User(u16::try_from(index).map_err(|_| {
            error(
                0,
                PrepareErrorKind::UnsupportedMethod("class bundle count limit"),
            )
        })?);
        let is_interface = class.access_flags & ACC_INTERFACE != 0;
        if is_interface && class.access_flags & ACC_ABSTRACT == 0 {
            return Err(error(0, PrepareErrorKind::InvalidClassAccessFlags));
        }
        environment.by_name.insert(name.to_vec(), id);
        environment.users.push(ClassInfo {
            id,
            name: name.to_vec(),
            access_flags: class.access_flags,
            superclass: None,
            interfaces: Vec::new(),
            is_interface,
            is_abstract: class.access_flags & ACC_ABSTRACT != 0,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods: Vec::new(),
        });
    }

    for (index, class) in class_files.iter().enumerate() {
        let id = ClassId::User(index as u16);
        let is_interface = environment.class(id).expect("inserted class").is_interface;
        let superclass = if class.super_class == 0 {
            None
        } else {
            let name = referenced_class_name(class, class.super_class, 0)?;
            let parent = environment
                .id_for_name(name)
                .ok_or_else(|| error(0, PrepareErrorKind::InvalidClassReference))?;
            if !class_is_accessible_from(&environment, parent, id) {
                return Err(error(0, PrepareErrorKind::InvalidClassReference));
            }
            if is_lcdui_object_class(parent)
                || matches!(parent, ClassId::Display | ClassId::Displayable)
                || matches!(parent, ClassId::Screen | ClassId::Item)
            {
                return Err(error(
                    0,
                    PrepareErrorKind::UnsupportedMethod("LCDUI platform subclassing unsupported"),
                ));
            }
            if is_interface {
                if parent != ClassId::Object {
                    return Err(error(0, PrepareErrorKind::InvalidClassReference));
                }
                None
            } else {
                if environment.class(parent).is_none_or(|parent| {
                    parent.is_interface || parent.access_flags & ACC_FINAL != 0
                }) {
                    return Err(error(0, PrepareErrorKind::InvalidClassReference));
                }
                Some(parent)
            }
        };
        if !is_interface && superclass.is_none() {
            return Err(error(0, PrepareErrorKind::InvalidClassReference));
        }
        let mut interfaces = Vec::new();
        interfaces
            .try_reserve_exact(class.interfaces.len())
            .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
        for interface_index in &class.interfaces {
            let name = referenced_class_name(class, *interface_index, 0)?;
            let interface = environment
                .id_for_name(name)
                .ok_or_else(|| error(0, PrepareErrorKind::InvalidClassReference))?;
            if !class_is_accessible_from(&environment, interface, id) {
                return Err(error(0, PrepareErrorKind::InvalidClassReference));
            }
            if !environment
                .class(interface)
                .is_some_and(|info| info.is_interface)
            {
                return Err(error(0, PrepareErrorKind::InvalidClassReference));
            }
            interfaces.push(interface);
        }
        let info = environment.class_mut(id).expect("inserted class");
        info.superclass = superclass;
        info.interfaces = interfaces;
    }

    bundle_hierarchy_order(&environment)?;
    environment.enable_typed_arrays();
    environment.enable_descriptor_arrays(class_files)?;

    let mut fields = Vec::new();
    let mut static_slot = 0usize;
    for (class_index, class) in class_files.iter().enumerate() {
        let owner = ClassId::User(class_index as u16);
        let class_fields_start = fields.len();
        if class.fields.len() > limits.fields.saturating_sub(class_fields_start) {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("field count limit"),
            ));
        }
        for member in &class.fields {
            let name = class
                .utf8_bytes(member.name_index)
                .ok_or_else(|| error(0, PrepareErrorKind::InvalidFieldName))?;
            validate_field_name(name, 0)?;
            let descriptor = class
                .utf8_bytes(member.descriptor_index)
                .ok_or_else(|| error(0, PrepareErrorKind::InvalidFieldReference))?;
            let value_type = parse_field_descriptor(descriptor, &environment).ok_or_else(|| {
                error(
                    0,
                    PrepareErrorKind::UnsupportedMethod("field descriptor outside bundle subset"),
                )
            })?;
            let visibility = ACC_PUBLIC | ACC_PRIVATE | ACC_PROTECTED;
            let allowed = visibility | ACC_STATIC | ACC_FINAL | ACC_VOLATILE;
            let final_volatile = ACC_FINAL | ACC_VOLATILE;
            if (member.access_flags & visibility).count_ones() > 1
                || member.access_flags & !allowed != 0
                || member.access_flags & final_volatile == final_volatile
            {
                return Err(error(0, PrepareErrorKind::InvalidFieldAccessFlags));
            }
            if environment
                .class(owner)
                .is_some_and(|info| info.is_interface)
                && member.access_flags != (ACC_PUBLIC | ACC_STATIC | ACC_FINAL)
            {
                return Err(error(0, PrepareErrorKind::InvalidFieldAccessFlags));
            }
            if fields[class_fields_start..]
                .iter()
                .any(|field: &FieldProgram| field.name == name && field.descriptor == descriptor)
            {
                return Err(error(0, PrepareErrorKind::DuplicateField));
            }
            let field_id = fields.len();
            let is_static = member.access_flags & ACC_STATIC != 0;
            let constant_value = primitive_constant_value(class, member, descriptor, is_static)?;
            let slot = if is_static {
                let slot = static_slot;
                static_slot += 1;
                slot
            } else {
                0
            };
            fields.push(FieldProgram {
                owner,
                name: name.to_vec(),
                descriptor: descriptor.to_vec(),
                value_type,
                constant_value,
                access_flags: member.access_flags,
                is_static,
                slot,
            });
            environment
                .class_mut(owner)
                .expect("known owner")
                .declared_fields
                .push(field_id);
        }
    }

    let mut declared_method_count = 0usize;
    for (class_index, class) in class_files.iter().enumerate() {
        let owner = ClassId::User(class_index as u16);
        let owner_is_interface = environment.class(owner).expect("known owner").is_interface;
        if class.methods.len() > limits.methods.saturating_sub(declared_method_count) {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("declared method count limit"),
            ));
        }
        declared_method_count += class.methods.len();
        let mut declarations = Vec::new();
        declarations
            .try_reserve_exact(class.methods.len())
            .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
        for member in &class.methods {
            let name = class
                .utf8_bytes(member.name_index)
                .ok_or_else(|| error(0, PrepareErrorKind::InvalidMethodReference))?;
            let descriptor = class
                .utf8_bytes(member.descriptor_index)
                .ok_or_else(|| error(0, PrepareErrorKind::InvalidMethodReference))?;
            let name_kind = method_name_kind(name, 0)?;
            let is_constructor = name_kind == MethodNameKind::Constructor;
            if name_kind == MethodNameKind::ClassInitializer {
                if descriptor != b"()V" {
                    return Err(error(
                        0,
                        PrepareErrorKind::UnsupportedMethod("class initializer descriptor"),
                    ));
                }
                if member.code.is_none() {
                    return Err(error(
                        0,
                        PrepareErrorKind::UnsupportedMethod("missing Code"),
                    ));
                }
            } else if is_constructor {
                if owner_is_interface
                    || parse_reference_descriptor_in(descriptor, &environment)
                        .is_none_or(|(_, result)| result != ReturnType::Void)
                    || !matches!(
                        member.access_flags,
                        0 | ACC_PUBLIC | ACC_PROTECTED | ACC_PRIVATE
                    )
                    || member.code.is_none()
                {
                    return Err(error(
                        0,
                        PrepareErrorKind::UnsupportedMethod(
                            "constructor outside supported void subset",
                        ),
                    ));
                }
            } else if allow_session_services && member.access_flags & ACC_NATIVE != 0 {
                let owner_name = environment.class_name(owner).expect("known bundle owner");
                if owner_is_interface
                    || member.access_flags != (ACC_PUBLIC | ACC_STATIC | ACC_NATIVE)
                    || member.code.is_some()
                    || SessionService::resolve(owner_name, name, descriptor).is_none()
                {
                    return Err(error(
                        0,
                        PrepareErrorKind::UnsupportedNativeMethod(
                            "native declaration outside session services",
                        ),
                    ));
                }
            } else {
                let signature = parse_reference_descriptor_in(descriptor, &environment)
                    .ok_or_else(|| {
                        error(
                            0,
                            PrepareErrorKind::UnsupportedMethod("descriptor outside bundle subset"),
                        )
                    })?;
                let _ = signature;
                const VISIBILITY: u16 = ACC_PUBLIC | ACC_PRIVATE | ACC_PROTECTED;
                const ALLOWED: u16 = VISIBILITY | ACC_STATIC | ACC_FINAL | ACC_ABSTRACT;
                if member.access_flags & !ALLOWED != 0
                    || (member.access_flags & VISIBILITY).count_ones() > 1
                {
                    return Err(error(0, PrepareErrorKind::InvalidMethodAccessFlags));
                }
                let is_abstract = member.access_flags & ACC_ABSTRACT != 0;
                if owner_is_interface {
                    if member.access_flags != (ACC_PUBLIC | ACC_ABSTRACT) || member.code.is_some() {
                        return Err(error(
                            0,
                            PrepareErrorKind::UnsupportedMethod(
                                "interfaces admit only public abstract methods",
                            ),
                        ));
                    }
                } else if is_abstract {
                    if member.access_flags & !VISIBILITY != ACC_ABSTRACT
                        || member.access_flags & ACC_PRIVATE != 0
                        || class.access_flags & ACC_ABSTRACT == 0
                        || member.code.is_some()
                    {
                        return Err(error(
                            0,
                            PrepareErrorKind::UnsupportedMethod(
                                "abstract methods require a public abstract class declaration",
                            ),
                        ));
                    }
                } else if member.code.is_none() {
                    return Err(error(
                        0,
                        PrepareErrorKind::UnsupportedMethod("missing Code"),
                    ));
                }
            }
            if declarations.iter().any(|method: &MethodDeclaration| {
                method.name == name && method.descriptor == descriptor
            }) {
                return Err(error(0, PrepareErrorKind::AmbiguousMethod));
            }
            declarations.push(MethodDeclaration {
                name: name.to_vec(),
                descriptor: descriptor.to_vec(),
                access_flags: if name_kind == MethodNameKind::ClassInitializer {
                    // JVMS Second Edition §4.6 ignores these flags except ACC_STRICT.
                    ACC_STATIC | (member.access_flags & 0x0800)
                } else {
                    member.access_flags
                },
                program_method: None,
            });
        }
        environment.class_mut(owner).expect("known owner").methods = declarations;
    }
    for class in &environment.users {
        for method in &class.methods {
            if method.name == b"<init>" || method.access_flags & (ACC_PRIVATE | ACC_STATIC) != 0 {
                continue;
            }
            let mut parent = class.superclass;
            while let Some(id) = parent {
                if environment
                    .declared_method(id, &method.name, &method.descriptor)
                    .is_some_and(|base| {
                        base.access_flags & (ACC_FINAL | ACC_STATIC | ACC_PRIVATE) == ACC_FINAL
                            && member_is_accessible_from(
                                &environment,
                                id,
                                base.access_flags,
                                class.id,
                            )
                    })
                {
                    return Err(error(0, PrepareErrorKind::InvalidMethodAccessFlags));
                }
                parent = environment.class(id).and_then(|info| info.superclass);
            }
        }
    }

    boxed_integral::install_fields(&mut environment, &mut fields, static_slot)?;
    reader::install_lock(&mut environment, &mut fields)?;
    let thread_referenced = java_thread::thread_class_referenced_in_bundle(class_files)
        || environment
            .users
            .iter()
            .any(|class| environment.is_class_assignable(class.id, ClassId::Thread));
    if thread_referenced {
        java_thread::ensure_fields(&mut environment, &mut fields, 0)?;
    }
    if command_object_referenced || alerts || lists {
        command::ensure_fields(&mut environment, &mut fields, 0)?;
    }
    if alerts {
        alert_constants::register(&mut environment, &mut fields)?;
    }
    if lists {
        list::register_constant(&mut environment, &mut fields)?;
    }
    font::register_constants(class_files, &mut environment, &mut fields)?;
    let allocates_byte_array_output = class_files.iter().enumerate().any(|(index, class)| {
        let references_class = class.constant_pool.iter().any(|constant| {
            matches!(constant, Constant::Class { name_index }
                if class.utf8_bytes(*name_index)
                    == Some(b"java/io/ByteArrayOutputStream".as_slice()))
        });
        references_class
            && class.methods.iter().any(|member| {
                let (Some(code), Some(descriptor)) = (
                    member.code.as_ref(),
                    class.utf8_bytes(member.descriptor_index),
                ) else {
                    return false;
                };
                let Some((parameters, return_type)) =
                    parse_reference_descriptor_in(descriptor, &environment)
                else {
                    return false;
                };
                MethodProgram::decode_typed_with_admission(
                    code,
                    parameters,
                    return_type,
                    ClassId::User(index as u16),
                    class.utf8_bytes(member.name_index) == Some(b"<init>".as_slice()),
                    OpcodeAdmission {
                        calls: true,
                        references: true,
                        monitors: true,
                    },
                    member.access_flags & ACC_STATIC != 0,
                )
                .is_ok_and(|method| {
                    method.instructions.iter().any(|instruction| {
                        matches!(instruction.op, Op::New(cp)
                            if referenced_class_name(class, cp, instruction.pc).ok()
                                == Some(b"java/io/ByteArrayOutputStream".as_slice()))
                    })
                })
            })
    });
    if print_stream::has_standard(&environment)
        || allocates_byte_array_output
        || environment
            .users
            .iter()
            .any(|class| environment.is_class_assignable(class.id, ClassId::ByteArrayOutputStream))
        || fields.iter().any(|field| {
            matches!(
                field.value_type,
                ValueType::Reference(ClassId::ByteArrayOutputStream)
            )
        })
    {
        byte_io::ensure_fields(&mut environment, &mut fields, 0)?;
    } else {
        rebuild_instance_layouts(&mut environment, &mut fields)?;
    }
    print_stream::install_fields(&mut environment, &mut fields)?;
    if media
        || class_files.iter().any(|class| {
            class.constant_pool.iter().any(|constant| {
                matches!(
                    constant, Constant::Class { name_index }
                        if class.utf8_bytes(*name_index) == Some(byte_input::BUFFER_NAME)
                )
            })
        })
    {
        byte_input::ensure_fields(&mut environment, &mut fields, 0)?;
    }
    if class_files.iter().any(|class| {
        class.constant_pool.iter().any(|constant| {
            matches!(
                constant, Constant::Class { name_index }
                    if class.utf8_bytes(*name_index) == Some(data_input::STREAM_NAME)
            )
        })
    }) {
        data_input::ensure_field(&mut environment, &mut fields, 0)?;
    }
    if class_files.iter().any(|class| {
        class.constant_pool.iter().any(|constant| {
            matches!(
                constant, Constant::Class { name_index }
                    if class.utf8_bytes(*name_index) == Some(data_output::STREAM_NAME)
            )
        })
    }) {
        data_output::ensure_field(&mut environment, &mut fields, 0)?;
    }
    if timer::referenced(class_files) {
        timer::enable_fields(&mut environment, &mut fields)?;
    }
    Ok((environment, fields))
}

fn rebuild_instance_layouts(
    environment: &mut ClassEnvironment,
    fields: &mut [FieldProgram],
) -> Result<(), PrepareError> {
    for index in bundle_hierarchy_order(environment)? {
        let info = &environment.users[index];
        let mut layout = info
            .superclass
            .and_then(|parent| environment.class(parent))
            .map_or_else(Vec::new, |parent| parent.instance_layout.clone());
        for &field_id in &info.declared_fields {
            let field = &mut fields[field_id];
            if !field.is_static {
                field.slot = layout.len();
                layout.push(field_id);
            }
        }
        let class = &mut environment.users[index];
        class.instance_field_count = layout.len();
        class.instance_layout = layout;
    }
    Ok(())
}

fn prepare_bundle_program(
    class_files: &[ClassFile<'_>],
    roots: &[(&[u8], &[u8], &[u8])],
    callbacks: &[CallbackEntry<'_>],
    mode: BundleMode,
) -> Result<IntProgram, PrepareError> {
    const ACC_PUBLIC: u16 = 0x0001;
    const ACC_PRIVATE: u16 = 0x0002;
    const ACC_STATIC: u16 = 0x0008;
    const ACC_FINAL: u16 = 0x0010;
    const ACC_SUPER: u16 = 0x0020;
    const ACC_SYNCHRONIZED: u16 = 0x0020;
    const ACC_NATIVE: u16 = 0x0100;
    const ACC_ABSTRACT: u16 = 0x0400;

    if roots.is_empty() || class_files.is_empty() {
        return Err(error(0, PrepareErrorKind::MethodNotFound));
    }
    let midlet = mode == BundleMode::MidletSession;
    let constructor_launch = matches!(
        mode,
        BundleMode::ConstructorSession | BundleMode::MidletSession
    );
    let allow_session_services = matches!(
        mode,
        BundleMode::Session | BundleMode::ConstructorSession | BundleMode::MidletSession
    );
    let (mut environment, mut fields) =
        build_class_environment(class_files, allow_session_services, midlet)?;
    let thread_referenced = java_thread::thread_class_referenced_in_bundle(class_files)
        || environment
            .users
            .iter()
            .any(|class| environment.is_class_assignable(class.id, ClassId::Thread));
    let mut root_members = Vec::new();
    let mut root_ids = Vec::new();
    let mut seen_roots = BTreeMap::new();
    root_members
        .try_reserve_exact(roots.len())
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    for (class_name, name, descriptor) in roots {
        if !constructor_launch
            && (*descriptor != b"()I"
                || method_name_kind(name, 0)? != MethodNameKind::Ordinary
                || seen_roots
                    .insert((*class_name, *name, *descriptor), ())
                    .is_some())
        {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod(
                    "root must be a unique public static ()I method",
                ),
            ));
        }
        let owner = environment
            .id_for_name(class_name)
            .ok_or_else(|| error(0, PrepareErrorKind::InvalidClassReference))?;
        let info = environment
            .class(owner)
            .ok_or_else(|| error(0, PrepareErrorKind::InvalidClassReference))?;
        if info.access_flags & ACC_PUBLIC == 0 {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("entry class must be public"),
            ));
        }
        if midlet && !environment.is_class_assignable(owner, ClassId::Midlet) {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("launch requires a MIDlet subclass"),
            ));
        }
        if constructor_launch
            && (!matches!(owner, ClassId::User(_))
                || info.is_abstract
                || info.is_interface
                || environment.is_throwable(owner))
        {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("launch requires a concrete application class"),
            ));
        }
        let member_index = info
            .methods
            .iter()
            .position(|method| method.name == *name && method.descriptor == *descriptor)
            .ok_or_else(|| error(0, PrepareErrorKind::MethodNotFound))?;
        let declaration = &info.methods[member_index];
        let required_access = if constructor_launch {
            ACC_PUBLIC
        } else {
            ACC_PUBLIC | ACC_STATIC
        };
        if declaration.access_flags
            & (ACC_PUBLIC | ACC_STATIC | ACC_ABSTRACT | ACC_SYNCHRONIZED | ACC_NATIVE)
            != required_access
            || info.is_interface
        {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("launch method has unsupported access flags"),
            ));
        }
        root_members.push((owner, member_index));
    }

    let object_constructor = MethodProgram {
        instructions: vec![Instruction {
            pc: 0,
            op: Op::ReturnVoid,
        }],
        code_len: 1,
        max_stack: 0,
        max_locals: 1,
        parameters: Vec::new(),
        return_type: ReturnType::Void,
        owner: ClassId::Object,
        access_flags: ACC_PUBLIC,
        is_static: false,
        constructor: true,
        name: b"<init>".to_vec(),
        descriptor: b"()V".to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    };
    let throwable_constructor = MethodProgram {
        instructions: vec![
            Instruction {
                pc: 0,
                op: Op::LoadReference(0),
            },
            Instruction {
                pc: 1,
                op: Op::Call(1),
            },
            Instruction {
                pc: 4,
                op: Op::ReturnVoid,
            },
        ],
        code_len: 5,
        max_stack: 1,
        max_locals: 1,
        parameters: Vec::new(),
        return_type: ReturnType::Void,
        owner: ClassId::Throwable,
        access_flags: ACC_PUBLIC,
        is_static: false,
        constructor: true,
        name: b"<init>".to_vec(),
        descriptor: b"()V".to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    };
    let mut methods = vec![None, Some(object_constructor), Some(throwable_constructor)];
    let mut method_ids = BTreeMap::<(ClassId, usize), usize>::new();
    let mut pending = VecDeque::new();
    for (position, (owner, member_index)) in root_members.iter().copied().enumerate() {
        let method_id = if position == 0 {
            0
        } else {
            methods.push(None);
            methods.len() - 1
        };
        method_ids.insert((owner, member_index), method_id);
        pending.push_back((owner, member_index));
        root_ids.push(method_id);
    }
    register_bootstrap_constructors(&mut environment, roots.len());
    methods.push(Some(bootstrap_super_constructor(ClassId::Exception, 2)));
    methods.push(Some(bootstrap_super_constructor(
        ClassId::RuntimeException,
        roots.len() + 2,
    )));
    methods.push(Some(bootstrap_super_constructor(
        ClassId::NullPointerException,
        roots.len() + 3,
    )));
    methods.push(Some(bootstrap_super_constructor(
        ClassId::IllegalMonitorStateException,
        roots.len() + 3,
    )));
    if midlet {
        let method_id = methods.len();
        let mut constructor = bootstrap_super_constructor(ClassId::Midlet, 1);
        constructor.access_flags = 0x0004;
        methods.push(Some(constructor));
        environment
            .class_mut(ClassId::Midlet)
            .expect("MIDlet bootstrap class")
            .methods
            .push(MethodDeclaration {
                name: b"<init>".to_vec(),
                descriptor: b"()V".to_vec(),
                access_flags: 0x0004,
                program_method: Some(method_id),
            });
    }
    if environment
        .class(ClassId::MidletStateChangeException)
        .is_some()
    {
        let method_id = methods.len();
        methods.push(Some(bootstrap_super_constructor(
            ClassId::MidletStateChangeException,
            roots.len() + 2,
        )));
        environment
            .class_mut(ClassId::MidletStateChangeException)
            .expect("MIDletStateChangeException bootstrap class")
            .methods
            .push(MethodDeclaration {
                name: b"<init>".to_vec(),
                descriptor: b"()V".to_vec(),
                access_flags: 0x0001,
                program_method: Some(method_id),
            });
    }

    ui::register_methods(&mut environment);
    if environment.class(ClassId::Form).is_some() {
        form_binding::register_methods(&mut environment);
    }

    for ((owner, member_index), method_id) in &method_ids {
        let declaration = environment
            .class_mut(*owner)
            .and_then(|class| class.methods.get_mut(*member_index))
            .ok_or_else(|| error(0, PrepareErrorKind::InvalidMethodReference))?;
        declaration.program_method = Some(*method_id);
    }

    let mut string_literals = Vec::new();
    let mut call_sites = Vec::new();
    let mut stack_maps = BTreeMap::new();
    let mut user_method_count = root_members.len();
    let mut reflection_callers = std::collections::BTreeSet::new();
    let mut queue = BundleMethodQueue {
        class_files,
        environment: &mut environment,
        methods: &mut methods,
        queued: &mut pending,
        method_ids: &mut method_ids,
        user_method_count: &mut user_method_count,
        fields: &mut fields,
        call_sites: &mut call_sites,
    };
    if thread_referenced {
        java_thread::prepare_run_methods(&mut queue, 0)?;
    }
    for &(owner, _) in &root_members {
        class_init::enqueue(owner, &mut queue)?;
    }
    for callback in callbacks {
        let (owner, member_index) = callback_member(queue.environment, callback)?;
        enqueue_bundle_method(owner, member_index, &mut queue, 0)?;
    }
    let canvas_classes = queue
        .environment
        .users
        .iter()
        .filter(|c| {
            !c.is_abstract
                && !c.is_interface
                && queue.environment.is_assignable(c.id, ClassId::Canvas)
        })
        .map(|c| c.id)
        .collect::<Vec<_>>();
    for &class in &canvas_classes {
        for &(name, descriptor) in ui::CALLBACKS {
            let (owner, index) =
                select_class_implementation(queue.environment, class, name, descriptor)
                    .ok_or_else(|| error(0, PrepareErrorKind::UnresolvedMethod))?;
            enqueue_bundle_method(owner, index, &mut queue, 0)?;
        }
    }
    ui::prepare_listeners(&mut queue, ClassId::CommandListener, command::ACTION)?;
    ui::prepare_listeners(
        &mut queue,
        ClassId::ItemStateListener,
        form_binding::ITEM_STATE_CHANGED,
    )?;
    let mut pointer_canvases = allow_session_services.then_some(canvas_classes);
    let mut media_listeners = media::uses_listeners(&environment);
    loop {
        let Some((owner, member_index)) = pending.pop_front() else {
            // Append these callbacks after the existing method closure to
            // preserve method identities used by older checkpoints.
            let mut queue = BundleMethodQueue {
                class_files,
                environment: &mut environment,
                methods: &mut methods,
                queued: &mut pending,
                method_ids: &mut method_ids,
                user_method_count: &mut user_method_count,
                fields: &mut fields,
                call_sites: &mut call_sites,
            };
            if let Some(canvases) = pointer_canvases.take() {
                ui::prepare_pointer_callbacks(&mut queue, &canvases)?;
            } else if std::mem::take(&mut media_listeners) {
                ui::prepare_listeners(&mut queue, ClassId::PlayerListener, media::UPDATE)?;
            } else {
                break;
            }
            continue;
        };
        let method_id = *method_ids
            .get(&(owner, member_index))
            .ok_or_else(|| error(0, PrepareErrorKind::UnresolvedMethod))?;
        let class_index = match owner {
            ClassId::User(index) => usize::from(index),
            _ => unreachable!(),
        };
        let class = &class_files[class_index];
        let member = &class.methods[member_index];
        let declaration = &environment.class(owner).expect("known owner").methods[member_index];
        let is_constructor = declaration.name == b"<init>";
        let is_static = declaration.access_flags & ACC_STATIC != 0;
        if declaration.access_flags & (ACC_SYNCHRONIZED | ACC_NATIVE) != 0 {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod(
                    "synchronized and native methods are unsupported",
                ),
            ));
        }
        let (parameters, return_type, catch_classes) = bundle_method_shape(
            class,
            member,
            &environment,
            owner,
            is_static,
            is_constructor,
        )?;
        let code = member.code.as_ref().expect("checked Code");
        let stack_map = stack_map::attribute(class, code)?;
        let mut method = MethodProgram::decode_typed_with_admission(
            code,
            parameters,
            return_type,
            owner,
            is_constructor,
            OpcodeAdmission {
                calls: true,
                references: true,
                monitors: mode != BundleMode::Singleton,
            },
            is_static,
        )?;
        method.access_flags = declaration.access_flags;
        method.name = declaration.name.clone();
        method.descriptor = declaration.descriptor.clone();
        let initializes_interface = method.name == b"<clinit>";
        let mut active_classes = std::collections::BTreeSet::new();
        if method.exception_handlers.len() != catch_classes.len() {
            return Err(error(0, PrepareErrorKind::InvalidExceptionHandler));
        }
        for (handler, catch_class) in method.exception_handlers.iter_mut().zip(catch_classes) {
            handler.catch_class = catch_class;
        }

        for instruction in &mut method.instructions {
            match instruction.op {
                Op::LoadConstant(cp) => {
                    instruction.op = match class.constant_pool.get(cp as usize) {
                        Some(Constant::Integer(value)) => Op::Push(*value),
                        Some(Constant::String { .. }) => {
                            strings::literal(class, cp, &mut string_literals, instruction.pc)?
                        }
                        Some(Constant::Float(bits)) => Op::PushFloat(*bits),
                        _ => {
                            return Err(error(
                                instruction.pc,
                                PrepareErrorKind::InvalidConstantReference,
                            ))
                        }
                    };
                }
                Op::WideConstant(cp) => {
                    instruction.op = match class.constant_pool.get(cp as usize) {
                        Some(Constant::Long(value)) => Op::PushLong(*value),
                        Some(Constant::Double(bits)) => Op::PushDouble(*bits),
                        _ => {
                            return Err(error(
                                instruction.pc,
                                PrepareErrorKind::InvalidConstantReference,
                            ))
                        }
                    };
                }
                Op::CheckCastConstant(cp) | Op::InstanceOfConstant(cp) => {
                    let name = referenced_class_name(class, cp, instruction.pc)?;
                    let target = environment.id_for_name(name).ok_or_else(|| {
                        error(instruction.pc, PrepareErrorKind::InvalidClassReference)
                    })?;
                    if !class_is_accessible_from(&environment, target, owner) {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidClassReference,
                        ));
                    }
                    instruction.op = if matches!(instruction.op, Op::CheckCastConstant(_)) {
                        Op::CheckCast(target)
                    } else {
                        Op::InstanceOf(target)
                    };
                }
                Op::New(cp) => {
                    let name = referenced_class_name(class, cp, instruction.pc)?;
                    let allocated = environment.id_for_name(name).ok_or_else(|| {
                        error(instruction.pc, PrepareErrorKind::InvalidClassReference)
                    })?;
                    if !class_is_accessible_from(&environment, allocated, owner) {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidClassReference,
                        ));
                    }
                    let info = environment.class(allocated).expect("resolved class");
                    if midlet && environment.is_class_assignable(allocated, ClassId::Midlet) {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::UnsupportedMethod(
                                "guest MIDlet creation unsupported",
                            ),
                        ));
                    }
                    if info.is_interface
                        || info.is_abstract
                        || matches!(
                            allocated,
                            ClassId::Class
                                | ClassId::Math
                                | ClassId::PcmPlayer
                                | ClassId::MediaManager
                        )
                        || is_array_class(allocated)
                        || is_lcdui_object_class(allocated)
                    {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidClassReference,
                        ));
                    }
                    if byte_io::is_class(allocated) {
                        byte_io::ensure_fields(&mut environment, &mut fields, instruction.pc)?;
                    }
                    instruction.op = Op::AllocateObject(allocated);
                    active_classes.insert(allocated);
                }
                Op::NewReferenceArrayConstant(cp) => {
                    let name = referenced_class_name(class, cp, instruction.pc)?;
                    let component = environment
                        .id_for_name(name)
                        .filter(|component| {
                            class_is_accessible_from(&environment, *component, owner)
                        })
                        .ok_or_else(|| {
                            error(instruction.pc, PrepareErrorKind::InvalidClassReference)
                        })?;
                    let array =
                        environment
                            .prepare_anewarray(component, name)?
                            .ok_or_else(|| {
                                error(
                                    instruction.pc,
                                    PrepareErrorKind::UnsupportedMethod(
                                        "anewarray component outside supported array dimensions",
                                    ),
                                )
                            })?;
                    instruction.op = if array == ClassId::ObjectArray {
                        Op::NewArray(ArrayKind::Reference)
                    } else {
                        Op::NewTypedArray(array)
                    };
                }
                Op::NewMultiArrayConstant { index, dimensions } => {
                    let at = instruction.pc;
                    let name = referenced_class_name(class, index, at)?;
                    let target = environment
                        .id_for_name(name)
                        .filter(|&id| {
                            is_array_class(id) && class_is_accessible_from(&environment, id, owner)
                        })
                        .ok_or_else(|| error(at, PrepareErrorKind::InvalidClassReference))?;
                    if dimensions == 0 || usize::from(dimensions) > multi_array::rank(name) {
                        return Err(error(at, PrepareErrorKind::InvalidClassReference));
                    }
                    instruction.op = Op::NewMultiArray {
                        class: target,
                        dimensions,
                    };
                }
                Op::GetField(cp, _)
                | Op::PutField(cp, _)
                | Op::GetStatic(cp)
                | Op::PutStatic(cp) => {
                    let (field_owner_name, name, descriptor) =
                        field_reference(class, cp as u16, instruction.pc)?;
                    if field_owner_name == math::CLASS_NAME {
                        instruction.op =
                            math::read_constant(instruction.op, name, descriptor, instruction.pc)?;
                        continue;
                    }
                    let field_owner =
                        environment.id_for_name(field_owner_name).ok_or_else(|| {
                            error(instruction.pc, PrepareErrorKind::InvalidFieldReference)
                        })?;
                    if !class_is_accessible_from(&environment, field_owner, owner) {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidFieldReference,
                        ));
                    }
                    let field_id =
                        match environment.resolve_field(&fields, field_owner, name, descriptor) {
                            Some(field_id) => field_id,
                            None => java_thread::resolve_priority_constant(
                                &mut environment,
                                &mut fields,
                                field_owner,
                                name,
                                descriptor,
                                instruction.pc,
                            )?
                            .ok_or_else(|| {
                                error(instruction.pc, PrepareErrorKind::UnresolvedField)
                            })?,
                        };
                    let field = &fields[field_id];
                    let is_static = matches!(instruction.op, Op::GetStatic(_) | Op::PutStatic(_));
                    let is_write = matches!(instruction.op, Op::PutField(..) | Op::PutStatic(_));
                    if field.is_static != is_static
                        || !member_is_accessible_from(
                            &environment,
                            field.owner,
                            field.access_flags,
                            owner,
                        )
                        || (is_write && field.access_flags & ACC_FINAL != 0 && field.owner != owner)
                        || (is_write
                            && is_static
                            && !initializes_interface
                            && environment
                                .class(field.owner)
                                .is_some_and(|class| class.is_interface))
                    {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidFieldReference,
                        ));
                    }
                    if is_static {
                        active_classes.insert(field.owner);
                    }
                    instruction.op = match instruction.op {
                        Op::GetField(..) => Op::GetField(field_id, field_owner),
                        Op::PutField(..) => Op::PutField(field_id, field_owner),
                        Op::GetStatic(_) => Op::GetStatic(field_id),
                        Op::PutStatic(_) => Op::PutStatic(field_id),
                        _ => unreachable!(),
                    };
                }
                Op::Invoke(cp) => {
                    let (target_owner, name, descriptor) =
                        method_reference(class, cp, instruction.pc)?;
                    if let Some(call) = MathCall::resolve(target_owner, name, descriptor) {
                        instruction.op = Op::Math(call);
                        continue;
                    }
                    if let Some(call) = DoubleTextCall::resolve(target_owner, name, descriptor) {
                        instruction.op = Op::DoubleText(call);
                        continue;
                    }
                    if let Some(call) = ScalarBitsCall::resolve(target_owner, name, descriptor) {
                        instruction.op = Op::ScalarBits(call);
                        continue;
                    }
                    if let Some(call) =
                        boxed_integral::Call::resolve(target_owner, name, descriptor, true)
                    {
                        instruction.op = Op::BoxedIntegral(call);
                        continue;
                    }
                    if let Some(call) = ClassCall::resolve_static(target_owner, name, descriptor) {
                        class_reflection::ensure_field(
                            &mut environment,
                            &mut fields,
                            instruction.pc,
                        )?;
                        instruction.op = Op::ClassCall(call);
                        continue;
                    }
                    if let Some(call) = RmsCall::resolve(target_owner, name, descriptor, true) {
                        instruction.op = Op::RmsCall(call);
                        continue;
                    }
                    if image_stream::resolves(target_owner, name, descriptor) {
                        let mut queue = BundleMethodQueue {
                            class_files,
                            environment: &mut environment,
                            methods: &mut methods,
                            queued: &mut pending,
                            method_ids: &mut method_ids,
                            user_method_count: &mut user_method_count,
                            fields: &mut fields,
                            call_sites: &mut call_sites,
                        };
                        instruction.op =
                            Op::Call(image_stream::enqueue(&mut queue, instruction.pc)?);
                        continue;
                    }
                    if let Some(call) = LcduiCall::resolve(target_owner, name, descriptor, true) {
                        instruction.op = Op::Lcdui(call);
                        continue;
                    }
                    if is_system_arraycopy(target_owner, name, descriptor) {
                        instruction.op = Op::ArrayCopy;
                        continue;
                    }
                    if is_system_gc(target_owner, name, descriptor)
                        && matches!(
                            environment.id_for_name(target_owner),
                            None | Some(ClassId::System)
                        )
                    {
                        instruction.op = Op::SystemGc;
                        continue;
                    }
                    if (target_owner, name, descriptor)
                        == (b"java/lang/System".as_slice(), b"currentTimeMillis", b"()J")
                        && matches!(
                            environment.id_for_name(target_owner),
                            None | Some(ClassId::System)
                        )
                    {
                        if !allow_session_services {
                            return Err(error(
                                instruction.pc,
                                PrepareErrorKind::UnsupportedMethod(
                                    "System.currentTimeMillis requires a package session",
                                ),
                            ));
                        }
                        instruction.op = Op::CurrentTimeMillis;
                        continue;
                    }
                    let symbolic_owner =
                        environment.id_for_name(target_owner).ok_or_else(|| {
                            error(instruction.pc, PrepareErrorKind::InvalidMethodReference)
                        })?;
                    if !class_is_accessible_from(&environment, symbolic_owner, owner) {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidMethodReference,
                        ));
                    }
                    let (declaring_owner, target_index) =
                        resolve_symbolic_method(&environment, symbolic_owner, name, descriptor)
                            .ok_or_else(|| {
                                error(instruction.pc, PrepareErrorKind::UnresolvedMethod)
                            })?;
                    if declaring_owner == ClassId::RecordStore {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::UnsupportedMethod(
                                "RecordStore calls require the exact API owner",
                            ),
                        ));
                    }
                    let target = &environment
                        .class(declaring_owner)
                        .expect("declaring class")
                        .methods[target_index];
                    check_guest_method_access(
                        &environment,
                        declaring_owner,
                        target,
                        owner,
                        instruction.pc,
                    )?;
                    if target.access_flags & ACC_STATIC == 0 {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidMethodReference,
                        ));
                    }
                    if target.access_flags & ACC_NATIVE != 0 {
                        let owner_name = environment
                            .class_name(declaring_owner)
                            .expect("known native owner");
                        let service = SessionService::resolve(owner_name, name, descriptor)
                            .ok_or_else(|| {
                                error(instruction.pc, PrepareErrorKind::InvalidNativeMethod)
                            })?;
                        instruction.op = Op::SessionCall(service);
                        continue;
                    }
                    let target_id = match target.program_method {
                        Some(id) => id,
                        None => {
                            let mut queue = BundleMethodQueue {
                                class_files,
                                environment: &mut environment,
                                methods: &mut methods,
                                queued: &mut pending,
                                method_ids: &mut method_ids,
                                user_method_count: &mut user_method_count,
                                fields: &mut fields,
                                call_sites: &mut call_sites,
                            };
                            enqueue_bundle_method(
                                declaring_owner,
                                target_index,
                                &mut queue,
                                instruction.pc,
                            )
                        }?,
                    };
                    instruction.op = Op::Call(target_id);
                    active_classes.insert(declaring_owner);
                }
                Op::InvokeSpecial(cp) => {
                    let BundleMethodReference {
                        owner: target_owner_name,
                        name,
                        descriptor,
                        interface: interface_ref,
                    } = bundle_method_reference(class, cp, instruction.pc)?;
                    if interface_ref {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidMethodReference,
                        ));
                    }
                    let symbolic_owner =
                        environment.id_for_name(target_owner_name).ok_or_else(|| {
                            error(instruction.pc, PrepareErrorKind::InvalidMethodReference)
                        })?;
                    if !class_is_accessible_from(&environment, symbolic_owner, owner) {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidMethodReference,
                        ));
                    }
                    let symbolic_class = environment.class(symbolic_owner).expect("symbolic owner");
                    if symbolic_class.is_interface {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidMethodReference,
                        ));
                    }
                    if symbolic_owner == ClassId::String && name == b"<init>" {
                        instruction.op = Op::Call(strings::constructor_target(
                            descriptor,
                            &mut methods,
                            instruction.pc,
                        )?);
                        continue;
                    }
                    if symbolic_owner == ClassId::StringBuffer && name == b"<init>" {
                        instruction.op = Op::Call(string_buffer::constructor_target(
                            descriptor,
                            &mut methods,
                            instruction.pc,
                        )?);
                        continue;
                    }
                    if symbolic_owner == ClassId::Command && name == b"<init>" {
                        instruction.op = Op::Call(command::constructor_target(
                            descriptor,
                            &mut methods,
                            instruction.pc,
                        )?);
                        continue;
                    }
                    if symbolic_owner == ClassId::NumberFormatException && name == b"<init>" {
                        if descriptor != b"()V" {
                            return Err(error(instruction.pc, PrepareErrorKind::UnresolvedMethod));
                        }
                        instruction.op = Op::Call(number_format_exception_constructor_target(
                            &mut environment,
                            &mut methods,
                            instruction.pc,
                        )?);
                        continue;
                    }
                    if name == b"<init>" {
                        if parse_reference_descriptor_in(descriptor, &environment)
                            .is_none_or(|(_, result)| result != ReturnType::Void)
                        {
                            return Err(error(
                                instruction.pc,
                                PrepareErrorKind::InvalidConstructor,
                            ));
                        }
                        let declaration =
                            environment.declared_method(symbolic_owner, name, descriptor);
                        if let Some(method) = declaration {
                            if is_protected_method(method.access_flags)
                                && (!is_constructor
                                    || !environment
                                        .is_constructor_delegation(owner, symbolic_owner))
                            {
                                return Err(error(
                                    instruction.pc,
                                    PrepareErrorKind::UnsupportedMethod(
                                        "protected constructor requires superclass initialization",
                                    ),
                                ));
                            }
                            if !member_is_accessible_from(
                                &environment,
                                symbolic_owner,
                                method.access_flags,
                                owner,
                            ) {
                                return Err(error(
                                    instruction.pc,
                                    PrepareErrorKind::InvalidConstructor,
                                ));
                            }
                        }
                        let target = if let Some(id) =
                            declaration.and_then(|method| method.program_method)
                        {
                            id
                        } else if let Some(member_index) =
                            environment.class(symbolic_owner).and_then(|info| {
                                info.methods.iter().position(|method| {
                                    method.name == name && method.descriptor == descriptor
                                })
                            })
                        {
                            {
                                let mut queue = BundleMethodQueue {
                                    class_files,
                                    environment: &mut environment,
                                    methods: &mut methods,
                                    queued: &mut pending,
                                    method_ids: &mut method_ids,
                                    user_method_count: &mut user_method_count,
                                    fields: &mut fields,
                                    call_sites: &mut call_sites,
                                };
                                enqueue_bundle_method(
                                    symbolic_owner,
                                    member_index,
                                    &mut queue,
                                    instruction.pc,
                                )
                            }?
                        } else {
                            return Err(error(instruction.pc, PrepareErrorKind::UnresolvedMethod));
                        };
                        instruction.op = Op::Call(target);
                    } else {
                        let invalid_reference =
                            || error(instruction.pc, PrepareErrorKind::InvalidMethodReference);
                        let unresolved =
                            || error(instruction.pc, PrepareErrorKind::UnresolvedMethod);
                        if !environment.is_class_assignable(owner, symbolic_owner) {
                            return Err(invalid_reference());
                        }
                        let (resolved_owner, resolved_index) =
                            resolve_symbolic_method(&environment, symbolic_owner, name, descriptor)
                                .ok_or_else(unresolved)?;
                        if let Some(call @ ClassCall::GetClass(_)) =
                            ClassCall::resolve_virtual(resolved_owner, owner, name, descriptor)
                        {
                            class_reflection::ensure_field(
                                &mut environment,
                                &mut fields,
                                instruction.pc,
                            )?;
                            instruction.op = Op::ClassCall(call);
                            continue;
                        }
                        let declaration = &environment
                            .class(resolved_owner)
                            .expect("resolved owner")
                            .methods[resolved_index];
                        let protected_get_graphics =
                            game_canvas_binding::permits_protected_get_graphics(
                                &environment,
                                owner,
                                resolved_owner,
                                declaration.access_flags,
                                name,
                                descriptor,
                            );
                        let protected_guest = !protected_get_graphics
                            && check_guest_method_access(
                                &environment,
                                resolved_owner,
                                declaration,
                                owner,
                                instruction.pc,
                            )?;
                        let required_access = if resolved_owner == owner {
                            ACC_PRIVATE
                        } else {
                            ACC_PUBLIC
                        };
                        let package_private = is_package_private_method(declaration.access_flags);
                        let access_matches =
                            if protected_get_graphics || protected_guest || package_private {
                                declaration.access_flags & (ACC_PRIVATE | ACC_STATIC) == 0
                            } else {
                                declaration.access_flags & (ACC_PUBLIC | ACC_PRIVATE | ACC_STATIC)
                                    == required_access
                            };
                        if !environment.is_class_assignable(owner, resolved_owner)
                            || !access_matches
                        {
                            return Err(invalid_reference());
                        }
                        let caller = environment.class(owner).expect("caller");
                        let (target_owner, target_index) = if resolved_owner != owner
                            && caller.access_flags & ACC_SUPER != 0
                        {
                            let direct_super = caller.superclass.ok_or_else(invalid_reference)?;
                            select_class_implementation(
                                &environment,
                                direct_super,
                                name,
                                descriptor,
                            )
                            .ok_or_else(unresolved)?
                        } else {
                            (resolved_owner, resolved_index)
                        };
                        let target_flags = environment
                            .class(target_owner)
                            .expect("method owner")
                            .methods[target_index]
                            .access_flags;
                        if !protected_get_graphics && !protected_guest && !package_private {
                            reject_protected_guest_call(target_flags, instruction.pc)?;
                        }
                        if target_owner == ClassId::Midlet {
                            if let Some(notification) =
                                MidletNotification::resolve(name, descriptor)
                            {
                                instruction.op = Op::MidletNotify(notification, owner);
                                continue;
                            }
                        }
                        let target_id = environment
                            .class(target_owner)
                            .expect("method owner")
                            .methods[target_index]
                            .program_method
                            .map_or_else(
                                || {
                                    let mut queue = BundleMethodQueue {
                                        class_files,
                                        environment: &mut environment,
                                        methods: &mut methods,
                                        queued: &mut pending,
                                        method_ids: &mut method_ids,
                                        user_method_count: &mut user_method_count,
                                        fields: &mut fields,
                                        call_sites: &mut call_sites,
                                    };
                                    enqueue_bundle_method(
                                        target_owner,
                                        target_index,
                                        &mut queue,
                                        instruction.pc,
                                    )
                                },
                                Ok,
                            )?;
                        let (parameters, return_type) =
                            parse_reference_descriptor_in(descriptor, &environment).ok_or_else(
                                || error(instruction.pc, PrepareErrorKind::InvalidMethodReference),
                            )?;
                        call_sites.push(CallSiteProgram {
                            owner,
                            kind: CallKind::Special,
                            name: name.to_vec(),
                            descriptor: descriptor.to_vec(),
                            parameters,
                            return_type,
                            targets: vec![(owner, target_id)],
                        });
                        instruction.op = Op::CallInstance(call_sites.len() - 1);
                    }
                }
                Op::InvokeVirtual(cp) | Op::InvokeInterface { index: cp, .. } => {
                    let is_interface_instruction =
                        matches!(instruction.op, Op::InvokeInterface { .. });
                    let BundleMethodReference {
                        owner: target_owner_name,
                        name,
                        descriptor,
                        interface: interface_ref,
                    } = bundle_method_reference(class, cp, instruction.pc)?;
                    if is_interface_instruction != interface_ref
                        || method_reference_name_kind(name, instruction.pc)?
                            != MethodNameKind::Ordinary
                    {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidMethodReference,
                        ));
                    }
                    let symbolic_owner =
                        environment.id_for_name(target_owner_name).ok_or_else(|| {
                            error(instruction.pc, PrepareErrorKind::InvalidMethodReference)
                        })?;
                    if !class_is_accessible_from(&environment, symbolic_owner, owner) {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidMethodReference,
                        ));
                    }
                    let owner_is_interface = environment
                        .class(symbolic_owner)
                        .is_some_and(|info| info.is_interface);
                    if owner_is_interface != is_interface_instruction {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidMethodReference,
                        ));
                    }
                    if !is_interface_instruction {
                        if let Some(call) = boxed_integral::Call::resolve(
                            target_owner_name,
                            name,
                            descriptor,
                            false,
                        ) {
                            instruction.op = Op::BoxedIntegral(call);
                            continue;
                        }
                        if let Some(call) =
                            RmsCall::resolve(target_owner_name, name, descriptor, false)
                        {
                            instruction.op = Op::RmsCall(call);
                            continue;
                        }
                        if let Some(call) = StringCall::resolve(target_owner_name, name, descriptor)
                        {
                            instruction.op = Op::StringCall(call);
                            continue;
                        }
                        if let Some(call) =
                            LcduiCall::resolve(target_owner_name, name, descriptor, false)
                        {
                            instruction.op = Op::Lcdui(call);
                            continue;
                        }
                    }
                    let resolved =
                        resolve_symbolic_method(&environment, symbolic_owner, name, descriptor)
                            .ok_or_else(|| {
                                error(instruction.pc, PrepareErrorKind::UnresolvedMethod)
                            })?;
                    if let Some(call) =
                        ClassCall::resolve_virtual(resolved.0, symbolic_owner, name, descriptor)
                    {
                        if matches!(call, ClassCall::GetClass(_)) {
                            class_reflection::ensure_field(
                                &mut environment,
                                &mut fields,
                                instruction.pc,
                            )?;
                        }
                        if call == ClassCall::GetResourceAsStream && !allow_session_services {
                            return Err(error(
                                instruction.pc,
                                PrepareErrorKind::UnsupportedMethod(
                                    "class resources require a package session",
                                ),
                            ));
                        }
                        if call == ClassCall::NewInstance && reflection_callers.insert(owner) {
                            let mut queue = BundleMethodQueue {
                                class_files,
                                environment: &mut environment,
                                methods: &mut methods,
                                queued: &mut pending,
                                method_ids: &mut method_ids,
                                user_method_count: &mut user_method_count,
                                fields: &mut fields,
                                call_sites: &mut call_sites,
                            };
                            class_reflection::prepare_factories(&mut queue, owner, instruction.pc)?;
                        }
                        instruction.op = Op::ClassCall(call);
                        continue;
                    }
                    if resolved.0 == ClassId::RecordStore {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::UnsupportedMethod(
                                "RecordStore calls require the exact API owner",
                            ),
                        ));
                    }
                    let declaration = &environment
                        .class(resolved.0)
                        .expect("resolved owner")
                        .methods[resolved.1];
                    let protected_get_graphics =
                        game_canvas_binding::permits_protected_get_graphics(
                            &environment,
                            owner,
                            resolved.0,
                            declaration.access_flags,
                            name,
                            descriptor,
                        );
                    let protected_guest = !protected_get_graphics
                        && check_guest_method_access(
                            &environment,
                            resolved.0,
                            declaration,
                            owner,
                            instruction.pc,
                        )?;
                    if declaration.access_flags & (ACC_STATIC | ACC_PRIVATE) != 0 {
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidMethodReference,
                        ));
                    }
                    let (parameters, return_type) = if matches!(
                        (resolved.0, name, descriptor),
                        (ClassId::Displayable, b"isShown", b"()Z")
                            | (ClassId::Thread, b"isAlive", b"()Z")
                    ) {
                        (Vec::new(), ReturnType::Int)
                    } else {
                        parse_reference_descriptor_in(descriptor, &environment).ok_or_else(
                            || error(instruction.pc, PrepareErrorKind::InvalidMethodReference),
                        )?
                    };
                    if let Op::InvokeInterface {
                        count, reserved, ..
                    } = instruction.op
                    {
                        let words = parameters
                            .iter()
                            .map(|parameter| parameter.local_slots())
                            .sum::<usize>()
                            + 1;
                        if reserved != 0 || usize::from(count) != words {
                            return Err(error(
                                instruction.pc,
                                PrepareErrorKind::InvalidMethodReference,
                            ));
                        }
                    }
                    if !is_interface_instruction && resolved.0 == ClassId::Midlet {
                        if let Some(notification) = MidletNotification::resolve(name, descriptor) {
                            instruction.op = Op::MidletNotify(notification, symbolic_owner);
                            continue;
                        }
                    }
                    // JVMS Second Edition invokevirtual only considers a declaring
                    // class whose code can access the resolved method.
                    let package_private = is_package_private_method(declaration.access_flags);
                    let receiver_owner = if protected_get_graphics {
                        owner
                    } else if protected_guest {
                        protected_receiver_owner(&environment, resolved.0, symbolic_owner, owner)
                            .ok_or_else(|| {
                                error(instruction.pc, PrepareErrorKind::InvalidMethodReference)
                            })?
                    } else {
                        symbolic_owner
                    };
                    let mut targets = Vec::new();
                    let receiver_classes = environment
                        .users
                        .iter()
                        .chain(environment.bootstrap.iter().filter(|c| {
                            matches!(
                                c.id,
                                ClassId::StringBuffer
                                    | ClassId::PackageInputStream
                                    | ClassId::Random
                                    | ClassId::PcmPlayer
                                    | ClassId::Display
                                    | ClassId::Form
                                    | ClassId::StringItem
                                    | ClassId::TextField
                                    | ClassId::ChoiceGroup
                                    | ClassId::List
                                    | ClassId::Alert
                            ) || (c.id == ClassId::Thread && !c.declared_fields.is_empty())
                                || (c.id == ClassId::ByteArrayOutputStream
                                    && !c.declared_fields.is_empty())
                                || (c.id == ClassId::ByteArrayInputStream
                                    && byte_input::has_layout(&environment))
                                || (c.id == ClassId::DataInputStream
                                    && data_input::has_layout(&environment))
                                || (c.id == ClassId::DataOutputStream
                                    && data_output::has_layout(&environment))
                                || (c.id == ClassId::PrintStream
                                    && print_stream::has_layout(&environment))
                                || (c.id == ClassId::Command && !c.declared_fields.is_empty())
                                || (c.id == ClassId::Timer && timer::has_layout(&environment, c.id))
                                || (checked_exception::is_getter(name, descriptor)
                                    && environment.is_throwable(c.id))
                        }))
                        .map(|info| info.id)
                        .collect::<Vec<_>>();
                    for receiver_class in receiver_classes {
                        let receiver = environment
                            .class(receiver_class)
                            .expect("bundle receiver class");
                        if receiver.is_interface
                            || receiver.is_abstract
                            || !environment.is_assignable(receiver_class, symbolic_owner)
                            || !environment.is_assignable(receiver_class, receiver_owner)
                        {
                            continue;
                        }
                        let Some((implementation_owner, implementation_index)) =
                            select_instance_method(
                                &environment,
                                receiver_class,
                                name,
                                descriptor,
                                package_private.then_some(resolved.0),
                            )
                        else {
                            continue;
                        };
                        let implementation = &environment
                            .class(implementation_owner)
                            .expect("implementation owner")
                            .methods[implementation_index];
                        let implementation_flags = implementation.access_flags;
                        let existing_target = implementation.program_method;
                        if !protected_get_graphics && !protected_guest && !package_private {
                            reject_protected_guest_call(implementation_flags, instruction.pc)?;
                        }
                        let accessible_visibility = implementation_flags & ACC_PUBLIC != 0
                            || (protected_get_graphics || protected_guest)
                                && is_protected_method(implementation_flags)
                            || package_private && !is_interface_instruction;
                        if !accessible_visibility || implementation_flags & ACC_ABSTRACT != 0 {
                            continue;
                        }
                        let target_id = match existing_target {
                            Some(id) => id,
                            None => {
                                let mut queue = BundleMethodQueue {
                                    class_files,
                                    environment: &mut environment,
                                    methods: &mut methods,
                                    queued: &mut pending,
                                    method_ids: &mut method_ids,
                                    user_method_count: &mut user_method_count,
                                    fields: &mut fields,
                                    call_sites: &mut call_sites,
                                };
                                enqueue_bundle_method(
                                    implementation_owner,
                                    implementation_index,
                                    &mut queue,
                                    instruction.pc,
                                )
                            }?,
                        };
                        targets.push((receiver_class, target_id));
                    }
                    // Resolution permits an abstract owner without a concrete
                    // receiver in this bundle. A null receiver still faults at the call.
                    if targets.is_empty()
                        && (is_array_class(receiver_owner)
                            || environment
                                .bootstrap
                                .iter()
                                .chain(&environment.users)
                                .any(|info| {
                                    !info.is_interface
                                        && !info.is_abstract
                                        && environment.is_assignable(info.id, symbolic_owner)
                                        && environment.is_assignable(info.id, receiver_owner)
                                }))
                    {
                        return Err(error(instruction.pc, PrepareErrorKind::UnresolvedMethod));
                    }
                    let site_id = call_sites.len();
                    call_sites.push(CallSiteProgram {
                        owner: receiver_owner,
                        kind: if is_interface_instruction {
                            CallKind::Interface
                        } else {
                            CallKind::Virtual
                        },
                        name: name.to_vec(),
                        descriptor: descriptor.to_vec(),
                        parameters,
                        return_type,
                        targets,
                    });
                    instruction.op = Op::CallInstance(site_id);
                }
                _ => {}
            }
        }
        if let Some(info) = stack_map {
            let frames = stack_map::decode(info, &method, class, &environment)?;
            stack_maps.insert(method_id, frames);
        }
        methods[method_id] = Some(method);
        let mut queue = BundleMethodQueue {
            class_files,
            environment: &mut environment,
            methods: &mut methods,
            queued: &mut pending,
            method_ids: &mut method_ids,
            user_method_count: &mut user_method_count,
            fields: &mut fields,
            call_sites: &mut call_sites,
        };
        for class in active_classes {
            class_init::enqueue(class, &mut queue)?;
        }
    }

    let methods = methods
        .into_iter()
        .map(|method| method.ok_or_else(|| error(0, PrepareErrorKind::UnresolvedMethod)))
        .collect::<Result<Vec<_>, _>>()?;
    for (id, method) in methods.iter().enumerate() {
        let stack_map = stack_maps.get(&id).map_or(&[][..], Vec::as_slice);
        method.validate_with_environment(
            &methods,
            &fields,
            &environment,
            &call_sites,
            stack_map,
        )?;
    }
    Ok(IntProgram {
        methods,
        entry: root_ids[0],
        entries: root_ids,
        fields,
        call_sites,
        class_environment: environment,
        string_literals,
        checkpoint_identity: None,
    })
}

struct BundleMethodReference<'bytes> {
    owner: &'bytes [u8],
    name: &'bytes [u8],
    descriptor: &'bytes [u8],
    interface: bool,
}

fn bundle_method_reference<'bytes>(
    class: &ClassFile<'bytes>,
    cp_index: u16,
    pc: usize,
) -> Result<BundleMethodReference<'bytes>, PrepareError> {
    let (class_index, name_and_type_index, interface_ref) =
        match class.constant_pool.get(cp_index as usize) {
            Some(Constant::Methodref {
                class_index,
                name_and_type_index,
            }) => (*class_index, *name_and_type_index, false),
            Some(Constant::InterfaceMethodref {
                class_index,
                name_and_type_index,
            }) => (*class_index, *name_and_type_index, true),
            _ => return Err(error(pc, PrepareErrorKind::InvalidMethodReference)),
        };
    let owner = referenced_class_name(class, class_index, pc)?;
    let Some(Constant::NameAndType {
        name_index,
        descriptor_index,
    }) = class.constant_pool.get(name_and_type_index as usize)
    else {
        return Err(error(pc, PrepareErrorKind::InvalidMethodReference));
    };
    let name = class
        .utf8_bytes(*name_index)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidMethodReference))?;
    let descriptor = class
        .utf8_bytes(*descriptor_index)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidMethodReference))?;
    Ok(BundleMethodReference {
        owner,
        name,
        descriptor,
        interface: interface_ref,
    })
}

fn bundle_hierarchy_order(environment: &ClassEnvironment) -> Result<Vec<usize>, PrepareError> {
    let count = environment.users.len();
    let mut remaining_parents = vec![0; count];
    let mut dependents = vec![Vec::new(); count];
    for (index, info) in environment.users.iter().enumerate() {
        for class in info.superclass.iter().chain(&info.interfaces) {
            if let ClassId::User(parent) = *class {
                dependents[usize::from(parent)].push(index);
                remaining_parents[index] += 1;
            }
        }
    }
    let mut order = Vec::with_capacity(count);
    order.extend((0..count).filter(|&index| remaining_parents[index] == 0));
    let mut next = 0;
    while let Some(&index) = order.get(next) {
        for &dependent in &dependents[index] {
            remaining_parents[dependent] -= 1;
            if remaining_parents[dependent] == 0 {
                order.push(dependent);
            }
        }
        next += 1;
    }
    if order.len() != count {
        return Err(error(0, PrepareErrorKind::InvalidClassReference));
    }
    Ok(order)
}

fn bundle_method_shape(
    class: &ClassFile<'_>,
    member: &Member<'_>,
    environment: &ClassEnvironment,
    owner: ClassId,
    is_static: bool,
    constructor: bool,
) -> Result<ReferenceMethodShape, PrepareError> {
    let descriptor = class
        .utf8_bytes(member.descriptor_index)
        .ok_or_else(|| error(0, PrepareErrorKind::InvalidMethodReference))?;
    let (parameters, return_type) = parse_reference_descriptor_in(descriptor, environment)
        .ok_or_else(|| {
            error(
                0,
                if constructor {
                    PrepareErrorKind::InvalidConstructor
                } else {
                    PrepareErrorKind::UnsupportedMethod("descriptor outside bundle subset")
                },
            )
        })?;
    if constructor && return_type != ReturnType::Void {
        return Err(error(0, PrepareErrorKind::InvalidConstructor));
    }
    let code = member
        .code
        .as_ref()
        .ok_or_else(|| error(0, PrepareErrorKind::UnsupportedMethod("missing Code")))?;
    if code.exceptions.len() > MAX_EXCEPTION_HANDLERS {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedExceptionHandler("handler count limit"),
        ));
    }
    let mut catch_classes = Vec::new();
    catch_classes
        .try_reserve_exact(code.exceptions.len())
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    for handler in &code.exceptions {
        if handler.catch_type == 0 {
            catch_classes.push(None);
            continue;
        }
        let name = referenced_class_name(class, handler.catch_type, handler.start_pc as usize)?;
        let catch = environment.id_for_name(name).ok_or_else(|| {
            error(
                handler.start_pc as usize,
                PrepareErrorKind::UnsupportedExceptionHandler(
                    "catch class outside the closed bundle",
                ),
            )
        })?;
        if !class_is_accessible_from(environment, catch, owner) {
            return Err(error(
                handler.start_pc as usize,
                PrepareErrorKind::InvalidClassReference,
            ));
        }
        if catch == ClassId::Object {
            return Err(error(
                handler.start_pc as usize,
                PrepareErrorKind::InvalidExceptionHandler,
            ));
        }
        if !environment.is_throwable(catch) {
            return Err(error(
                handler.start_pc as usize,
                PrepareErrorKind::UnsupportedExceptionHandler(
                    "catch class is not assignable to Throwable",
                ),
            ));
        }
        catch_classes.push(Some(catch));
    }
    let _ = (owner, is_static);
    Ok((parameters, return_type, catch_classes))
}

struct BundleMethodQueue<'a, 'bytes> {
    class_files: &'a [ClassFile<'bytes>],
    environment: &'a mut ClassEnvironment,
    methods: &'a mut Vec<Option<MethodProgram>>,
    queued: &'a mut VecDeque<(ClassId, usize)>,
    method_ids: &'a mut BTreeMap<(ClassId, usize), usize>,
    user_method_count: &'a mut usize,
    fields: &'a mut Vec<FieldProgram>,
    call_sites: &'a mut Vec<CallSiteProgram>,
}

fn enqueue_bundle_method(
    owner: ClassId,
    member_index: usize,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    if let Some(kind) = boxed_integral::Kind::of_class(owner).filter(|_| member_index == 0) {
        return boxed_integral::enqueue(kind, queue, pc);
    }
    if string_buffer::is_class(owner) {
        return string_buffer::enqueue_builtin(owner, member_index, queue, pc);
    }
    if owner == ClassId::Random {
        return random::enqueue_builtin(owner, member_index, queue, pc);
    }
    if owner == ClassId::GameCanvas {
        return game_canvas_binding::enqueue_builtin(owner, member_index, queue, pc);
    }
    if form_binding::is_class(owner)
        || owner == ClassId::Displayable
            && queue
                .environment
                .class(owner)
                .and_then(|class| class.methods.get(member_index))
                .is_some_and(|method| method.name == b"getTitle")
    {
        return form_binding::enqueue_builtin(owner, member_index, queue, pc);
    }
    if ui::is_ui_class(owner) {
        return ui::enqueue_builtin(owner, member_index, queue, pc);
    }
    if owner == ClassId::Command {
        return command::enqueue_builtin(owner, member_index, queue, pc);
    }
    if owner == ClassId::Thread {
        return java_thread::enqueue_builtin(owner, member_index, queue, pc);
    }
    if byte_io::is_class(owner) {
        return byte_io::enqueue_builtin(owner, member_index, queue, pc);
    }
    if byte_input::is_class(owner) {
        return byte_input::enqueue_builtin(owner, member_index, queue, pc);
    }
    if owner == ClassId::Reader {
        return reader::enqueue(member_index, queue, pc);
    }
    if owner == ClassId::DataInputStream {
        return data_input::enqueue(member_index, queue, pc);
    }
    if timer::is_class(owner) {
        return timer::enqueue(owner, member_index, queue, pc);
    }
    if matches!(owner, ClassId::MediaManager | ClassId::PcmPlayer) {
        return media::enqueue(owner, member_index, queue, pc);
    }
    if owner == ClassId::DataOutputStream {
        return data_output::enqueue(member_index, queue, pc);
    }
    if owner == ClassId::PrintStream {
        return print_stream::enqueue(member_index, queue, pc);
    }
    if checked_exception::is_class(owner) || owner == ClassId::Throwable {
        return checked_exception::enqueue(owner, member_index, queue, pc);
    }
    if let Some(id) = queue.method_ids.get(&(owner, member_index)) {
        return Ok(*id);
    }
    if *queue.user_method_count >= queue.environment.bundle_limits().methods {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("reachable method count limit"),
        ));
    }
    let class_index = match owner {
        ClassId::User(index) => usize::from(index),
        _ => return Err(error(pc, PrepareErrorKind::UnresolvedMethod)),
    };
    let member = queue
        .class_files
        .get(class_index)
        .and_then(|class| class.methods.get(member_index))
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    if (member.code.is_none() && member.access_flags & 0x0100 == 0)
        || member.access_flags & 0x0400 != 0
    {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("abstract target has no executable body"),
        ));
    }
    let method_id = queue.methods.len();
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    queue
        .queued
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    queue.methods.push(None);
    queue.queued.push_back((owner, member_index));
    queue.method_ids.insert((owner, member_index), method_id);
    if let Some(declaration) = queue
        .environment
        .class_mut(owner)
        .and_then(|class| class.methods.get_mut(member_index))
    {
        declaration.program_method = Some(method_id);
    } else {
        return Err(error(pc, PrepareErrorKind::UnresolvedMethod));
    }
    *queue.user_method_count += 1;
    Ok(method_id)
}

fn supported_method_arguments(
    class: &ClassFile<'_>,
    member: &Member<'_>,
) -> Result<usize, PrepareError> {
    // JVMS Second Edition Â§4.6: at most one method visibility flag.
    if (member.access_flags & 0x0007).count_ones() > 1 {
        return Err(error(0, PrepareErrorKind::InvalidMethodAccessFlags));
    }
    let arguments = match class.utf8_bytes(member.descriptor_index) {
        Some(signature) if signature == b"()I" => 0,
        Some(signature) if signature == b"(I)I" => 1,
        _ => {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("signature must be ()I or (I)I"),
            ))
        }
    };
    let method_name = class
        .utf8_bytes(member.name_index)
        .ok_or_else(|| error(0, PrepareErrorKind::InvalidMethodReference))?;
    require_ordinary_method_name(method_name, 0)?;
    if member.access_flags & 0x0008 == 0 || member.access_flags & (0x0020 | 0x0100 | 0x0400) != 0 {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("requires static unsynchronized concrete method"),
        ));
    }
    let code = member
        .code
        .as_ref()
        .ok_or_else(|| error(0, PrepareErrorKind::UnsupportedMethod("missing Code")))?;
    if !code.exceptions.is_empty() || !code.attributes.is_empty() {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("handlers and nested attributes unsupported"),
        ));
    }
    Ok(arguments)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObjectId(u64);

impl ObjectId {
    /// Stable machine-local logical ID for explicit trace and fixture output.
    pub fn logical_id(self) -> u64 {
        self.0
    }
}

/// A non-rooting reference that is valid only for the VM timeline that
/// produced it. Its logical ID remains stable for guest state and trace output.
/// Raw guest IDs cannot be supplied where this handle is required.
/// Successful restores and forks start a new scope; failed restores preserve
/// handles from the existing scope.
///
/// ```compile_fail
/// use kilox::{execution::ObjectId, session::HeadlessSession};
///
/// fn activate_raw_id(session: &mut HeadlessSession<'_>, id: ObjectId) {
///     let _ = session.activate_callback(0, id, b"tick", None);
/// }
/// ```
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct HostObjectHandle {
    object_id: ObjectId,
    scope: u64,
}

impl std::fmt::Debug for HostObjectHandle {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_tuple("HostObjectHandle")
            .field(&self.object_id.logical_id())
            .finish()
    }
}

impl HostObjectHandle {
    /// Stable guest logical ID for logs and trace output.
    pub fn logical_id(self) -> u64 {
        self.object_id.logical_id()
    }

    fn new(object_id: ObjectId, scope: u64) -> Self {
        Self { object_id, scope }
    }
}

/// Inspection value owned by one `IntMachine`; object IDs are meaningful only
/// in the machine that produced them. References cannot be injected into it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Value {
    Int(i32),
    /// Signed Java `long`; one logical value occupying two operand-stack or
    /// local words in the bounded typed reference engine.
    Long(i64),
    /// IEEE 754 binary32 bits, occupying one guest stack word or local.
    Float(u32),
    /// IEEE 754 binary64 bits, occupying two guest words.
    Double(u64),
    Null,
    Object(ObjectId),
    UninitializedObject(ObjectId),
}

impl Value {
    fn is_wide(self) -> bool {
        matches!(self, Self::Long(_) | Self::Double(_))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntFrame {
    method: usize,
    position: usize,
    call_site_pc: Option<usize>,
    invocation_receiver: Option<ObjectId>,
    constructor_super_initialized: bool,
    stack: Vec<Value>,
    locals: Vec<Option<Value>>,
}

impl IntFrame {
    fn new(
        method: usize,
        program: &MethodProgram,
        receiver: Option<Value>,
        arguments: &[Value],
        call_site_pc: Option<usize>,
    ) -> Self {
        let invocation_receiver = receiver.map(|receiver| match receiver {
            Value::Object(id) | Value::UninitializedObject(id) => id,
            Value::Int(_) | Value::Long(_) | Value::Float(_) | Value::Double(_) | Value::Null => {
                unreachable!("validated instance receiver")
            }
        });
        let constructor_super_initialized = program.constructor && program.owner == ClassId::Object;
        let mut locals = vec![None; program.max_locals];
        let mut next = 0;
        if let Some(receiver) = receiver {
            locals[0] = Some(receiver);
            next = 1;
        }
        for (parameter, value) in program.parameters.iter().zip(arguments.iter().copied()) {
            locals[next] = Some(value);
            if parameter.local_slots() == 2 {
                locals[next + 1] = None;
            }
            next += parameter.local_slots();
        }
        Self {
            method,
            position: 0,
            call_site_pc,
            invocation_receiver,
            constructor_super_initialized,
            stack: Vec::new(),
            locals,
        }
    }

    pub fn method_id(&self) -> usize {
        self.method
    }

    pub fn invocation_receiver(&self) -> Option<ObjectId> {
        self.invocation_receiver
    }

    /// Immutable receiver identity for this instance activation, even if guest
    /// code overwrites local slot zero after entry.
    pub fn operand_stack(&self) -> &[Value] {
        &self.stack
    }
    pub fn locals(&self) -> &[Option<Value>] {
        &self.locals
    }
}

fn invalidate_runtime_local_word(locals: &mut [Option<Value>], index: usize) {
    if index > 0 && locals[index - 1].is_some_and(Value::is_wide) {
        locals[index - 1] = None;
    }
    if locals[index].is_some_and(Value::is_wide) && index + 1 < locals.len() {
        locals[index + 1] = None;
    }
    locals[index] = None;
}

fn store_runtime_local(locals: &mut [Option<Value>], index: usize, value: Value, width: usize) {
    invalidate_runtime_local_word(locals, index);
    if width == 2 {
        invalidate_runtime_local_word(locals, index + 1);
        locals[index] = Some(value);
        locals[index + 1] = None;
    } else {
        locals[index] = Some(value);
    }
}

fn default_value(value_type: ValueType) -> Value {
    match value_type {
        ValueType::Int => Value::Int(0),
        ValueType::Long => Value::Long(0),
        ValueType::Float => Value::Float(0),
        ValueType::Double => Value::Double(0),
        ValueType::Reference(_) => Value::Null,
    }
}

fn runtime_value_assignable(
    value: Value,
    target: ValueType,
    environment: &ClassEnvironment,
    objects: &[ObjectRecord],
) -> bool {
    match (value, target) {
        (Value::Int(_), ValueType::Int)
        | (Value::Long(_), ValueType::Long)
        | (Value::Float(_), ValueType::Float)
        | (Value::Double(_), ValueType::Double) => true,
        (Value::Null, ValueType::Reference(_)) => true,
        (Value::Object(id), ValueType::Reference(expected)) => heap_object(objects, id)
            .is_some_and(|object| environment.is_assignable(object.class, expected)),
        _ => false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutionError {
    CallDepthExceeded,
    ObjectLimitExceeded,
    ObjectIdExhausted,
    InvalidHeapState,
    ArrayLimitExceeded,
    StringLimitExceeded,
    AllocationFailed,
    ImageLimitExceeded,
    GraphicsStateLimitExceeded,
    InvalidConstructorState,
    MonitorReentryLimitExceeded,
    MonitorQueueLimitExceeded,
    InvalidMonitorState,
    UnsupportedMonitorTermination,
    SchedulerContextRequired,
    SchedulerContextLimit,
    SchedulerContextIdExhausted,
    UnsupportedClassOperation,
    SessionServiceUnavailable,
    SessionServiceRejected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MachineOutcome {
    Running,
    AwaitingHost,
    Returned(i32),
    Failed(ExecutionError),
    Uncaught(ObjectId),
    HostTerminated(HostTerminalOutcome),
}

/// A Throwable creation-time frame. `method_id` indexes the immutable method
/// table owned by the same prepared program; `pc` is a guest bytecode PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThrowableTraceFrame {
    method_id: usize,
    pc: usize,
}

impl ThrowableTraceFrame {
    pub fn method_id(&self) -> usize {
        self.method_id
    }

    pub fn pc(&self) -> usize {
        self.pc
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ObjectRecord {
    id: ObjectId,
    class: ClassId,
    // No constructor remains active, and initialized guest references are usable.
    construction_complete: bool,
    throwable_trace: Option<Box<[ThrowableTraceFrame]>>,
    body: ObjectBody,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum GraphicsTarget {
    Image(ObjectId),
    Screen { canvas: ObjectId, lease: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ObjectBody {
    Instance(Vec<Value>),
    PackageInput(package_input::State),
    IntArray(Box<[i32]>),
    ByteArray(Box<[i8]>),
    BooleanArray(Box<[bool]>),
    CharArray(Box<[u16]>),
    ShortArray(Box<[i16]>),
    LongArray(Box<[i64]>),
    FloatArray(Box<[u32]>),
    DoubleArray(Box<[u64]>),
    // Zero is the reserved null ObjectId; all live guest identities are nonzero.
    ReferenceArray(Box<[ObjectId]>),
    String {
        value: JavaString,
        interned: bool,
    },
    StringBuffer(string_buffer::State),
    Image(RasterImage),
    Display {
        midlet: ObjectId,
    },
    Form(form::FormState),
    StringItem(form::ItemState),
    TextField(form::TextFieldState),
    ChoiceGroup(choice::ChoiceGroupState),
    List(list::State),
    Player(media::Player),
    Alert(alert::AlertState),
    RecordStore {
        name: String,
        opens: u32,
    },
    Graphics {
        target: GraphicsTarget,
        state: GraphicsState,
        font: Option<ObjectId>,
    },
    Font(font::FontSpec),
}

fn distinct_objects_mut(
    objects: &mut [ObjectRecord],
    first: usize,
    second: usize,
) -> (&mut ObjectRecord, &mut ObjectRecord) {
    assert_ne!(first, second, "distinct validated heap object kinds");
    if first < second {
        let (before, after) = objects.split_at_mut(second);
        (&mut before[first], &mut after[0])
    } else {
        let (before, after) = objects.split_at_mut(first);
        (&mut after[0], &mut before[second])
    }
}

// Records stay in identity order even when their storage positions change.
fn object_index(objects: &[ObjectRecord], id: ObjectId) -> Option<usize> {
    if id.0 == 0 {
        return None;
    }
    objects
        .binary_search_by_key(&id.0, |object| object.id.0)
        .ok()
}

fn heap_object(objects: &[ObjectRecord], id: ObjectId) -> Option<&ObjectRecord> {
    objects.get(object_index(objects, id)?)
}

fn heap_object_mut(objects: &mut [ObjectRecord], id: ObjectId) -> Option<&mut ObjectRecord> {
    let index = object_index(objects, id)?;
    objects.get_mut(index)
}

impl ObjectRecord {
    fn instance_fields(&self) -> Option<&[Value]> {
        match &self.body {
            ObjectBody::Instance(fields) => Some(fields),
            ObjectBody::Form(form) => Some(&form.fields),
            ObjectBody::List(list) => Some(&list.fields),
            ObjectBody::Alert(alert) => Some(&alert.fields),
            ObjectBody::StringItem(item)
            | ObjectBody::TextField(form::TextFieldState { item, .. })
            | ObjectBody::ChoiceGroup(choice::ChoiceGroupState { item, .. }) => Some(&item.fields),
            _ => None,
        }
    }

    fn instance_fields_mut(&mut self) -> Option<&mut [Value]> {
        match &mut self.body {
            ObjectBody::Instance(fields) => Some(fields),
            ObjectBody::Form(form) => Some(&mut form.fields),
            ObjectBody::List(list) => Some(&mut list.fields),
            ObjectBody::Alert(alert) => Some(&mut alert.fields),
            ObjectBody::StringItem(item)
            | ObjectBody::TextField(form::TextFieldState { item, .. })
            | ObjectBody::ChoiceGroup(choice::ChoiceGroupState { item, .. }) => {
                Some(&mut item.fields)
            }
            _ => None,
        }
    }

    fn array_bytes(&self) -> Option<usize> {
        match &self.body {
            ObjectBody::Instance(_)
            | ObjectBody::PackageInput(_)
            | ObjectBody::String { .. }
            | ObjectBody::StringBuffer(_)
            | ObjectBody::Image(_)
            | ObjectBody::Graphics { .. }
            | ObjectBody::Font(_)
            | ObjectBody::Display { .. }
            | ObjectBody::Form(_)
            | ObjectBody::List(_)
            | ObjectBody::Player(_)
            | ObjectBody::StringItem(_)
            | ObjectBody::TextField(_)
            | ObjectBody::ChoiceGroup(_)
            | ObjectBody::Alert(_)
            | ObjectBody::RecordStore { .. } => Some(0),
            ObjectBody::IntArray(values) => values.len().checked_mul(4),
            ObjectBody::ByteArray(values) => Some(values.len()),
            ObjectBody::BooleanArray(values) => Some(values.len()),
            ObjectBody::CharArray(values) => values.len().checked_mul(2),
            ObjectBody::ShortArray(values) => values.len().checked_mul(2),
            ObjectBody::LongArray(values) => values.len().checked_mul(8),
            ObjectBody::FloatArray(values) => values.len().checked_mul(4),
            ObjectBody::DoubleArray(values) => values.len().checked_mul(8),
            ObjectBody::ReferenceArray(values) => values.len().checked_mul(8),
        }
    }

    fn array_len(&self) -> Option<usize> {
        match &self.body {
            ObjectBody::Instance(_)
            | ObjectBody::PackageInput(_)
            | ObjectBody::String { .. }
            | ObjectBody::StringBuffer(_)
            | ObjectBody::Image(_)
            | ObjectBody::Graphics { .. }
            | ObjectBody::Font(_)
            | ObjectBody::Display { .. }
            | ObjectBody::Form(_)
            | ObjectBody::List(_)
            | ObjectBody::Player(_)
            | ObjectBody::StringItem(_)
            | ObjectBody::TextField(_)
            | ObjectBody::ChoiceGroup(_)
            | ObjectBody::Alert(_)
            | ObjectBody::RecordStore { .. } => None,
            ObjectBody::IntArray(values) => Some(values.len()),
            ObjectBody::ByteArray(values) => Some(values.len()),
            ObjectBody::BooleanArray(values) => Some(values.len()),
            ObjectBody::CharArray(values) => Some(values.len()),
            ObjectBody::ShortArray(values) => Some(values.len()),
            ObjectBody::LongArray(values) => Some(values.len()),
            ObjectBody::FloatArray(values) => Some(values.len()),
            ObjectBody::DoubleArray(values) => Some(values.len()),
            ObjectBody::ReferenceArray(values) => Some(values.len()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct MonitorRecord {
    owner_thread: Option<u64>,
    reentry_count: u32,
    entry_queue: VecDeque<u64>,
}

struct SchedulerInstructionContext<'a, 'services> {
    thread_id: u64,
    guest_thread: Option<ObjectId>,
    contexts: &'a [SchedulerContext],
    owns_monitor: bool,
    monitors: &'a mut [Option<MonitorRecord>],
    next_timer_sequence: &'a mut u64,
    session_services: Option<&'services mut dyn SessionServiceHandler>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PendingHostCall {
    operation: HostOperation,
    argument: i32,
    sequence: u64,
    caller_method: usize,
    call_site_pc: usize,
    continuation_pc: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HostBindingState {
    Unbound,
    Bound {
        owner: HostIdentity,
        activation: HostIdentity,
    },
    Retired,
}

impl HostBindingState {
    fn request(self, pending: PendingHostCall) -> Option<HostRequest> {
        let Self::Bound { owner, activation } = self else {
            return None;
        };
        Some(HostRequest {
            token: HostToken {
                owner,
                activation,
                sequence: pending.sequence,
            },
            operation: pending.operation,
            argument: pending.argument,
        })
    }

    fn for_restore(
        self,
        has_pending: bool,
        provider: Option<&mut dyn HostIdentityProvider>,
    ) -> Result<Self, CheckpointError> {
        match self {
            Self::Bound {
                owner,
                activation: old,
            } => {
                let provider = provider.ok_or(CheckpointError::IdentityReservationRequired)?;
                let activation = provider
                    .reserve_activation(owner)
                    .map_err(|_| CheckpointError::IdentityUnavailable)?;
                if activation == old {
                    return Err(CheckpointError::IdentityCollision);
                }
                Ok(Self::Bound { owner, activation })
            }
            Self::Unbound if has_pending => {
                let provider = provider.ok_or(CheckpointError::IdentityReservationRequired)?;
                let owner = provider
                    .reserve_owner()
                    .map_err(|_| CheckpointError::IdentityUnavailable)?;
                let activation = provider
                    .reserve_activation(owner)
                    .map_err(|_| CheckpointError::IdentityUnavailable)?;
                Ok(Self::Bound { owner, activation })
            }
            Self::Unbound => Ok(Self::Unbound),
            Self::Retired => Err(CheckpointError::TargetRetired),
        }
    }
}

/// A bounded guest machine and its current host-callback authority.
///
/// This type intentionally does not implement [`Clone`]. An explicit detached
/// logical fork is available through [`IntMachine::fork_detached`].
///
/// ```compile_fail
/// use kilox::execution::IntMachine;
///
/// fn requires_clone<T: Clone>() {}
/// requires_clone::<IntMachine>();
/// ```
#[derive(Debug)]
pub struct IntMachine {
    program: IntProgram,
    frames: Vec<IntFrame>,
    objects: Vec<ObjectRecord>,
    object_record_limit: usize,
    next_object_id: u64,
    // Lower bound on the ID of any incomplete construction. IDs only become
    // incomplete when allocated, and compaction preserves their order.
    incomplete_scan_from: u64,
    static_fields: Vec<Value>,
    class_initialization: class_init::States,
    outcome: MachineOutcome,
    pending_host_call: Option<PendingHostCall>,
    next_request_sequence: u64,
    host_binding: HostBindingState,
    ui: Option<ui::UiState>,
    host_object_scope: u64,
}

impl PartialEq for IntMachine {
    fn eq(&self, other: &Self) -> bool {
        self.program == other.program
            && self.frames == other.frames
            && self.objects == other.objects
            && self.object_record_limit == other.object_record_limit
            && self.next_object_id == other.next_object_id
            && self.static_fields == other.static_fields
            && self.class_initialization == other.class_initialization
            && self.outcome == other.outcome
            && self.pending_host_call == other.pending_host_call
            && self.next_request_sequence == other.next_request_sequence
            && self.host_binding == other.host_binding
            && self.ui == other.ui
    }
}

impl Eq for IntMachine {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Completed a collection safepoint without executing or advancing an instruction.
    GarbageCollected {
        objects: usize,
    },
    Advanced {
        next_pc: usize,
    },
    /// Internal scheduler result: monitorenter remains at its original PC.
    MonitorBlocked(ObjectId),
    ClassInitializationBlocked(u16),
    TimerBlocked {
        deadline: u64,
        sequence: u64,
    },
    HostRequested(HostRequest),
    AwaitingHost,
    HostPrecondition(HostPreconditionFailure),
    HostTerminated(HostTerminalOutcome),
    AlreadyHostTerminated(HostTerminalOutcome),
    Returned(i32),
    AlreadyReturned(i32),
    Failed(ExecutionError),
    AlreadyFailed(ExecutionError),
    Uncaught(ObjectId),
    AlreadyUncaught(ObjectId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchedulerTerminalOutcome {
    Returned(i32),
    ReturnedVoid,
    Uncaught(ObjectId),
    HostTerminated(HostTerminalOutcome),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchedulerThreadState {
    Ready,
    Running,
    /// Waiting in this object's entry queue; the context will retry monitorenter.
    BlockedOnMonitor(ObjectId),
    WaitingForClassInitialization(u16),
    WaitingForTimer {
        deadline: u64,
    },
    WaitingForHost,
    Terminated(SchedulerTerminalOutcome),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchedulerFailure {
    pub thread_id: u64,
    pub method_id: usize,
    pub pc: usize,
    pub reason: ExecutionError,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchedulerHostPrecondition {
    pub thread_id: u64,
    pub method_id: usize,
    pub pc: usize,
    pub reason: HostPreconditionFailure,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchedulerStep {
    /// Global collection leaves guest PCs, virtual time and the selected quantum unchanged.
    GarbageCollected {
        objects: usize,
    },
    Advanced {
        thread_id: u64,
        method_id: usize,
        pc: usize,
    },
    Returned {
        thread_id: u64,
        method_id: usize,
        pc: usize,
        value: i32,
    },
    ReturnedVoid {
        thread_id: u64,
        method_id: usize,
        pc: usize,
    },
    Uncaught {
        thread_id: u64,
        method_id: usize,
        pc: usize,
        object: HostObjectHandle,
    },
    /// Contended monitorenter blocked this context without consuming its operand or PC.
    MonitorBlocked {
        thread_id: u64,
        method_id: usize,
        pc: usize,
        object: ObjectId,
    },
    ClassInitializationBlocked {
        thread_id: u64,
        method_id: usize,
        pc: usize,
        class_index: u16,
    },
    TimerBlocked {
        thread_id: u64,
        method_id: usize,
        pc: usize,
        deadline: u64,
    },
    HostRequested {
        thread_id: u64,
        request: HostRequest,
    },
    HostPrecondition(SchedulerHostPrecondition),
    Paused,
    ExecutionFailed(SchedulerFailure),
    AlreadyFailed(SchedulerFailure),
    /// No context is runnable; live contexts are blocked on monitors, timers or host requests.
    Quiescent,
    Complete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchedulerRunStop {
    BudgetExhausted,
    /// No context is runnable; live contexts are blocked on monitors, timers or host requests.
    Quiescent,
    Complete,
    ExecutionFailed(SchedulerFailure),
    HostPrecondition(SchedulerHostPrecondition),
    Paused,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchedulerActivationError {
    InvalidRoot,
    InvalidReceiver,
    UnpreparedCallback,
    InvalidArgument,
    RootStillActive,
    ExecutionFailed,
    FrameLimit,
    IdExhausted,
    AllocationFailed,
    Paused,
    ContextLimit,
    InvalidContext,
    ContextStillActive,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SchedulerContext {
    id: u64,
    root_method: usize,
    guest_thread: Option<ObjectId>,
    frames: Vec<IntFrame>,
    blocked: Option<SchedulerBlock>,
    terminal: Option<SchedulerTerminalOutcome>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SchedulerBlock {
    Monitor(ObjectId),
    ClassInitialization(u16),
    Timer { deadline: u64, sequence: u64 },
    Host(PendingHostCall),
}

/// Deterministic equal-priority scheduler for a single shared program and heap.
#[derive(Debug, PartialEq, Eq)]
pub struct SchedulerMachine {
    engine: IntMachine,
    contexts: Vec<SchedulerContext>,
    monitors: Vec<Option<MonitorRecord>>,
    ready: VecDeque<u64>,
    selected: Option<u64>,
    remaining_quantum: u8,
    next_thread_id: u64,
    next_timer_sequence: u64,
    ui_foreground_override: Option<bool>,
    failure: Option<SchedulerFailure>,
}

impl IntMachine {
    /// Create a logical fork without copying bound callback authority.
    ///
    /// A bound source produces an unbound fork while remaining bound itself.
    /// Unbound and retired binding states are preserved. A pending pure request
    /// can be reissued after the fork receives fresh host identities; a pending
    /// unsupported resource request remains unavailable. Equality includes the
    /// binding state, so a bound machine and its detached fork are unequal.
    ///
    /// This is an explicit operation rather than [`Clone`]: Rust documents that
    /// for a type implementing both `Clone` and `Eq`, `x.clone() == x` is
    /// required. Dropping callback authority would violate that law
    /// ([Rust `Clone` and `PartialEq`/`Eq`](https://doc.rust-lang.org/std/clone/trait.Clone.html#clone-and-partialeqeq)).
    pub fn fork_detached(&self) -> Self {
        Self {
            ui: self.ui.clone(),
            program: self.program.clone(),
            frames: self.frames.clone(),
            objects: self.objects.clone(),
            object_record_limit: self.object_record_limit,
            next_object_id: self.next_object_id,
            incomplete_scan_from: self.incomplete_scan_from,
            static_fields: self.static_fields.clone(),
            class_initialization: self.class_initialization.clone(),
            outcome: self.outcome,
            pending_host_call: self.pending_host_call,
            next_request_sequence: self.next_request_sequence,
            host_binding: if matches!(self.host_binding, HostBindingState::Bound { .. }) {
                HostBindingState::Unbound
            } else {
                self.host_binding
            },
            host_object_scope: next_host_object_scope(),
        }
    }

    fn available_object_id(&self) -> Result<ObjectId, ExecutionError> {
        self.next_object_id
            .checked_add(1)
            .ok_or(ExecutionError::ObjectIdExhausted)?;
        Ok(ObjectId(self.next_object_id))
    }

    fn consume_object_id(&mut self, id: ObjectId) {
        debug_assert_eq!(self.next_object_id, id.0);
        self.next_object_id = id.0.checked_add(1).expect("reserved object identity");
    }

    fn needs_explicit_heap_ids(&self) -> bool {
        self.next_object_id != self.objects.len() as u64 + 1
            || self
                .objects
                .iter()
                .enumerate()
                .any(|(index, object)| object.id.0 != index as u64 + 1)
    }

    fn host_handle(&self, id: ObjectId) -> HostObjectHandle {
        HostObjectHandle::new(id, self.host_object_scope)
    }

    fn resolve_host_handle(&self, handle: HostObjectHandle) -> Option<ObjectId> {
        (handle.scope == self.host_object_scope).then_some(handle.object_id)
    }

    pub fn new(program: IntProgram) -> Self {
        assert_eq!(
            program.entries.len(),
            1,
            "use SchedulerMachine for a multi-root program"
        );
        assert!(
            program.methods[program.entry].parameters.is_empty(),
            "use with_int_arg for (I)I"
        );
        Self::create(program, &[])
    }

    pub fn with_int_arg(program: IntProgram, value: i32) -> Self {
        assert_eq!(
            program.entries.len(),
            1,
            "use SchedulerMachine for a multi-root program"
        );
        assert_eq!(
            program.methods[program.entry].parameters,
            [ValueType::Int],
            "use new for ()I"
        );
        Self::create(program, &[Value::Int(value)])
    }

    fn step_lcdui(
        &mut self,
        current: usize,
        call: LcduiCall,
        pc: usize,
        owns_monitor: bool,
        context_id: Option<u64>,
    ) -> Step {
        let count = call.parameters().len() + usize::from(!call.is_static());
        let start = self.frames[current].stack.len() - count;
        let mut arguments = [Value::Null; MAX_ARGUMENT_SLOTS];
        arguments[..count].copy_from_slice(&self.frames[current].stack[start..]);
        let result = match self.call_lcdui(call, &arguments[..count], context_id) {
            Ok(result) => result,
            Err(LcduiFault::Guest(exception)) => {
                return self.throw_implicit_exception(exception, pc, owns_monitor)
            }
            Err(LcduiFault::Host(reason)) => {
                self.outcome = MachineOutcome::Failed(reason);
                return Step::Failed(reason);
            }
        };
        let frame = &mut self.frames[current];
        frame.stack.truncate(start);
        if let Some(result) = result {
            frame.stack.push(result);
        }
        frame.position += 1;
        Step::Advanced { next_pc: self.pc() }
    }

    fn step_command(
        &mut self,
        current: usize,
        call: CommandCall,
        pc: usize,
        owns_monitor: bool,
    ) -> Step {
        let count = 1;
        let start = self.frames[current].stack.len() - count;
        let arguments = [self.frames[current].stack[start]];
        match self.call_command(call, &arguments) {
            Ok(Some(value)) => {
                let frame = &mut self.frames[current];
                frame.stack.truncate(start);
                frame.stack.push(value);
                frame.position += 1;
                Step::Advanced { next_pc: self.pc() }
            }
            Ok(None) => {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                Step::Failed(ExecutionError::UnsupportedClassOperation)
            }
            Err(command::CommandFault::Guest(class)) => {
                self.throw_implicit_exception(class, pc, owns_monitor)
            }
            Err(command::CommandFault::Host(reason)) => {
                self.outcome = MachineOutcome::Failed(reason);
                Step::Failed(reason)
            }
        }
    }

    fn create(program: IntProgram, arguments: &[Value]) -> Self {
        let frame = IntFrame::new(
            program.entry,
            &program.methods[program.entry],
            None,
            arguments,
            None,
        );
        let mut machine = Self::without_frames(program);
        machine.frames.push(frame);
        if let Err(reason) = print_stream::install_standard(&mut machine) {
            machine.outcome = MachineOutcome::Failed(reason);
        }
        machine
    }

    fn without_frames(program: IntProgram) -> Self {
        Self::without_frames_with_object_record_limit(program, DEFAULT_HEAP_OBJECT_RECORDS)
    }

    fn without_frames_with_object_record_limit(
        program: IntProgram,
        object_record_limit: usize,
    ) -> Self {
        let class_initialization = class_init::initial_states(&program);
        let static_fields = program
            .fields
            .iter()
            .filter(|field| field.is_static)
            .map(|field| {
                if class_initialization.contains_key(&field.owner) {
                    default_value(field.value_type)
                } else {
                    field.initial_value()
                }
            })
            .collect();
        Self {
            program,
            frames: Vec::new(),
            objects: Vec::new(),
            object_record_limit,
            next_object_id: 1,
            incomplete_scan_from: 1,
            ui: None,
            static_fields,
            class_initialization,
            outcome: MachineOutcome::Running,
            pending_host_call: None,
            next_request_sequence: 1,
            host_binding: HostBindingState::Unbound,
            host_object_scope: next_host_object_scope(),
        }
    }

    fn copy_array(
        &mut self,
        source: Value,
        source_offset: i32,
        destination: Value,
        destination_offset: i32,
        length: i32,
    ) -> Result<(), ClassId> {
        if source == Value::Null || destination == Value::Null {
            return Err(ClassId::NullPointerException);
        }
        let (Value::Object(source), Value::Object(destination)) = (source, destination) else {
            unreachable!("verified arraycopy references")
        };
        let source_index = object_index(&self.objects, source).expect("live array");
        let destination_index = object_index(&self.objects, destination).expect("live array");
        let source_object = &self.objects[source_index];
        let destination_object = &self.objects[destination_index];
        let environment = &self.program.class_environment;
        let reference_components = environment
            .reference_component(source_object.class)
            .zip(environment.reference_component(destination_object.class));
        if !is_array_class(source_object.class)
            || (source_object.class != destination_object.class && reference_components.is_none())
        {
            return Err(ClassId::ArrayStoreException);
        }
        let source_len = source_object.array_len().expect("validated array body");
        let destination_len = destination_object
            .array_len()
            .expect("validated array body");
        if source_offset < 0 || destination_offset < 0 || length < 0 {
            return Err(ClassId::IndexOutOfBoundsException);
        }
        let source_offset = source_offset as usize;
        let destination_offset = destination_offset as usize;
        let length = length as usize;
        let source_end = source_offset
            .checked_add(length)
            .filter(|end| *end <= source_len)
            .ok_or(ClassId::IndexOutOfBoundsException)?;
        let destination_end = destination_offset
            .checked_add(length)
            .filter(|end| *end <= destination_len)
            .ok_or(ClassId::IndexOutOfBoundsException)?;
        if source == destination {
            match &mut self.objects[source_index].body {
                ObjectBody::IntArray(values) => {
                    values.copy_within(source_offset..source_end, destination_offset)
                }
                ObjectBody::ByteArray(values) => {
                    values.copy_within(source_offset..source_end, destination_offset)
                }
                ObjectBody::BooleanArray(values) => {
                    values.copy_within(source_offset..source_end, destination_offset)
                }
                ObjectBody::CharArray(values) => {
                    values.copy_within(source_offset..source_end, destination_offset)
                }
                ObjectBody::ShortArray(values) => {
                    values.copy_within(source_offset..source_end, destination_offset)
                }
                ObjectBody::LongArray(values) => {
                    values.copy_within(source_offset..source_end, destination_offset)
                }
                ObjectBody::FloatArray(values) => {
                    values.copy_within(source_offset..source_end, destination_offset)
                }
                ObjectBody::DoubleArray(values) => {
                    values.copy_within(source_offset..source_end, destination_offset)
                }
                ObjectBody::ReferenceArray(values) => {
                    values.copy_within(source_offset..source_end, destination_offset)
                }
                _ => unreachable!("validated arraycopy kind"),
            }
        } else {
            let prefix = if let Some((_, destination_component)) = reference_components
                .filter(|(source, destination)| !environment.is_assignable(*source, *destination))
            {
                let ObjectBody::ReferenceArray(from) = &source_object.body else {
                    unreachable!("validated reference array");
                };
                from[source_offset..source_end]
                    .iter()
                    .position(|id| {
                        id.0 != 0
                            && !runtime_value_assignable(
                                Value::Object(*id),
                                ValueType::Reference(destination_component),
                                environment,
                                &self.objects,
                            )
                    })
                    .unwrap_or(length)
            } else {
                length
            };
            let (source, destination) =
                distinct_objects_mut(&mut self.objects, source_index, destination_index);
            match (&source.body, &mut destination.body) {
                (ObjectBody::IntArray(from), ObjectBody::IntArray(to)) => to
                    [destination_offset..destination_end]
                    .copy_from_slice(&from[source_offset..source_end]),
                (ObjectBody::ByteArray(from), ObjectBody::ByteArray(to)) => to
                    [destination_offset..destination_end]
                    .copy_from_slice(&from[source_offset..source_end]),
                (ObjectBody::BooleanArray(from), ObjectBody::BooleanArray(to)) => to
                    [destination_offset..destination_end]
                    .copy_from_slice(&from[source_offset..source_end]),
                (ObjectBody::CharArray(from), ObjectBody::CharArray(to)) => to
                    [destination_offset..destination_end]
                    .copy_from_slice(&from[source_offset..source_end]),
                (ObjectBody::ShortArray(from), ObjectBody::ShortArray(to)) => to
                    [destination_offset..destination_end]
                    .copy_from_slice(&from[source_offset..source_end]),
                (ObjectBody::LongArray(from), ObjectBody::LongArray(to)) => to
                    [destination_offset..destination_end]
                    .copy_from_slice(&from[source_offset..source_end]),
                (ObjectBody::FloatArray(from), ObjectBody::FloatArray(to)) => to
                    [destination_offset..destination_end]
                    .copy_from_slice(&from[source_offset..source_end]),
                (ObjectBody::DoubleArray(from), ObjectBody::DoubleArray(to)) => to
                    [destination_offset..destination_end]
                    .copy_from_slice(&from[source_offset..source_end]),
                (ObjectBody::ReferenceArray(from), ObjectBody::ReferenceArray(to)) => to
                    [destination_offset..destination_offset + prefix]
                    .copy_from_slice(&from[source_offset..source_offset + prefix]),
                _ => unreachable!("validated matching arraycopy kinds"),
            }
            if prefix != length {
                return Err(ClassId::ArrayStoreException);
            }
        }
        Ok(())
    }

    fn array_allocation_budget(
        &mut self,
        kind: ArrayKind,
        length: usize,
    ) -> Result<(), ExecutionError> {
        let bytes = length
            .checked_mul(kind.element_bytes())
            .ok_or(ExecutionError::ArrayLimitExceeded)?;
        let used = self
            .objects
            .iter()
            .try_fold(0usize, |sum, object| sum.checked_add(object.array_bytes()?))
            .ok_or(ExecutionError::ArrayLimitExceeded)?;
        if length > kind.element_limit(self.object_record_limit)
            || used
                .checked_add(bytes)
                .is_none_or(|total| total > MAX_ARRAY_PAYLOAD_BYTES)
        {
            return Err(ExecutionError::ArrayLimitExceeded);
        }
        if self.objects.len() >= self.object_record_limit {
            return Err(ExecutionError::ObjectLimitExceeded);
        }
        self.objects
            .try_reserve(1)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        self.available_object_id()?;
        Ok(())
    }

    fn install_byte_array(&mut self, values: Vec<i8>) -> Result<ObjectId, ExecutionError> {
        self.array_allocation_budget(ArrayKind::Byte, values.len())?;
        let id = self.available_object_id()?;
        self.objects.push(ObjectRecord {
            id,
            class: ClassId::ByteArray,
            construction_complete: true,
            throwable_trace: None,
            body: ObjectBody::ByteArray(values.into_boxed_slice()),
        });
        self.consume_object_id(id);
        Ok(id)
    }

    fn allocate_array(
        &mut self,
        class: ClassId,
        length: usize,
    ) -> Result<ObjectId, ExecutionError> {
        let kind = ArrayKind::of_class(class).expect("verified array allocation");
        self.array_allocation_budget(kind, length)?;
        let body = multi_array::zeroed_body(kind, length)?;
        let id = self.available_object_id()?;
        self.objects.push(ObjectRecord {
            id,
            class,
            construction_complete: true,
            throwable_trace: None,
            body,
        });
        self.consume_object_id(id);
        Ok(id)
    }

    /// Borrows the complete Java int array owned by this machine.
    pub fn int_array(&self, id: ObjectId) -> Option<&[i32]> {
        match &heap_object(&self.objects, id)?.body {
            ObjectBody::IntArray(values) => Some(values),
            _ => None,
        }
    }

    /// Borrows signed Java bytes; callers may interpret each element's raw eight bits.
    pub fn byte_array(&self, id: ObjectId) -> Option<&[i8]> {
        match &heap_object(&self.objects, id)?.body {
            ObjectBody::ByteArray(values) => Some(values),
            _ => None,
        }
    }

    pub fn char_array(&self, id: ObjectId) -> Option<&[u16]> {
        match &heap_object(&self.objects, id)?.body {
            ObjectBody::CharArray(values) => Some(values),
            _ => None,
        }
    }

    fn allocate_object(&mut self, class: ClassId) -> Result<ObjectId, ExecutionError> {
        if self.objects.len() >= self.object_record_limit {
            return Err(ExecutionError::ObjectLimitExceeded);
        }
        let info = self
            .program
            .class_environment
            .class(class)
            .ok_or(ExecutionError::UnsupportedClassOperation)?;
        let mut fields = Vec::with_capacity(info.instance_layout.len());
        for field_id in &info.instance_layout {
            let field = self
                .program
                .fields
                .get(*field_id)
                .ok_or(ExecutionError::UnsupportedClassOperation)?;
            fields.push(default_value(field.value_type));
        }
        let id = self.available_object_id()?;
        let body =
            match form::storage_class(&self.program.class_environment, class).unwrap_or(class) {
                ClassId::String => ObjectBody::String {
                    value: JavaString::empty(),
                    interned: false,
                },
                ClassId::StringBuffer => {
                    ObjectBody::StringBuffer(string_buffer::State::uninitialized())
                }
                ClassId::List => ObjectBody::List(list::State {
                    fields,
                    ..Default::default()
                }),
                ClassId::Form => ObjectBody::Form(form::FormState {
                    fields,
                    ..Default::default()
                }),
                ClassId::StringItem => ObjectBody::StringItem(form::ItemState {
                    fields,
                    ..Default::default()
                }),
                ClassId::TextField => ObjectBody::TextField(form::TextFieldState {
                    item: form::ItemState {
                        fields,
                        ..Default::default()
                    },
                    ..Default::default()
                }),
                ClassId::ChoiceGroup => ObjectBody::ChoiceGroup(choice::ChoiceGroupState {
                    item: form::ItemState {
                        fields,
                        ..Default::default()
                    },
                    ..Default::default()
                }),
                ClassId::Alert => ObjectBody::Alert(alert::AlertState {
                    fields,
                    ..Default::default()
                }),
                _ => ObjectBody::Instance(fields),
            };
        self.objects.push(ObjectRecord {
            id,
            class,
            construction_complete: false,
            throwable_trace: None,
            body,
        });
        self.consume_object_id(id);
        Ok(id)
    }

    pub fn frames(&self) -> &[IntFrame] {
        &self.frames
    }
    pub fn frame_pc(&self, depth: usize) -> Option<usize> {
        let frame = self.frames.get(depth)?;
        let method = &self.program.methods[frame.method];
        Some(
            method
                .instructions
                .get(frame.position)
                .map_or(method.code_len, |instruction| instruction.pc),
        )
    }
    /// Return the exact prepared method identity for a frame depth.
    pub fn frame_method_signature(&self, depth: usize) -> Option<(&[u8], &[u8])> {
        let frame = self.frames.get(depth)?;
        let method = &self.program.methods[frame.method];
        Some((&method.name, &method.descriptor))
    }
    pub fn frame_owner_name(&self, depth: usize) -> Option<&[u8]> {
        let frame = self.frames.get(depth)?;
        self.program
            .class_environment
            .class_name(self.program.methods.get(frame.method)?.owner)
    }
    pub fn method_owner_name(&self, method_id: usize) -> Option<&[u8]> {
        self.program
            .class_environment
            .class_name(self.program.methods.get(method_id)?.owner)
    }
    pub fn object_class_name(&self, id: ObjectId) -> Option<&[u8]> {
        let object = heap_object(&self.objects, id)?;
        self.program.class_environment.class_name(object.class)
    }
    pub fn pc(&self) -> usize {
        self.frame_pc(self.frames.len().saturating_sub(1))
            .unwrap_or_else(|| self.program.methods[self.program.entry].code_len)
    }
    pub fn operand_stack(&self) -> &[Value] {
        self.frames
            .last()
            .map_or(&[], |frame| frame.operand_stack())
    }
    pub fn locals(&self) -> &[Option<Value>] {
        self.frames.last().map_or(&[], |frame| frame.locals())
    }
    pub fn result(&self) -> Option<i32> {
        match self.outcome {
            MachineOutcome::Returned(value) => Some(value),
            MachineOutcome::Running
            | MachineOutcome::AwaitingHost
            | MachineOutcome::Failed(_)
            | MachineOutcome::Uncaught(_)
            | MachineOutcome::HostTerminated(_) => None,
        }
    }
    pub fn failure(&self) -> Option<ExecutionError> {
        match self.outcome {
            MachineOutcome::Failed(error) => Some(error),
            MachineOutcome::Running
            | MachineOutcome::AwaitingHost
            | MachineOutcome::Returned(_)
            | MachineOutcome::Uncaught(_)
            | MachineOutcome::HostTerminated(_) => None,
        }
    }
    /// Return the identity of an object that left the active frame chain uncaught.
    pub fn uncaught_exception(&self) -> Option<ObjectId> {
        match self.outcome {
            MachineOutcome::Uncaught(object) => Some(object),
            MachineOutcome::Running
            | MachineOutcome::AwaitingHost
            | MachineOutcome::Returned(_)
            | MachineOutcome::Failed(_)
            | MachineOutcome::HostTerminated(_) => None,
        }
    }
    pub fn host_terminal_outcome(&self) -> Option<HostTerminalOutcome> {
        match self.outcome {
            MachineOutcome::HostTerminated(outcome) => Some(outcome),
            _ => None,
        }
    }
    pub fn object_count(&self) -> usize {
        self.objects.len()
    }

    /// Bind callback authority using identities supplied by the embedding.
    /// A pending pure Echo call is returned for dispatch with its new token.
    pub fn bind_host<P: HostIdentityProvider>(
        &mut self,
        provider: &mut P,
    ) -> Result<Option<HostRequest>, HostBindingError> {
        match self.host_binding {
            HostBindingState::Bound { .. } => return Err(HostBindingError::AlreadyBound),
            HostBindingState::Retired => return Err(HostBindingError::Retired),
            HostBindingState::Unbound => {}
        }
        if !matches!(
            self.outcome,
            MachineOutcome::Running | MachineOutcome::AwaitingHost
        ) {
            return Err(HostBindingError::MachineNotRunning);
        }
        if self
            .pending_host_call
            .is_some_and(|call| call.operation == HostOperation::UnsupportedResource)
        {
            return Err(HostBindingError::UnsupportedPendingResource);
        }
        let owner = provider
            .reserve_owner()
            .map_err(|_| HostBindingError::IdentityUnavailable)?;
        let activation = provider
            .reserve_activation(owner)
            .map_err(|_| HostBindingError::IdentityUnavailable)?;
        self.host_binding = HostBindingState::Bound { owner, activation };
        Ok(self.pending_host_request())
    }

    /// Retire callback authority when the embedding stops or disposes a VM.
    /// The logical guest state is retained for inspection but cannot be rebound.
    pub fn retire_host(&mut self) -> Result<(), HostBindingError> {
        match self.host_binding {
            HostBindingState::Retired => Err(HostBindingError::Retired),
            HostBindingState::Unbound | HostBindingState::Bound { .. } => {
                self.host_binding = HostBindingState::Retired;
                Ok(())
            }
        }
    }

    /// Return the currently dispatchable request, if this machine has both a
    /// pending call and live callback authority.
    pub fn pending_host_request(&self) -> Option<HostRequest> {
        self.host_binding.request(self.pending_host_call?)
    }

    /// Deliver a controlled integer result for the current request. Echo is
    /// deterministic and only accepts the saved argument; the synthetic
    /// unsupported-resource hook has no deterministic result promise.
    pub fn complete_host_request(
        &mut self,
        token: HostToken,
        result: i32,
    ) -> Result<(), HostEventError> {
        let pending = self
            .pending_host_call
            .ok_or(HostEventError::NoPendingRequest)?;
        self.validate_host_token(token, pending)?;
        push_host_result(self.frames.last_mut(), &self.program, pending, result)?;
        self.pending_host_call = None;
        self.outcome = MachineOutcome::Running;
        Ok(())
    }

    pub fn fail_host_request(
        &mut self,
        token: HostToken,
        host_code: u16,
    ) -> Result<(), HostEventError> {
        let pending = self
            .pending_host_call
            .ok_or(HostEventError::NoPendingRequest)?;
        self.validate_host_token(token, pending)?;
        self.pending_host_call = None;
        self.outcome = MachineOutcome::HostTerminated(HostTerminalOutcome::Failed(host_code));
        Ok(())
    }

    pub fn cancel_host_request(&mut self, token: HostToken) -> Result<(), HostEventError> {
        let pending = self
            .pending_host_call
            .ok_or(HostEventError::NoPendingRequest)?;
        self.validate_host_token(token, pending)?;
        self.pending_host_call = None;
        self.outcome = MachineOutcome::HostTerminated(HostTerminalOutcome::Cancelled);
        Ok(())
    }

    fn validate_host_token(
        &self,
        token: HostToken,
        pending: PendingHostCall,
    ) -> Result<(), HostEventError> {
        let HostBindingState::Bound { owner, activation } = self.host_binding else {
            return Err(HostEventError::NoCallbackAuthority);
        };
        let expected = HostToken {
            owner,
            activation,
            sequence: pending.sequence,
        };
        if token != expected {
            return Err(HostEventError::StaleToken);
        }
        Ok(())
    }

    /// Encode a bounded running state. Programs prepared from mutable parsed
    /// class models are intentionally executable but have no byte-bound image
    /// identity and therefore cannot be checkpointed.
    pub fn checkpoint(&self) -> Result<Vec<u8>, CheckpointError> {
        if self
            .pending_host_call
            .is_some_and(|call| call.operation == HostOperation::UnsupportedResource)
        {
            return Err(CheckpointError::UnsupportedWhileActive);
        }
        let identity = self
            .program
            .checkpoint_identity
            .as_ref()
            .ok_or(CheckpointError::UnboundProgram)?;
        validate_checkpoint_state(
            &self.program,
            identity,
            CheckpointState {
                static_fields: &self.static_fields,
                objects: &self.objects,
                frames: &self.frames,
                outcome: self.outcome,
                pending_host_call: self.pending_host_call,
                next_request_sequence: self.next_request_sequence,
            },
        )?;
        encode_checkpoint(self, identity)
    }

    /// Validate an image against this machine's immutable prepared program,
    /// build a complete candidate off to the side, then replace logical state
    /// in one commit. This convenience path restores only unbound images into
    /// unbound targets; host-aware restores use the identity-provider method.
    /// Every error leaves this machine unchanged.
    pub fn restore_checkpoint(&mut self, image: &[u8]) -> Result<(), CheckpointError> {
        self.restore_checkpoint_inner(image, None).map(|_| ())
    }

    /// Restore and reserve callback authority only after the complete candidate
    /// image has passed validation. A pending pure call is returned for
    /// dispatch under the new activation.
    pub fn restore_checkpoint_with_provider<P: HostIdentityProvider>(
        &mut self,
        image: &[u8],
        provider: &mut P,
    ) -> Result<Option<HostRequest>, CheckpointError> {
        self.restore_checkpoint_inner(image, Some(provider))
    }

    fn restore_checkpoint_inner(
        &mut self,
        image: &[u8],
        provider: Option<&mut dyn HostIdentityProvider>,
    ) -> Result<Option<HostRequest>, CheckpointError> {
        // Target eligibility is checked before parsing or comparing the image
        // identity, so a live request is never displaced by an image.
        if self.outcome != MachineOutcome::Running || self.pending_host_call.is_some() {
            return Err(CheckpointError::BusyTarget);
        }
        if self.host_binding == HostBindingState::Retired {
            return Err(CheckpointError::TargetRetired);
        }
        let identity = self
            .program
            .checkpoint_identity
            .as_ref()
            .ok_or(CheckpointError::UnboundProgram)?;
        let candidate = decode_checkpoint(&self.program, identity, image)?;
        class_init::validate(
            &self.program,
            &candidate.class_initialization,
            [(0, candidate.frames.as_slice(), None)],
        )?;
        class_init::validate_static_fields(
            &self.program,
            &candidate.class_initialization,
            &candidate.static_fields,
        )?;
        validate_checkpoint_state(
            &self.program,
            identity,
            CheckpointState {
                static_fields: &candidate.static_fields,
                objects: &candidate.objects,
                frames: &candidate.frames,
                outcome: candidate.outcome,
                pending_host_call: candidate.pending_host_call,
                next_request_sequence: candidate.next_request_sequence,
            },
        )?;

        let new_binding = self
            .host_binding
            .for_restore(candidate.pending_host_call.is_some(), provider)?;

        self.static_fields = candidate.static_fields;
        self.class_initialization = candidate.class_initialization;
        self.objects = candidate.objects;
        self.next_object_id = candidate.next_object_id;
        self.incomplete_scan_from = candidate.next_object_id;
        self.frames = candidate.frames;
        self.pending_host_call = candidate.pending_host_call;
        self.next_request_sequence = candidate.next_request_sequence;
        self.outcome = candidate.outcome;
        self.host_binding = new_binding;
        self.host_object_scope = next_host_object_scope();
        Ok(self.pending_host_request())
    }

    /// Return the immutable logical creation trace for a completed Throwable.
    /// Object references and incomplete constructor chains have no trace view.
    pub fn throwable_trace(&self, id: ObjectId) -> Option<&[ThrowableTraceFrame]> {
        let object = heap_object(&self.objects, id)?;
        if !self.program.class_environment.is_throwable(object.class)
            || !object.construction_complete
        {
            return None;
        }
        object.throwable_trace.as_deref()
    }

    /// Inspect the completed throwable's detail message.
    pub fn throwable_message(&self, id: ObjectId) -> Option<Value> {
        let object = heap_object(&self.objects, id)?;
        if !self.program.class_environment.is_throwable(object.class)
            || !object.construction_complete
        {
            return None;
        }
        let field = self
            .program
            .class_environment
            .class(ClassId::Throwable)
            .and_then(|class| class.instance_layout.first())
            .map(|&id| &self.program.fields[id]);
        match field {
            Some(field) => object.instance_fields()?.get(field.slot).copied(),
            None => Some(Value::Null),
        }
    }

    /// Inspect a built-in exception's actual class name without exposing a guest `Class` API.
    pub fn exception_class_name(&self, id: ObjectId) -> Option<&'static str> {
        let object = heap_object(&self.objects, id)?;
        self.program
            .class_environment
            .is_throwable(object.class)
            .then(|| class_name(object.class))
            .flatten()
    }

    /// Read one admitted static field by its exact class-file signature.
    pub fn static_field(&self, name: &[u8], descriptor: &[u8]) -> Option<Value> {
        let field = self.program.fields.iter().find(|field| {
            field.is_static && field.name == name && field.descriptor == descriptor
        })?;
        self.static_fields.get(field.slot).copied()
    }

    pub fn static_field_for_class(
        &self,
        class_name: &[u8],
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<Value> {
        let owner = self.program.class_environment.id_for_name(class_name)?;
        let field_id = self.program.class_environment.resolve_field(
            &self.program.fields,
            owner,
            name,
            descriptor,
        )?;
        let field = &self.program.fields[field_id];
        field
            .is_static
            .then(|| self.static_fields.get(field.slot).copied())
            .flatten()
    }

    /// Read one admitted instance field from a machine-owned guest object.
    pub fn instance_field(&self, id: ObjectId, name: &[u8], descriptor: &[u8]) -> Option<Value> {
        let object = heap_object(&self.objects, id)?;
        let mut current = Some(object.class);
        let field = loop {
            let class = current?;
            let info = self.program.class_environment.class(class)?;
            if let Some(field_id) = info.declared_fields.iter().find(|field_id| {
                let field = &self.program.fields[**field_id];
                !field.is_static && field.name == name && field.descriptor == descriptor
            }) {
                break &self.program.fields[*field_id];
            }
            current = info.superclass;
        };
        object.instance_fields()?.get(field.slot).copied()
    }

    pub fn instance_field_for_class(
        &self,
        id: ObjectId,
        class_name: &[u8],
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<Value> {
        let object = heap_object(&self.objects, id)?;
        let owner = self.program.class_environment.id_for_name(class_name)?;
        if !self
            .program
            .class_environment
            .is_assignable(object.class, owner)
        {
            return None;
        }
        let field_id = self.program.class_environment.resolve_field(
            &self.program.fields,
            owner,
            name,
            descriptor,
        )?;
        let field = &self.program.fields[field_id];
        (!field.is_static)
            .then(|| object.instance_fields()?.get(field.slot).copied())
            .flatten()
    }

    /// Read the VM-owned CLDC Thread lifecycle value for a completed Thread.
    fn thread_state(&self, id: ObjectId) -> Option<i32> {
        java_thread::state(&self.program, &self.objects, id)
    }

    /// Set the VM-owned CLDC Thread lifecycle value on a completed Thread.
    fn set_thread_state(&mut self, id: ObjectId, state: i32) -> Result<(), ExecutionError> {
        java_thread::set_state(&self.program, &mut self.objects, id, state)
    }

    fn creation_trace(&self, current_pc: usize) -> Vec<ThrowableTraceFrame> {
        self.creation_trace_from(self.frames.len(), current_pc)
    }

    fn creation_trace_from(&self, depth: usize, current_pc: usize) -> Vec<ThrowableTraceFrame> {
        let frames = &self.frames[..depth];
        frames
            .iter()
            .enumerate()
            .map(|(index, frame)| ThrowableTraceFrame {
                method_id: frame.method,
                pc: frames.get(index + 1).map_or(current_pc, |callee| {
                    callee
                        .call_site_pc
                        .expect("suspended caller has an invocation PC")
                }),
            })
            .collect()
    }

    fn throw_implicit_exception(
        &mut self,
        class: ClassId,
        fault_pc: usize,
        owns_monitor: bool,
    ) -> Step {
        if owns_monitor && self.exception_route(class, fault_pc).handler.is_none() {
            self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedMonitorTermination);
            return Step::Failed(ExecutionError::UnsupportedMonitorTermination);
        }
        if self.objects.len() >= self.object_record_limit {
            self.outcome = MachineOutcome::Failed(ExecutionError::ObjectLimitExceeded);
            return Step::Failed(ExecutionError::ObjectLimitExceeded);
        }
        let trace = self.creation_trace(fault_pc).into_boxed_slice();
        let id = match self.allocate_object(class) {
            Ok(id) => id,
            Err(reason) => {
                self.outcome = MachineOutcome::Failed(reason);
                return Step::Failed(reason);
            }
        };
        let object = self.objects.last_mut().expect("just allocated exception");
        object.construction_complete = true;
        object.throwable_trace = Some(trace);
        self.dispatch_throw(id, fault_pc, owns_monitor)
    }

    fn call_double_text(
        &mut self,
        call: DoubleTextCall,
        argument: Value,
    ) -> Result<Value, StringFault> {
        match call {
            DoubleTextCall::ParseDouble => {
                let source = self.string_value(argument)?;
                match double_text::parse(source.as_units())? {
                    Some(bits) => Ok(Value::Double(bits)),
                    None => Err(StringFault::Guest(ClassId::NumberFormatException)),
                }
            }
            DoubleTextCall::ToString => {
                let Value::Double(bits) = argument else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                let units = double_text::format(bits)?;
                let string = JavaString::from_owned_units(units)?;
                self.allocate_string(string, false).map(Value::Object)
            }
        }
    }

    fn call_scalar_bits(
        &self,
        call: ScalarBitsCall,
        argument: Value,
    ) -> Result<Value, ExecutionError> {
        match (call, argument) {
            (ScalarBitsCall::FloatToIntBits, Value::Float(bits)) => {
                let bits = if bits & 0x7f80_0000 == 0x7f80_0000 && bits & 0x007f_ffff != 0 {
                    0x7fc0_0000
                } else {
                    bits
                };
                Ok(Value::Int(bits as i32))
            }
            (ScalarBitsCall::IntBitsToFloat, Value::Int(bits)) => Ok(Value::Float(bits as u32)),
            (ScalarBitsCall::DoubleToLongBits, Value::Double(bits)) => {
                let bits = if bits & 0x7ff0_0000_0000_0000 == 0x7ff0_0000_0000_0000
                    && bits & 0x000f_ffff_ffff_ffff != 0
                {
                    0x7ff8_0000_0000_0000
                } else {
                    bits
                };
                Ok(Value::Long(bits as i64))
            }
            (ScalarBitsCall::LongBitsToDouble, Value::Long(bits)) => Ok(Value::Double(bits as u64)),
            _ => Err(ExecutionError::InvalidHeapState),
        }
    }

    fn exception_route(
        &self,
        mut thrown_class: ClassId,
        mut throwing_pc: usize,
    ) -> class_init::ExceptionRoute {
        let mut wrapper = None;
        for frame_index in (0..self.frames.len()).rev() {
            let frame = &self.frames[frame_index];
            let method = &self.program.methods[frame.method];
            if frame_index == 0
                && class_init::entry_class(&self.program, frame).is_some_and(|class| {
                    self.class_initialization[&class] == class_init::Status::Erroneous
                        || self.frames.get(1).is_some_and(|child| {
                            self.program.class_environment.initializers.get(&class)
                                == Some(&child.method)
                        })
                })
            {
                break;
            }
            if let Some(handler_index) = method
                .exception_handlers
                .iter()
                .find(|handler| {
                    throwing_pc >= handler.start_pc
                        && throwing_pc < handler.end_pc
                        && handler.catch_class.is_none_or(|catch| {
                            self.program
                                .class_environment
                                .is_assignable(thrown_class, catch)
                        })
                })
                .map(|handler| handler.handler_index)
            {
                return class_init::ExceptionRoute {
                    handler: Some((frame_index, handler_index)),
                    wrapper,
                };
            }
            if class_init::initializer_fault_site(method, throwing_pc)
                && !self
                    .program
                    .class_environment
                    .is_assignable(thrown_class, ClassId::Error)
            {
                wrapper = Some((frame_index, throwing_pc));
                thrown_class = ClassId::Error;
            }
            if frame_index > 0 {
                throwing_pc = frame
                    .call_site_pc
                    .expect("suspended caller has an invocation PC");
            }
        }
        class_init::ExceptionRoute {
            handler: None,
            wrapper,
        }
    }

    fn complete_unwound_guest_objects(&mut self, keep: usize) {
        let (retained, unwound) = self.frames.split_at(keep);
        for frame in unwound {
            if !frame.constructor_super_initialized
                || !self.program.methods[frame.method].constructor
            {
                continue;
            }
            let id = frame.invocation_receiver.expect("constructor receiver");
            if retained.iter().any(|frame| {
                frame.invocation_receiver == Some(id)
                    && self.program.methods[frame.method].constructor
            }) {
                continue;
            }
            let object = heap_object_mut(&mut self.objects, id).expect("live constructor receiver");
            if matches!(object.class, ClassId::User(_)) {
                // A superclass can publish its initialized view of this even
                // when a more derived constructor never returns. Preserve
                // that view without promoting any uninitialized caller aliases.
                object.construction_complete = true;
            }
        }
    }

    fn dispatch_throw(&mut self, mut id: ObjectId, throwing_pc: usize, owns_monitor: bool) -> Step {
        let object = heap_object(&self.objects, id).expect("verified Throwable identity exists");
        debug_assert!(self.program.class_environment.is_throwable(object.class));
        let route = self.exception_route(object.class, throwing_pc);
        if route.handler.is_none() && owns_monitor {
            self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedMonitorTermination);
            return Step::Failed(ExecutionError::UnsupportedMonitorTermination);
        }
        if let Some((frame_index, pc)) = route.wrapper {
            // CLDC permits throwing the nearest supported Error superclass.
            let trace = self
                .creation_trace_from(frame_index + 1, pc)
                .into_boxed_slice();
            id = match self.allocate_object(ClassId::Error) {
                Ok(id) => id,
                Err(reason) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            };
            let wrapper = self.objects.last_mut().expect("just allocated Error");
            wrapper.construction_complete = true;
            wrapper.throwable_trace = Some(trace);
        }
        let keep = route.handler.map_or(0, |(frame, _)| frame + 1);
        self.complete_unwound_guest_objects(keep);
        class_init::fail_frames(
            &self.program,
            &mut self.class_initialization,
            &self.frames[keep..],
        );
        if let Some((frame_index, handler_index)) = route.handler {
            self.frames.truncate(frame_index + 1);
            let frame = self.frames.last_mut().expect("handler frame exists");
            frame.stack.clear();
            frame.stack.push(Value::Object(id));
            frame.position = handler_index;
            Step::Advanced { next_pc: self.pc() }
        } else {
            self.frames.clear();
            self.outcome = MachineOutcome::Uncaught(id);
            Step::Uncaught(id)
        }
    }

    fn reader_skip_lock_is_initialized_constructor_receiver(
        &self,
        frame_index: usize,
        object_id: ObjectId,
    ) -> bool {
        let Some(frame) = self.frames.get(frame_index) else {
            return false;
        };
        let Some(method) = self.program.methods.get(frame.method) else {
            return false;
        };
        reader::generated_skip(method)
            && frame.locals.get(reader::SKIP_LOCK_LOCAL).copied().flatten()
                == Some(Value::Object(object_id))
            && self.frames.iter().any(|frame| {
                frame.invocation_receiver == Some(object_id)
                    && frame.constructor_super_initialized
                    && self
                        .program
                        .methods
                        .get(frame.method)
                        .is_some_and(|method| method.constructor)
            })
    }

    fn monitor_operand_is_ready(&self, object: &ObjectRecord, frame_index: usize) -> bool {
        let method = &self.program.methods[self.frames[frame_index].method];
        object.construction_complete
            || (self
                .program
                .class_environment
                .is_assignable(object.class, ClassId::Random)
                && random::permits_incomplete_receiver(
                    method,
                    object.id,
                    &self.frames,
                    frame_index,
                ))
            || self.reader_skip_lock_is_initialized_constructor_receiver(frame_index, object.id)
    }

    fn step_monitor_instruction(
        &mut self,
        frame_index: usize,
        instruction: Instruction,
        context: &mut SchedulerInstructionContext<'_, '_>,
    ) -> Step {
        let Some(value) = self.frames[frame_index].stack.last().copied() else {
            unreachable!("verified monitor operand")
        };
        if value == Value::Null {
            return self.throw_implicit_exception(
                ClassId::NullPointerException,
                instruction.pc,
                context.owns_monitor,
            );
        }
        let Value::Object(object_id) = value else {
            unreachable!("verified monitor reference")
        };
        let Some(object_index) = object_index(&self.objects, object_id) else {
            self.outcome = MachineOutcome::Failed(ExecutionError::InvalidMonitorState);
            return Step::Failed(ExecutionError::InvalidMonitorState);
        };
        if !self.monitor_operand_is_ready(&self.objects[object_index], frame_index) {
            self.outcome = MachineOutcome::Failed(ExecutionError::InvalidMonitorState);
            return Step::Failed(ExecutionError::InvalidMonitorState);
        }
        let Some(monitor_slot) = context.monitors.get_mut(object_index) else {
            self.outcome = MachineOutcome::Failed(ExecutionError::InvalidMonitorState);
            return Step::Failed(ExecutionError::InvalidMonitorState);
        };

        match instruction.op {
            Op::MonitorEnter => match monitor_slot {
                None => {
                    *monitor_slot = Some(MonitorRecord {
                        owner_thread: Some(context.thread_id),
                        reentry_count: 1,
                        entry_queue: VecDeque::new(),
                    });
                }
                Some(monitor) if monitor.owner_thread == Some(context.thread_id) => {
                    let Some(count) = monitor.reentry_count.checked_add(1) else {
                        self.outcome =
                            MachineOutcome::Failed(ExecutionError::MonitorReentryLimitExceeded);
                        return Step::Failed(ExecutionError::MonitorReentryLimitExceeded);
                    };
                    monitor.reentry_count = count;
                }
                Some(monitor) if monitor.owner_thread.is_some() => {
                    if monitor.entry_queue.contains(&context.thread_id)
                        || monitor.entry_queue.len() >= context.contexts.len()
                        || monitor.entry_queue.try_reserve(1).is_err()
                    {
                        self.outcome =
                            MachineOutcome::Failed(ExecutionError::MonitorQueueLimitExceeded);
                        return Step::Failed(ExecutionError::MonitorQueueLimitExceeded);
                    }
                    monitor.entry_queue.push_back(context.thread_id);
                    return Step::MonitorBlocked(object_id);
                }
                Some(monitor) if monitor.entry_queue.is_empty() => {
                    monitor.owner_thread = Some(context.thread_id);
                    monitor.reentry_count = 1;
                }
                Some(_) => {
                    self.outcome = MachineOutcome::Failed(ExecutionError::InvalidMonitorState);
                    return Step::Failed(ExecutionError::InvalidMonitorState);
                }
            },
            Op::MonitorExit => {
                let Some(monitor) = monitor_slot.as_mut() else {
                    return self.throw_implicit_exception(
                        ClassId::IllegalMonitorStateException,
                        instruction.pc,
                        context.owns_monitor,
                    );
                };
                if monitor.owner_thread != Some(context.thread_id) {
                    return self.throw_implicit_exception(
                        ClassId::IllegalMonitorStateException,
                        instruction.pc,
                        context.owns_monitor,
                    );
                }
                if monitor.reentry_count > 1 {
                    monitor.reentry_count -= 1;
                } else {
                    monitor.owner_thread = None;
                    monitor.reentry_count = 0;
                }
            }
            _ => unreachable!("only monitor instructions use this path"),
        }

        let frame = &mut self.frames[frame_index];
        frame.stack.pop();
        frame.position += 1;
        Step::Advanced { next_pc: self.pc() }
    }

    /// Exactly one guest opcode, including call or return, is one step. No
    /// native Rust recursion is used for nested Java calls.
    pub fn step(&mut self) -> Step {
        self.step_with_reserved_frames(0)
    }

    fn step_with_reserved_frames(&mut self, reserved_frames: usize) -> Step {
        let pressure = self
            .frames
            .last()
            .and_then(|frame| gc::allocation_need(self, frame, None))
            .is_some_and(|need| gc::under_pressure(self, need));
        if self.outcome == MachineOutcome::Running && (pressure || gc::incomplete_cleanup(self)) {
            match self.plan_collection(&[], &[]) {
                Ok(plan) if plan.reclaimed > 0 && (pressure || plan.reclaims_incomplete) => {
                    let objects = plan.reclaimed;
                    self.apply_collection(plan, &mut []);
                    return Step::GarbageCollected { objects };
                }
                Ok(_) => {}
                Err(reason) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            }
        }
        self.step_with_scheduler_context(reserved_frames, None)
    }

    fn step_with_scheduler_context(
        &mut self,
        reserved_frames: usize,
        mut scheduler: Option<&mut SchedulerInstructionContext<'_, '_>>,
    ) -> Step {
        match self.outcome {
            MachineOutcome::Running => {}
            MachineOutcome::AwaitingHost => return Step::AwaitingHost,
            MachineOutcome::Returned(value) => return Step::AlreadyReturned(value),
            MachineOutcome::Failed(error) => return Step::AlreadyFailed(error),
            MachineOutcome::Uncaught(object) => return Step::AlreadyUncaught(object),
            MachineOutcome::HostTerminated(outcome) => return Step::AlreadyHostTerminated(outcome),
        }
        let current = self.frames.len() - 1;
        let method_id = self.frames[current].method;
        let instruction =
            self.program.methods[method_id].instructions[self.frames[current].position].clone();
        if matches!(instruction.op, Op::MonitorEnter | Op::MonitorExit) {
            let Some(context) = scheduler.as_deref_mut() else {
                let method = &self.program.methods[method_id];
                let reader_skip_monitor = reader::generated_skip(method);
                if reader_skip_monitor
                    || string_buffer::generated(method)
                    || random::generated(method)
                {
                    let Some(value) = self.frames[current].stack.last().copied() else {
                        self.outcome = MachineOutcome::Failed(ExecutionError::InvalidMonitorState);
                        return Step::Failed(ExecutionError::InvalidMonitorState);
                    };
                    if value == Value::Null && reader_skip_monitor {
                        return self.throw_implicit_exception(
                            ClassId::NullPointerException,
                            instruction.pc,
                            false,
                        );
                    }
                    let Value::Object(id) = value else {
                        self.outcome = MachineOutcome::Failed(ExecutionError::InvalidMonitorState);
                        return Step::Failed(ExecutionError::InvalidMonitorState);
                    };
                    if !heap_object(&self.objects, id)
                        .is_some_and(|object| self.monitor_operand_is_ready(object, current))
                    {
                        self.outcome = MachineOutcome::Failed(ExecutionError::InvalidMonitorState);
                        return Step::Failed(ExecutionError::InvalidMonitorState);
                    }
                    let frame = &mut self.frames[current];
                    frame.stack.pop();
                    frame.position += 1;
                    return Step::Advanced { next_pc: self.pc() };
                }
                self.outcome = MachineOutcome::Failed(ExecutionError::SchedulerContextRequired);
                return Step::Failed(ExecutionError::SchedulerContextRequired);
            };
            return self.step_monitor_instruction(current, instruction, context);
        }
        let owns_monitor = scheduler
            .as_ref()
            .is_some_and(|context| context.owns_monitor);
        if !self.class_initialization.is_empty() {
            let thread = scheduler.as_ref().map_or(0, |context| context.thread_id);
            let entry = class_init::entry_class(&self.program, &self.frames[current]);
            let active = class_init::operation_class(&self.program, instruction.op)
                .filter(|class| self.class_initialization.contains_key(class));
            for class in entry.into_iter().chain(active) {
                if let Some(step) = self.request_class_initialization(
                    class,
                    thread,
                    instruction.pc,
                    owns_monitor,
                    reserved_frames,
                ) {
                    return step;
                }
            }
        }
        if matches!(instruction.op, Op::InitializeClass(_)) {
            self.frames[current].position += 1;
            return Step::Advanced { next_pc: self.pc() };
        }
        if let Op::InitializeConstants(class) = instruction.op {
            for &field in &self
                .program
                .class_environment
                .class(class)
                .expect("linked class")
                .declared_fields
            {
                let field = &self.program.fields[field];
                if field.is_static && field.constant_value.is_some() {
                    self.static_fields[field.slot] = field.initial_value();
                }
            }
            self.frames[current].position += 1;
            return Step::Advanced { next_pc: self.pc() };
        }
        if let Op::Call(target) = instruction.op {
            let callee = &self.program.methods[target];
            if !callee.is_static && !callee.constructor {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Step::Failed(ExecutionError::UnsupportedClassOperation);
            }
            if let Some(call) = ui::builtin_call(&self.program.methods[target]) {
                return self.step_lcdui(
                    current,
                    LcduiCall::Ui(call),
                    instruction.pc,
                    owns_monitor,
                    scheduler.as_ref().map(|c| c.thread_id),
                );
            }
            if let Some(operation) = self.program.methods[target].native_hook {
                return self.begin_host_call(current, target, operation, instruction.pc);
            }
            if self.frames.len().saturating_add(reserved_frames) >= MAX_FRAMES {
                self.outcome = MachineOutcome::Failed(ExecutionError::CallDepthExceeded);
                return Step::Failed(ExecutionError::CallDepthExceeded);
            }
            let callee = &self.program.methods[target];
            let receiver_count = usize::from(callee.constructor);
            let argument_count = callee.parameters.len();
            let needed = receiver_count + argument_count;
            let start = self.frames[current]
                .stack
                .len()
                .checked_sub(needed)
                .expect("validated invocation stack");
            let receiver = if callee.constructor {
                Some(self.frames[current].stack[start])
            } else {
                None
            };
            if let Some(Value::UninitializedObject(id)) = receiver {
                let valid_receiver = heap_object(&self.objects, id).is_some_and(|object| {
                    !object.construction_complete
                        && self
                            .program
                            .class_environment
                            .is_assignable(object.class, callee.owner)
                });
                if !valid_receiver {
                    self.outcome =
                        MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                    return Step::Failed(ExecutionError::UnsupportedClassOperation);
                }
            } else if receiver.is_some() {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Step::Failed(ExecutionError::UnsupportedClassOperation);
            }
            let arguments_start = start + receiver_count;
            let arguments = self.frames[current].stack[arguments_start..].to_vec();
            if arguments
                .iter()
                .zip(&callee.parameters)
                .any(|(value, expected)| {
                    !runtime_value_assignable(
                        *value,
                        *expected,
                        &self.program.class_environment,
                        &self.objects,
                    )
                })
            {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Step::Failed(ExecutionError::UnsupportedClassOperation);
            }
            let trace_capture = if callee.constructor
                && self.program.class_environment.is_throwable(callee.owner)
            {
                let Some(Value::UninitializedObject(id)) = receiver else {
                    unreachable!("verified exception constructor receiver")
                };
                let object = heap_object(&self.objects, id)
                    .expect("exception constructor allocation exists");
                if object.class == callee.owner && object.throwable_trace.is_none() {
                    debug_assert!(!object.construction_complete);
                    Some((id, self.creation_trace(instruction.pc)))
                } else {
                    None
                }
            } else {
                None
            };
            let callee_frame =
                IntFrame::new(target, callee, receiver, &arguments, Some(instruction.pc));
            // No caller state changes until the depth/argument/frame preflight
            // and callee frame construction have succeeded.
            if let Some((id, trace)) = trace_capture {
                heap_object_mut(&mut self.objects, id)
                    .expect("live object")
                    .throwable_trace = Some(trace.into_boxed_slice());
            }
            self.frames[current].position += 1;
            self.frames[current].stack.truncate(start);
            self.frames.push(callee_frame);
            return Step::Advanced { next_pc: self.pc() };
        }
        if let Op::MidletNotify(notification, owner) = instruction.op {
            let receiver = self.frames[current]
                .stack
                .last()
                .copied()
                .expect("verified receiver");
            if receiver == Value::Null {
                return self.throw_implicit_exception(
                    ClassId::NullPointerException,
                    instruction.pc,
                    owns_monitor,
                );
            }
            let valid_receiver = match receiver {
                // Constructor launch reserves the sole admitted MIDlet as object 1.
                Value::Object(ObjectId(1)) => {
                    heap_object(&self.objects, ObjectId(1)).is_some_and(|object| {
                        self.program
                            .class_environment
                            .is_assignable(object.class, owner)
                            && self
                                .program
                                .class_environment
                                .is_class_assignable(object.class, ClassId::Midlet)
                    })
                }
                _ => false,
            };
            if !valid_receiver {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Step::Failed(ExecutionError::UnsupportedClassOperation);
            }
            let result = scheduler
                .as_mut()
                .and_then(|context| context.session_services.as_deref_mut())
                .ok_or(ExecutionError::SessionServiceUnavailable)
                .and_then(|services| services.notify_midlet(notification));
            if let Err(error) = result {
                self.outcome = MachineOutcome::Failed(error);
                return Step::Failed(error);
            }
            self.frames[current].stack.pop();
            self.frames[current].position += 1;
            return Step::Advanced { next_pc: self.pc() };
        }
        if instruction.op == Op::GameCanvasInit {
            return match self.initialize_game_canvas(current) {
                Ok(()) => {
                    self.frames[current].position += 1;
                    Step::Advanced { next_pc: self.pc() }
                }
                Err(error) => {
                    self.outcome = MachineOutcome::Failed(error);
                    Step::Failed(error)
                }
            };
        }
        if let Op::GameCanvas(call) = instruction.op {
            return self.step_game_canvas(
                current,
                call,
                instruction.pc,
                owns_monitor,
                scheduler.as_ref().map(|c| c.thread_id),
            );
        }
        if let Op::Form(call) = instruction.op {
            return self.step_form(current, call, instruction.pc, owns_monitor);
        }
        if matches!(
            instruction.op,
            Op::TimerCall(_) | Op::TimerPoll | Op::TimerFinish
        ) {
            self.outcome = MachineOutcome::Failed(ExecutionError::SessionServiceUnavailable);
            return Step::Failed(ExecutionError::SessionServiceUnavailable);
        }
        if let Op::Media(call) = instruction.op {
            let services = scheduler
                .as_ref()
                .and_then(|context| context.session_services.as_deref());
            return self.step_media(current, call, instruction.pc, owns_monitor, services);
        }
        if let Op::ClassCall(call) = instruction.op {
            if call == ClassCall::NewInstance {
                return self.step_reflective_new(
                    current,
                    instruction.pc,
                    owns_monitor,
                    reserved_frames,
                );
            }
            let services = scheduler
                .as_ref()
                .and_then(|context| context.session_services.as_deref());
            return self.step_class(current, call, instruction.pc, owns_monitor, services);
        }
        if let Op::RmsCall(call) = instruction.op {
            let services = scheduler
                .as_mut()
                .and_then(|context| context.session_services.take());
            return self.step_rms(current, call, instruction.pc, owns_monitor, services);
        }
        if instruction.op == Op::CurrentTimeMillis {
            let millis = scheduler
                .as_ref()
                .and_then(|context| context.session_services.as_deref())
                .and_then(SessionServiceHandler::current_time_millis);
            let Some(millis) = millis else {
                self.outcome = MachineOutcome::Failed(ExecutionError::SessionServiceUnavailable);
                return Step::Failed(ExecutionError::SessionServiceUnavailable);
            };
            let frame = &mut self.frames[current];
            frame.stack.push(Value::Long(millis));
            frame.position += 1;
            return Step::Advanced { next_pc: self.pc() };
        }
        if instruction.op == Op::SystemGc {
            let (contexts, monitors) = scheduler.map_or((&[][..], &mut [][..]), |context| {
                (context.contexts, &mut *context.monitors)
            });
            let plan = match self.plan_collection(contexts, monitors) {
                Ok(plan) => plan,
                Err(reason) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            };
            if plan.reclaimed > 0 {
                self.apply_collection(plan, monitors);
            }
            self.frames[current].position += 1;
            return Step::Advanced { next_pc: self.pc() };
        }
        if let Op::SessionCall(service) = instruction.op {
            let Some(context) = scheduler.as_mut() else {
                self.outcome = MachineOutcome::Failed(ExecutionError::SessionServiceUnavailable);
                return Step::Failed(ExecutionError::SessionServiceUnavailable);
            };
            let Some(handler) = context.session_services.as_deref_mut() else {
                self.outcome = MachineOutcome::Failed(ExecutionError::SessionServiceUnavailable);
                return Step::Failed(ExecutionError::SessionServiceUnavailable);
            };
            if service == SessionService::HostEcho {
                return self.register_host_call(current, HostOperation::Echo, instruction.pc);
            }
            let frame = &mut self.frames[current];
            let start = frame.stack.len() - service.argument_count();
            let mut arguments = [0; 3];
            for (argument, value) in arguments.iter_mut().zip(&frame.stack[start..]) {
                let Value::Int(value) = value else {
                    unreachable!("validated session service argument");
                };
                *argument = *value;
            }
            let (value, blocked) = match handler.call(service, arguments) {
                Ok(SessionCallOutcome::Returned(value)) => (value, None),
                Ok(SessionCallOutcome::DelayUntil(deadline)) => {
                    let sequence = *context.next_timer_sequence;
                    let Some(next) = sequence.checked_add(1) else {
                        self.outcome =
                            MachineOutcome::Failed(ExecutionError::SessionServiceRejected);
                        return Step::Failed(ExecutionError::SessionServiceRejected);
                    };
                    *context.next_timer_sequence = next;
                    (0, Some(Step::TimerBlocked { deadline, sequence }))
                }
                Err(reason) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            };
            frame.stack.truncate(start);
            frame.stack.push(Value::Int(value));
            frame.position += 1;
            return blocked.unwrap_or_else(|| Step::Advanced { next_pc: self.pc() });
        }
        if let Op::CallInstance(site_id) = instruction.op {
            let Some(site) = self.program.call_sites.get(site_id).cloned() else {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Step::Failed(ExecutionError::UnsupportedClassOperation);
            };
            let needed = site.parameters.len() + 1;
            let start = self.frames[current]
                .stack
                .len()
                .checked_sub(needed)
                .expect("verified instance call stack");
            let receiver = self.frames[current].stack[start];
            let Value::Object(receiver_id) = receiver else {
                if receiver == Value::Null {
                    return self.throw_implicit_exception(
                        ClassId::NullPointerException,
                        instruction.pc,
                        owns_monitor,
                    );
                }
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Step::Failed(ExecutionError::UnsupportedClassOperation);
            };
            let Some(object) = heap_object(&self.objects, receiver_id) else {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Step::Failed(ExecutionError::UnsupportedClassOperation);
            };
            if !self
                .program
                .class_environment
                .is_assignable(object.class, site.owner)
            {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Step::Failed(ExecutionError::UnsupportedClassOperation);
            }
            let target = match site.kind {
                CallKind::Special => site.targets.first().map(|(_, method)| *method),
                CallKind::Virtual | CallKind::Interface => site
                    .targets
                    .iter()
                    .find(|(class, _)| *class == object.class)
                    .map(|(_, method)| *method),
            };
            let Some(target) = target else {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Step::Failed(ExecutionError::UnsupportedClassOperation);
            };
            let callee = &self.program.methods[target];
            let arguments = &self.frames[current].stack[start + 1..];
            if callee.is_static
                || callee.constructor
                || callee.name != site.name
                || callee.descriptor != site.descriptor
                || arguments.len() != callee.parameters.len()
                || arguments
                    .iter()
                    .zip(&callee.parameters)
                    .any(|(value, expected)| {
                        !runtime_value_assignable(
                            *value,
                            *expected,
                            &self.program.class_environment,
                            &self.objects,
                        )
                    })
            {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Step::Failed(ExecutionError::UnsupportedClassOperation);
            }
            if let Some(call) = ui::builtin_call(callee) {
                return self.step_lcdui(
                    current,
                    LcduiCall::Ui(call),
                    instruction.pc,
                    owns_monitor,
                    scheduler.as_ref().map(|c| c.thread_id),
                );
            }
            if let Some(call) = byte_io::native_call(callee) {
                return self.step_byte_io(current, call, instruction.pc, owns_monitor);
            }
            if self.frames.len().saturating_add(reserved_frames) >= MAX_FRAMES {
                self.outcome = MachineOutcome::Failed(ExecutionError::CallDepthExceeded);
                return Step::Failed(ExecutionError::CallDepthExceeded);
            }
            let argument_values = arguments.to_vec();
            let callee_frame = IntFrame::new(
                target,
                callee,
                Some(receiver),
                &argument_values,
                Some(instruction.pc),
            );
            self.frames[current].position += 1;
            self.frames[current].stack.truncate(start);
            self.frames.push(callee_frame);
            return Step::Advanced { next_pc: self.pc() };
        }
        if instruction.op == Op::Throw {
            match self.frames[current]
                .stack
                .last()
                .copied()
                .expect("verified athrow operand")
            {
                Value::Null => {
                    return self.throw_implicit_exception(
                        ClassId::NullPointerException,
                        instruction.pc,
                        owns_monitor,
                    );
                }
                Value::Object(id) => return self.dispatch_throw(id, instruction.pc, owns_monitor),
                Value::Int(_)
                | Value::Long(_)
                | Value::Float(_)
                | Value::Double(_)
                | Value::UninitializedObject(_) => {
                    unreachable!("verified athrow operand")
                }
            }
        }
        if let Op::GetField(field_id, symbolic_owner) | Op::PutField(field_id, symbolic_owner) =
            instruction.op
        {
            let receiver_offset = 1 + usize::from(matches!(instruction.op, Op::PutField(..)));
            let receiver_index = self.frames[current].stack.len() - receiver_offset;
            if self.frames[current].stack[receiver_index] == Value::Null {
                return self.throw_implicit_exception(
                    ClassId::NullPointerException,
                    instruction.pc,
                    owns_monitor,
                );
            }
            let field = &self.program.fields[field_id];
            let receiver_id = match self.frames[current].stack[receiver_index] {
                Value::Object(id) => id,
                _ => {
                    self.outcome =
                        MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                    return Step::Failed(ExecutionError::UnsupportedClassOperation);
                }
            };
            let valid_receiver = heap_object(&self.objects, receiver_id).is_some_and(|object| {
                self.program
                    .class_environment
                    .is_assignable(object.class, symbolic_owner)
                    && protected_field_receiver(
                        &self.program.class_environment,
                        field,
                        self.program.methods[method_id].owner,
                        object.class,
                    )
            });
            if !valid_receiver {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Step::Failed(ExecutionError::UnsupportedClassOperation);
            }
            if matches!(instruction.op, Op::PutField(..)) {
                let value = *self.frames[current]
                    .stack
                    .last()
                    .expect("verified field value");
                if !runtime_value_assignable(
                    value,
                    field.value_type,
                    &self.program.class_environment,
                    &self.objects,
                ) {
                    self.outcome =
                        MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                    return Step::Failed(ExecutionError::UnsupportedClassOperation);
                }
            }
        }
        if let Op::PutStatic(field_id) = instruction.op {
            let field = &self.program.fields[field_id];
            let value = *self.frames[current]
                .stack
                .last()
                .expect("verified static value");
            if !runtime_value_assignable(
                value,
                field.value_type,
                &self.program.class_environment,
                &self.objects,
            ) {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Step::Failed(ExecutionError::UnsupportedClassOperation);
            }
        }
        if instruction.op == Op::ReturnReference {
            let method = &self.program.methods[method_id];
            let ReturnType::Reference(expected) = method.return_type else {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Step::Failed(ExecutionError::UnsupportedClassOperation);
            };
            let value = *self.frames[current]
                .stack
                .last()
                .expect("verified reference return");
            if !runtime_value_assignable(
                value,
                ValueType::Reference(expected),
                &self.program.class_environment,
                &self.objects,
            ) {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Step::Failed(ExecutionError::UnsupportedClassOperation);
            }
        }
        if matches!(
            instruction.op,
            Op::ReturnInt
                | Op::ReturnLong
                | Op::ReturnFloat
                | Op::ReturnDouble
                | Op::ReturnReference
        ) {
            if self.frames.len() == 1 && owns_monitor {
                self.outcome =
                    MachineOutcome::Failed(ExecutionError::UnsupportedMonitorTermination);
                return Step::Failed(ExecutionError::UnsupportedMonitorTermination);
            }
            let value = self.frames[current]
                .stack
                .pop()
                .expect("validated return value");
            self.frames.pop();
            if let Some(caller) = self.frames.last_mut() {
                caller.stack.push(value);
                return Step::Advanced { next_pc: self.pc() };
            }
            let Value::Int(value) = value else {
                unreachable!("the only entry method returns int")
            };
            self.outcome = MachineOutcome::Returned(value);
            return Step::Returned(value);
        }
        if instruction.op == Op::ReturnVoid {
            if self.frames.len() == 1 && owns_monitor {
                self.outcome =
                    MachineOutcome::Failed(ExecutionError::UnsupportedMonitorTermination);
                return Step::Failed(ExecutionError::UnsupportedMonitorTermination);
            }
            let active = &self.frames[current];
            let method = &self.program.methods[active.method];
            if method.constructor
                && self
                    .program
                    .class_environment
                    .class(method.owner)
                    .is_some_and(|info| info.superclass.is_some())
                && !active.constructor_super_initialized
            {
                self.outcome = MachineOutcome::Failed(ExecutionError::InvalidConstructorState);
                return Step::Failed(ExecutionError::InvalidConstructorState);
            }
            if method.owner == ClassId::Canvas && method.constructor {
                let id = active.invocation_receiver.expect("Canvas receiver");
                let Some(ui) = self.ui.as_mut() else {
                    self.outcome =
                        MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                    return Step::Failed(ExecutionError::UnsupportedClassOperation);
                };
                if ui.canvases.iter().any(|c| c.id == id) {
                    self.outcome = MachineOutcome::Failed(ExecutionError::InvalidConstructorState);
                    return Step::Failed(ExecutionError::InvalidConstructorState);
                }
                if ui.canvases.try_reserve(1).is_err() {
                    self.outcome = MachineOutcome::Failed(ExecutionError::AllocationFailed);
                    return Step::Failed(ExecutionError::AllocationFailed);
                }
                ui.canvases.push(ui::CanvasState::new(id));
            }
            let returning = self.frames.pop().expect("active frame");
            self.finish_class_initialization(&returning);
            let method = &self.program.methods[returning.method];
            if method.constructor {
                let id = returning
                    .invocation_receiver
                    .expect("constructor frame retains original receiver identity");
                let returns_to_delegating_constructor = self.frames.last().is_some_and(|caller| {
                    let caller_method = &self.program.methods[caller.method];
                    caller_method.constructor
                        && caller.invocation_receiver == Some(id)
                        && self
                            .program
                            .class_environment
                            .is_constructor_delegation(caller_method.owner, method.owner)
                });
                if returns_to_delegating_constructor {
                    let caller = self
                        .frames
                        .last_mut()
                        .expect("superconstructor caller exists");
                    caller.constructor_super_initialized = true;
                    promote_frame_reference(caller, id);
                } else {
                    let object = heap_object_mut(&mut self.objects, id)
                        .expect("constructor receiver exists in heap");
                    debug_assert_eq!(object.class, method.owner);
                    debug_assert!(!object.construction_complete);
                    object.construction_complete = true;
                    for frame in &mut self.frames {
                        promote_frame_reference(frame, id);
                    }
                }
            }
            return Step::Advanced { next_pc: self.pc() };
        }

        if matches!(
            instruction.op,
            Op::StringLiteral(_) | Op::StringCall(_) | Op::StringInit(_)
        ) {
            let result: Result<Option<Value>, StringFault> = match instruction.op {
                Op::StringLiteral(index) => {
                    let value = &self.program.string_literals[index];
                    if let Some(id) = self.canonical_string(value.as_units()) {
                        Ok(Some(Value::Object(id)))
                    } else {
                        self.string_budget(value.as_units().len() * 2)
                            .and_then(|()| {
                                JavaString::from_units(value.as_units()).map_err(StringFault::from)
                            })
                            .and_then(|v| self.allocate_string(v, true))
                            .map(|id| Some(Value::Object(id)))
                    }
                }
                Op::StringCall(call) => {
                    let count = call.parameters().len() + 1;
                    let stack = &self.frames[current].stack;
                    let mut args = [Value::Null; 5];
                    args[..count].copy_from_slice(&stack[stack.len() - count..]);
                    self.call_string(call, &args[..count])
                }
                Op::StringInit(ctor) => self.initialize_string(current, ctor).map(|()| None),
                _ => unreachable!(),
            };
            let result = match result {
                Ok(value) => value,
                Err(StringFault::Guest(class)) => {
                    return self.throw_implicit_exception(class, instruction.pc, owns_monitor)
                }
                Err(StringFault::Host(reason)) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            };
            let frame = &mut self.frames[current];
            if let Op::StringCall(call) = instruction.op {
                frame
                    .stack
                    .truncate(frame.stack.len() - call.parameters().len() - 1);
            }
            if let Some(value) = result {
                frame.stack.push(value);
            }
            frame.position += 1;
            return Step::Advanced { next_pc: self.pc() };
        }
        if let Op::StringBufferInit(constructor) = instruction.op {
            return match self.initialize_string_buffer(current, constructor) {
                Ok(()) => {
                    self.frames[current].position += 1;
                    Step::Advanced { next_pc: self.pc() }
                }
                Err(StringFault::Guest(class)) => {
                    self.throw_implicit_exception(class, instruction.pc, owns_monitor)
                }
                Err(StringFault::Host(reason)) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    Step::Failed(reason)
                }
            };
        }
        if let Op::StringBuffer(call) = instruction.op {
            return self.step_string_buffer(
                current,
                call,
                instruction.pc,
                owns_monitor,
                scheduler.as_deref_mut(),
            );
        }
        if let Op::Random(primitive) = instruction.op {
            return self.step_random(current, primitive);
        }
        if instruction.op == Op::RandomBoundCheck {
            return self.step_random_bound_check(current, instruction.pc, owns_monitor);
        }
        if matches!(
            instruction.op,
            Op::DoubleText(_) | Op::ScalarBits(_) | Op::BoxedIntegral(_)
        ) {
            let stack = &self.frames[current].stack;
            let count = match instruction.op {
                Op::BoxedIntegral(call) => call.arguments().len(),
                _ => 1,
            };
            let start = stack.len() - count;
            let mut arguments = [Value::Null; 2];
            arguments[..count].copy_from_slice(&stack[start..]);
            let result = match instruction.op {
                Op::DoubleText(call) => self.call_double_text(call, arguments[0]),
                Op::ScalarBits(call) => self
                    .call_scalar_bits(call, arguments[0])
                    .map_err(StringFault::Host),
                Op::BoxedIntegral(call) => self.call_boxed_integral(call, &arguments[..count]),
                _ => unreachable!(),
            };
            let value = match result {
                Ok(value) => value,
                Err(StringFault::Guest(class)) => {
                    return self.throw_implicit_exception(class, instruction.pc, owns_monitor)
                }
                Err(StringFault::Host(reason)) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            };
            let frame = &mut self.frames[current];
            frame.stack.truncate(start);
            frame.stack.push(value);
            frame.position += 1;
            return Step::Advanced { next_pc: self.pc() };
        }
        if let Op::CommandInit(constructor) = instruction.op {
            match self.initialize_command(current, constructor) {
                Ok(()) => {
                    self.frames[current].position += 1;
                    return Step::Advanced { next_pc: self.pc() };
                }
                Err(command::CommandFault::Guest(class)) => {
                    return self.throw_implicit_exception(class, instruction.pc, owns_monitor)
                }
                Err(command::CommandFault::Host(reason)) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            }
        }
        if let Op::CommandCall(call) = instruction.op {
            return self.step_command(current, call, instruction.pc, owns_monitor);
        }
        if let Op::ByteIo(call) = instruction.op {
            return self.step_byte_io(current, call, instruction.pc, owns_monitor);
        }
        if matches!(
            instruction.op,
            Op::DataInputDecode(_) | Op::DataOutputEncode(_) | Op::PrintEncode(_)
        ) {
            let value = *self.frames[current]
                .stack
                .last()
                .expect("validated decode argument");
            let conversion = match instruction.op {
                Op::DataInputDecode(kind) => self.decode_data_input(kind, value),
                Op::DataOutputEncode(kind) => self.encode_data_output(kind, value),
                Op::PrintEncode(kind) => self.encode_print(kind, value),
                _ => unreachable!(),
            };
            match conversion {
                Ok(decoded) => {
                    let frame = &mut self.frames[current];
                    *frame.stack.last_mut().unwrap() = decoded;
                    frame.position += 1;
                    return Step::Advanced { next_pc: self.pc() };
                }
                Err(StringFault::Guest(class)) => {
                    return self.throw_implicit_exception(class, instruction.pc, owns_monitor);
                }
                Err(StringFault::Host(reason)) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            }
        }
        let io_init = match instruction.op {
            Op::ByteIoInit(kind) => Some(self.initialize_byte_io(current, kind)),
            Op::ByteInputInit(kind) => Some(self.initialize_byte_input(current, kind)),
            _ => None,
        };
        if let Some(result) = io_init {
            match result {
                Ok(()) => {
                    self.frames[current].position += 1;
                    return Step::Advanced { next_pc: self.pc() };
                }
                Err(IoFault::Guest(class)) => {
                    return self.throw_implicit_exception(class, instruction.pc, owns_monitor)
                }
                Err(IoFault::Host(reason)) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            }
        }
        if let Op::ThreadInit(constructor) = instruction.op {
            let Some(receiver) = self.frames[current].invocation_receiver else {
                self.outcome = MachineOutcome::Failed(ExecutionError::InvalidConstructorState);
                return Step::Failed(ExecutionError::InvalidConstructorState);
            };
            let target = if constructor == ThreadConstructor::Runnable {
                match self.frames[current].locals.get(1).copied().flatten() {
                    Some(target) => target,
                    None => {
                        self.outcome =
                            MachineOutcome::Failed(ExecutionError::InvalidConstructorState);
                        return Step::Failed(ExecutionError::InvalidConstructorState);
                    }
                }
            } else {
                Value::Null
            };
            let creator_priority = scheduler
                .as_ref()
                .and_then(|context| context.guest_thread)
                .and_then(|id| java_thread::priority(&self.program, &self.objects, id))
                .unwrap_or(java_thread::NORM_PRIORITY);
            match java_thread::initialize(
                &self.program,
                &mut self.objects,
                receiver,
                constructor,
                target,
                creator_priority,
            ) {
                Ok(()) => {
                    self.frames[current].position += 1;
                    return Step::Advanced { next_pc: self.pc() };
                }
                Err(reason) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            }
        }
        if let Op::JavaThread(call) = instruction.op {
            use java_thread::ThreadCall::{GetPriority, IsAlive, SetPriority};
            let frame = &self.frames[current];
            let start =
                frame.stack.len() - call.parameters().len() - usize::from(!call.is_static());
            let result = match call {
                IsAlive => java_thread::is_alive(&self.program, &self.objects, frame.stack[start])
                    .map(Some),
                GetPriority => {
                    let Value::Object(id) = frame.stack[start] else {
                        unreachable!("verified Thread receiver");
                    };
                    java_thread::priority(&self.program, &self.objects, id)
                        .map(Some)
                        .ok_or(ExecutionError::InvalidHeapState)
                }
                SetPriority => {
                    let [Value::Object(id), Value::Int(value)] = frame.stack[start..] else {
                        unreachable!("verified Thread receiver and priority");
                    };
                    if !java_thread::valid_priority(value) {
                        return self.throw_implicit_exception(
                            ClassId::IllegalArgumentException,
                            instruction.pc,
                            owns_monitor,
                        );
                    }
                    java_thread::set_priority(&self.program, &mut self.objects, id, value)
                        .map(|()| None)
                }
                _ => Err(if scheduler.is_none() {
                    ExecutionError::SchedulerContextRequired
                } else {
                    ExecutionError::UnsupportedClassOperation
                }),
            };
            return match result {
                Ok(result) => {
                    let frame = &mut self.frames[current];
                    frame.stack.truncate(start);
                    frame.stack.extend(result.map(Value::Int));
                    frame.position += 1;
                    Step::Advanced { next_pc: self.pc() }
                }
                Err(reason) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    Step::Failed(reason)
                }
            };
        }
        if let Op::Lcdui(call) = instruction.op {
            return self.step_lcdui(
                current,
                call,
                instruction.pc,
                owns_monitor,
                scheduler.as_ref().map(|c| c.thread_id),
            );
        }
        if instruction.op == Op::ArrayCopy {
            let start = self.frames[current].stack.len() - 5;
            let operands = &self.frames[current].stack[start..];
            let (Value::Int(source_offset), Value::Int(destination_offset), Value::Int(length)) =
                (operands[1], operands[3], operands[4])
            else {
                unreachable!("verified arraycopy integer arguments")
            };
            if let Err(exception) = self.copy_array(
                operands[0],
                source_offset,
                operands[2],
                destination_offset,
                length,
            ) {
                return self.throw_implicit_exception(exception, instruction.pc, owns_monitor);
            }
            let frame = &mut self.frames[current];
            frame.stack.truncate(start);
            frame.position += 1;
            return Step::Advanced { next_pc: self.pc() };
        }
        let zero_divisor = match instruction.op {
            Op::Divide | Op::Remainder => self.frames[current].stack.last() == Some(&Value::Int(0)),
            Op::DivideLong | Op::RemainderLong => {
                self.frames[current].stack.last() == Some(&Value::Long(0))
            }
            _ => false,
        };
        if zero_divisor {
            return self.throw_implicit_exception(
                ClassId::ArithmeticException,
                instruction.pc,
                owns_monitor,
            );
        }
        if let Op::CheckCast(target) | Op::InstanceOf(target) = instruction.op {
            let value = *self.frames[current]
                .stack
                .last()
                .expect("verified reference operand");
            let is_instance = match value {
                Value::Null => false,
                Value::Object(id) => {
                    let Some(object) = heap_object(&self.objects, id) else {
                        self.outcome =
                            MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                        return Step::Failed(ExecutionError::UnsupportedClassOperation);
                    };
                    self.program
                        .class_environment
                        .is_assignable(object.class, target)
                }
                _ => {
                    self.outcome =
                        MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                    return Step::Failed(ExecutionError::UnsupportedClassOperation);
                }
            };
            if matches!(instruction.op, Op::CheckCast(_)) {
                if value != Value::Null && !is_instance {
                    return self.throw_implicit_exception(
                        ClassId::ClassCastException,
                        instruction.pc,
                        owns_monitor,
                    );
                }
            } else {
                *self.frames[current]
                    .stack
                    .last_mut()
                    .expect("verified reference operand") = Value::Int(i32::from(is_instance));
            }
            self.frames[current].position += 1;
            return Step::Advanced { next_pc: self.pc() };
        }
        if let Op::NewMultiArray { class, dimensions } = instruction.op {
            let dimensions = usize::from(dimensions);
            match self.allocate_multi_array(current, class, dimensions) {
                Ok(Some(id)) => {
                    let frame = &mut self.frames[current];
                    frame.stack.truncate(frame.stack.len() - dimensions);
                    frame.stack.push(Value::Object(id));
                    frame.position += 1;
                    return Step::Advanced { next_pc: self.pc() };
                }
                Ok(None) => {
                    return self.throw_implicit_exception(
                        ClassId::NegativeArraySizeException,
                        instruction.pc,
                        owns_monitor,
                    );
                }
                Err(reason) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            }
        }
        let array_to_allocate = match instruction.op {
            Op::NewArray(kind) => Some(kind.class()),
            Op::NewTypedArray(class) => Some(class),
            _ => None,
        };
        if let Some(class) = array_to_allocate {
            let Some(Value::Int(length)) = self.frames[current].stack.last().copied() else {
                unreachable!("verified array size")
            };
            if length < 0 {
                return self.throw_implicit_exception(
                    ClassId::NegativeArraySizeException,
                    instruction.pc,
                    owns_monitor,
                );
            }
            let id = match self.allocate_array(class, length as usize) {
                Ok(id) => id,
                Err(reason) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            };
            let frame = &mut self.frames[current];
            *frame.stack.last_mut().expect("verified array size") = Value::Object(id);
            frame.position += 1;
            return Step::Advanced { next_pc: self.pc() };
        }
        if matches!(
            instruction.op,
            Op::ArrayLength | Op::ArrayLoad(_) | Op::ArrayStore(_)
        ) {
            let operands = match instruction.op {
                Op::ArrayLength => 1,
                Op::ArrayLoad(_) => 2,
                _ => 3,
            };
            let start = self.frames[current].stack.len() - operands;
            let reference = self.frames[current].stack[start];
            if reference == Value::Null {
                return self.throw_implicit_exception(
                    ClassId::NullPointerException,
                    instruction.pc,
                    owns_monitor,
                );
            }
            let Value::Object(id) = reference else {
                unreachable!("verified array reference")
            };
            let object = &heap_object(&self.objects, id).expect("live object");
            let length = object.array_len().expect("verified array body");
            let index = if operands > 1 {
                let Value::Int(index) = self.frames[current].stack[start + 1] else {
                    unreachable!("verified array index")
                };
                if index < 0 || index as usize >= length {
                    return self.throw_implicit_exception(
                        ClassId::ArrayIndexOutOfBoundsException,
                        instruction.pc,
                        owns_monitor,
                    );
                }
                index as usize
            } else {
                0
            };
            let result = match instruction.op {
                Op::ArrayLength => Some(Value::Int(length as i32)),
                Op::ArrayLoad(ArrayKind::Int) => match &object.body {
                    ObjectBody::IntArray(values) => Some(Value::Int(values[index])),
                    _ => unreachable!("verified int array"),
                },
                Op::ArrayLoad(ArrayKind::Byte) => match &object.body {
                    ObjectBody::ByteArray(values) => Some(Value::Int(i32::from(values[index]))),
                    ObjectBody::BooleanArray(values) => Some(Value::Int(i32::from(values[index]))),
                    _ => unreachable!("verified byte array"),
                },
                Op::ArrayLoad(ArrayKind::Char) => match &object.body {
                    ObjectBody::CharArray(values) => Some(Value::Int(i32::from(values[index]))),
                    _ => unreachable!("verified char array"),
                },
                Op::ArrayLoad(ArrayKind::Short) => match &object.body {
                    ObjectBody::ShortArray(values) => Some(Value::Int(i32::from(values[index]))),
                    _ => unreachable!("verified short array"),
                },
                Op::ArrayLoad(ArrayKind::Long) => match &object.body {
                    ObjectBody::LongArray(values) => Some(Value::Long(values[index])),
                    _ => unreachable!("verified array type"),
                },
                Op::ArrayLoad(ArrayKind::Float) => match &object.body {
                    ObjectBody::FloatArray(values) => Some(Value::Float(values[index])),
                    _ => unreachable!("verified array type"),
                },
                Op::ArrayLoad(ArrayKind::Double) => match &object.body {
                    ObjectBody::DoubleArray(values) => Some(Value::Double(values[index])),
                    _ => unreachable!("verified array type"),
                },
                Op::ArrayLoad(ArrayKind::Reference) => match &object.body {
                    ObjectBody::ReferenceArray(values) => Some(if values[index].0 == 0 {
                        Value::Null
                    } else {
                        Value::Object(values[index])
                    }),
                    _ => unreachable!("verified reference array"),
                },
                Op::ArrayStore(kind) => {
                    if kind == ArrayKind::Reference {
                        let reference = self.frames[current].stack[start + 2];
                        let component = self
                            .program
                            .class_environment
                            .reference_component(object.class)
                            .expect("verified reference array");
                        if !runtime_value_assignable(
                            reference,
                            ValueType::Reference(component),
                            &self.program.class_environment,
                            &self.objects,
                        ) {
                            return self.throw_implicit_exception(
                                ClassId::ArrayStoreException,
                                instruction.pc,
                                owns_monitor,
                            );
                        }
                        let value = match reference {
                            Value::Null => ObjectId(0),
                            Value::Object(id) => id,
                            _ => unreachable!("verified reference array store"),
                        };
                        let ObjectBody::ReferenceArray(values) =
                            &mut heap_object_mut(&mut self.objects, id)
                                .expect("live object")
                                .body
                        else {
                            unreachable!("verified reference array")
                        };
                        values[index] = value;
                    } else {
                        let body = &mut heap_object_mut(&mut self.objects, id)
                            .expect("live object")
                            .body;
                        let value = self.frames[current].stack[start + 2];
                        match (kind, body, value) {
                            (ArrayKind::Int, ObjectBody::IntArray(values), Value::Int(value)) => {
                                values[index] = value
                            }
                            (ArrayKind::Byte, ObjectBody::ByteArray(values), Value::Int(value)) => {
                                values[index] = value as i8
                            }
                            (
                                ArrayKind::Byte,
                                ObjectBody::BooleanArray(values),
                                Value::Int(value),
                            ) => values[index] = value & 1 != 0,
                            (ArrayKind::Char, ObjectBody::CharArray(values), Value::Int(value)) => {
                                values[index] = value as u16
                            }
                            (
                                ArrayKind::Short,
                                ObjectBody::ShortArray(values),
                                Value::Int(value),
                            ) => values[index] = value as i16,
                            (
                                ArrayKind::Long,
                                ObjectBody::LongArray(values),
                                Value::Long(value),
                            ) => values[index] = value,
                            (
                                ArrayKind::Float,
                                ObjectBody::FloatArray(values),
                                Value::Float(value),
                            ) => values[index] = value,
                            (
                                ArrayKind::Double,
                                ObjectBody::DoubleArray(values),
                                Value::Double(value),
                            ) => values[index] = value,
                            _ => unreachable!("verified typed array"),
                        }
                    }
                    None
                }
                _ => unreachable!(),
            };
            let frame = &mut self.frames[current];
            frame.stack.truncate(start);
            if let Some(value) = result {
                frame.stack.push(value);
            }
            frame.position += 1;
            return Step::Advanced { next_pc: self.pc() };
        }

        if let Op::AllocateObject(class) = instruction.op {
            let id = match self.allocate_object(class) {
                Ok(id) => id,
                Err(reason) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            };
            let frame = &mut self.frames[current];
            frame.stack.push(Value::UninitializedObject(id));
            frame.position += 1;
            debug_assert!(
                runtime_stack_words(&frame.stack) <= self.program.methods[frame.method].max_stack
            );
            return Step::Advanced { next_pc: self.pc() };
        }

        let frame = &mut self.frames[current];
        frame.position += 1;
        match instruction.op {
            Op::Math(call) => {
                let start = frame.stack.len() - call.arity();
                let value = call.evaluate(&frame.stack[start..]);
                frame.stack.truncate(start);
                frame.stack.push(value);
            }
            Op::IntToByte | Op::IntToChar | Op::IntToShort | Op::Negate => {
                let Some(Value::Int(value)) = frame.stack.last_mut() else {
                    unreachable!("verified integer unary operand")
                };
                *value = match instruction.op {
                    Op::IntToByte => i32::from(*value as i8),
                    Op::IntToChar => i32::from(*value as u16),
                    Op::IntToShort => i32::from(*value as i16),
                    Op::Negate => value.wrapping_neg(),
                    _ => unreachable!("integer unary instruction"),
                };
            }
            Op::Push(value) => frame.stack.push(Value::Int(value)),
            Op::PushLong(value) => frame.stack.push(Value::Long(value)),
            Op::PushFloat(bits) => frame.stack.push(Value::Float(bits)),
            Op::PushDouble(bits) => frame.stack.push(Value::Double(bits)),
            Op::WideConstant(_) | Op::LoadConstant(_) => {
                unreachable!("constant pool operand was resolved at prepare")
            }
            Op::LoadInt(local) | Op::LoadFloat(local) | Op::LoadReference(local) => frame
                .stack
                .push(frame.locals[local].expect("validated local read")),
            Op::LoadLong(local) | Op::LoadDouble(local) => {
                let value = frame.locals[local].expect("verified wide local");
                debug_assert!(matches!(
                    (instruction.op, value),
                    (Op::LoadLong(_), Value::Long(_)) | (Op::LoadDouble(_), Value::Double(_))
                ));
                debug_assert_eq!(frame.locals[local + 1], None);
                frame.stack.push(value);
            }
            Op::StoreInt(local) | Op::StoreFloat(local) | Op::StoreReference(local) => {
                let value = frame.stack.pop().expect("validated store");
                store_runtime_local(&mut frame.locals, local, value, 1);
            }
            Op::StoreLong(local) | Op::StoreDouble(local) => {
                let value = frame.stack.pop().expect("verified wide store");
                debug_assert!(matches!(
                    (instruction.op, value),
                    (Op::StoreLong(_), Value::Long(_)) | (Op::StoreDouble(_), Value::Double(_))
                ));
                store_runtime_local(&mut frame.locals, local, value, 2);
            }
            Op::PushNull => frame.stack.push(Value::Null),
            Op::Pop
            | Op::Pop2
            | Op::Duplicate
            | Op::Duplicate2
            | Op::DuplicateUnder { .. }
            | Op::Swap => {
                apply_stack_operation(instruction.op, &mut frame.stack, |value| value.is_wide())
                    .expect("verified stack operand layout");
            }
            Op::Increment(local, amount) => {
                let Some(Value::Int(value)) = frame.locals[local] else {
                    unreachable!("validated integer local")
                };
                frame.locals[local] = Some(Value::Int(value.wrapping_add(amount)));
            }
            Op::Add
            | Op::Subtract
            | Op::Multiply
            | Op::Divide
            | Op::Remainder
            | Op::And
            | Op::Or
            | Op::Xor
            | Op::ShiftLeft
            | Op::ShiftRight
            | Op::UnsignedShiftRight => {
                let Some(Value::Int(rhs)) = frame.stack.pop() else {
                    unreachable!("validated RHS")
                };
                let Some(Value::Int(lhs)) = frame.stack.pop() else {
                    unreachable!("validated LHS")
                };
                let value = match instruction.op {
                    Op::Add => lhs.wrapping_add(rhs),
                    Op::Subtract => lhs.wrapping_sub(rhs),
                    Op::Multiply => lhs.wrapping_mul(rhs),
                    // Zero was dispatched before mutation; MIN / -1 wraps in Java.
                    Op::Divide => lhs.wrapping_div(rhs),
                    Op::Remainder => lhs.wrapping_rem(rhs),
                    Op::And => lhs & rhs,
                    Op::Or => lhs | rhs,
                    Op::Xor => lhs ^ rhs,
                    // JVM shift distances use the low five bits, including negatives.
                    Op::ShiftLeft => lhs << (rhs as u32 & 31),
                    Op::ShiftRight => lhs >> (rhs as u32 & 31),
                    Op::UnsignedShiftRight => ((lhs as u32) >> (rhs as u32 & 31)) as i32,
                    _ => unreachable!("integer arithmetic instruction"),
                };
                frame.stack.push(Value::Int(value));
            }
            Op::AddFloat
            | Op::SubtractFloat
            | Op::MultiplyFloat
            | Op::DivideFloat
            | Op::RemainderFloat
            | Op::CompareFloat { .. } => {
                let Some(Value::Float(rhs)) = frame.stack.pop() else {
                    unreachable!("verified float RHS")
                };
                let Some(Value::Float(lhs)) = frame.stack.pop() else {
                    unreachable!("verified float LHS")
                };
                let (lhs, rhs) = (f32::from_bits(lhs), f32::from_bits(rhs));
                let value = match instruction.op {
                    Op::AddFloat => float_result(lhs + rhs),
                    Op::SubtractFloat => float_result(lhs - rhs),
                    Op::MultiplyFloat => float_result(lhs * rhs),
                    Op::DivideFloat => float_result(lhs / rhs),
                    Op::RemainderFloat => float_result(lhs % rhs),
                    Op::CompareFloat { nan_result } => compare_floating(lhs, rhs, nan_result),
                    _ => unreachable!("binary float instruction"),
                };
                frame.stack.push(value);
            }
            Op::NegateFloat
            | Op::IntToFloat
            | Op::LongToFloat
            | Op::FloatToInt
            | Op::FloatToLong
            | Op::NegateDouble
            | Op::IntToDouble
            | Op::LongToDouble
            | Op::FloatToDouble
            | Op::DoubleToInt
            | Op::DoubleToLong
            | Op::DoubleToFloat => {
                let input = frame.stack.last_mut().expect("verified conversion operand");
                *input = match (instruction.op, *input) {
                    (Op::NegateFloat, Value::Float(bits)) => Value::Float(bits ^ 0x8000_0000),
                    (Op::IntToFloat, Value::Int(value)) => Value::Float((value as f32).to_bits()),
                    (Op::LongToFloat, Value::Long(value)) => Value::Float((value as f32).to_bits()),
                    // Rust's saturating, toward-zero casts implement the JVM rules,
                    // including NaN to zero and infinities to the integer endpoints.
                    (Op::FloatToInt, Value::Float(bits)) => Value::Int(f32::from_bits(bits) as i32),
                    (Op::FloatToLong, Value::Float(bits)) => {
                        Value::Long(f32::from_bits(bits) as i64)
                    }
                    (Op::NegateDouble, Value::Double(bits)) => Value::Double(bits ^ (1 << 63)),
                    (Op::IntToDouble, Value::Int(value)) => {
                        Value::Double(f64::from(value).to_bits())
                    }
                    (Op::LongToDouble, Value::Long(value)) => {
                        Value::Double((value as f64).to_bits())
                    }
                    (Op::FloatToDouble, Value::Float(bits)) => {
                        double_result(f64::from(f32::from_bits(bits)))
                    }
                    (Op::DoubleToInt, Value::Double(bits)) => {
                        Value::Int(f64::from_bits(bits) as i32)
                    }
                    (Op::DoubleToLong, Value::Double(bits)) => {
                        Value::Long(f64::from_bits(bits) as i64)
                    }
                    (Op::DoubleToFloat, Value::Double(bits)) => {
                        float_result(f64::from_bits(bits) as f32)
                    }
                    _ => unreachable!("verified floating-point unary instruction"),
                };
            }
            Op::AddDouble
            | Op::SubtractDouble
            | Op::MultiplyDouble
            | Op::DivideDouble
            | Op::RemainderDouble
            | Op::CompareDouble { .. } => {
                let Some(Value::Double(rhs)) = frame.stack.pop() else {
                    unreachable!("verified double RHS")
                };
                let Some(Value::Double(lhs)) = frame.stack.pop() else {
                    unreachable!("verified double LHS")
                };
                let lhs = f64::from_bits(lhs);
                let rhs = f64::from_bits(rhs);
                frame.stack.push(match instruction.op {
                    Op::AddDouble => double_result(lhs + rhs),
                    Op::SubtractDouble => double_result(lhs - rhs),
                    Op::MultiplyDouble => double_result(lhs * rhs),
                    Op::DivideDouble => double_result(lhs / rhs),
                    Op::RemainderDouble => double_result(lhs % rhs),
                    Op::CompareDouble { nan_result } => compare_floating(lhs, rhs, nan_result),
                    _ => unreachable!("verified double binary instruction"),
                });
            }
            Op::AddLong
            | Op::SubtractLong
            | Op::MultiplyLong
            | Op::DivideLong
            | Op::RemainderLong
            | Op::AndLong
            | Op::OrLong
            | Op::XorLong => {
                let Some(Value::Long(rhs)) = frame.stack.pop() else {
                    unreachable!("validated long RHS")
                };
                let Some(Value::Long(lhs)) = frame.stack.pop() else {
                    unreachable!("validated long LHS")
                };
                let value = match instruction.op {
                    Op::AddLong => lhs.wrapping_add(rhs),
                    Op::SubtractLong => lhs.wrapping_sub(rhs),
                    Op::MultiplyLong => lhs.wrapping_mul(rhs),
                    Op::DivideLong => lhs.wrapping_div(rhs),
                    Op::RemainderLong => lhs.wrapping_rem(rhs),
                    Op::AndLong => lhs & rhs,
                    Op::OrLong => lhs | rhs,
                    Op::XorLong => lhs ^ rhs,
                    _ => unreachable!("long arithmetic instruction"),
                };
                frame.stack.push(Value::Long(value));
            }
            Op::ShiftLeftLong | Op::ShiftRightLong | Op::UnsignedShiftRightLong => {
                let Some(Value::Int(distance)) = frame.stack.pop() else {
                    unreachable!("validated long shift distance")
                };
                let Some(Value::Long(value)) = frame.stack.pop() else {
                    unreachable!("validated long shift value")
                };
                let distance = distance as u32 & 63;
                let result = match instruction.op {
                    Op::ShiftLeftLong => value << distance,
                    Op::ShiftRightLong => value >> distance,
                    Op::UnsignedShiftRightLong => ((value as u64) >> distance) as i64,
                    _ => unreachable!("long shift instruction"),
                };
                frame.stack.push(Value::Long(result));
            }
            Op::NegateLong => {
                let Some(Value::Long(value)) = frame.stack.pop() else {
                    unreachable!("validated long negation")
                };
                frame.stack.push(Value::Long(value.wrapping_neg()));
            }
            Op::IntToLong => {
                let Some(Value::Int(value)) = frame.stack.pop() else {
                    unreachable!("validated i2l")
                };
                frame.stack.push(Value::Long(i64::from(value)));
            }
            Op::LongToInt => {
                let Some(Value::Long(value)) = frame.stack.pop() else {
                    unreachable!("validated l2i")
                };
                frame.stack.push(Value::Int(value as i32));
            }
            Op::CompareLong => {
                let Some(Value::Long(rhs)) = frame.stack.pop() else {
                    unreachable!("validated lcmp RHS")
                };
                let Some(Value::Long(lhs)) = frame.stack.pop() else {
                    unreachable!("validated lcmp LHS")
                };
                frame.stack.push(Value::Int(match lhs.cmp(&rhs) {
                    std::cmp::Ordering::Less => -1,
                    std::cmp::Ordering::Equal => 0,
                    std::cmp::Ordering::Greater => 1,
                }));
            }
            Op::ZeroBranch(condition, target) => {
                let Some(Value::Int(value)) = frame.stack.pop() else {
                    unreachable!("validated unary integer branch")
                };
                if condition.test(value, 0) {
                    frame.position = target;
                }
            }
            Op::CompareBranch(condition, target) => {
                let Some(Value::Int(rhs)) = frame.stack.pop() else {
                    unreachable!("validated RHS")
                };
                let Some(Value::Int(lhs)) = frame.stack.pop() else {
                    unreachable!("validated LHS")
                };
                if condition.test(lhs, rhs) {
                    frame.position = target;
                }
            }
            Op::ReferenceCompareBranch(condition, target) => {
                let rhs = frame.stack.pop().expect("validated reference RHS");
                let lhs = frame.stack.pop().expect("validated reference LHS");
                let same_reference = reference_identity(lhs) == reference_identity(rhs);
                let take_branch = match condition {
                    Comparison::Equal => same_reference,
                    Comparison::NotEqual => !same_reference,
                    _ => unreachable!("only reference equality branches are decoded"),
                };
                if take_branch {
                    frame.position = target;
                }
            }
            Op::NullBranch(branch_if_null, target) => {
                let value = frame.stack.pop().expect("validated reference");
                if matches!(value, Value::Null) == branch_if_null {
                    frame.position = target;
                }
            }
            Op::GetStatic(field_id) => {
                let field = &self.program.fields[field_id];
                frame.stack.push(self.static_fields[field.slot]);
            }
            Op::PutStatic(field_id) => {
                let field = &self.program.fields[field_id];
                let value = frame.stack.pop().expect("verified field value");
                self.static_fields[field.slot] = field.normalize_store_value(value);
            }
            Op::GetField(field_id, _) => {
                let Some(Value::Object(id)) = frame.stack.pop() else {
                    unreachable!("verified non-null field receiver")
                };
                let field = &self.program.fields[field_id];
                let value = heap_object(&self.objects, id)
                    .expect("live object")
                    .instance_fields()
                    .expect("validated instance field")[field.slot];
                frame.stack.push(value);
            }
            Op::PutField(field_id, _) => {
                let value = frame.stack.pop().expect("verified field value");
                let Some(Value::Object(id)) = frame.stack.pop() else {
                    unreachable!("verified non-null field receiver")
                };
                let field = &self.program.fields[field_id];
                heap_object_mut(&mut self.objects, id)
                    .expect("live object")
                    .instance_fields_mut()
                    .expect("validated instance field")[field.slot] =
                    field.normalize_store_value(value);
            }
            Op::Goto(target) => frame.position = target,
            Op::Switch(id) => {
                let Some(Value::Int(key)) = frame.stack.pop() else {
                    unreachable!("verified switch key")
                };
                frame.position = self.program.methods[frame.method].switches[id].destination(key);
            }
            Op::ReturnInt
            | Op::ReturnLong
            | Op::ReturnFloat
            | Op::ReturnDouble
            | Op::ReturnReference
            | Op::ReturnVoid
            | Op::Call(_)
            | Op::SessionCall(_)
            | Op::CurrentTimeMillis
            | Op::SystemGc
            | Op::MidletNotify(..)
            | Op::CallInstance(_)
            | Op::InitializeClass(_)
            | Op::InitializeConstants(_)
            | Op::Invoke(_)
            | Op::InvokeSpecial(_)
            | Op::InvokeVirtual(_)
            | Op::InvokeInterface { .. }
            | Op::New(_)
            | Op::NewReferenceArrayConstant(_)
            | Op::NewMultiArrayConstant { .. }
            | Op::CheckCastConstant(_)
            | Op::InstanceOfConstant(_)
            | Op::CheckCast(_)
            | Op::InstanceOf(_)
            | Op::MonitorEnter
            | Op::MonitorExit
            | Op::Throw
            | Op::AllocateObject(_)
            | Op::NewArray(_)
            | Op::NewTypedArray(_)
            | Op::NewMultiArray { .. }
            | Op::ArrayLength
            | Op::ArrayLoad(_)
            | Op::ArrayStore(_)
            | Op::ArrayCopy
            | Op::StringLiteral(_)
            | Op::StringCall(_)
            | Op::StringBuffer(_)
            | Op::Random(_)
            | Op::RandomBoundCheck
            | Op::DoubleText(_)
            | Op::ScalarBits(_)
            | Op::BoxedIntegral(_)
            | Op::StringInit(_)
            | Op::StringBufferInit(_)
            | Op::CommandCall(_)
            | Op::CommandInit(_)
            | Op::RmsCall(_)
            | Op::ClassCall(_)
            | Op::Media(_)
            | Op::TimerCall(_)
            | Op::TimerPoll
            | Op::TimerFinish
            | Op::ByteIo(_)
            | Op::ByteIoInit(_)
            | Op::ByteInputInit(_)
            | Op::DataInputDecode(_)
            | Op::DataOutputEncode(_)
            | Op::PrintEncode(_)
            | Op::JavaThread(_)
            | Op::ThreadInit(_)
            | Op::GameCanvas(_)
            | Op::GameCanvasInit
            | Op::Form(_)
            | Op::Lcdui(_) => {
                unreachable!("handled or rejected before execution")
            }
        }
        debug_assert!(
            runtime_stack_words(&frame.stack) <= self.program.methods[frame.method].max_stack
        );
        Step::Advanced { next_pc: self.pc() }
    }

    /// Guest instruction budget spans every nested call. Failure is terminal
    /// and separately inspectable; budget exhaustion leaves frames resumable.
    pub fn run(&mut self, budget: usize) -> Option<i32> {
        match self.outcome {
            MachineOutcome::Returned(value) => return Some(value),
            MachineOutcome::Running => {}
            MachineOutcome::Failed(_)
            | MachineOutcome::Uncaught(_)
            | MachineOutcome::HostTerminated(_) => return None,
            MachineOutcome::AwaitingHost => return None,
        }
        for _ in 0..budget.min(MAX_RUN_STEPS) {
            match self.step() {
                Step::Returned(value) | Step::AlreadyReturned(value) => return Some(value),
                Step::HostRequested(_)
                | Step::AwaitingHost
                | Step::HostPrecondition(_)
                | Step::HostTerminated(_)
                | Step::AlreadyHostTerminated(_) => return None,
                Step::Failed(_)
                | Step::AlreadyFailed(_)
                | Step::Uncaught(_)
                | Step::MonitorBlocked(_)
                | Step::ClassInitializationBlocked(_)
                | Step::TimerBlocked { .. }
                | Step::AlreadyUncaught(_) => return None,
                Step::Advanced { .. } | Step::GarbageCollected { .. } => {}
            }
        }
        None
    }

    fn begin_host_call(
        &mut self,
        frame_index: usize,
        method_id: usize,
        operation: HostOperation,
        call_site_pc: usize,
    ) -> Step {
        let method = &self.program.methods[method_id];
        debug_assert_eq!(method.native_hook, Some(operation));
        debug_assert_eq!(method.parameters, [ValueType::Int]);
        debug_assert_eq!(method.return_type, ReturnType::Int);
        self.register_host_call(frame_index, operation, call_site_pc)
    }

    fn register_host_call(
        &mut self,
        frame_index: usize,
        operation: HostOperation,
        call_site_pc: usize,
    ) -> Step {
        match self.host_binding {
            HostBindingState::Unbound => {
                return Step::HostPrecondition(HostPreconditionFailure::ActivationRequired)
            }
            HostBindingState::Retired => {
                return Step::HostPrecondition(HostPreconditionFailure::ActivationRetired)
            }
            HostBindingState::Bound { .. } => {}
        }
        if self.next_request_sequence == u64::MAX {
            return Step::HostPrecondition(HostPreconditionFailure::RequestSequenceExhausted);
        }

        let frame = &self.frames[frame_index];
        let Some(Value::Int(argument)) = frame.stack.last().copied() else {
            unreachable!("verified native argument")
        };
        let continuation = self.program.methods[frame.method]
            .instructions
            .get(frame.position + 1)
            .expect("validated native call has a continuation")
            .pc;
        let pending = PendingHostCall {
            operation,
            argument,
            sequence: self.next_request_sequence,
            caller_method: frame.method,
            call_site_pc,
            continuation_pc: continuation,
        };

        let frame = &mut self.frames[frame_index];
        frame.stack.pop();
        frame.position += 1;
        self.next_request_sequence += 1;
        self.pending_host_call = Some(pending);
        self.outcome = MachineOutcome::AwaitingHost;
        Step::HostRequested(
            self.pending_host_request()
                .expect("preflight established live host binding"),
        )
    }
}

fn compare_floating<T: PartialOrd>(left: T, right: T, nan_result: i32) -> Value {
    use std::cmp::Ordering;
    Value::Int(match left.partial_cmp(&right) {
        Some(Ordering::Less) => -1,
        Some(Ordering::Equal) => 0,
        Some(Ordering::Greater) => 1,
        None => nan_result,
    })
}

fn double_result(value: f64) -> Value {
    let bits = if value.is_nan() {
        0x7ff8_0000_0000_0000
    } else {
        value.to_bits()
    };
    Value::Double(bits)
}

fn float_result(value: f32) -> Value {
    // Keep arithmetic-produced NaNs deterministic across host processors.
    let bits = if value.is_nan() {
        0x7fc0_0000
    } else {
        value.to_bits()
    };
    Value::Float(bits)
}

fn push_host_result(
    frame: Option<&mut IntFrame>,
    program: &IntProgram,
    pending: PendingHostCall,
    result: i32,
) -> Result<(), HostEventError> {
    if pending.operation == HostOperation::Echo && result != pending.argument {
        return Err(HostEventError::MismatchedEchoResult);
    }
    let frame = frame.ok_or(HostEventError::NoPendingRequest)?;
    if frame.method != pending.caller_method
        || runtime_stack_words(&frame.stack) >= program.methods[frame.method].max_stack
    {
        return Err(HostEventError::NoPendingRequest);
    }
    frame
        .stack
        .try_reserve(1)
        .map_err(|_| HostEventError::AllocationFailed)?;
    frame.stack.push(Value::Int(result));
    Ok(())
}

impl SchedulerMachine {
    pub(crate) fn uses_current_time_millis(&self) -> bool {
        self.engine
            .program
            .methods
            .iter()
            .flat_map(|method| &method.instructions)
            .any(|instruction| instruction.op == Op::CurrentTimeMillis)
    }

    /// Create every launch context and root frame before any guest instruction
    /// can execute. The input must come from the multi-root reference preparer.
    pub fn new(program: IntProgram) -> Result<Self, PrepareError> {
        Self::new_with_object_record_limit(program, DEFAULT_HEAP_OBJECT_RECORDS)
    }

    pub(crate) fn new_with_object_record_limit(
        program: IntProgram,
        object_record_limit: usize,
    ) -> Result<Self, PrepareError> {
        if object_record_limit != DEFAULT_HEAP_OBJECT_RECORDS
            && (object_record_limit != EXPANDED_MIDLET_HEAP_OBJECT_RECORDS
                || program.class_environment.class(ClassId::Midlet).is_none())
        {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("invalid MIDlet heap profile"),
            ));
        }
        let constructor_class = program.launch_constructor().map(|method| method.owner);
        if constructor_class.is_none()
            && (!(2..=MAX_THREADS).contains(&program.entries.len())
                || program.entries.iter().any(|method_id| {
                    let Some(method) = program.methods.get(*method_id) else {
                        return true;
                    };
                    !method.parameters.is_empty()
                        || method.return_type != ReturnType::Int
                        || !matches!(method.owner, ClassId::User(_))
                        || method.access_flags & 0x0009 != 0x0009
                        || method.constructor
                        || method.native_hook.is_some()
                }))
        {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("invalid scheduler launch plan"),
            ));
        }

        let mut engine =
            IntMachine::without_frames_with_object_record_limit(program, object_record_limit);
        let receiver = constructor_class
            .map(|class| engine.allocate_object(class))
            .transpose()
            .map_err(|_| error(0, PrepareErrorKind::InvalidClassReference))?
            .map(Value::UninitializedObject);
        print_stream::install_standard(&mut engine)
            .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
        if form::uses_alerts(&engine.program) {
            alert_constants::install(&mut engine)?;
        }
        if list::uses(&engine.program) {
            list::install_constant(&mut engine)?;
        }
        let mut contexts = Vec::new();
        contexts
            .try_reserve_exact(MAX_THREADS)
            .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
        let mut ready = VecDeque::new();
        ready
            // At most one queue entry can exist per launch context. Reserve
            // the full bound so waking an entry queue cannot fail halfway.
            .try_reserve_exact(MAX_THREADS)
            .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
        let mut monitors = Vec::new();
        monitors
            .try_reserve_exact(object_record_limit)
            .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
        monitors.resize_with(object_record_limit, || None);
        for (index, root_method) in engine.program.entries.iter().copied().enumerate() {
            let frames = vec![IntFrame::new(
                root_method,
                &engine.program.methods[root_method],
                receiver,
                &[],
                None,
            )];
            let id = u64::try_from(index + 1)
                .map_err(|_| error(0, PrepareErrorKind::UnsupportedMethod("thread ID limit")))?;
            contexts.push(SchedulerContext {
                id,
                root_method,
                guest_thread: None,
                frames,
                blocked: None,
                terminal: None,
            });
            if index > 0 {
                ready.push_back(id);
            }
        }
        let next_thread_id = u64::try_from(engine.program.entries.len())
            .unwrap_or(u64::MAX)
            .saturating_add(1);

        Ok(Self {
            engine,
            contexts,
            monitors,
            ready,
            selected: Some(1),
            remaining_quantum: SCHEDULER_QUANTUM,
            next_thread_id,
            next_timer_sequence: 1,
            ui_foreground_override: Some(false),
            failure: None,
        })
    }

    pub fn thread_count(&self) -> usize {
        self.contexts.len()
    }

    pub(crate) fn bind_host<P: HostIdentityProvider>(
        &mut self,
        provider: &mut P,
    ) -> Result<(), HostBindingError> {
        if self.failure.is_some() {
            return Err(HostBindingError::MachineNotRunning);
        }
        self.engine.bind_host(provider).map(|_| ())
    }

    pub(crate) fn retire_host(&mut self) -> Result<(), HostBindingError> {
        self.engine.retire_host()
    }

    /// Outstanding requests under the current binding, in launch slot order.
    pub fn pending_host_requests(&self) -> impl Iterator<Item = (u64, HostRequest)> + '_ {
        self.contexts.iter().filter_map(|context| {
            let Some(SchedulerBlock::Host(pending)) = context.blocked else {
                return None;
            };
            self.engine
                .host_binding
                .request(pending)
                .map(|request| (context.id, request))
        })
    }

    pub(crate) fn complete_host_request(
        &mut self,
        token: HostToken,
        result: i32,
    ) -> Result<(), HostEventError> {
        let (index, pending) = self.host_request_context(token)?;
        let context = &mut self.contexts[index];
        push_host_result(
            context.frames.last_mut(),
            &self.engine.program,
            pending,
            result,
        )?;
        context.blocked = None;
        self.ready.push_back(context.id);
        if self.selected.is_none() {
            self.select_next();
        }
        Ok(())
    }

    fn host_request_context(
        &self,
        token: HostToken,
    ) -> Result<(usize, PendingHostCall), HostEventError> {
        if self.failure.is_some() {
            return Err(HostEventError::MachineNotRunning);
        }
        let (index, pending) = self
            .contexts
            .iter()
            .enumerate()
            .find_map(|(index, context)| {
                let Some(SchedulerBlock::Host(pending)) = context.blocked else {
                    return None;
                };
                (pending.sequence == token.sequence).then_some((index, pending))
            })
            .ok_or(HostEventError::NoPendingRequest)?;
        self.engine.validate_host_token(token, pending)?;
        Ok((index, pending))
    }

    pub(crate) fn terminate_host_request(
        &mut self,
        token: HostToken,
        outcome: HostTerminalOutcome,
    ) -> Result<(), HostEventError> {
        let (index, _) = self.host_request_context(token)?;
        let context = &self.contexts[index];
        if self.owns_monitor(context.id) {
            return Err(HostEventError::ActiveMonitor);
        }
        if context.frames.iter().any(|frame| {
            self.engine.program.methods[frame.method].constructor
                || frame
                    .locals
                    .iter()
                    .flatten()
                    .chain(&frame.stack)
                    .any(|value| matches!(value, Value::UninitializedObject(_)))
        }) {
            return Err(HostEventError::UnfinishedConstruction);
        }
        let timer = timer::worker_receiver(&self.engine.program, context);
        class_init::fail_frames(
            &self.engine.program,
            &mut self.engine.class_initialization,
            &context.frames,
        );
        let context = &mut self.contexts[index];
        context.frames.clear();
        context.blocked = None;
        context.terminal = Some(SchedulerTerminalOutcome::HostTerminated(outcome));
        if let Some(timer) = timer {
            self.retire_timer_worker(index, timer, true);
        } else {
            self.retire_java_thread(index);
        }
        self.wake_class_initialization_waiters();
        Ok(())
    }

    fn owns_monitor(&self, thread_id: u64) -> bool {
        self.monitors
            .iter()
            .flatten()
            .any(|monitor| monitor.owner_thread == Some(thread_id) && monitor.reentry_count > 0)
    }

    /// Returns the application object after its launch constructor completes.
    pub fn launch_receiver(&self) -> Option<HostObjectHandle> {
        self.launch_receiver_id()
            .map(|id| self.engine.host_handle(id))
    }

    pub(crate) fn launch_receiver_id(&self) -> Option<ObjectId> {
        let owner = self.engine.program.launch_constructor()?.owner;
        let launch = self.contexts.first()?;
        // A throwing constructor can leave usable guest references, but the
        // host launch receiver is available only after a successful launch.
        if launch.id == 1 && launch.terminal != Some(SchedulerTerminalOutcome::ReturnedVoid) {
            return None;
        }
        // Constructor launch reserves the first heap object before executing guest code.
        let object = heap_object(&self.engine.objects, ObjectId(1))?;
        (object.class == owner && object.construction_complete).then_some(ObjectId(1))
    }

    /// Returns the current activation ID for the prepared root slot.
    pub fn thread_id_at(&self, launch_index: usize) -> Option<u64> {
        self.contexts[..self.engine.program.entries.len()]
            .get(launch_index)
            .map(|context| context.id)
    }

    /// Activates a completed root again on the same heap and static store.
    /// The new activation receives a fresh ID and replaces the old outcome.
    pub fn reactivate_root(
        &mut self,
        launch_index: usize,
    ) -> Result<u64, SchedulerActivationError> {
        let method = self
            .engine
            .program
            .entries
            .get(launch_index)
            .copied()
            .ok_or(SchedulerActivationError::InvalidRoot)?;
        if self.engine.program.methods[method].constructor {
            return Err(SchedulerActivationError::InvalidRoot);
        }
        self.activate_frame(launch_index, method, None, &[])
    }

    /// Activates a prepared public or protected instance method on a live object.
    /// An absent argument selects `()V`; an integer argument selects `(I)V`.
    pub fn activate_callback(
        &mut self,
        launch_index: usize,
        receiver: HostObjectHandle,
        name: &[u8],
        argument: Option<i32>,
    ) -> Result<u64, SchedulerActivationError> {
        self.activate_typed_callback(
            launch_index,
            receiver,
            name,
            argument.map_or(CallbackArgument::None, CallbackArgument::Int),
        )
    }

    /// Selects the exact overload represented by the supplied argument.
    pub fn activate_typed_callback(
        &mut self,
        launch_index: usize,
        receiver: HostObjectHandle,
        name: &[u8],
        argument: CallbackArgument,
    ) -> Result<u64, SchedulerActivationError> {
        let receiver = self
            .engine
            .resolve_host_handle(receiver)
            .ok_or(SchedulerActivationError::InvalidReceiver)?;
        let argument = argument.into_owned(self.engine.host_object_scope)?;
        self.activate_typed_callback_owned(launch_index, receiver, name, argument)
    }

    pub(crate) fn activate_typed_callback_owned(
        &mut self,
        launch_index: usize,
        receiver: ObjectId,
        name: &[u8],
        argument: OwnedCallbackArgument,
    ) -> Result<u64, SchedulerActivationError> {
        let (descriptor, arguments, count) = argument.into_frame_arguments();
        if self.engine.ui.is_some()
            && ui::is_canvas_callback((name, descriptor))
            && heap_object(&self.engine.objects, receiver).is_some_and(|o| {
                self.engine
                    .program
                    .class_environment
                    .is_assignable(o.class, ClassId::Canvas)
            })
        {
            return Err(SchedulerActivationError::InvalidContext);
        }
        let method = self.callback_method(receiver, name, descriptor)?;
        self.activate_frame(
            launch_index,
            method,
            Some(Value::Object(receiver)),
            &arguments[..count],
        )
    }

    pub(crate) fn spawn_callback(
        &mut self,
        receiver: HostObjectHandle,
        name: &[u8],
        argument: CallbackArgument,
    ) -> Result<u64, SchedulerActivationError> {
        let receiver = self
            .engine
            .resolve_host_handle(receiver)
            .ok_or(SchedulerActivationError::InvalidReceiver)?;
        let argument = argument.into_owned(self.engine.host_object_scope)?;
        let (descriptor, _, _) = argument.into_frame_arguments();
        if self.engine.ui.is_some()
            && ui::is_canvas_callback((name, descriptor))
            && heap_object(&self.engine.objects, receiver).is_some_and(|o| {
                self.engine
                    .program
                    .class_environment
                    .is_assignable(o.class, ClassId::Canvas)
            })
        {
            return Err(SchedulerActivationError::InvalidContext);
        }
        self.spawn_callback_owned(receiver, name, argument)
    }

    pub(crate) fn spawn_callback_owned(
        &mut self,
        receiver: ObjectId,
        name: &[u8],
        argument: OwnedCallbackArgument,
    ) -> Result<u64, SchedulerActivationError> {
        let (descriptor, arguments, count) = argument.into_frame_arguments();
        self.spawn_callback_from_args(receiver, name, descriptor, &arguments[..count])
    }

    fn spawn_callback_from_args(
        &mut self,
        receiver: ObjectId,
        name: &[u8],
        descriptor: &[u8],
        arguments: &[Value],
    ) -> Result<u64, SchedulerActivationError> {
        if self.failure.is_some() {
            return Err(SchedulerActivationError::ExecutionFailed);
        }
        if self.contexts.len() == MAX_THREADS {
            return Err(SchedulerActivationError::ContextLimit);
        }
        let method = self.callback_method(receiver, name, descriptor)?;
        let context = self.prepare_activation(method, Some(Value::Object(receiver)), arguments)?;
        let id = context.id;
        self.contexts.push(context);
        self.enqueue_activation(id);
        Ok(id)
    }

    pub(crate) fn retire_callback(&mut self, id: u64) -> Result<(), SchedulerActivationError> {
        let index = self
            .context_index(id)
            .filter(|&index| index >= self.engine.program.entries.len())
            .ok_or(SchedulerActivationError::InvalidContext)?;
        if self.contexts[index].terminal.is_none() {
            return Err(SchedulerActivationError::ContextStillActive);
        }
        self.contexts.remove(index);
        Ok(())
    }

    fn callback_method(
        &self,
        receiver: ObjectId,
        name: &[u8],
        descriptor: &[u8],
    ) -> Result<usize, SchedulerActivationError> {
        let object = heap_object(&self.engine.objects, receiver)
            .filter(|object| object.construction_complete)
            .ok_or(SchedulerActivationError::InvalidReceiver)?;
        prepared_callback(&self.engine.program, object.class, name, descriptor)
            .ok_or(SchedulerActivationError::UnpreparedCallback)
    }

    fn activate_frame(
        &mut self,
        launch_index: usize,
        root_method: usize,
        receiver: Option<Value>,
        arguments: &[Value],
    ) -> Result<u64, SchedulerActivationError> {
        if self.failure.is_some() {
            return Err(SchedulerActivationError::ExecutionFailed);
        }
        let context = self.contexts[..self.engine.program.entries.len()]
            .get(launch_index)
            .ok_or(SchedulerActivationError::InvalidRoot)?;
        if context.terminal.is_none() {
            return Err(SchedulerActivationError::RootStillActive);
        }
        if self.engine.program.methods[context.root_method].constructor
            && context.terminal != Some(SchedulerTerminalOutcome::ReturnedVoid)
        {
            return Err(SchedulerActivationError::InvalidContext);
        }
        let context = self.prepare_activation(root_method, receiver, arguments)?;
        let id = context.id;
        self.contexts[launch_index] = context;
        self.enqueue_activation(id);
        Ok(id)
    }

    fn prepare_activation(
        &self,
        root_method: usize,
        receiver: Option<Value>,
        arguments: &[Value],
    ) -> Result<SchedulerContext, SchedulerActivationError> {
        let method = &self.engine.program.methods[root_method];
        if arguments.len() != method.parameters.len()
            || arguments
                .iter()
                .copied()
                .zip(method.parameters.iter().copied())
                .any(|(value, expected)| {
                    validate_typed_value(
                        value,
                        expected,
                        &self.engine.program,
                        &self.engine.objects,
                    )
                    .is_err()
                })
        {
            return Err(SchedulerActivationError::InvalidArgument);
        }
        if self
            .contexts
            .iter()
            .map(|context| context.frames.len())
            .sum::<usize>()
            + self.engine.frames.len()
            >= MAX_FRAMES
        {
            return Err(SchedulerActivationError::FrameLimit);
        }
        self.next_thread_id
            .checked_add(1)
            .ok_or(SchedulerActivationError::IdExhausted)?;
        let mut frames = Vec::new();
        frames
            .try_reserve_exact(1)
            .map_err(|_| SchedulerActivationError::AllocationFailed)?;
        frames.push(IntFrame::new(
            root_method,
            &self.engine.program.methods[root_method],
            receiver,
            arguments,
            None,
        ));
        Ok(SchedulerContext {
            id: self.next_thread_id,
            root_method,
            guest_thread: None,
            frames,
            blocked: None,
            terminal: None,
        })
    }

    fn enqueue_activation(&mut self, id: u64) {
        self.next_thread_id += 1;
        self.ready.push_back(id);
        if self.selected.is_none() {
            self.select_next();
        }
    }

    pub fn thread_state(&self, thread_id: u64) -> Option<SchedulerThreadState> {
        let context = self.context(thread_id)?;
        if let Some(outcome) = context.terminal {
            Some(SchedulerThreadState::Terminated(outcome))
        } else if self.selected == Some(thread_id) {
            Some(SchedulerThreadState::Running)
        } else {
            Some(match context.blocked {
                Some(SchedulerBlock::Monitor(object)) => {
                    SchedulerThreadState::BlockedOnMonitor(object)
                }
                Some(SchedulerBlock::ClassInitialization(class)) => {
                    SchedulerThreadState::WaitingForClassInitialization(class)
                }
                Some(SchedulerBlock::Timer { deadline, .. }) => {
                    SchedulerThreadState::WaitingForTimer { deadline }
                }
                Some(SchedulerBlock::Host(_)) => SchedulerThreadState::WaitingForHost,
                None => SchedulerThreadState::Ready,
            })
        }
    }

    pub fn thread_frames(&self, thread_id: u64) -> Option<&[IntFrame]> {
        Some(&self.context(thread_id)?.frames)
    }

    pub fn thread_root_method(&self, thread_id: u64) -> Option<usize> {
        Some(self.context(thread_id)?.root_method)
    }

    pub(crate) fn launch_method_signature(&self, launch_index: usize) -> Option<(&[u8], &[u8])> {
        let id = self.thread_id_at(launch_index)?;
        let method = self
            .engine
            .program
            .methods
            .get(self.thread_root_method(id)?)?;
        Some((&method.name, &method.descriptor))
    }

    pub(crate) fn is_runtime_exception(&self, id: ObjectId) -> bool {
        self.object_is_assignable(id, ClassId::RuntimeException)
    }

    pub(crate) fn uses_midlet_notifications(&self) -> bool {
        uses_midlet_notifications(&self.engine.program)
    }

    pub(crate) fn supports_midlet_notification(&self, requested: MidletNotification) -> bool {
        self.engine.program.methods.iter().flat_map(|method| &method.instructions)
            .any(|instruction| matches!(instruction.op, Op::MidletNotify(notification, _) if notification == requested))
    }

    pub(crate) fn is_midlet_state_change_exception(&self, id: ObjectId) -> bool {
        self.object_is_assignable(id, ClassId::MidletStateChangeException)
    }

    fn object_is_assignable(&self, id: ObjectId, class: ClassId) -> bool {
        heap_object(&self.engine.objects, id).is_some_and(|object| {
            self.engine
                .program
                .class_environment
                .is_class_assignable(object.class, class)
        })
    }

    pub(crate) fn midlet_instance_count(&self) -> usize {
        self.engine
            .objects
            .iter()
            .filter(|object| {
                self.engine
                    .program
                    .class_environment
                    .is_class_assignable(object.class, ClassId::Midlet)
            })
            .count()
    }

    pub(crate) fn launch_callback_is_selected(&self, launch_index: usize) -> bool {
        let Some(receiver) = self.launch_receiver_id() else {
            return false;
        };
        let Some(id) = self.thread_id_at(launch_index) else {
            return false;
        };
        let Some(method) = self.thread_root_method(id) else {
            return false;
        };
        let root = &self.engine.program.methods[method];
        self.callback_method(receiver, &root.name, &root.descriptor) == Ok(method)
    }

    pub fn method_owner_name(&self, method_id: usize) -> Option<&[u8]> {
        self.engine.method_owner_name(method_id)
    }

    pub fn thread_frame_owner_name(&self, thread_id: u64, depth: usize) -> Option<&[u8]> {
        let frame = self.context(thread_id)?.frames.get(depth)?;
        self.engine.method_owner_name(frame.method)
    }

    fn object_id(&self, handle: HostObjectHandle) -> Option<ObjectId> {
        self.engine.resolve_host_handle(handle)
    }

    pub fn object_class_name(&self, handle: HostObjectHandle) -> Option<&[u8]> {
        self.engine.object_class_name(self.object_id(handle)?)
    }

    pub fn static_field_for_class(
        &self,
        class_name: &[u8],
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<Value> {
        self.engine
            .static_field_for_class(class_name, name, descriptor)
    }

    pub fn instance_field_for_class(
        &self,
        handle: HostObjectHandle,
        class_name: &[u8],
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<Value> {
        self.engine
            .instance_field_for_class(self.object_id(handle)?, class_name, name, descriptor)
    }

    pub fn thread_frame_pc(&self, thread_id: u64, depth: usize) -> Option<usize> {
        let frame = self.context(thread_id)?.frames.get(depth)?;
        let method = self.engine.program.methods.get(frame.method)?;
        Some(
            method
                .instructions
                .get(frame.position)
                .map_or(method.code_len, |instruction| instruction.pc),
        )
    }

    pub fn thread_frame_method_signature(
        &self,
        thread_id: u64,
        depth: usize,
    ) -> Option<(&[u8], &[u8])> {
        let frame = self.context(thread_id)?.frames.get(depth)?;
        let method = self.engine.program.methods.get(frame.method)?;
        Some((&method.name, &method.descriptor))
    }

    /// Returns a scoped handle when the selected local currently contains an
    /// initialized guest object reference.
    pub fn thread_frame_local_object(
        &self,
        thread_id: u64,
        depth: usize,
        local_index: usize,
    ) -> Option<HostObjectHandle> {
        let value = self
            .context(thread_id)?
            .frames
            .get(depth)?
            .locals
            .get(local_index)
            .copied()??;
        let Value::Object(id) = value else {
            return None;
        };
        Some(self.engine.host_handle(id))
    }

    pub fn thread_terminal_outcome(&self, thread_id: u64) -> Option<SchedulerTerminalOutcome> {
        self.context(thread_id)?.terminal
    }

    /// Returns a scoped handle for a thread's uncaught exception when it has
    /// terminated with one.
    pub fn thread_uncaught_exception(&self, thread_id: u64) -> Option<HostObjectHandle> {
        let SchedulerTerminalOutcome::Uncaught(id) = self.thread_terminal_outcome(thread_id)?
        else {
            return None;
        };
        Some(self.engine.host_handle(id))
    }

    pub fn selected_thread_id(&self) -> Option<u64> {
        self.selected
    }

    pub fn remaining_quantum(&self) -> u8 {
        self.remaining_quantum
    }

    /// Earliest registered deadline, including due timers awaiting the next step.
    pub fn next_timer_deadline(&self) -> Option<u64> {
        self.contexts
            .iter()
            .filter_map(|context| match context.blocked {
                Some(SchedulerBlock::Timer { deadline, .. }) => Some(deadline),
                _ => None,
            })
            .chain(self.alert_deadline())
            .chain(media::player_deadlines(&self.engine.objects))
            .min()
    }

    pub fn ready_order(&self) -> impl Iterator<Item = u64> + '_ {
        self.ready.iter().copied()
    }

    pub fn failure(&self) -> Option<SchedulerFailure> {
        self.failure
    }

    pub fn object_count(&self) -> usize {
        self.engine.object_count()
    }

    /// Borrows an int array from the shared scheduler heap.
    pub fn int_array(&self, handle: HostObjectHandle) -> Option<&[i32]> {
        self.engine.int_array(self.object_id(handle)?)
    }

    /// Borrows the image on the shared heap without granting mutable host access.
    pub fn image(&self, handle: HostObjectHandle) -> Option<&RasterImage> {
        self.engine.image(self.object_id(handle)?)
    }

    pub fn graphics_target(&self, handle: HostObjectHandle) -> Option<HostObjectHandle> {
        self.engine
            .graphics_target(self.object_id(handle)?)
            .map(|id| self.engine.host_handle(id))
    }

    pub fn graphics_state(&self, handle: HostObjectHandle) -> Option<&GraphicsState> {
        self.engine.graphics_state(self.object_id(handle)?)
    }

    /// Borrows a signed byte array from the shared scheduler heap.
    pub fn byte_array(&self, handle: HostObjectHandle) -> Option<&[i8]> {
        self.engine.byte_array(self.object_id(handle)?)
    }

    pub fn char_array(&self, handle: HostObjectHandle) -> Option<&[u16]> {
        self.engine
            .char_array(self.engine.resolve_host_handle(handle)?)
    }

    pub fn static_field(&self, name: &[u8], descriptor: &[u8]) -> Option<Value> {
        self.engine.static_field(name, descriptor)
    }

    pub fn static_object_field(&self, name: &[u8], descriptor: &[u8]) -> Option<HostObjectHandle> {
        let Value::Object(id) = self.static_field(name, descriptor)? else {
            return None;
        };
        Some(self.engine.host_handle(id))
    }

    pub fn static_object_field_for_class(
        &self,
        class_name: &[u8],
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<HostObjectHandle> {
        let Value::Object(id) = self.static_field_for_class(class_name, name, descriptor)? else {
            return None;
        };
        Some(self.engine.host_handle(id))
    }

    pub fn instance_field(
        &self,
        handle: HostObjectHandle,
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<Value> {
        self.engine
            .instance_field(self.object_id(handle)?, name, descriptor)
    }

    pub fn instance_object_field(
        &self,
        handle: HostObjectHandle,
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<HostObjectHandle> {
        let Value::Object(id) = self.instance_field(handle, name, descriptor)? else {
            return None;
        };
        Some(self.engine.host_handle(id))
    }

    pub fn throwable_trace(&self, handle: HostObjectHandle) -> Option<&[ThrowableTraceFrame]> {
        self.engine.throwable_trace(self.object_id(handle)?)
    }

    pub fn exception_class_name(&self, handle: HostObjectHandle) -> Option<&'static str> {
        self.engine.exception_class_name(self.object_id(handle)?)
    }

    /// Return the logical owner of a complete object, or `None` when unowned.
    pub fn monitor_owner(&self, handle: HostObjectHandle) -> Option<u64> {
        let object = self.object_id(handle)?;
        let index = object_index(&self.engine.objects, object)?;
        self.engine.objects.get(index)?;
        self.monitors.get(index)?.as_ref()?.owner_thread
    }

    /// Return an object's monitor recursion count; zero means currently unowned.
    pub fn monitor_reentry_count(&self, handle: HostObjectHandle) -> Option<u32> {
        let object = self.object_id(handle)?;
        let index = object_index(&self.engine.objects, object)?;
        self.engine.objects.get(index)?;
        Some(
            self.monitors
                .get(index)?
                .as_ref()
                .map_or(0, |monitor| monitor.reentry_count),
        )
    }

    /// Return blocked entrants in their deterministic FIFO wake order.
    pub fn monitor_entry_order(&self, handle: HostObjectHandle) -> Option<Vec<u64>> {
        let object = self.object_id(handle)?;
        let index = object_index(&self.engine.objects, object)?;
        self.engine.objects.get(index)?;
        Some(
            self.monitors
                .get(index)?
                .as_ref()
                .map_or_else(Vec::new, |monitor| {
                    monitor.entry_queue.iter().copied().collect()
                }),
        )
    }

    /// Execute exactly one guest instruction from the selected context.
    pub fn step(&mut self) -> SchedulerStep {
        self.step_with_session(None)
    }

    pub(crate) fn step_with_session(
        &mut self,
        mut services: Option<&mut dyn SessionServiceHandler>,
    ) -> SchedulerStep {
        if let Some(failure) = self.failure {
            return SchedulerStep::AlreadyFailed(failure);
        }
        let need = self
            .selected
            .and_then(|id| self.context(id))
            .and_then(|context| context.frames.last())
            .and_then(|frame| gc::allocation_need(&self.engine, frame, services.as_deref()));
        let pressure = need.is_some_and(|need| gc::under_pressure(&self.engine, need))
            || services.is_some()
                && self.ui_work_ready()
                && gc::under_pressure(&self.engine, gc::AllocationNeed::Object);
        if pressure || gc::incomplete_cleanup(&mut self.engine) {
            match self.engine.plan_collection(&self.contexts, &self.monitors) {
                Ok(plan) if plan.reclaimed > 0 && (pressure || plan.reclaims_incomplete) => {
                    let objects = plan.reclaimed;
                    self.engine.apply_collection(plan, &mut self.monitors);
                    return SchedulerStep::GarbageCollected { objects };
                }
                Ok(_) => {}
                Err(reason) => {
                    let thread_id = self.selected.unwrap_or(1);
                    let frame = self
                        .context(thread_id)
                        .and_then(|context| context.frames.last());
                    let method_id = frame.map_or(self.engine.program.entry, |frame| frame.method);
                    let pc = frame.map_or(0, |frame| {
                        self.engine.program.methods[frame.method].instructions[frame.position].pc
                    });
                    let failure = SchedulerFailure {
                        thread_id,
                        method_id,
                        pc,
                        reason,
                    };
                    self.failure = Some(failure);
                    return SchedulerStep::ExecutionFailed(failure);
                }
            }
        }
        if let Some(handler) = services.as_deref_mut() {
            let now = handler.now_nanos();
            self.wake_due_timers(now);
            let media = if media::uses(&self.engine.program) {
                self.pump_media(now)
            } else {
                Ok(())
            };
            if let Err(reason) = media.and_then(|()| self.pump_ui(handler)) {
                let failure = SchedulerFailure {
                    thread_id: self.selected.unwrap_or(1),
                    method_id: self.engine.program.entry,
                    pc: 0,
                    reason,
                };
                self.failure = Some(failure);
                return SchedulerStep::ExecutionFailed(failure);
            }
        }
        let Some(thread_id) = self.selected else {
            return if self
                .contexts
                .iter()
                .all(|context| context.terminal.is_some())
                && !media::has_playing(&self.engine.objects)
            {
                SchedulerStep::Complete
            } else {
                SchedulerStep::Quiescent
            };
        };
        let Some(context_index) = self.context_index(thread_id) else {
            unreachable!("selected scheduler ID resolves to one context")
        };
        let context = &self.contexts[context_index];
        let frame = context
            .frames
            .last()
            .expect("live context has a root frame");
        let method_id = frame.method;
        let method = &self.engine.program.methods[method_id];
        let instruction = &method.instructions[frame.position];
        let op = class_init::entry_class(&self.engine.program, frame)
            .filter(|class| {
                let status = self.engine.class_initialization[class];
                status != class_init::Status::Initialized
                    && status != class_init::Status::Initializing(thread_id)
            })
            .map_or(instruction.op, Op::InitializeClass);
        let pc = instruction.pc;
        let reserved_frames = self
            .contexts
            .iter()
            .filter(|context| context.id != thread_id && context.terminal.is_none())
            .map(|context| context.frames.len())
            .sum();
        let owns_monitor = self.owns_monitor(thread_id);
        let worker = timer::worker_receiver(&self.engine.program, context);
        let guest_thread = context.guest_thread;

        self.engine.frames = std::mem::take(&mut self.contexts[context_index].frames);
        debug_assert_eq!(self.engine.outcome, MachineOutcome::Running);
        use java_thread::ThreadCall::{Sleep, Start, Yield};
        let (result, yielded) = if let Op::JavaThread(call @ (Start | Yield | Sleep)) = op {
            let now = services.as_deref().map(SessionServiceHandler::now_nanos);
            self.step_java_thread(call, pc, owns_monitor, now)
        } else if matches!(op, Op::TimerCall(_) | Op::TimerPoll | Op::TimerFinish) {
            let now = services.as_deref().map(SessionServiceHandler::now_nanos);
            (self.step_timer(op, pc, owns_monitor, now), false)
        } else if op == Op::ReturnVoid
            && self.engine.frames.len() == 1
            && worker.is_some_and(|timer| self.rearm_timer_worker(timer))
        {
            (
                Step::Advanced {
                    next_pc: self.engine.pc(),
                },
                false,
            )
        } else {
            let mut scheduler_context = SchedulerInstructionContext {
                thread_id,
                guest_thread,
                contexts: &self.contexts,
                owns_monitor,
                monitors: &mut self.monitors,
                next_timer_sequence: &mut self.next_timer_sequence,
                session_services: services,
            };
            (
                self.engine
                    .step_with_scheduler_context(reserved_frames, Some(&mut scheduler_context)),
                false,
            )
        };
        self.contexts[context_index].frames = std::mem::take(&mut self.engine.frames);
        self.wake_class_initialization_waiters();

        match result {
            // A void activation completes when its root frame returns.
            Step::Advanced { .. } if self.contexts[context_index].frames.is_empty() => {
                self.contexts[context_index].terminal =
                    Some(SchedulerTerminalOutcome::ReturnedVoid);
                self.finish_selected(thread_id);
                if let Some(timer) = worker {
                    self.retire_timer_worker(context_index, timer, false);
                } else {
                    self.retire_java_thread(context_index);
                }
                SchedulerStep::ReturnedVoid {
                    thread_id,
                    method_id,
                    pc,
                }
            }
            Step::Advanced { .. } => {
                self.engine.outcome = MachineOutcome::Running;
                self.wake_released_monitors();
                if yielded {
                    self.finish_selected(thread_id);
                    if self.selected.is_some() {
                        self.ready.push_back(thread_id);
                    } else {
                        self.selected = Some(thread_id);
                        self.remaining_quantum = SCHEDULER_QUANTUM;
                    }
                } else {
                    self.consume_quantum(thread_id);
                }
                SchedulerStep::Advanced {
                    thread_id,
                    method_id,
                    pc,
                }
            }
            Step::MonitorBlocked(object) => {
                self.engine.outcome = MachineOutcome::Running;
                self.contexts[context_index].blocked = Some(SchedulerBlock::Monitor(object));
                self.finish_selected(thread_id);
                SchedulerStep::MonitorBlocked {
                    thread_id,
                    method_id,
                    pc,
                    object,
                }
            }
            Step::ClassInitializationBlocked(class_index) => {
                self.engine.outcome = MachineOutcome::Running;
                self.contexts[context_index].blocked =
                    Some(SchedulerBlock::ClassInitialization(class_index));
                self.finish_selected(thread_id);
                SchedulerStep::ClassInitializationBlocked {
                    thread_id,
                    method_id,
                    pc,
                    class_index,
                }
            }
            Step::TimerBlocked { deadline, sequence } => {
                self.contexts[context_index].blocked =
                    Some(SchedulerBlock::Timer { deadline, sequence });
                self.finish_selected(thread_id);
                SchedulerStep::TimerBlocked {
                    thread_id,
                    method_id,
                    pc,
                    deadline,
                }
            }
            Step::Returned(value) => {
                self.engine.outcome = MachineOutcome::Running;
                self.contexts[context_index].terminal =
                    Some(SchedulerTerminalOutcome::Returned(value));
                self.finish_selected(thread_id);
                SchedulerStep::Returned {
                    thread_id,
                    method_id,
                    pc,
                    value,
                }
            }
            Step::Uncaught(object) => {
                self.engine.outcome = MachineOutcome::Running;
                self.contexts[context_index].terminal =
                    Some(SchedulerTerminalOutcome::Uncaught(object));
                self.finish_selected(thread_id);
                if let Some(timer) = worker {
                    self.retire_timer_worker(context_index, timer, true);
                } else {
                    self.retire_java_thread(context_index);
                }
                SchedulerStep::Uncaught {
                    thread_id,
                    method_id,
                    pc,
                    object: self.engine.host_handle(object),
                }
            }
            Step::Failed(reason) => {
                self.engine.outcome = MachineOutcome::Running;
                let failure = SchedulerFailure {
                    thread_id,
                    method_id,
                    pc,
                    reason,
                };
                self.failure = Some(failure);
                SchedulerStep::ExecutionFailed(failure)
            }
            Step::HostRequested(request) => {
                let pending = self
                    .engine
                    .pending_host_call
                    .take()
                    .expect("registered host request");
                self.engine.outcome = MachineOutcome::Running;
                self.contexts[context_index].blocked = Some(SchedulerBlock::Host(pending));
                self.finish_selected(thread_id);
                SchedulerStep::HostRequested { thread_id, request }
            }
            Step::HostPrecondition(reason) => {
                SchedulerStep::HostPrecondition(SchedulerHostPrecondition {
                    thread_id,
                    method_id,
                    pc,
                    reason,
                })
            }
            Step::GarbageCollected { .. }
            | Step::AwaitingHost
            | Step::HostTerminated(_)
            | Step::AlreadyHostTerminated(_)
            | Step::AlreadyReturned(_)
            | Step::AlreadyFailed(_)
            | Step::AlreadyUncaught(_) => {
                unreachable!("scheduler handles pending host calls per context")
            }
        }
    }

    /// Run at most the requested number of guest instructions.
    pub fn run(&mut self, budget: usize) -> SchedulerRunStop {
        self.run_with(budget, Self::step)
    }

    pub(crate) fn run_with_session(
        &mut self,
        budget: usize,
        services: &mut dyn SessionServiceHandler,
    ) -> SchedulerRunStop {
        let stop = self.run_with(budget, |machine| {
            machine.step_with_session(Some(&mut *services))
        });
        if stop == SchedulerRunStop::Complete
            && self.engine.ui.is_some()
            && services.ui_input().is_some()
        {
            SchedulerRunStop::BudgetExhausted
        } else {
            stop
        }
    }

    fn run_with(
        &mut self,
        budget: usize,
        mut step: impl FnMut(&mut Self) -> SchedulerStep,
    ) -> SchedulerRunStop {
        for _ in 0..budget.min(MAX_RUN_STEPS) {
            match step(self) {
                SchedulerStep::GarbageCollected { .. }
                | SchedulerStep::Advanced { .. }
                | SchedulerStep::Returned { .. }
                | SchedulerStep::ReturnedVoid { .. }
                | SchedulerStep::Uncaught { .. }
                | SchedulerStep::HostRequested { .. }
                | SchedulerStep::TimerBlocked { .. }
                | SchedulerStep::MonitorBlocked { .. }
                | SchedulerStep::ClassInitializationBlocked { .. } => {}
                SchedulerStep::ExecutionFailed(failure) | SchedulerStep::AlreadyFailed(failure) => {
                    return SchedulerRunStop::ExecutionFailed(failure)
                }
                SchedulerStep::HostPrecondition(reason) => {
                    return SchedulerRunStop::HostPrecondition(reason)
                }
                SchedulerStep::Paused => return SchedulerRunStop::Paused,
                SchedulerStep::Quiescent => return SchedulerRunStop::Quiescent,
                SchedulerStep::Complete => return SchedulerRunStop::Complete,
            }
        }
        if let Some(failure) = self.failure {
            SchedulerRunStop::ExecutionFailed(failure)
        } else if self.selected.is_none() && self.ui_work_ready() {
            SchedulerRunStop::BudgetExhausted
        } else if self.selected.is_none() {
            if self
                .contexts
                .iter()
                .all(|context| context.terminal.is_some())
                && !media::has_playing(&self.engine.objects)
            {
                SchedulerRunStop::Complete
            } else {
                SchedulerRunStop::Quiescent
            }
        } else {
            SchedulerRunStop::BudgetExhausted
        }
    }

    /// Encode a bounded scheduler image at the current instruction boundary.
    pub fn checkpoint(&self) -> Result<Vec<u8>, CheckpointError> {
        if self.failure.is_some() {
            return Err(CheckpointError::UnsupportedState);
        }
        let identity = self
            .engine
            .program
            .checkpoint_identity
            .as_ref()
            .ok_or(CheckpointError::UnboundProgram)?;
        validate_scheduler_checkpoint_state(
            &self.engine.program,
            identity,
            self.engine.object_record_limit,
            SchedulerCheckpointState {
                ui: self.engine.ui.as_ref(),
                static_fields: &self.engine.static_fields,
                objects: &self.engine.objects,
                monitors: &self.monitors,
                contexts: &self.contexts,
                ready: &self.ready,
                selected: self.selected,
                remaining_quantum: self.remaining_quantum,
                next_thread_id: self.next_thread_id,
                next_timer_sequence: self.next_timer_sequence,
                next_request_sequence: self.engine.next_request_sequence,
            },
        )?;
        encode_scheduler_checkpoint(self, identity)
    }

    /// Decode and validate the whole candidate before replacing any scheduler
    /// state. An invalid image leaves the target timeline unchanged.
    pub fn restore_checkpoint(&mut self, image: &[u8]) -> Result<(), CheckpointError> {
        self.restore_checkpoint_with_context(image, None, None, None, None)
    }

    pub(crate) fn restore_checkpoint_with_context(
        &mut self,
        image: &[u8],
        now_nanos: Option<u64>,
        records: Option<&crate::session::SessionRecords>,
        archive: Option<&PackageArchive<'_>>,
        provider: Option<&mut dyn HostIdentityProvider>,
    ) -> Result<(), CheckpointError> {
        if self.engine.host_binding == HostBindingState::Retired {
            return Err(CheckpointError::TargetRetired);
        }
        let identity = self
            .engine
            .program
            .checkpoint_identity
            .as_ref()
            .ok_or(CheckpointError::UnboundProgram)?;
        let mut candidate = decode_scheduler_checkpoint(
            &self.engine.program,
            identity,
            image,
            self.engine.object_record_limit,
        )?;
        package_input::restore_backing(&mut candidate.objects, archive)?;
        class_init::validate(
            &self.engine.program,
            &candidate.class_initialization,
            candidate
                .contexts
                .iter()
                .map(|c| (c.id, c.frames.as_slice(), c.blocked)),
        )?;
        rms::validate_records(&candidate.objects, records)?;
        class_init::validate_static_fields(
            &self.engine.program,
            &candidate.class_initialization,
            &candidate.static_fields,
        )?;
        validate_scheduler_checkpoint_state(
            &self.engine.program,
            identity,
            self.engine.object_record_limit,
            SchedulerCheckpointState {
                ui: candidate.ui.as_ref(),
                static_fields: &candidate.static_fields,
                objects: &candidate.objects,
                monitors: &candidate.monitors,
                contexts: &candidate.contexts,
                ready: &candidate.ready,
                selected: candidate.selected,
                remaining_quantum: candidate.remaining_quantum,
                next_thread_id: candidate.next_thread_id,
                next_timer_sequence: candidate.next_timer_sequence,
                next_request_sequence: candidate.next_request_sequence,
            },
        )?;

        if let Some(now) = now_nanos {
            ui::validate_alert_clock(candidate.ui.as_ref(), &candidate.objects, now)?;
            if !media::valid_clock(&candidate.objects, now) {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            for context in &candidate.contexts {
                if let Some(SchedulerBlock::Timer { deadline, .. }) = context.blocked {
                    if deadline.saturating_sub(now) > i32::MAX as u64
                        && !thread_scheduler::is_sleep_continuation(
                            &self.engine.program,
                            context.frames.last().expect("validated blocked frame"),
                        )
                        && !timer::is_poll(
                            &self.engine.program,
                            context.frames.last().expect("validated blocked frame"),
                        )
                    {
                        return Err(CheckpointError::InvalidEncoding);
                    }
                }
            }
        }

        let has_pending = candidate
            .contexts
            .iter()
            .any(|context| matches!(context.blocked, Some(SchedulerBlock::Host(_))));
        let binding = self
            .engine
            .host_binding
            .for_restore(has_pending, provider)?;

        self.engine.ui = candidate.ui;
        self.engine.static_fields = candidate.static_fields;
        self.engine.class_initialization = candidate.class_initialization;
        self.engine.objects = candidate.objects;
        self.engine.next_object_id = candidate.next_object_id;
        self.engine.incomplete_scan_from = candidate.next_object_id;
        self.monitors = candidate.monitors;
        self.contexts = candidate.contexts;
        self.ready = candidate.ready;
        self.selected = candidate.selected;
        self.remaining_quantum = candidate.remaining_quantum;
        self.next_thread_id = candidate.next_thread_id;
        self.next_timer_sequence = candidate.next_timer_sequence;
        self.failure = None;
        self.engine.frames.clear();
        self.engine.outcome = MachineOutcome::Running;
        self.engine.pending_host_call = None;
        self.engine.next_request_sequence = candidate.next_request_sequence;
        self.engine.host_binding = binding;
        self.engine.host_object_scope = next_host_object_scope();
        Ok(())
    }

    fn context(&self, thread_id: u64) -> Option<&SchedulerContext> {
        self.contexts.iter().find(|context| context.id == thread_id)
    }

    fn context_index(&self, thread_id: u64) -> Option<usize> {
        self.contexts
            .iter()
            .position(|context| context.id == thread_id)
    }

    fn consume_quantum(&mut self, thread_id: u64) {
        debug_assert_eq!(self.selected, Some(thread_id));
        self.remaining_quantum -= 1;
        if self.remaining_quantum == 0 {
            self.ready.push_back(thread_id);
            self.select_next();
        }
    }

    fn finish_selected(&mut self, thread_id: u64) {
        debug_assert_eq!(self.selected, Some(thread_id));
        self.selected = None;
        self.remaining_quantum = 0;
        self.select_next();
    }

    fn select_next(&mut self) {
        self.selected = if self.ready.len() > 1 && java_thread::has_priorities(&self.engine.program)
        {
            let index = self
                .ready
                .iter()
                .enumerate()
                .max_by_key(|&(index, thread)| {
                    let priority = self
                        .context(*thread)
                        .and_then(|context| context.guest_thread)
                        .and_then(|id| {
                            java_thread::priority(&self.engine.program, &self.engine.objects, id)
                        })
                        .unwrap_or(java_thread::NORM_PRIORITY);
                    (priority, std::cmp::Reverse(index))
                })
                .map(|(index, _)| index)
                .expect("nonempty ready queue");
            self.ready.remove(index)
        } else {
            self.ready.pop_front()
        };
        self.remaining_quantum = if self.selected.is_some() {
            SCHEDULER_QUANTUM
        } else {
            0
        };
    }

    fn wake_released_monitors(&mut self) {
        for index in 0..self.monitors.len() {
            let released = self.monitors[index]
                .as_ref()
                .is_some_and(|monitor| monitor.owner_thread.is_none());
            if !released {
                continue;
            }

            let Some(mut monitor) = self.monitors[index].take() else {
                unreachable!("released monitor was present")
            };
            debug_assert_eq!(monitor.reentry_count, 0);
            let object = self.engine.objects[index].id;
            for thread_id in monitor.entry_queue.drain(..) {
                let context_index = self
                    .context_index(thread_id)
                    .expect("monitor entry queue identifies a launch context");
                let context = &mut self.contexts[context_index];
                debug_assert_eq!(context.blocked, Some(SchedulerBlock::Monitor(object)));
                context.blocked = None;
                self.ready.push_back(thread_id);
            }
        }
    }

    fn wake_due_timers(&mut self, now: u64) {
        while let Some((_, _, index)) = self
            .contexts
            .iter()
            .enumerate()
            .filter_map(|(index, context)| match context.blocked {
                Some(SchedulerBlock::Timer { deadline, sequence }) if deadline <= now => {
                    Some((deadline, sequence, index))
                }
                _ => None,
            })
            .min()
        {
            let context = &mut self.contexts[index];
            context.blocked = None;
            self.ready.push_back(context.id);
        }
        if self.selected.is_none() && !self.ready.is_empty() {
            self.select_next();
        }
    }
}

struct CheckpointWriter {
    bytes: Vec<u8>,
    limit: usize,
    explicit_ids: bool,
}

impl CheckpointWriter {
    fn new(limit: usize) -> Self {
        Self {
            bytes: Vec::new(),
            limit,
            explicit_ids: false,
        }
    }

    fn push(&mut self, bytes: &[u8]) -> Result<(), CheckpointError> {
        let new_len = self
            .bytes
            .len()
            .checked_add(bytes.len())
            .ok_or(CheckpointError::InputTooLarge)?;
        if new_len > self.limit {
            return Err(CheckpointError::InputTooLarge);
        }
        self.bytes
            .try_reserve(bytes.len())
            .map_err(|_| CheckpointError::AllocationFailed)?;
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }

    fn u8(&mut self, value: u8) -> Result<(), CheckpointError> {
        self.push(&[value])
    }

    fn object_id(&mut self, id: ObjectId) -> Result<(), CheckpointError> {
        if self.explicit_ids {
            self.u64(id.0)
        } else {
            let encoded = u16::try_from(id.0).map_err(|_| CheckpointError::UnsupportedState)?;
            self.u16(usize::from(encoded))
        }
    }

    fn u16(&mut self, value: usize) -> Result<(), CheckpointError> {
        let value = u16::try_from(value).map_err(|_| CheckpointError::InputTooLarge)?;
        self.push(&value.to_be_bytes())
    }

    fn u32(&mut self, value: usize) -> Result<(), CheckpointError> {
        let value = u32::try_from(value).map_err(|_| CheckpointError::InputTooLarge)?;
        self.push(&value.to_be_bytes())
    }

    fn u64(&mut self, value: u64) -> Result<(), CheckpointError> {
        self.push(&value.to_be_bytes())
    }

    fn i32(&mut self, value: i32) -> Result<(), CheckpointError> {
        self.push(&value.to_be_bytes())
    }

    fn i64(&mut self, value: i64) -> Result<(), CheckpointError> {
        self.push(&value.to_be_bytes())
    }
}

fn checkpoint_identity_within_limits(identity: &ProgramIdentity) -> bool {
    let limits = BundleLimits::for_midlet(identity.is_midlet());
    identity.launch_entries.len() <= MAX_THREADS
        && !identity.launch_entries.is_empty()
        && !identity.class_files.is_empty()
        && identity.class_files.len() <= limits.classes
        && identity
            .class_files
            .iter()
            .try_fold(0usize, |total, bytes| total.checked_add(bytes.len()))
            .is_some_and(|total| total <= limits.class_bytes)
        && identity
            .launch_entries
            .iter()
            .all(|(class, name, descriptor)| {
                class.len() <= usize::from(u16::MAX)
                    && name.len() <= usize::from(u16::MAX)
                    && descriptor.len() <= usize::from(u16::MAX)
            })
}

fn encode_program_identity(
    writer: &mut CheckpointWriter,
    identity: &ProgramIdentity,
) -> Result<(), CheckpointError> {
    if !checkpoint_identity_within_limits(identity) {
        return Err(CheckpointError::InputTooLarge);
    }
    writer.u8(identity.preparation_mode)?;
    encode_method_entries(writer, &identity.launch_entries)?;
    writer.u16(identity.class_files.len())?;
    for class_file in &identity.class_files {
        writer.u32(class_file.len())?;
        writer.push(class_file)?;
    }
    Ok(())
}

fn verify_program_identity(
    reader: &mut CheckpointReader<'_>,
    identity: &ProgramIdentity,
) -> Result<(), CheckpointError> {
    if reader.u8()? != identity.preparation_mode {
        return Err(CheckpointError::ProgramMismatch);
    }
    verify_method_entries(reader, &identity.launch_entries, MAX_THREADS)?;
    let limits = BundleLimits::for_midlet(identity.is_midlet());
    let class_count = bounded_count(reader.u16()?, limits.classes)?;
    if class_count != identity.class_files.len() {
        return Err(CheckpointError::ProgramMismatch);
    }
    for class_file in &identity.class_files {
        let class_len = reader.u32()?;
        if class_len > limits.class_bytes {
            return Err(CheckpointError::InputTooLarge);
        }
        if reader.take(class_len)? != class_file {
            return Err(CheckpointError::ProgramMismatch);
        }
    }
    Ok(())
}

fn encode_method_entries(
    writer: &mut CheckpointWriter,
    entries: &[QualifiedMethod],
) -> Result<(), CheckpointError> {
    writer.u16(entries.len())?;
    for (class, name, descriptor) in entries {
        for part in [class, name, descriptor] {
            writer.u16(part.len())?;
            writer.push(part)?;
        }
    }
    Ok(())
}

fn verify_method_entries(
    reader: &mut CheckpointReader<'_>,
    entries: &[QualifiedMethod],
    max_entries: usize,
) -> Result<(), CheckpointError> {
    if bounded_count(reader.u16()?, max_entries)? != entries.len() {
        return Err(CheckpointError::ProgramMismatch);
    }
    for (class, name, descriptor) in entries {
        for part in [class, name, descriptor] {
            let len = reader.u16()?;
            if reader.take(len)? != part {
                return Err(CheckpointError::ProgramMismatch);
            }
        }
    }
    Ok(())
}

fn encode_checkpoint(
    machine: &IntMachine,
    identity: &ProgramIdentity,
) -> Result<Vec<u8>, CheckpointError> {
    if identity.preparation_mode != CHECKPOINT_REFERENCE_PREPARATION_MODE
        || !checkpoint_identity_within_limits(identity)
        || identity.launch_entries.len() != 1
    {
        return Err(CheckpointError::UnsupportedState);
    }
    class_init::validate(
        &machine.program,
        &machine.class_initialization,
        [(0, machine.frames.as_slice(), None)],
    )?;
    let features = HeapFeatures::of(&machine.program);
    let limit = features.limit(identity);
    validate_heap_counter(&machine.objects, machine.next_object_id)?;
    let explicit_ids = machine.needs_explicit_heap_ids();
    let format_version = if explicit_ids {
        EXPLICIT_HEAP_FORMAT_VERSION
    } else {
        features.format()
    };
    let mut payload = CheckpointWriter::new(limit - CHECKPOINT_HEADER_LEN);
    payload.explicit_ids = explicit_ids;
    encode_program_identity(&mut payload, identity)?;
    let pending = match machine.outcome {
        MachineOutcome::Running if machine.pending_host_call.is_none() => None,
        MachineOutcome::AwaitingHost => machine.pending_host_call,
        _ => return Err(CheckpointError::UnsupportedState),
    };
    payload.u8(u8::from(pending.is_some()))?; // 0 Running; 1 AwaitingHost.
    payload.u64(machine.next_request_sequence)?;
    if let Some(pending) = pending {
        if pending.operation != HostOperation::Echo {
            return Err(CheckpointError::UnsupportedWhileActive);
        }
        payload.u8(1)?; // hostEcho(I)I
        payload.u64(pending.sequence)?;
        payload.i32(pending.argument)?;
        payload.u16(pending.call_site_pc)?;
    }
    payload.u16(machine.static_fields.len())?;
    for value in &machine.static_fields {
        encode_value(&mut payload, Some(*value))?;
    }
    class_init::encode(&mut payload, &machine.class_initialization)?;
    payload.u16(machine.objects.len())?;
    if explicit_ids {
        payload.u64(machine.next_object_id)?;
    }
    for (index, object) in machine.objects.iter().enumerate() {
        encode_object_record(&mut payload, index + 1, object, features)?;
    }
    payload.u16(machine.frames.len())?;
    for frame in &machine.frames {
        payload.u16(frame.method)?;
        let method = &machine.program.methods[frame.method];
        let pc = method
            .instructions
            .get(frame.position)
            .ok_or(CheckpointError::InvalidFrame)?
            .pc;
        payload.u16(pc)?;
        match frame.call_site_pc {
            None => payload.u8(0)?,
            Some(pc) => {
                payload.u8(1)?;
                payload.u16(pc)?;
            }
        }
        match frame.invocation_receiver {
            None => payload.u8(0)?,
            Some(id) => {
                payload.u8(1)?;
                payload.object_id(id)?;
            }
        }
        payload.u16(frame.locals.len())?;
        for value in &frame.locals {
            encode_value(&mut payload, *value)?;
        }
        payload.u16(frame.stack.len())?;
        for value in &frame.stack {
            encode_value(&mut payload, Some(*value))?;
        }
    }

    let mut image = CheckpointWriter::new(limit);
    image.push(CHECKPOINT_MAGIC)?;
    image.push(&format_version.to_be_bytes())?;
    image.push(
        &(if explicit_ids {
            features.runtime().max(EXPLICIT_HEAP_RUNTIME_VERSION)
        } else {
            features.runtime()
        })
        .to_be_bytes(),
    )?;
    image.u32(payload.bytes.len())?;
    image.push(&[0, 0, 0, 0])?;
    image.push(&payload.bytes)?;
    let checksum = crc32_parts(&image.bytes[..16], &image.bytes[CHECKPOINT_HEADER_LEN..]);
    image.bytes[16..20].copy_from_slice(&checksum.to_be_bytes());
    Ok(image.bytes)
}

fn encode_value(
    writer: &mut CheckpointWriter,
    value: Option<Value>,
) -> Result<(), CheckpointError> {
    match value {
        None => writer.u8(0),
        Some(Value::Int(value)) => {
            writer.u8(1)?;
            writer.i32(value)
        }
        Some(Value::Long(value)) => {
            writer.u8(4)?;
            writer.i64(value)
        }
        Some(Value::Float(bits)) => {
            writer.u8(5)?;
            writer.i32(bits as i32)
        }
        Some(Value::Double(bits)) => {
            writer.u8(6)?;
            writer.u64(bits)
        }
        Some(Value::Null) => writer.u8(2),
        Some(Value::Object(id)) => {
            writer.u8(3)?;
            writer.object_id(id)
        }
        Some(Value::UninitializedObject(_)) => Err(CheckpointError::UnsupportedState),
    }
}

struct CheckpointReader<'a> {
    bytes: &'a [u8],
    offset: usize,
    explicit_ids: bool,
    floats: bool,
    doubles: bool,
}

impl<'a> CheckpointReader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            offset: 0,
            explicit_ids: false,
            floats: false,
            doubles: false,
        }
    }

    fn object_id(&mut self) -> Result<ObjectId, CheckpointError> {
        if self.explicit_ids {
            self.u64().map(ObjectId)
        } else {
            self.u16().map(|value| ObjectId(value as u64))
        }
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], CheckpointError> {
        let end = self
            .offset
            .checked_add(count)
            .ok_or(CheckpointError::InvalidLength)?;
        let result = self
            .bytes
            .get(self.offset..end)
            .ok_or(CheckpointError::InvalidLength)?;
        self.offset = end;
        Ok(result)
    }

    fn u8(&mut self) -> Result<u8, CheckpointError> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<usize, CheckpointError> {
        Ok(u16::from_be_bytes(self.take(2)?.try_into().expect("two bytes")) as usize)
    }

    fn u32(&mut self) -> Result<usize, CheckpointError> {
        usize::try_from(u32::from_be_bytes(
            self.take(4)?.try_into().expect("four bytes"),
        ))
        .map_err(|_| CheckpointError::InvalidLength)
    }

    fn u64(&mut self) -> Result<u64, CheckpointError> {
        Ok(u64::from_be_bytes(
            self.take(8)?.try_into().expect("eight bytes"),
        ))
    }

    fn i32(&mut self) -> Result<i32, CheckpointError> {
        Ok(i32::from_be_bytes(
            self.take(4)?.try_into().expect("four bytes"),
        ))
    }

    fn i64(&mut self) -> Result<i64, CheckpointError> {
        Ok(i64::from_be_bytes(
            self.take(8)?.try_into().expect("eight bytes"),
        ))
    }

    fn finish(self) -> Result<(), CheckpointError> {
        if self.offset == self.bytes.len() {
            Ok(())
        } else {
            Err(CheckpointError::InvalidLength)
        }
    }
}

struct CheckpointCandidate {
    class_initialization: class_init::States,
    static_fields: Vec<Value>,
    objects: Vec<ObjectRecord>,
    next_object_id: u64,
    frames: Vec<IntFrame>,
    outcome: MachineOutcome,
    pending_host_call: Option<PendingHostCall>,
    next_request_sequence: u64,
}

struct SchedulerCheckpointCandidate {
    class_initialization: class_init::States,
    ui: Option<ui::UiState>,
    static_fields: Vec<Value>,
    objects: Vec<ObjectRecord>,
    next_object_id: u64,
    monitors: Vec<Option<MonitorRecord>>,
    contexts: Vec<SchedulerContext>,
    ready: VecDeque<u64>,
    selected: Option<u64>,
    remaining_quantum: u8,
    next_thread_id: u64,
    next_timer_sequence: u64,
    next_request_sequence: u64,
}

struct CheckpointState<'a> {
    static_fields: &'a [Value],
    objects: &'a [ObjectRecord],
    frames: &'a [IntFrame],
    outcome: MachineOutcome,
    pending_host_call: Option<PendingHostCall>,
    next_request_sequence: u64,
}

struct SchedulerCheckpointState<'a> {
    ui: Option<&'a ui::UiState>,
    static_fields: &'a [Value],
    objects: &'a [ObjectRecord],
    monitors: &'a [Option<MonitorRecord>],
    contexts: &'a [SchedulerContext],
    ready: &'a VecDeque<u64>,
    selected: Option<u64>,
    remaining_quantum: u8,
    next_thread_id: u64,
    next_timer_sequence: u64,
    next_request_sequence: u64,
}

fn decode_checkpoint(
    program: &IntProgram,
    identity: &ProgramIdentity,
    image: &[u8],
) -> Result<CheckpointCandidate, CheckpointError> {
    let features = HeapFeatures::of(program);
    if image.len() > features.limit(identity) {
        return Err(CheckpointError::InputTooLarge);
    }
    if image.len() < CHECKPOINT_HEADER_LEN || &image[..8] != CHECKPOINT_MAGIC {
        return Err(CheckpointError::InvalidHeader);
    }
    let format_version = u16::from_be_bytes(image[8..10].try_into().expect("header slice"));
    let explicit_ids = format_version == EXPLICIT_HEAP_FORMAT_VERSION;
    if !explicit_ids && format_version != features.format() {
        return Err(CheckpointError::UnsupportedFormatVersion);
    }
    let runtime_version = u16::from_be_bytes(image[10..12].try_into().expect("header slice"));
    if runtime_version
        != if explicit_ids {
            features.runtime().max(EXPLICIT_HEAP_RUNTIME_VERSION)
        } else {
            features.runtime()
        }
    {
        return Err(CheckpointError::UnsupportedRuntimeVersion);
    }
    let payload_len = u32::from_be_bytes(image[12..16].try_into().expect("header slice")) as usize;
    if payload_len != image.len() - CHECKPOINT_HEADER_LEN {
        return Err(CheckpointError::InvalidLength);
    }
    let expected_checksum = u32::from_be_bytes(image[16..20].try_into().expect("header slice"));
    if crc32_parts(&image[..16], &image[CHECKPOINT_HEADER_LEN..]) != expected_checksum {
        return Err(CheckpointError::ChecksumMismatch);
    }

    let mut reader = CheckpointReader::new(&image[CHECKPOINT_HEADER_LEN..]);
    reader.explicit_ids = explicit_ids;
    reader.floats = features.floats;
    reader.doubles = features.doubles;
    verify_program_identity(&mut reader, identity)?;
    let outcome_tag = reader.u8()?;
    let next_request_sequence = reader.u64()?;
    if next_request_sequence == 0 {
        return Err(CheckpointError::InvalidEncoding);
    }
    let pending_record = match outcome_tag {
        0 => None,
        1 => {
            let operation = match reader.u8()? {
                1 => HostOperation::Echo,
                _ => return Err(CheckpointError::UnsupportedState),
            };
            let sequence = reader.u64()?;
            let argument = reader.i32()?;
            let call_site_pc = reader.u16()?;
            if sequence == 0
                || sequence == u64::MAX
                || sequence.checked_add(1) != Some(next_request_sequence)
            {
                return Err(CheckpointError::InvalidEncoding);
            }
            Some((operation, argument, sequence, call_site_pc))
        }
        _ => return Err(CheckpointError::InvalidEncoding),
    };

    let static_fields = decode_field_values(&mut reader, program.fields.len())?;

    let class_initialization = class_init::decode(&mut reader, program)?;
    let object_count = bounded_count(reader.u16()?, DEFAULT_HEAP_OBJECT_RECORDS)?;
    let next_object_id = if explicit_ids {
        reader.u64()?
    } else {
        object_count as u64 + 1
    };
    let mut objects = Vec::new();
    objects
        .try_reserve_exact(object_count)
        .map_err(|_| CheckpointError::AllocationFailed)?;
    let mut budget = HeapDecodeBudget::default();
    for index in 0..object_count {
        objects.push(decode_object_record(
            &mut reader,
            index + 1,
            &program.class_environment,
            features,
            &mut budget,
        )?);
    }
    validate_heap_counter(&objects, next_object_id)?;
    let frame_count = bounded_count(reader.u16()?, MAX_FRAMES)?;
    if frame_count == 0 {
        return Err(CheckpointError::InvalidFrame);
    }
    let mut frames = Vec::new();
    frames
        .try_reserve_exact(frame_count)
        .map_err(|_| CheckpointError::AllocationFailed)?;
    for _ in 0..frame_count {
        let method_id = reader.u16()?;
        let method = program
            .methods
            .get(method_id)
            .ok_or(CheckpointError::InvalidFrame)?;
        let next_pc = reader.u16()?;
        let position = method
            .instructions
            .binary_search_by_key(&next_pc, |instruction| instruction.pc)
            .map_err(|_| CheckpointError::InvalidFrame)?;
        let call_site_pc = match reader.u8()? {
            0 => None,
            1 => Some(reader.u16()?),
            _ => return Err(CheckpointError::InvalidEncoding),
        };
        let invocation_receiver = match reader.u8()? {
            0 => None,
            1 => Some(reader.object_id()?),
            _ => return Err(CheckpointError::InvalidEncoding),
        };
        let local_count = bounded_count(reader.u16()?, MAX_TYPED_LOCALS)?;
        if local_count != method.max_locals {
            return Err(CheckpointError::InvalidFrame);
        }
        let mut locals = Vec::new();
        locals
            .try_reserve_exact(local_count)
            .map_err(|_| CheckpointError::AllocationFailed)?;
        for _ in 0..local_count {
            locals.push(decode_value(&mut reader, true)?);
        }
        let stack_count = bounded_count(reader.u16()?, MAX_STACK)?;
        let mut stack = Vec::new();
        stack
            .try_reserve_exact(stack_count)
            .map_err(|_| CheckpointError::AllocationFailed)?;
        for _ in 0..stack_count {
            stack.push(decode_value(&mut reader, false)?.expect("nonempty stack value"));
        }
        if runtime_stack_words(&stack) > method.max_stack {
            return Err(CheckpointError::InvalidFrame);
        }
        frames.push(IntFrame {
            method: method_id,
            position,
            call_site_pc,
            invocation_receiver,
            constructor_super_initialized: false,
            stack,
            locals,
        });
    }
    reader.finish()?;
    let (outcome, pending_host_call) = match pending_record {
        None => (MachineOutcome::Running, None),
        Some((operation, argument, sequence, call_site_pc)) => {
            let frame = frames.last().ok_or(CheckpointError::InvalidFrame)?;
            let method = program
                .methods
                .get(frame.method)
                .ok_or(CheckpointError::InvalidFrame)?;
            let continuation_pc = method
                .instructions
                .get(frame.position)
                .ok_or(CheckpointError::InvalidFrame)?
                .pc;
            (
                MachineOutcome::AwaitingHost,
                Some(PendingHostCall {
                    operation,
                    argument,
                    sequence,
                    caller_method: frame.method,
                    call_site_pc,
                    continuation_pc,
                }),
            )
        }
    };
    Ok(CheckpointCandidate {
        class_initialization,
        static_fields,
        objects,
        next_object_id,
        frames,
        outcome,
        pending_host_call,
        next_request_sequence,
    })
}

fn bounded_count(count: usize, maximum: usize) -> Result<usize, CheckpointError> {
    if count > maximum {
        Err(CheckpointError::InputTooLarge)
    } else {
        Ok(count)
    }
}

fn decode_value(
    reader: &mut CheckpointReader<'_>,
    allow_empty: bool,
) -> Result<Option<Value>, CheckpointError> {
    match reader.u8()? {
        0 if allow_empty => Ok(None),
        0 => Err(CheckpointError::InvalidEncoding),
        1 => Ok(Some(Value::Int(reader.i32()?))),
        2 => Ok(Some(Value::Null)),
        3 => Ok(Some(Value::Object(reader.object_id()?))),
        4 => Ok(Some(Value::Long(reader.i64()?))),
        5 if reader.floats => Ok(Some(Value::Float(reader.i32()? as u32))),
        6 if reader.doubles => Ok(Some(Value::Double(reader.u64()?))),
        _ => Err(CheckpointError::InvalidEncoding),
    }
}

fn class_tag(class: ClassId) -> u16 {
    match class {
        ClassId::User(index @ 0..=63) => 0x0100 + index,
        ClassId::TypedArray(index @ 0..=255) => 0x0200 + index,
        ClassId::User(index) => 0x1000 + index,
        ClassId::TypedArray(index) => 0x2000 + index,
        ClassId::Object => 1,
        ClassId::Runnable => 61,
        ClassId::Throwable => 2,
        ClassId::Exception => 3,
        ClassId::RuntimeException => 4,
        ClassId::NullPointerException => 5,
        ClassId::IllegalMonitorStateException => 6,
        ClassId::Thread => 31,
        ClassId::IllegalThreadStateException => 32,
        ClassId::InterruptedException => 33,
        ClassId::RecordStore => 34,
        ClassId::RecordStoreException => 35,
        ClassId::RecordStoreNotFoundException => 36,
        ClassId::RecordStoreNotOpenException => 37,
        ClassId::RecordStoreFullException => 38,
        ClassId::InvalidRecordIdException => 39,
        ClassId::Midlet => 7,
        ClassId::MidletStateChangeException => 8,
        ClassId::IntArray => 9,
        ClassId::ByteArray => 10,
        ClassId::BooleanArray => 44,
        ClassId::CharArray => 24,
        ClassId::ShortArray => 77,
        ClassId::LongArray => 78,
        ClassId::FloatArray => 79,
        ClassId::DoubleArray => 80,
        ClassId::ObjectArray => 28,
        ClassId::String => 25,
        ClassId::OutputStream => 26,
        ClassId::ByteArrayOutputStream => 27,
        ClassId::IndexOutOfBoundsException => 11,
        ClassId::ArrayIndexOutOfBoundsException => 12,
        ClassId::NegativeArraySizeException => 13,
        ClassId::ArrayStoreException => 14,
        ClassId::Image => 15,
        ClassId::Graphics => 16,
        ClassId::Font => 81,
        ClassId::StringIndexOutOfBoundsException => 82,
        ClassId::Error => 83,
        ClassId::NoClassDefFoundError => 84,
        ClassId::IllegalArgumentException => 17,
        ClassId::IllegalStateException => 18,
        ClassId::ArithmeticException => 19,
        ClassId::ClassCastException => 23,
        ClassId::NumberFormatException => 48,
        ClassId::Display => 20,
        ClassId::Displayable => 21,
        ClassId::Canvas => 22,
        ClassId::GameCanvas => 40,
        ClassId::Form => 41,
        ClassId::StringItem => 42,
        ClassId::TextField => 43,
        ClassId::ChoiceGroup => 45,
        ClassId::Alert => 46,
        ClassId::AlertType => 47,
        ClassId::StringBuffer => 49,
        ClassId::IoException => 50,
        ClassId::EofException => 51,
        ClassId::InputStream => 52,
        ClassId::ByteArrayInputStream => 53,
        ClassId::PackageInputStream => 96,
        ClassId::DataInputStream => 54,
        ClassId::DataInput => 55,
        ClassId::UtfDataFormatException => 56,
        ClassId::DataOutputStream => 57,
        ClassId::DataOutput => 58,
        ClassId::Class => 59,
        ClassId::ClassNotFoundException => 60,
        ClassId::Screen => 62,
        ClassId::Item => 63,
        ClassId::ItemStateListener => 64,
        ClassId::Choice => 65,
        ClassId::Timer => 66,
        ClassId::TimerTask => 67,
        ClassId::List => 68,
        ClassId::MediaManager => 69,
        ClassId::Player => 70,
        ClassId::PcmPlayer => 71,
        ClassId::PlayerListener => 72,
        ClassId::MediaException => 73,
        ClassId::Controllable => 74,
        ClassId::MediaControl => 75,
        ClassId::VolumeControl => 76,
        ClassId::InstantiationException => 85,
        ClassId::IllegalAccessException => 86,
        ClassId::Math => 87,
        ClassId::BoxedLong => 88,
        ClassId::BoxedInteger => 89,
        ClassId::PrintStream => 90,
        ClassId::System => 91,
        ClassId::Random => 92,
        ClassId::Enumeration => 93,
        ClassId::NoSuchElementException => 94,
        ClassId::Reader => 95,
        ClassId::Command => 29,
        ClassId::CommandListener => 30,
    }
}

fn class_from_tag(tag: usize, environment: &ClassEnvironment) -> Result<ClassId, CheckpointError> {
    match tag {
        1 => Ok(ClassId::Object),
        2 => Ok(ClassId::Throwable),
        3 => Ok(ClassId::Exception),
        4 => Ok(ClassId::RuntimeException),
        5 => Ok(ClassId::NullPointerException),
        6 => Ok(ClassId::IllegalMonitorStateException),
        31 => Ok(ClassId::Thread),
        32 => Ok(ClassId::IllegalThreadStateException),
        33 => Ok(ClassId::InterruptedException),
        34..=39 => {
            let id = match tag {
                34 => ClassId::RecordStore,
                35 => ClassId::RecordStoreException,
                36 => ClassId::RecordStoreNotFoundException,
                37 => ClassId::RecordStoreNotOpenException,
                38 => ClassId::RecordStoreFullException,
                39 => ClassId::InvalidRecordIdException,
                _ => unreachable!(),
            };
            environment
                .class(id)
                .map(|_| id)
                .ok_or(CheckpointError::InvalidObjectGraph)
        }
        7 => environment
            .class(ClassId::Midlet)
            .map(|_| ClassId::Midlet)
            .ok_or(CheckpointError::InvalidObjectGraph),
        8 => environment
            .class(ClassId::MidletStateChangeException)
            .map(|_| ClassId::MidletStateChangeException)
            .ok_or(CheckpointError::InvalidObjectGraph),
        9 => Ok(ClassId::IntArray),
        10 => Ok(ClassId::ByteArray),
        44 => Ok(ClassId::BooleanArray),
        24 => Ok(ClassId::CharArray),
        77 => Ok(ClassId::ShortArray),
        78 => Ok(ClassId::LongArray),
        79 => Ok(ClassId::FloatArray),
        80 => Ok(ClassId::DoubleArray),
        28 => Ok(ClassId::ObjectArray),
        25 => Ok(ClassId::String),
        26 | 27 => {
            let id = if tag == 26 {
                ClassId::OutputStream
            } else {
                ClassId::ByteArrayOutputStream
            };
            environment
                .class(id)
                .map(|_| id)
                .ok_or(CheckpointError::InvalidObjectGraph)
        }
        11 => Ok(ClassId::IndexOutOfBoundsException),
        12 => Ok(ClassId::ArrayIndexOutOfBoundsException),
        13 => Ok(ClassId::NegativeArraySizeException),
        14 => Ok(ClassId::ArrayStoreException),
        15 => Ok(ClassId::Image),
        16 => Ok(ClassId::Graphics),
        81 => Ok(ClassId::Font),
        82 => Ok(ClassId::StringIndexOutOfBoundsException),
        83 => Ok(ClassId::Error),
        84 => Ok(ClassId::NoClassDefFoundError),
        17 => Ok(ClassId::IllegalArgumentException),
        18 => Ok(ClassId::IllegalStateException),
        19 => Ok(ClassId::ArithmeticException),
        48 => environment
            .class(ClassId::NumberFormatException)
            .map(|_| ClassId::NumberFormatException)
            .ok_or(CheckpointError::InvalidObjectGraph),
        49 => environment
            .class(ClassId::StringBuffer)
            .map(|_| ClassId::StringBuffer)
            .ok_or(CheckpointError::InvalidObjectGraph),
        88 | 89 => {
            let class = if tag == 88 {
                ClassId::BoxedLong
            } else {
                ClassId::BoxedInteger
            };
            environment
                .class(class)
                .map(|_| class)
                .ok_or(CheckpointError::InvalidObjectGraph)
        }
        90 | 91 => {
            let class = if tag == 90 {
                ClassId::PrintStream
            } else {
                ClassId::System
            };
            environment
                .class(class)
                .map(|_| class)
                .ok_or(CheckpointError::InvalidObjectGraph)
        }
        92 => environment
            .class(ClassId::Random)
            .map(|_| ClassId::Random)
            .ok_or(CheckpointError::InvalidObjectGraph),
        95 => environment
            .class(ClassId::Reader)
            .map(|_| ClassId::Reader)
            .ok_or(CheckpointError::InvalidObjectGraph),
        96 => environment
            .class(ClassId::PackageInputStream)
            .map(|_| ClassId::PackageInputStream)
            .ok_or(CheckpointError::InvalidObjectGraph),
        93 | 94 => {
            let class = if tag == 93 {
                ClassId::Enumeration
            } else {
                ClassId::NoSuchElementException
            };
            environment
                .class(class)
                .map(|_| class)
                .ok_or(CheckpointError::InvalidObjectGraph)
        }
        50..=58 => {
            let class = match tag {
                50 => ClassId::IoException,
                51 => ClassId::EofException,
                52 => ClassId::InputStream,
                53 => ClassId::ByteArrayInputStream,
                54 => ClassId::DataInputStream,
                55 => ClassId::DataInput,
                56 => ClassId::UtfDataFormatException,
                57 => ClassId::DataOutputStream,
                _ => ClassId::DataOutput,
            };
            environment
                .class(class)
                .map(|_| class)
                .ok_or(CheckpointError::InvalidObjectGraph)
        }
        23 => Ok(ClassId::ClassCastException),
        20 => Ok(ClassId::Display),
        21 => Ok(ClassId::Displayable),
        22 => Ok(ClassId::Canvas),
        40 => environment
            .class(ClassId::GameCanvas)
            .map(|_| ClassId::GameCanvas)
            .ok_or(CheckpointError::InvalidObjectGraph),
        41..=43 | 45..=47 => {
            let class = match tag {
                41 => ClassId::Form,
                42 => ClassId::StringItem,
                43 => ClassId::TextField,
                45 => ClassId::ChoiceGroup,
                46 => ClassId::Alert,
                _ => ClassId::AlertType,
            };
            environment
                .class(class)
                .map(|_| class)
                .ok_or(CheckpointError::InvalidObjectGraph)
        }
        29 => environment
            .class(ClassId::Command)
            .map(|_| ClassId::Command)
            .ok_or(CheckpointError::InvalidObjectGraph),
        30 | 59..=76 | 85..=87 => {
            let id = match tag {
                30 => ClassId::CommandListener,
                59 => ClassId::Class,
                60 => ClassId::ClassNotFoundException,
                61 => ClassId::Runnable,
                62 => ClassId::Screen,
                63 => ClassId::Item,
                64 => ClassId::ItemStateListener,
                65 => ClassId::Choice,
                66 => ClassId::Timer,
                67 => ClassId::TimerTask,
                68 => ClassId::List,
                69 => ClassId::MediaManager,
                70 => ClassId::Player,
                71 => ClassId::PcmPlayer,
                72 => ClassId::PlayerListener,
                73 => ClassId::MediaException,
                74 => ClassId::Controllable,
                75 => ClassId::MediaControl,
                76 => ClassId::VolumeControl,
                85 => ClassId::InstantiationException,
                86 => ClassId::IllegalAccessException,
                _ => ClassId::Math,
            };
            environment
                .class(id)
                .map(|_| id)
                .ok_or(CheckpointError::InvalidObjectGraph)
        }
        0x0100..=0x013f | 0x1040..=0x17ff => {
            let base = if tag < 0x1000 { 0x0100 } else { 0x1000 };
            let id = ClassId::User((tag - base) as u16);
            environment
                .class(id)
                .map(|_| id)
                .ok_or(CheckpointError::InvalidObjectGraph)
        }
        0x0200..=0x02ff | 0x2100..=0x2fff => {
            let base = if tag < 0x2000 { 0x0200 } else { 0x2000 };
            let id = ClassId::TypedArray((tag - base) as u16);
            environment
                .class(id)
                .map(|_| id)
                .ok_or(CheckpointError::InvalidObjectGraph)
        }
        _ => Err(CheckpointError::InvalidObjectGraph),
    }
}

fn encode_instance_fields(
    writer: &mut CheckpointWriter,
    fields: &[Value],
) -> Result<(), CheckpointError> {
    writer.u16(fields.len())?;
    for value in fields {
        encode_value(writer, Some(*value))?;
    }
    Ok(())
}

fn decode_field_values(
    reader: &mut CheckpointReader<'_>,
    limit: usize,
) -> Result<Vec<Value>, CheckpointError> {
    let field_count = bounded_count(reader.u16()?, limit)?;
    let mut fields = Vec::new();
    fields
        .try_reserve_exact(field_count)
        .map_err(|_| CheckpointError::AllocationFailed)?;
    for _ in 0..field_count {
        fields.push(decode_value(reader, false)?.expect("nonempty field value"));
    }
    Ok(fields)
}

fn encode_object_record(
    writer: &mut CheckpointWriter,
    id: usize,
    object: &ObjectRecord,
    features: HeapFeatures,
) -> Result<(), CheckpointError> {
    if object.class == ClassId::CommandListener {
        return Err(CheckpointError::UnsupportedState);
    }
    if !writer.explicit_ids && object.id.0 != id as u64 {
        return Err(CheckpointError::UnsupportedState);
    }
    writer.object_id(object.id)?;
    writer.u16(usize::from(class_tag(object.class)))?;
    writer.u8(u8::from(object.construction_complete))?;
    if (!features.byte_io
        && (byte_io::is_class(object.class) || byte_input::is_class(object.class)))
        || (!features.commands && object.class == ClassId::Command)
        || (!features.threads
            && matches!(
                object.class,
                ClassId::Thread
                    | ClassId::IllegalThreadStateException
                    | ClassId::InterruptedException
            ))
        || (!features.strings && object.class == ClassId::String)
        || (!features.string_buffers && object.class == ClassId::StringBuffer)
        || (!features.random && object.class == ClassId::Random)
        || (!features.reference_checks && object.class == ClassId::ClassCastException)
        || (!features.arithmetic_faults && object.class == ClassId::ArithmeticException)
        || (!features.allows_number_format_exception_objects()
            && object.class == ClassId::NumberFormatException)
        || (!features.arrays
            && (is_array_class(object.class)
                || (is_array_exception(object.class)
                    && !((features.strings || features.forms)
                        && object.class == ClassId::IndexOutOfBoundsException))))
        || (!features.char_arrays && object.class == ClassId::CharArray)
        || (!features.short_arrays && object.class == ClassId::ShortArray)
        || (!features.wide_arrays && is_wide_array(object.class))
        || (!features.fonts && font::is_class(object.class))
        || (!features.boolean_arrays && object.class == ClassId::BooleanArray)
        || (!features.object_arrays && object.class == ClassId::ObjectArray)
        || (!features.typed_arrays && matches!(object.class, ClassId::TypedArray(_)))
        || (!features.arraycopy
            && !features.typed_arrays
            && object.class == ClassId::ArrayStoreException)
        || (!features.lcdui
            && is_lcdui_class(object.class)
            && !((features.byte_io
                || features.rms
                || features.text_fields
                || features.timers
                || features.media)
                && object.class == ClassId::IllegalArgumentException)
            && !((features.forms || features.timers || features.media)
                && object.class == ClassId::IllegalStateException))
        || (!features.ui && ui::is_ui_class(object.class))
    {
        return Err(CheckpointError::UnsupportedState);
    }
    match &object.body {
        ObjectBody::PackageInput(state) if object.class == ClassId::PackageInputStream => {
            state.encode(writer)?;
        }
        ObjectBody::String { value, interned }
            if features.strings && object.class == ClassId::String =>
        {
            writer.u8(u8::from(*interned))?;
            writer.u32(value.as_units().len())?;
            for unit in value.as_units() {
                writer.u16(usize::from(*unit))?;
            }
        }
        ObjectBody::StringBuffer(state)
            if features.string_buffers && object.class == ClassId::StringBuffer =>
        {
            if state.capacity < state.units.len()
                || state.capacity > string_buffer::MAX_BUFFER_BYTES / 2
            {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            writer.u32(state.capacity)?;
            writer.u32(state.units.len())?;
            for unit in &state.units {
                writer.u16(usize::from(*unit))?;
            }
        }
        ObjectBody::Display { midlet } if features.ui && object.class == ClassId::Display => {
            writer.object_id(*midlet)?;
        }
        ObjectBody::Form(_)
        | ObjectBody::List(_)
        | ObjectBody::StringItem(_)
        | ObjectBody::TextField(_)
        | ObjectBody::ChoiceGroup(_)
        | ObjectBody::Alert(_)
            if features.forms =>
        {
            form::encode(writer, &object.body, features)?;
        }
        ObjectBody::Player(player) if features.media && object.class == ClassId::PcmPlayer => {
            media::encode(writer, player)?;
        }
        ObjectBody::RecordStore { name, opens }
            if features.rms && object.class == ClassId::RecordStore =>
        {
            rms::encode_body(writer, name, *opens)?;
        }
        ObjectBody::Image(_) if features.lcdui && object.class == ClassId::Image => {
            lcdui::encode_body(writer, &object.body, features.ui, features.fonts)?
        }
        ObjectBody::Graphics { .. } if features.lcdui && object.class == ClassId::Graphics => {
            lcdui::encode_body(writer, &object.body, features.ui, features.fonts)?
        }
        ObjectBody::Font(_) if features.fonts && object.class == ClassId::Font => {
            lcdui::encode_body(writer, &object.body, features.ui, features.fonts)?
        }
        ObjectBody::Instance(fields)
            if !is_array_class(object.class) && !is_lcdui_object_class(object.class) =>
        {
            encode_instance_fields(writer, fields)?;
        }
        ObjectBody::IntArray(values) if features.arrays && object.class == ClassId::IntArray => {
            writer.u32(values.len())?;
            for value in values {
                writer.i32(*value)?;
            }
        }
        ObjectBody::ByteArray(values) if features.arrays && object.class == ClassId::ByteArray => {
            writer.u32(values.len())?;
            for value in values {
                writer.u8(*value as u8)?;
            }
        }
        ObjectBody::BooleanArray(values)
            if features.boolean_arrays && object.class == ClassId::BooleanArray =>
        {
            writer.u32(values.len())?;
            for value in values {
                writer.u8(u8::from(*value))?;
            }
        }
        ObjectBody::CharArray(values)
            if features.char_arrays && object.class == ClassId::CharArray =>
        {
            writer.u32(values.len())?;
            for value in values {
                writer.u16(usize::from(*value))?;
            }
        }
        ObjectBody::ShortArray(values)
            if features.short_arrays && object.class == ClassId::ShortArray =>
        {
            writer.u32(values.len())?;
            for value in values {
                writer.u16(usize::from(*value as u16))?;
            }
        }
        ObjectBody::LongArray(values)
            if features.wide_arrays && object.class == ClassId::LongArray =>
        {
            writer.u32(values.len())?;
            for value in values {
                writer.i64(*value)?;
            }
        }
        ObjectBody::FloatArray(values)
            if features.wide_arrays && object.class == ClassId::FloatArray =>
        {
            writer.u32(values.len())?;
            for value in values {
                writer.i32(*value as i32)?;
            }
        }
        ObjectBody::DoubleArray(values)
            if features.wide_arrays && object.class == ClassId::DoubleArray =>
        {
            writer.u32(values.len())?;
            for value in values {
                writer.u64(*value)?;
            }
        }
        ObjectBody::ReferenceArray(values) if is_reference_array_class(object.class) => {
            writer.u32(values.len())?;
            for value in values {
                writer.object_id(*value)?;
            }
        }
        _ => return Err(CheckpointError::InvalidObjectGraph),
    }
    match &object.throwable_trace {
        None => writer.u8(0),
        Some(trace) => {
            writer.u8(1)?;
            writer.u16(trace.len())?;
            for frame in trace.iter() {
                writer.u16(frame.method_id)?;
                writer.u16(frame.pc)?;
            }
            Ok(())
        }
    }
}

fn decode_primitive_array<const BYTES: usize, T>(
    raw: &[u8],
    decode: impl Fn([u8; BYTES]) -> T,
) -> Result<Box<[T]>, CheckpointError> {
    let (elements, remaining) = raw.as_chunks::<BYTES>();
    debug_assert!(remaining.is_empty());
    let mut values = Vec::new();
    values
        .try_reserve_exact(elements.len())
        .map_err(|_| CheckpointError::AllocationFailed)?;
    values.extend(elements.iter().copied().map(decode));
    Ok(values.into_boxed_slice())
}

fn decode_object_record(
    reader: &mut CheckpointReader<'_>,
    expected_id: usize,
    environment: &ClassEnvironment,
    features: HeapFeatures,
    budget: &mut HeapDecodeBudget,
) -> Result<ObjectRecord, CheckpointError> {
    let id = reader.object_id()?;
    if id.0 == 0 || (!reader.explicit_ids && id.0 != expected_id as u64) {
        return Err(CheckpointError::InvalidObjectGraph);
    }
    let class = class_from_tag(reader.u16()?, environment)?;
    let construction_complete = match reader.u8()? {
        0 => false,
        1 => true,
        _ => return Err(CheckpointError::InvalidEncoding),
    };
    if (!features.byte_io && (byte_io::is_class(class) || byte_input::is_class(class)))
        || (!features.commands && class == ClassId::Command)
        || (!features.threads
            && matches!(
                class,
                ClassId::Thread
                    | ClassId::IllegalThreadStateException
                    | ClassId::InterruptedException
            ))
        || (!features.strings && class == ClassId::String)
        || (!features.string_buffers && class == ClassId::StringBuffer)
        || (!features.random && class == ClassId::Random)
        || (!features.reference_checks && class == ClassId::ClassCastException)
        || (!features.arithmetic_faults && class == ClassId::ArithmeticException)
        || (!features.allows_number_format_exception_objects()
            && class == ClassId::NumberFormatException)
        || (!features.arrays
            && (is_array_class(class)
                || (is_array_exception(class)
                    && !((features.strings || features.forms)
                        && class == ClassId::IndexOutOfBoundsException))))
        || (!features.char_arrays && class == ClassId::CharArray)
        || (!features.short_arrays && class == ClassId::ShortArray)
        || (!features.wide_arrays && is_wide_array(class))
        || (!features.fonts && font::is_class(class))
        || (!features.boolean_arrays && class == ClassId::BooleanArray)
        || (!features.object_arrays && class == ClassId::ObjectArray)
        || (!features.typed_arrays && matches!(class, ClassId::TypedArray(_)))
        || (!features.arraycopy && !features.typed_arrays && class == ClassId::ArrayStoreException)
        || (!features.lcdui
            && is_lcdui_class(class)
            && !((features.byte_io
                || features.rms
                || features.text_fields
                || features.timers
                || features.media)
                && class == ClassId::IllegalArgumentException)
            && !((features.forms || features.timers || features.media)
                && class == ClassId::IllegalStateException))
        || (!features.ui && ui::is_ui_class(class))
    {
        return Err(CheckpointError::InvalidObjectGraph);
    }
    let body = if class == ClassId::PackageInputStream {
        ObjectBody::PackageInput(package_input::State::decode(reader)?)
    } else if class == ClassId::String {
        if !features.strings || !construction_complete {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        let interned = match reader.u8()? {
            0 => false,
            1 => true,
            _ => return Err(CheckpointError::InvalidEncoding),
        };
        let length = bounded_count(reader.u32()?, strings::MAX_STRING_BYTES / 2)?;
        let bytes = length
            .checked_mul(2)
            .ok_or(CheckpointError::InputTooLarge)?;
        budget.string_bytes = budget
            .string_bytes
            .checked_add(bytes)
            .filter(|n| *n <= strings::MAX_STRING_BYTES)
            .ok_or(CheckpointError::InputTooLarge)?;
        let raw = reader.take(bytes)?;
        let mut units = Vec::new();
        units
            .try_reserve_exact(length)
            .map_err(|_| CheckpointError::AllocationFailed)?;
        for pair in raw.as_chunks::<2>().0 {
            units.push(u16::from_be_bytes(*pair));
        }
        let value =
            JavaString::from_owned_units(units).map_err(|_| CheckpointError::InvalidObjectGraph)?;
        ObjectBody::String { value, interned }
    } else if class == ClassId::StringBuffer {
        if !features.string_buffers || !construction_complete {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        let capacity = bounded_count(reader.u32()?, string_buffer::MAX_BUFFER_BYTES / 2)?;
        let length = bounded_count(reader.u32()?, capacity)?;
        let bytes = length
            .checked_mul(2)
            .ok_or(CheckpointError::InputTooLarge)?;
        budget.string_buffer_bytes = budget
            .string_buffer_bytes
            .checked_add(
                capacity
                    .checked_mul(2)
                    .ok_or(CheckpointError::InputTooLarge)?,
            )
            .filter(|total| *total <= string_buffer::MAX_BUFFER_BYTES)
            .ok_or(CheckpointError::InputTooLarge)?;
        let raw = reader.take(bytes)?;
        let mut units = Vec::new();
        units
            .try_reserve_exact(length)
            .map_err(|_| CheckpointError::AllocationFailed)?;
        for pair in raw.as_chunks::<2>().0 {
            units.push(u16::from_be_bytes(*pair));
        }
        ObjectBody::StringBuffer(string_buffer::State::from_checkpoint(units, capacity)?)
    } else if class == ClassId::Display {
        if !features.ui || !construction_complete {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        ObjectBody::Display {
            midlet: reader.object_id()?,
        }
    } else if let Some(base) = form::storage_class(environment, class) {
        if !features.forms || !construction_complete {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        let field_limit = environment
            .class(class)
            .expect("decoded class")
            .instance_layout
            .len();
        form::decode(
            reader,
            base,
            features,
            field_limit,
            budget.object_record_limit,
        )?
    } else if class == ClassId::PcmPlayer {
        if !features.media || !construction_complete {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        ObjectBody::Player(media::decode(
            reader,
            &mut budget.audio_bytes,
            media::uses_listeners(environment),
        )?)
    } else if class == ClassId::RecordStore {
        if !features.rms || !construction_complete {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        rms::decode_body(reader)?
    } else if is_lcdui_object_class(class) {
        if !construction_complete {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        lcdui::decode_body(
            reader,
            class,
            &mut budget.image_bytes,
            features.ui,
            features.fonts,
        )?
    } else if is_array_class(class) {
        if !construction_complete {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        let kind = ArrayKind::of_class(class).expect("decoded array class");
        let length = bounded_count(
            reader.u32()?,
            kind.element_limit(budget.object_record_limit),
        )?;
        let element_bytes = kind.element_bytes();
        let bytes = length
            .checked_mul(element_bytes)
            .ok_or(CheckpointError::InputTooLarge)?;
        budget.array_bytes = budget
            .array_bytes
            .checked_add(bytes)
            .filter(|total| *total <= MAX_ARRAY_PAYLOAD_BYTES)
            .ok_or(CheckpointError::InputTooLarge)?;
        let raw = if is_reference_array_class(class) {
            &[][..]
        } else {
            reader.take(bytes)?
        };
        if class == ClassId::IntArray {
            ObjectBody::IntArray(decode_primitive_array(raw, i32::from_be_bytes)?)
        } else if class == ClassId::BooleanArray {
            let mut values = Vec::new();
            values
                .try_reserve_exact(length)
                .map_err(|_| CheckpointError::AllocationFailed)?;
            for byte in raw {
                match byte {
                    0 => values.push(false),
                    1 => values.push(true),
                    _ => return Err(CheckpointError::InvalidObjectGraph),
                }
            }
            ObjectBody::BooleanArray(values.into_boxed_slice())
        } else if class == ClassId::CharArray {
            ObjectBody::CharArray(decode_primitive_array(raw, u16::from_be_bytes)?)
        } else if class == ClassId::ShortArray {
            ObjectBody::ShortArray(decode_primitive_array(raw, i16::from_be_bytes)?)
        } else if class == ClassId::LongArray {
            ObjectBody::LongArray(decode_primitive_array(raw, i64::from_be_bytes)?)
        } else if class == ClassId::FloatArray {
            ObjectBody::FloatArray(decode_primitive_array(raw, u32::from_be_bytes)?)
        } else if class == ClassId::DoubleArray {
            ObjectBody::DoubleArray(decode_primitive_array(raw, u64::from_be_bytes)?)
        } else if is_reference_array_class(class) {
            let mut values = Vec::new();
            values
                .try_reserve_exact(length)
                .map_err(|_| CheckpointError::AllocationFailed)?;
            for _ in 0..length {
                values.push(reader.object_id()?);
            }
            ObjectBody::ReferenceArray(values.into_boxed_slice())
        } else {
            let mut values = Vec::new();
            values
                .try_reserve_exact(length)
                .map_err(|_| CheckpointError::AllocationFailed)?;
            values.extend(raw.iter().map(|byte| *byte as i8));
            ObjectBody::ByteArray(values.into_boxed_slice())
        }
    } else {
        let field_limit = environment
            .class(class)
            .ok_or(CheckpointError::InvalidObjectGraph)?
            .instance_layout
            .len();
        ObjectBody::Instance(decode_field_values(reader, field_limit)?)
    };
    let throwable_trace = match reader.u8()? {
        0 => None,
        1 if !is_array_class(class) && !is_lcdui_object_class(class) => {
            let trace_count = bounded_count(reader.u16()?, MAX_FRAMES)?;
            let mut trace = Vec::new();
            trace
                .try_reserve_exact(trace_count)
                .map_err(|_| CheckpointError::AllocationFailed)?;
            for _ in 0..trace_count {
                trace.push(ThrowableTraceFrame {
                    method_id: reader.u16()?,
                    pc: reader.u16()?,
                });
            }
            Some(trace.into_boxed_slice())
        }
        _ => return Err(CheckpointError::InvalidEncoding),
    };
    Ok(ObjectRecord {
        id,
        class,
        construction_complete,
        throwable_trace,
        body,
    })
}
fn uses_session_service(program: &IntProgram, service: SessionService) -> bool {
    program
        .methods
        .iter()
        .flat_map(|method| &method.instructions)
        .any(|instruction| instruction.op == Op::SessionCall(service))
}

fn uses_midlet_notifications(program: &IntProgram) -> bool {
    program
        .methods
        .iter()
        .flat_map(|method| &method.instructions)
        .any(|instruction| matches!(instruction.op, Op::MidletNotify(..)))
}

fn program_references_class(program: &IntProgram, matches: fn(ClassId) -> bool) -> bool {
    let matches_type = |value_type| match value_type {
        ValueType::Reference(class) => matches(class),
        _ => false,
    };
    program
        .fields
        .iter()
        .any(|field| matches_type(field.value_type))
        || program.methods.iter().any(|method| {
            let matches_return = match method.return_type {
                ReturnType::Reference(class) => matches(class),
                _ => false,
            };
            matches(method.owner)
                || method.parameters.iter().copied().any(matches_type)
                || matches_return
                || method
                    .exception_handlers
                    .iter()
                    .any(|handler| handler.catch_class.is_some_and(matches))
                || method
                    .instructions
                    .iter()
                    .any(|instruction| match instruction.op {
                        Op::AllocateObject(class)
                        | Op::NewTypedArray(class)
                        | Op::CheckCast(class)
                        | Op::InstanceOf(class) => matches(class),
                        Op::NewMultiArray {
                            mut class,
                            dimensions,
                        } => {
                            for _ in 0..dimensions {
                                if matches(class) {
                                    return true;
                                }
                                class = match program.class_environment.reference_component(class) {
                                    Some(component) => component,
                                    None => return false,
                                };
                            }
                            false
                        }
                        Op::Media(call) => {
                            call.operands().iter().copied().any(matches_type)
                                || call
                                    .result(&program.class_environment)
                                    .is_some_and(matches_type)
                        }
                        Op::ClassCall(call) => {
                            call.parameters().iter().copied().any(matches_type)
                                || matches_type(call.result())
                        }
                        Op::RmsCall(call) => {
                            call.parameters().iter().copied().any(matches_type)
                                || call.result().is_some_and(matches_type)
                        }
                        _ => false,
                    })
        })
}

fn uses_arraycopy(program: &IntProgram) -> bool {
    program_references_class(program, |class| class == ClassId::ArrayStoreException)
        || program
            .methods
            .iter()
            .flat_map(|method| &method.instructions)
            .any(|instruction| instruction.op == Op::ArrayCopy)
}

fn uses_arrays(program: &IntProgram) -> bool {
    // Bootstrap metadata is always present; the wire profile follows prepared behavior.
    byte_io::uses(program)
        || byte_input::uses(program)
        || program_references_class(program, |class| {
            is_array_class(class) || is_array_exception(class)
        })
        || program
            .methods
            .iter()
            .flat_map(|method| &method.instructions)
            .any(|instruction| {
                matches!(
                    instruction.op,
                    Op::StringCall(
                        StringCall::ToCharArray | StringCall::GetChars | StringCall::GetBytes
                    ) | Op::NewArray(_)
                        | Op::StringBufferInit(string_buffer::Constructor::Capacity)
                        | Op::PrintEncode(_)
                        | Op::ArrayLength
                        | Op::ArrayLoad(_)
                        | Op::ArrayStore(_)
                        | Op::ArrayCopy
                        | Op::Lcdui(
                            LcduiCall::CreateEncodedImage
                                | LcduiCall::CreateRgbImage
                                | LcduiCall::GetRgb
                                | LcduiCall::Text(
                                    font::TextCall::DrawChars | font::TextCall::CharsWidth
                                )
                        )
                )
            })
}

fn is_division_or_remainder(op: Op) -> bool {
    matches!(
        op,
        Op::Divide | Op::Remainder | Op::DivideLong | Op::RemainderLong
    )
}

fn uses_arithmetic_exceptions(program: &IntProgram) -> bool {
    program_references_class(program, |class| class == ClassId::ArithmeticException)
        || program
            .methods
            .iter()
            .flat_map(|method| &method.instructions)
            .any(|instruction| is_division_or_remainder(instruction.op))
}

fn uses_reference_checks(program: &IntProgram) -> bool {
    program_references_class(program, |class| class == ClassId::ClassCastException)
        || program
            .methods
            .iter()
            .flat_map(|method| &method.instructions)
            .any(|instruction| matches!(instruction.op, Op::CheckCast(_) | Op::InstanceOf(_)))
}

fn uses_lcdui(program: &IntProgram) -> bool {
    game_canvas_binding::uses(program)
        || form::uses_choice(program)
        || form::uses_alerts(program)
        || program_references_class(program, is_lcdui_class)
        || program
            .methods
            .iter()
            .flat_map(|method| &method.instructions)
            .any(|instruction| matches!(instruction.op, Op::Lcdui(_)))
}

fn uses_strings(program: &IntProgram) -> bool {
    list::uses(program)
        || media::uses_listeners(&program.class_environment)
        || string_buffer::uses(program)
        || form::uses_text(program)
        || form::uses_choice(program)
        || form::uses_alerts(program)
        || program_references_class(program, |class| class == ClassId::String)
        || program
            .methods
            .iter()
            .flat_map(|m| &m.instructions)
            .any(|i| {
                matches!(
                    i.op,
                    Op::StringLiteral(_)
                        | Op::StringCall(_)
                        | Op::DoubleText(_)
                        | Op::StringInit(_)
                )
                    || matches!(i.op, Op::BoxedIntegral(call) if call.result() == ValueType::Reference(ClassId::String))
            })
}

fn uses_char_arrays(program: &IntProgram) -> bool {
    program_references_class(program, |class| class == ClassId::CharArray)
        || program
            .methods
            .iter()
            .flat_map(|method| &method.instructions)
            .any(|instruction| {
                matches!(
                    instruction.op,
                    Op::StringCall(StringCall::ToCharArray | StringCall::GetChars)
                        | Op::NewArray(ArrayKind::Char)
                        | Op::ArrayLoad(ArrayKind::Char)
                        | Op::ArrayStore(ArrayKind::Char)
                )
            })
}

fn uses_short_arrays(program: &IntProgram) -> bool {
    program_references_class(program, |class| class == ClassId::ShortArray)
        || program
            .methods
            .iter()
            .flat_map(|method| &method.instructions)
            .any(|instruction| {
                matches!(
                    instruction.op,
                    Op::NewArray(ArrayKind::Short)
                        | Op::ArrayLoad(ArrayKind::Short)
                        | Op::ArrayStore(ArrayKind::Short)
                )
            })
}

fn is_wide_array(class: ClassId) -> bool {
    matches!(
        class,
        ClassId::LongArray | ClassId::FloatArray | ClassId::DoubleArray
    )
}

fn uses_wide_arrays(program: &IntProgram) -> bool {
    program_references_class(program, is_wide_array)
        || program
            .methods
            .iter()
            .flat_map(|method| &method.instructions)
            .any(|instruction| {
                matches!(
                    instruction.op,
                    Op::NewArray(ArrayKind::Long | ArrayKind::Float | ArrayKind::Double)
                        | Op::ArrayLoad(ArrayKind::Long | ArrayKind::Float | ArrayKind::Double)
                        | Op::ArrayStore(ArrayKind::Long | ArrayKind::Float | ArrayKind::Double)
                )
            })
}

fn uses_boolean_arrays(program: &IntProgram) -> bool {
    program_references_class(program, |class| class == ClassId::BooleanArray)
        || program
            .methods
            .iter()
            .flat_map(|method| &method.instructions)
            .any(|instruction| instruction.op == Op::NewArray(ArrayKind::Boolean))
}

fn uses_object_arrays(program: &IntProgram) -> bool {
    program_references_class(program, |class| class == ClassId::ObjectArray)
        || program
            .methods
            .iter()
            .flat_map(|method| &method.instructions)
            .any(|instruction| {
                matches!(
                    instruction.op,
                    Op::NewArray(ArrayKind::Reference)
                        | Op::ArrayLoad(ArrayKind::Reference)
                        | Op::ArrayStore(ArrayKind::Reference)
                )
            })
}

#[derive(Clone, Copy)]
struct HeapFeatures {
    floats: bool,
    doubles: bool,
    number_format_exceptions: bool,
    typed_arrays: bool,
    boolean_arrays: bool,
    forms: bool,
    text_fields: bool,
    choices: bool,
    alerts: bool,
    string_buffers: bool,
    random: bool,
    strings: bool,
    commands: bool,
    byte_io: bool,
    threads: bool,
    char_arrays: bool,
    short_arrays: bool,
    wide_arrays: bool,
    fonts: bool,
    class_initializers: bool,
    object_arrays: bool,
    reference_checks: bool,
    ui: bool,
    arithmetic_faults: bool,
    arrays: bool,
    arraycopy: bool,
    lcdui: bool,
    rms: bool,
    timers: bool,
    media: bool,
}

impl HeapFeatures {
    fn item_events(self) -> bool {
        self.text_fields || self.choices
    }

    fn allows_number_format_exception_objects(self) -> bool {
        self.doubles || self.number_format_exceptions
    }

    fn of(program: &IntProgram) -> Self {
        Self {
            floats: uses_floats(program),
            doubles: uses_doubles(program),
            number_format_exceptions: uses_number_format_exceptions(program),
            typed_arrays: uses_typed_arrays(program),
            boolean_arrays: uses_boolean_arrays(program),
            forms: form::uses(program),
            text_fields: form::uses_text(program),
            choices: form::uses_choice(program),
            alerts: form::uses_alerts(program),
            string_buffers: string_buffer::uses(program),
            random: random::uses(program) || random::has_state_field(&program.fields),
            strings: uses_strings(program),
            commands: command::uses(program),
            byte_io: byte_io::uses(program) || byte_input::uses(program),
            threads: java_thread::uses(program),
            char_arrays: uses_char_arrays(program),
            short_arrays: uses_short_arrays(program),
            wide_arrays: uses_wide_arrays(program),
            fonts: font::uses(program),
            class_initializers: class_init::uses(program),
            object_arrays: uses_object_arrays(program),
            reference_checks: uses_reference_checks(program),
            ui: ui::uses_ui(program),
            arithmetic_faults: uses_arithmetic_exceptions(program),
            arrays: uses_arrays(program),
            arraycopy: uses_arraycopy(program),
            lcdui: uses_lcdui(program),
            rms: rms_binding::uses(program),
            timers: timer::uses(program),
            media: media::uses(program),
        }
    }
    fn format(self) -> u16 {
        if self.ui {
            UI_CHECKPOINT_FORMAT_VERSION
        } else if self.lcdui {
            LCDUI_CHECKPOINT_FORMAT_VERSION
        } else if self.arrays || self.boolean_arrays || self.strings || self.string_buffers {
            ARRAY_CHECKPOINT_FORMAT_VERSION
        } else {
            CHECKPOINT_FORMAT_VERSION
        }
    }
    fn runtime(self) -> u16 {
        if self.random {
            RANDOM_CHECKPOINT_RUNTIME_VERSION
        } else if self.class_initializers {
            CLASS_INITIALIZATION_CHECKPOINT_RUNTIME_VERSION
        } else if self.fonts {
            FONT_CHECKPOINT_RUNTIME_VERSION
        } else if self.wide_arrays {
            WIDE_ARRAY_CHECKPOINT_RUNTIME_VERSION
        } else if self.short_arrays {
            SHORT_ARRAY_CHECKPOINT_RUNTIME_VERSION
        } else if self.string_buffers {
            STRING_BUFFER_CHECKPOINT_RUNTIME_VERSION
        } else if self.number_format_exceptions {
            NUMBER_FORMAT_EXCEPTION_CHECKPOINT_RUNTIME_VERSION
        } else if self.doubles {
            DOUBLE_CHECKPOINT_RUNTIME_VERSION
        } else if self.alerts {
            ALERT_CHECKPOINT_RUNTIME_VERSION
        } else if self.choices {
            CHOICE_CHECKPOINT_RUNTIME_VERSION
        } else if self.boolean_arrays {
            BOOLEAN_ARRAY_CHECKPOINT_RUNTIME_VERSION
        } else if self.text_fields {
            TEXT_FIELD_CHECKPOINT_RUNTIME_VERSION
        } else if self.forms {
            FORM_CHECKPOINT_RUNTIME_VERSION
        } else if self.typed_arrays {
            TYPED_ARRAY_CHECKPOINT_RUNTIME_VERSION
        } else if self.floats {
            FLOAT_CHECKPOINT_RUNTIME_VERSION
        } else if self.threads {
            THREAD_CHECKPOINT_RUNTIME_VERSION
        } else if self.commands {
            COMMAND_CHECKPOINT_RUNTIME_VERSION
        } else if self.byte_io {
            BYTE_IO_RUNTIME_VERSION
        } else if self.object_arrays {
            OBJECT_ARRAY_RUNTIME_VERSION
        } else if self.strings {
            STRING_RUNTIME_VERSION
        } else if self.char_arrays {
            CHAR_ARRAY_RUNTIME_VERSION
        } else if self.reference_checks {
            REFERENCE_CHECK_RUNTIME_VERSION
        } else if self.ui {
            UI_CHECKPOINT_RUNTIME_VERSION
        } else if self.arithmetic_faults {
            ARITHMETIC_CHECKPOINT_RUNTIME_VERSION
        } else if self.lcdui {
            LCDUI_CHECKPOINT_RUNTIME_VERSION
        } else if self.arraycopy {
            ARRAYCOPY_CHECKPOINT_RUNTIME_VERSION
        } else if self.arrays {
            ARRAY_CHECKPOINT_RUNTIME_VERSION
        } else {
            CHECKPOINT_RUNTIME_SEMANTICS_VERSION
        }
    }
    fn limit(self, identity: &ProgramIdentity) -> usize {
        if self.ui || self.media || identity.is_midlet() {
            MAX_UI_CHECKPOINT_BYTES
        } else if self.lcdui {
            MAX_LCDUI_CHECKPOINT_BYTES
        } else if self.arrays || self.boolean_arrays || self.strings || self.string_buffers {
            MAX_ARRAY_CHECKPOINT_BYTES
        } else {
            MAX_CHECKPOINT_BYTES
        }
    }
}

struct HeapDecodeBudget {
    object_record_limit: usize,
    array_bytes: usize,
    image_bytes: usize,
    string_bytes: usize,
    string_buffer_bytes: usize,
    audio_bytes: usize,
}

impl Default for HeapDecodeBudget {
    fn default() -> Self {
        Self {
            object_record_limit: DEFAULT_HEAP_OBJECT_RECORDS,
            array_bytes: 0,
            image_bytes: 0,
            string_bytes: 0,
            string_buffer_bytes: 0,
            audio_bytes: 0,
        }
    }
}

fn uses_floats(program: &IntProgram) -> bool {
    program
        .fields
        .iter()
        .any(|field| field.value_type == ValueType::Float)
        || program.methods.iter().any(|method| {
            method.return_type == ReturnType::Float
                || method.parameters.contains(&ValueType::Float)
                || method.instructions.iter().any(|instruction| {
                    matches!(instruction.op, Op::Math(call) if call.value_type() == ValueType::Float)
                        || matches!(instruction.op, Op::BoxedIntegral(call) if call.result() == ValueType::Float)
                        || matches!(instruction.op, Op::ScalarBits(call) if call.uses_float())
                        || matches!(
                        instruction.op,
                        Op::PushFloat(_)
                            | Op::ArrayLoad(ArrayKind::Float)
                            | Op::ArrayStore(ArrayKind::Float)
                            | Op::LoadFloat(_)
                            | Op::StoreFloat(_)
                            | Op::AddFloat
                            | Op::SubtractFloat
                            | Op::MultiplyFloat
                            | Op::DivideFloat
                            | Op::RemainderFloat
                            | Op::NegateFloat
                            | Op::IntToFloat
                            | Op::LongToFloat
                            | Op::FloatToInt
                            | Op::FloatToLong
                            | Op::FloatToDouble
                            | Op::DoubleToFloat
                            | Op::CompareFloat { .. }
                            | Op::ReturnFloat
                    )
                })
        })
}

fn uses_doubles(program: &IntProgram) -> bool {
    program
        .fields
        .iter()
        .any(|field| field.value_type == ValueType::Double)
        || program.methods.iter().any(|method| {
            method.return_type == ReturnType::Double
                || method.parameters.contains(&ValueType::Double)
                || method.instructions.iter().any(|instruction| {
                    matches!(instruction.op, Op::Math(call) if call.value_type() == ValueType::Double)
                        || matches!(instruction.op, Op::BoxedIntegral(call) if call.result() == ValueType::Double)
                        || matches!(instruction.op, Op::ScalarBits(call) if call.uses_double())
                        || matches!(
                        instruction.op,
                        Op::PushDouble(_)
                            | Op::ArrayLoad(ArrayKind::Double)
                            | Op::ArrayStore(ArrayKind::Double)
                            | Op::LoadDouble(_)
                            | Op::StoreDouble(_)
                            | Op::AddDouble
                            | Op::SubtractDouble
                            | Op::MultiplyDouble
                            | Op::DivideDouble
                            | Op::RemainderDouble
                            | Op::NegateDouble
                            | Op::IntToDouble
                            | Op::LongToDouble
                            | Op::FloatToDouble
                            | Op::DoubleToInt
                            | Op::DoubleToLong
                            | Op::DoubleToFloat
                            | Op::CompareDouble { .. }
                            | Op::ReturnDouble
                            | Op::DoubleText(_)
                    )
                })
        })
}

fn uses_explicit_number_format_exception_constructor(program: &IntProgram) -> bool {
    program.methods.iter().any(|method| {
        method.owner == ClassId::NumberFormatException
            && method.constructor
            && method.name == b"<init>"
            && method.descriptor == b"()V"
    })
}

fn uses_number_format_exceptions(program: &IntProgram) -> bool {
    uses_explicit_number_format_exception_constructor(program)
        || boxed_integral::uses_parse(program)
}

fn uses_typed_arrays(program: &IntProgram) -> bool {
    program_references_class(program, |class| matches!(class, ClassId::TypedArray(_)))
}

fn scheduler_runtime_version(program: &IntProgram, identity: &ProgramIdentity) -> u16 {
    let package_input = program
        .class_environment
        .class(ClassId::PackageInputStream)
        .is_some();
    match (package_input, ui::uses_canvas_viewport(program)) {
        (true, true) => SCHEDULER_PACKAGE_INPUT_VIEWPORT_RUNTIME_VERSION,
        (true, false) => SCHEDULER_PACKAGE_INPUT_RUNTIME_VERSION,
        (false, true) => SCHEDULER_CANVAS_VIEWPORT_RUNTIME_VERSION,
        (false, false) => legacy_scheduler_runtime_version(program, identity),
    }
}

fn scheduler_checkpoint_has_canvas_viewport(program: &IntProgram, version: u16) -> bool {
    matches!(
        version,
        SCHEDULER_CANVAS_VIEWPORT_RUNTIME_VERSION
            | SCHEDULER_PACKAGE_INPUT_VIEWPORT_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_EXPANDED_MIDLET_HEAP_RUNTIME_VERSION
    ) && ui::uses_canvas_viewport(program)
}

fn scheduler_runtime_version_with_heap_limit(
    program: &IntProgram,
    identity: &ProgramIdentity,
    object_record_limit: usize,
) -> u16 {
    if object_record_limit == EXPANDED_MIDLET_HEAP_OBJECT_RECORDS {
        SCHEDULER_CHECKPOINT_EXPANDED_MIDLET_HEAP_RUNTIME_VERSION
    } else {
        scheduler_runtime_version(program, identity)
    }
}

fn legacy_scheduler_runtime_version(program: &IntProgram, identity: &ProgramIdentity) -> u16 {
    if random::has_state_field(&program.fields) {
        SCHEDULER_RANDOM_RUNTIME_VERSION
    } else if class_init::uses(program) {
        SCHEDULER_CLASS_INITIALIZATION_RUNTIME_VERSION
    } else if font::uses(program) {
        SCHEDULER_FONT_RUNTIME_VERSION
    } else if uses_wide_arrays(program) {
        SCHEDULER_WIDE_ARRAY_RUNTIME_VERSION
    } else if uses_short_arrays(program) {
        SCHEDULER_SHORT_ARRAY_RUNTIME_VERSION
    } else if string_buffer::uses(program) {
        SCHEDULER_STRING_BUFFER_RUNTIME_VERSION
    } else if uses_number_format_exceptions(program) {
        SCHEDULER_NUMBER_FORMAT_EXCEPTION_RUNTIME_VERSION
    } else if uses_doubles(program) {
        SCHEDULER_DOUBLE_RUNTIME_VERSION
    } else if form::uses_alerts(program) {
        SCHEDULER_ALERT_RUNTIME_VERSION
    } else if form::uses_choice(program) {
        SCHEDULER_CHOICE_RUNTIME_VERSION
    } else if uses_boolean_arrays(program) {
        SCHEDULER_BOOLEAN_ARRAY_RUNTIME_VERSION
    } else if form::uses_text(program) {
        SCHEDULER_TEXT_FIELD_RUNTIME_VERSION
    } else if form::uses(program) {
        SCHEDULER_FORM_RUNTIME_VERSION
    } else if uses_typed_arrays(program) {
        SCHEDULER_TYPED_ARRAY_RUNTIME_VERSION
    } else if uses_floats(program) {
        SCHEDULER_FLOAT_RUNTIME_VERSION
    } else if game_canvas_binding::uses(program) {
        SCHEDULER_GAME_CANVAS_RUNTIME_VERSION
    } else if rms_binding::uses(program) {
        SCHEDULER_RMS_RUNTIME_VERSION
    } else if java_thread::uses(program) {
        SCHEDULER_THREAD_RUNTIME_VERSION
    } else if command::uses(program) {
        SCHEDULER_COMMAND_RUNTIME_VERSION
    } else if byte_io::uses(program) || byte_input::uses(program) {
        SCHEDULER_BYTE_IO_RUNTIME_VERSION
    } else if uses_object_arrays(program) {
        SCHEDULER_OBJECT_ARRAY_RUNTIME_VERSION
    } else if uses_strings(program) {
        SCHEDULER_STRING_RUNTIME_VERSION
    } else if uses_char_arrays(program) {
        SCHEDULER_CHAR_ARRAY_RUNTIME_VERSION
    } else if uses_reference_checks(program) {
        SCHEDULER_REFERENCE_CHECK_RUNTIME_VERSION
    } else if ui::uses_ui(program) {
        SCHEDULER_UI_RUNTIME_VERSION
    } else if uses_arithmetic_exceptions(program) {
        SCHEDULER_ARITHMETIC_RUNTIME_VERSION
    } else if uses_lcdui(program) {
        SCHEDULER_LCDUI_RUNTIME_VERSION
    } else if uses_arraycopy(program) {
        SCHEDULER_ARRAYCOPY_RUNTIME_VERSION
    } else if uses_arrays(program) {
        SCHEDULER_ARRAY_RUNTIME_VERSION
    } else if uses_midlet_notifications(program) {
        SCHEDULER_CHECKPOINT_MIDLET_NOTIFICATION_RUNTIME_VERSION
    } else if program
        .class_environment
        .class(ClassId::MidletStateChangeException)
        .is_some()
    {
        SCHEDULER_CHECKPOINT_MIDLET_REFUSAL_RUNTIME_VERSION
    } else if program.class_environment.class(ClassId::Midlet).is_some() {
        SCHEDULER_CHECKPOINT_MIDLET_RUNTIME_VERSION
    } else if uses_session_service(program, SessionService::HostEcho) {
        SCHEDULER_CHECKPOINT_HOST_TERMINATION_RUNTIME_VERSION
    } else if uses_session_service(program, SessionService::DelayNanos) || timer::uses(program) {
        SCHEDULER_CHECKPOINT_TIMER_RUNTIME_VERSION
    } else if program.launch_constructor().is_some() {
        SCHEDULER_CHECKPOINT_CONSTRUCTOR_RUNTIME_VERSION
    } else if !identity.callback_entries.is_empty() {
        SCHEDULER_CHECKPOINT_EXPLICIT_CALLBACK_RUNTIME_VERSION
    } else {
        SCHEDULER_CHECKPOINT_RUNTIME_SEMANTICS_VERSION
    }
}

fn is_midlet_runtime_version(version: u16) -> bool {
    matches!(
        version,
        SCHEDULER_CHECKPOINT_MIDLET_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_MIDLET_REFUSAL_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_MIDLET_NOTIFICATION_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_EXPANDED_MIDLET_HEAP_RUNTIME_VERSION
    )
}

fn scheduler_preparation_mode(program: &IntProgram) -> u8 {
    if program.class_environment.class(ClassId::Midlet).is_some() {
        CHECKPOINT_MIDLET_PREPARATION_MODE
    } else {
        CHECKPOINT_SCHEDULER_PREPARATION_MODE
    }
}

fn encode_scheduler_checkpoint(
    machine: &SchedulerMachine,
    identity: &ProgramIdentity,
) -> Result<Vec<u8>, CheckpointError> {
    if identity.preparation_mode != scheduler_preparation_mode(&machine.engine.program)
        || !checkpoint_identity_within_limits(identity)
    {
        return Err(CheckpointError::UnsupportedState);
    }
    class_init::validate(
        &machine.engine.program,
        &machine.engine.class_initialization,
        machine
            .contexts
            .iter()
            .map(|c| (c.id, c.frames.as_slice(), c.blocked)),
    )?;
    let features = HeapFeatures::of(&machine.engine.program);
    let limit = features.limit(identity);
    validate_heap_counter(&machine.engine.objects, machine.engine.next_object_id)?;
    let explicit_ids = machine.engine.needs_explicit_heap_ids();
    let format_version = if explicit_ids {
        EXPLICIT_HEAP_FORMAT_VERSION
    } else {
        features.format()
    };
    let mut payload = CheckpointWriter::new(limit - CHECKPOINT_HEADER_LEN);
    payload.explicit_ids = explicit_ids;
    encode_program_identity(&mut payload, identity)?;
    let expected_runtime = scheduler_runtime_version_with_heap_limit(
        &machine.engine.program,
        identity,
        machine.engine.object_record_limit,
    );
    let runtime_version = if explicit_ids {
        expected_runtime.max(SCHEDULER_EXPLICIT_HEAP_RUNTIME_VERSION)
    } else if expected_runtime == SCHEDULER_THREAD_RUNTIME_VERSION
        || features.random
        || features.string_buffers
        || features.floats
        || features.doubles
        || features.number_format_exceptions
        || features.rms
        || features.fonts
        || features.class_initializers
        || is_midlet_runtime_version(expected_runtime)
        || features.ui
        || features.strings
        || features.object_arrays
        || features.arrays
        || features.lcdui
        || features.reference_checks
        || features.arithmetic_faults
    {
        expected_runtime
    } else if machine.contexts.len() > machine.engine.program.entries.len() {
        SCHEDULER_CHECKPOINT_DYNAMIC_CALLBACK_RUNTIME_VERSION
    } else {
        scheduler_runtime_version(&machine.engine.program, identity)
    };
    if runtime_version >= SCHEDULER_CHECKPOINT_EXPLICIT_CALLBACK_RUNTIME_VERSION {
        encode_method_entries(&mut payload, &identity.callback_entries)?;
    }
    payload.u64(machine.selected.unwrap_or(0))?;
    payload.u8(machine.remaining_quantum)?;
    payload.u64(machine.next_thread_id)?;
    if runtime_version >= SCHEDULER_CHECKPOINT_TIMER_RUNTIME_VERSION {
        payload.u64(machine.next_timer_sequence)?;
    }
    if runtime_version >= SCHEDULER_CHECKPOINT_HOST_RUNTIME_VERSION {
        payload.u64(machine.engine.next_request_sequence)?;
    }

    payload.u16(machine.ready.len())?;
    for thread_id in &machine.ready {
        payload.u64(*thread_id)?;
    }

    payload.u16(machine.engine.static_fields.len())?;
    for value in &machine.engine.static_fields {
        encode_value(&mut payload, Some(*value))?;
    }
    class_init::encode(&mut payload, &machine.engine.class_initialization)?;
    payload.u16(machine.engine.objects.len())?;
    if explicit_ids {
        payload.u64(machine.engine.next_object_id)?;
    }
    for (index, object) in machine.engine.objects.iter().enumerate() {
        encode_object_record(&mut payload, index + 1, object, features)?;
    }
    if features.ui {
        ui::encode(
            &mut payload,
            machine
                .engine
                .ui
                .as_ref()
                .ok_or(CheckpointError::UnsupportedState)?,
            features.commands,
            game_canvas_binding::uses(&machine.engine.program),
            features.item_events(),
            features.alerts,
            scheduler_checkpoint_has_canvas_viewport(&machine.engine.program, runtime_version),
        )?;
    }
    let active_monitors = machine
        .monitors
        .iter()
        .filter(|monitor| monitor.is_some())
        .count();
    payload.u16(active_monitors)?;
    for (index, monitor) in machine.monitors.iter().enumerate() {
        let Some(monitor) = monitor else {
            continue;
        };
        let owner = monitor
            .owner_thread
            .ok_or(CheckpointError::InvalidObjectGraph)?;
        if monitor.reentry_count == 0 {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        payload.object_id(
            machine
                .engine
                .objects
                .get(index)
                .ok_or(CheckpointError::InvalidObjectGraph)?
                .id,
        )?;
        payload.u64(owner)?;
        payload.u32(
            usize::try_from(monitor.reentry_count).map_err(|_| CheckpointError::InvalidEncoding)?,
        )?;
        payload.u16(monitor.entry_queue.len())?;
        for thread_id in &monitor.entry_queue {
            payload.u64(*thread_id)?;
        }
    }
    payload.u16(machine.contexts.len())?;
    for context in &machine.contexts {
        payload.u64(context.id)?;
        payload.u16(context.root_method)?;
        if features.threads {
            match context.guest_thread {
                Some(id) => {
                    payload.u8(1)?;
                    payload.object_id(id)?;
                }
                None => payload.u8(0)?,
            }
        }
        match context.terminal {
            None => payload.u8(0)?,
            Some(SchedulerTerminalOutcome::Returned(value)) => {
                payload.u8(1)?;
                payload.i32(value)?;
            }
            Some(SchedulerTerminalOutcome::Uncaught(object)) => {
                payload.u8(2)?;
                payload.object_id(object)?;
            }
            Some(SchedulerTerminalOutcome::ReturnedVoid) => payload.u8(3)?,
            Some(SchedulerTerminalOutcome::HostTerminated(HostTerminalOutcome::Cancelled)) => {
                payload.u8(4)?
            }
            Some(SchedulerTerminalOutcome::HostTerminated(HostTerminalOutcome::Failed(code))) => {
                payload.u8(5)?;
                payload.u16(usize::from(code))?;
            }
        }
        match context.blocked {
            None => payload.u8(0)?,
            Some(SchedulerBlock::Monitor(object)) => {
                payload.u8(1)?;
                payload.object_id(object)?;
            }
            Some(SchedulerBlock::ClassInitialization(index)) => {
                payload.u8(4)?;
                payload.u16(usize::from(index))?;
            }
            Some(SchedulerBlock::Timer { deadline, sequence }) => {
                payload.u8(2)?;
                payload.u64(deadline)?;
                payload.u64(sequence)?;
            }
            Some(SchedulerBlock::Host(pending)) => {
                payload.u8(3)?;
                payload.u64(pending.sequence)?;
                payload.i32(pending.argument)?;
                payload.u16(pending.caller_method)?;
                payload.u16(pending.call_site_pc)?;
                payload.u16(pending.continuation_pc)?;
            }
        }
        payload.u16(context.frames.len())?;
        for frame in &context.frames {
            payload.u16(frame.method)?;
            let method = &machine.engine.program.methods[frame.method];
            let pc = method
                .instructions
                .get(frame.position)
                .ok_or(CheckpointError::InvalidFrame)?
                .pc;
            payload.u16(pc)?;
            match frame.call_site_pc {
                None => payload.u8(0)?,
                Some(pc) => {
                    payload.u8(1)?;
                    payload.u16(pc)?;
                }
            }
            match frame.invocation_receiver {
                None => payload.u8(0)?,
                Some(id) => {
                    payload.u8(1)?;
                    payload.object_id(id)?;
                }
            }
            payload.u16(frame.locals.len())?;
            for value in &frame.locals {
                encode_value(&mut payload, *value)?;
            }
            payload.u16(frame.stack.len())?;
            for value in &frame.stack {
                encode_value(&mut payload, Some(*value))?;
            }
        }
    }

    let mut image = CheckpointWriter::new(limit);
    image.push(CHECKPOINT_MAGIC)?;
    image.push(&format_version.to_be_bytes())?;
    image.push(&runtime_version.to_be_bytes())?;
    image.u32(payload.bytes.len())?;
    image.push(&[0, 0, 0, 0])?;
    image.push(&payload.bytes)?;
    let checksum = crc32_parts(&image.bytes[..16], &image.bytes[CHECKPOINT_HEADER_LEN..]);
    image.bytes[16..20].copy_from_slice(&checksum.to_be_bytes());
    Ok(image.bytes)
}

fn decode_scheduler_checkpoint(
    program: &IntProgram,
    identity: &ProgramIdentity,
    image: &[u8],
    object_record_limit: usize,
) -> Result<SchedulerCheckpointCandidate, CheckpointError> {
    let features = HeapFeatures::of(program);
    if image.len() > features.limit(identity) {
        return Err(CheckpointError::InputTooLarge);
    }
    if image.len() < CHECKPOINT_HEADER_LEN || &image[..8] != CHECKPOINT_MAGIC {
        return Err(CheckpointError::InvalidHeader);
    }
    let format_version = u16::from_be_bytes(image[8..10].try_into().expect("header slice"));
    let explicit_ids = format_version == EXPLICIT_HEAP_FORMAT_VERSION;
    if !explicit_ids && format_version != features.format() {
        return Err(CheckpointError::UnsupportedFormatVersion);
    }
    let runtime_version = u16::from_be_bytes(image[10..12].try_into().expect("header slice"));
    if !matches!(
        runtime_version,
        SCHEDULER_CHECKPOINT_LEGACY_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_REACTIVATION_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_RUNTIME_SEMANTICS_VERSION
            | SCHEDULER_CHECKPOINT_EXPLICIT_CALLBACK_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_CONSTRUCTOR_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_TIMER_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_HOST_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_HOST_TERMINATION_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_DYNAMIC_CALLBACK_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_MIDLET_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_MIDLET_REFUSAL_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_MIDLET_NOTIFICATION_RUNTIME_VERSION
            | SCHEDULER_ARRAY_RUNTIME_VERSION
            | SCHEDULER_ARRAYCOPY_RUNTIME_VERSION
            | SCHEDULER_LCDUI_RUNTIME_VERSION
            | SCHEDULER_ARITHMETIC_RUNTIME_VERSION
            | SCHEDULER_REFERENCE_CHECK_RUNTIME_VERSION
            | SCHEDULER_UI_RUNTIME_VERSION
            | SCHEDULER_EXPLICIT_HEAP_RUNTIME_VERSION
            | SCHEDULER_CHAR_ARRAY_RUNTIME_VERSION
            | SCHEDULER_STRING_RUNTIME_VERSION
            | SCHEDULER_BYTE_IO_RUNTIME_VERSION
            | SCHEDULER_OBJECT_ARRAY_RUNTIME_VERSION
            | SCHEDULER_COMMAND_RUNTIME_VERSION
            | SCHEDULER_THREAD_RUNTIME_VERSION
            | SCHEDULER_RMS_RUNTIME_VERSION
            | SCHEDULER_GAME_CANVAS_RUNTIME_VERSION
            | SCHEDULER_FLOAT_RUNTIME_VERSION
            | SCHEDULER_TYPED_ARRAY_RUNTIME_VERSION
            | SCHEDULER_FORM_RUNTIME_VERSION
            | SCHEDULER_TEXT_FIELD_RUNTIME_VERSION
            | SCHEDULER_BOOLEAN_ARRAY_RUNTIME_VERSION
            | SCHEDULER_CHOICE_RUNTIME_VERSION
            | SCHEDULER_ALERT_RUNTIME_VERSION
            | SCHEDULER_DOUBLE_RUNTIME_VERSION
            | SCHEDULER_NUMBER_FORMAT_EXCEPTION_RUNTIME_VERSION
            | SCHEDULER_STRING_BUFFER_RUNTIME_VERSION
            | SCHEDULER_SHORT_ARRAY_RUNTIME_VERSION
            | SCHEDULER_WIDE_ARRAY_RUNTIME_VERSION
            | SCHEDULER_FONT_RUNTIME_VERSION
            | SCHEDULER_CLASS_INITIALIZATION_RUNTIME_VERSION
            | SCHEDULER_CANVAS_VIEWPORT_RUNTIME_VERSION
            | SCHEDULER_RANDOM_RUNTIME_VERSION
            | SCHEDULER_PACKAGE_INPUT_RUNTIME_VERSION
            | SCHEDULER_PACKAGE_INPUT_VIEWPORT_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_EXPANDED_MIDLET_HEAP_RUNTIME_VERSION
    ) {
        return Err(CheckpointError::UnsupportedRuntimeVersion);
    }
    if !explicit_ids && runtime_version == SCHEDULER_EXPLICIT_HEAP_RUNTIME_VERSION {
        return Err(CheckpointError::UnsupportedRuntimeVersion);
    }
    let payload_len = u32::from_be_bytes(image[12..16].try_into().expect("header slice")) as usize;
    if payload_len != image.len() - CHECKPOINT_HEADER_LEN {
        return Err(CheckpointError::InvalidLength);
    }
    let expected_checksum = u32::from_be_bytes(image[16..20].try_into().expect("header slice"));
    if crc32_parts(&image[..16], &image[CHECKPOINT_HEADER_LEN..]) != expected_checksum {
        return Err(CheckpointError::ChecksumMismatch);
    }

    let mut reader = CheckpointReader::new(&image[CHECKPOINT_HEADER_LEN..]);
    reader.explicit_ids = explicit_ids;
    verify_program_identity(&mut reader, identity)?;
    let expected_runtime = if explicit_ids {
        scheduler_runtime_version_with_heap_limit(program, identity, object_record_limit)
            .max(SCHEDULER_EXPLICIT_HEAP_RUNTIME_VERSION)
    } else {
        scheduler_runtime_version_with_heap_limit(program, identity, object_record_limit)
    };
    let legacy_canvas = match expected_runtime {
        SCHEDULER_CANVAS_VIEWPORT_RUNTIME_VERSION => {
            runtime_version
                == legacy_scheduler_runtime_version(program, identity).max(if explicit_ids {
                    SCHEDULER_EXPLICIT_HEAP_RUNTIME_VERSION
                } else {
                    0
                })
        }
        SCHEDULER_PACKAGE_INPUT_VIEWPORT_RUNTIME_VERSION => {
            runtime_version == SCHEDULER_PACKAGE_INPUT_RUNTIME_VERSION
        }
        _ => false,
    };
    let fixed_profile = explicit_ids
        || expected_runtime == SCHEDULER_PACKAGE_INPUT_RUNTIME_VERSION
        || features.random
        || features.floats
        || features.doubles
        || features.number_format_exceptions
        || features.string_buffers
        || features.rms
        || features.fonts
        || features.class_initializers
        || features.boolean_arrays
        || java_thread::uses(program)
        || features.commands
        || features.ui
        || features.strings
        || features.object_arrays
        || features.arrays
        || features.lcdui
        || features.reference_checks
        || features.arithmetic_faults
        || object_record_limit != DEFAULT_HEAP_OBJECT_RECORDS;
    let extended_runtime = matches!(
        runtime_version,
        SCHEDULER_STRING_RUNTIME_VERSION
            | SCHEDULER_COMMAND_RUNTIME_VERSION
            | SCHEDULER_THREAD_RUNTIME_VERSION
            | SCHEDULER_RMS_RUNTIME_VERSION
            | SCHEDULER_GAME_CANVAS_RUNTIME_VERSION
            | SCHEDULER_FLOAT_RUNTIME_VERSION
            | SCHEDULER_TYPED_ARRAY_RUNTIME_VERSION
            | SCHEDULER_FORM_RUNTIME_VERSION
            | SCHEDULER_TEXT_FIELD_RUNTIME_VERSION
            | SCHEDULER_BOOLEAN_ARRAY_RUNTIME_VERSION
            | SCHEDULER_CHOICE_RUNTIME_VERSION
            | SCHEDULER_ALERT_RUNTIME_VERSION
            | SCHEDULER_DOUBLE_RUNTIME_VERSION
            | SCHEDULER_NUMBER_FORMAT_EXCEPTION_RUNTIME_VERSION
            | SCHEDULER_STRING_BUFFER_RUNTIME_VERSION
            | SCHEDULER_SHORT_ARRAY_RUNTIME_VERSION
            | SCHEDULER_WIDE_ARRAY_RUNTIME_VERSION
            | SCHEDULER_FONT_RUNTIME_VERSION
            | SCHEDULER_CLASS_INITIALIZATION_RUNTIME_VERSION
            | SCHEDULER_CANVAS_VIEWPORT_RUNTIME_VERSION
            | SCHEDULER_PACKAGE_INPUT_RUNTIME_VERSION
            | SCHEDULER_PACKAGE_INPUT_VIEWPORT_RUNTIME_VERSION
            | SCHEDULER_BYTE_IO_RUNTIME_VERSION
            | SCHEDULER_OBJECT_ARRAY_RUNTIME_VERSION
            | SCHEDULER_ARRAY_RUNTIME_VERSION
            | SCHEDULER_ARRAYCOPY_RUNTIME_VERSION
            | SCHEDULER_LCDUI_RUNTIME_VERSION
            | SCHEDULER_ARITHMETIC_RUNTIME_VERSION
            | SCHEDULER_REFERENCE_CHECK_RUNTIME_VERSION
            | SCHEDULER_UI_RUNTIME_VERSION
            | SCHEDULER_CHECKPOINT_EXPANDED_MIDLET_HEAP_RUNTIME_VERSION
    );
    if (fixed_profile && runtime_version != expected_runtime && !legacy_canvas)
        || (!fixed_profile && extended_runtime)
        || is_midlet_runtime_version(runtime_version) != is_midlet_runtime_version(expected_runtime)
    {
        return Err(CheckpointError::ProgramMismatch);
    }
    let dynamic = runtime_version == SCHEDULER_CHECKPOINT_DYNAMIC_CALLBACK_RUNTIME_VERSION;
    let flexible_contexts = explicit_ids
        || features.random
        || features.floats
        || features.doubles
        || features.number_format_exceptions
        || features.string_buffers
        || features.rms
        || features.fonts
        || features.class_initializers
        || features.boolean_arrays
        || runtime_version == SCHEDULER_COMMAND_RUNTIME_VERSION
        || runtime_version == SCHEDULER_THREAD_RUNTIME_VERSION
        || is_midlet_runtime_version(runtime_version)
        || features.ui
        || features.strings
        || features.object_arrays
        || features.arrays
        || features.lcdui
        || features.reference_checks
        || features.arithmetic_faults
        || object_record_limit != DEFAULT_HEAP_OBJECT_RECORDS;
    let legacy_host = runtime_version == SCHEDULER_CHECKPOINT_HOST_RUNTIME_VERSION
        && expected_runtime == SCHEDULER_CHECKPOINT_HOST_TERMINATION_RUNTIME_VERSION;
    if runtime_version != expected_runtime
        && !legacy_host
        && !legacy_canvas
        && !dynamic
        && (runtime_version >= SCHEDULER_CHECKPOINT_EXPLICIT_CALLBACK_RUNTIME_VERSION
            || expected_runtime >= SCHEDULER_CHECKPOINT_EXPLICIT_CALLBACK_RUNTIME_VERSION)
    {
        return Err(CheckpointError::ProgramMismatch);
    }
    reader.floats = features.floats;
    reader.doubles = features.doubles;
    if runtime_version >= SCHEDULER_CHECKPOINT_EXPLICIT_CALLBACK_RUNTIME_VERSION {
        verify_method_entries(
            &mut reader,
            &identity.callback_entries,
            MAX_CALLBACK_ENTRIES,
        )?;
    }

    let selected = match reader.u64()? {
        0 => None,
        thread_id => Some(thread_id),
    };
    let remaining_quantum = reader.u8()?;
    let next_thread_id = reader.u64()?;
    let next_timer_sequence = if runtime_version >= SCHEDULER_CHECKPOINT_TIMER_RUNTIME_VERSION {
        reader.u64()?
    } else {
        1
    };
    let next_request_sequence = if runtime_version >= SCHEDULER_CHECKPOINT_HOST_RUNTIME_VERSION {
        reader.u64()?
    } else {
        1
    };

    let ready_count = bounded_count(reader.u16()?, MAX_THREADS)?;
    if !dynamic && !flexible_contexts && ready_count > program.entries.len() {
        return Err(CheckpointError::InvalidEncoding);
    }
    let mut ready = VecDeque::new();
    ready
        .try_reserve_exact(MAX_THREADS)
        .map_err(|_| CheckpointError::AllocationFailed)?;
    for _ in 0..ready_count {
        ready.push_back(reader.u64()?);
    }

    let static_fields = decode_field_values(&mut reader, program.fields.len())?;

    let class_initialization = class_init::decode(&mut reader, program)?;
    let object_count = bounded_count(reader.u16()?, object_record_limit)?;
    let next_object_id = if explicit_ids {
        reader.u64()?
    } else {
        object_count as u64 + 1
    };
    let mut objects = Vec::new();
    objects
        .try_reserve_exact(object_count)
        .map_err(|_| CheckpointError::AllocationFailed)?;
    let mut budget = HeapDecodeBudget {
        object_record_limit,
        ..Default::default()
    };
    for index in 0..object_count {
        objects.push(decode_object_record(
            &mut reader,
            index + 1,
            &program.class_environment,
            features,
            &mut budget,
        )?);
    }
    validate_heap_counter(&objects, next_object_id)?;
    let ui = if features.ui {
        Some(ui::decode(
            &mut reader,
            features.commands,
            game_canvas_binding::uses(program),
            features.item_events(),
            features.alerts,
            scheduler_checkpoint_has_canvas_viewport(program, runtime_version),
            object_record_limit,
        )?)
    } else {
        None
    };
    let monitor_count = bounded_count(reader.u16()?, object_record_limit)?;
    let mut monitors = Vec::new();
    monitors
        .try_reserve_exact(object_record_limit)
        .map_err(|_| CheckpointError::AllocationFailed)?;
    monitors.resize_with(object_record_limit, || None);
    let mut queued_context_count = 0usize;
    for _ in 0..monitor_count {
        let object_id = reader.object_id()?;
        let object_index =
            object_index(&objects, object_id).ok_or(CheckpointError::InvalidObjectGraph)?;
        if monitors[object_index].is_some() {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        let owner_thread = reader.u64()?;
        let reentry_count =
            u32::try_from(reader.u32()?).map_err(|_| CheckpointError::InvalidEncoding)?;
        if owner_thread == 0 || reentry_count == 0 {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        let entry_count = bounded_count(reader.u16()?, MAX_THREADS)?;
        queued_context_count = queued_context_count
            .checked_add(entry_count)
            .filter(|count| *count <= MAX_THREADS)
            .ok_or(CheckpointError::InputTooLarge)?;
        let mut entry_queue = VecDeque::new();
        entry_queue
            .try_reserve(entry_count)
            .map_err(|_| CheckpointError::AllocationFailed)?;
        for _ in 0..entry_count {
            entry_queue.push_back(reader.u64()?);
        }
        monitors[object_index] = Some(MonitorRecord {
            owner_thread: Some(owner_thread),
            reentry_count,
            entry_queue,
        });
    }
    let context_count = bounded_count(reader.u16()?, MAX_THREADS)?;
    let fixed_count = program.entries.len();
    if context_count < fixed_count || !flexible_contexts && (context_count > fixed_count) != dynamic
    {
        return Err(CheckpointError::InvalidEncoding);
    }
    let mut contexts = Vec::new();
    contexts
        .try_reserve_exact(MAX_THREADS)
        .map_err(|_| CheckpointError::AllocationFailed)?;
    let mut aggregate_frames = 0usize;
    for index in 0..context_count {
        let id = reader.u64()?;
        if runtime_version == SCHEDULER_CHECKPOINT_LEGACY_RUNTIME_VERSION
            && id != (index + 1) as u64
        {
            return Err(CheckpointError::InvalidEncoding);
        }
        let root_method = reader.u16()?;
        if runtime_version < SCHEDULER_CHECKPOINT_RUNTIME_SEMANTICS_VERSION
            && program.entries.get(index) != Some(&root_method)
        {
            return Err(CheckpointError::InvalidEncoding);
        }
        let guest_thread = if features.threads {
            match reader.u8()? {
                0 => None,
                1 => Some(reader.object_id()?),
                _ => return Err(CheckpointError::InvalidEncoding),
            }
        } else {
            None
        };
        let terminal = match reader.u8()? {
            0 => None,
            1 => Some(SchedulerTerminalOutcome::Returned(reader.i32()?)),
            2 => Some(SchedulerTerminalOutcome::Uncaught(reader.object_id()?)),
            3 if runtime_version >= SCHEDULER_CHECKPOINT_RUNTIME_SEMANTICS_VERSION => {
                Some(SchedulerTerminalOutcome::ReturnedVoid)
            }
            4 if runtime_version >= SCHEDULER_CHECKPOINT_HOST_TERMINATION_RUNTIME_VERSION => Some(
                SchedulerTerminalOutcome::HostTerminated(HostTerminalOutcome::Cancelled),
            ),
            5 if runtime_version >= SCHEDULER_CHECKPOINT_HOST_TERMINATION_RUNTIME_VERSION => {
                let code = reader.u16()? as u16;
                Some(SchedulerTerminalOutcome::HostTerminated(
                    HostTerminalOutcome::Failed(code),
                ))
            }
            _ => return Err(CheckpointError::InvalidEncoding),
        };
        let blocked = match reader.u8()? {
            0 => None,
            1 => Some(SchedulerBlock::Monitor(reader.object_id()?)),
            4 if features.class_initializers => {
                Some(SchedulerBlock::ClassInitialization(reader.u16()? as u16))
            }
            2 if runtime_version >= SCHEDULER_CHECKPOINT_TIMER_RUNTIME_VERSION => {
                Some(SchedulerBlock::Timer {
                    deadline: reader.u64()?,
                    sequence: reader.u64()?,
                })
            }
            3 if runtime_version >= SCHEDULER_CHECKPOINT_HOST_RUNTIME_VERSION => {
                Some(SchedulerBlock::Host(PendingHostCall {
                    operation: HostOperation::Echo,
                    sequence: reader.u64()?,
                    argument: reader.i32()?,
                    caller_method: reader.u16()?,
                    call_site_pc: reader.u16()?,
                    continuation_pc: reader.u16()?,
                }))
            }
            _ => return Err(CheckpointError::InvalidEncoding),
        };
        let frame_count = bounded_count(reader.u16()?, MAX_FRAMES)?;
        aggregate_frames = aggregate_frames
            .checked_add(frame_count)
            .filter(|count| *count <= MAX_FRAMES)
            .ok_or(CheckpointError::InputTooLarge)?;
        let mut frames = Vec::new();
        frames
            .try_reserve_exact(frame_count)
            .map_err(|_| CheckpointError::AllocationFailed)?;
        for _ in 0..frame_count {
            let method_id = reader.u16()?;
            let method = program
                .methods
                .get(method_id)
                .ok_or(CheckpointError::InvalidFrame)?;
            let pc = reader.u16()?;
            let position = method
                .instructions
                .binary_search_by_key(&pc, |instruction| instruction.pc)
                .map_err(|_| CheckpointError::InvalidFrame)?;
            let call_site_pc = match reader.u8()? {
                0 => None,
                1 => Some(reader.u16()?),
                _ => return Err(CheckpointError::InvalidEncoding),
            };
            let invocation_receiver = match reader.u8()? {
                0 => None,
                1 => Some(reader.object_id()?),
                _ => return Err(CheckpointError::InvalidEncoding),
            };
            let local_count = bounded_count(reader.u16()?, MAX_TYPED_LOCALS)?;
            if local_count != method.max_locals {
                return Err(CheckpointError::InvalidFrame);
            }
            let mut locals = Vec::new();
            locals
                .try_reserve_exact(local_count)
                .map_err(|_| CheckpointError::AllocationFailed)?;
            for _ in 0..local_count {
                locals.push(decode_value(&mut reader, true)?);
            }
            let stack_count = bounded_count(reader.u16()?, MAX_STACK)?;
            let mut stack = Vec::new();
            stack
                .try_reserve_exact(stack_count)
                .map_err(|_| CheckpointError::AllocationFailed)?;
            for _ in 0..stack_count {
                stack.push(decode_value(&mut reader, false)?.expect("nonempty stack value"));
            }
            if runtime_stack_words(&stack) > method.max_stack {
                return Err(CheckpointError::InvalidFrame);
            }
            frames.push(IntFrame {
                method: method_id,
                position,
                call_site_pc,
                invocation_receiver,
                constructor_super_initialized: false,
                stack,
                locals,
            });
        }
        contexts.push(SchedulerContext {
            id,
            root_method,
            guest_thread,
            frames,
            blocked,
            terminal,
        });
    }
    reader.finish()?;
    Ok(SchedulerCheckpointCandidate {
        class_initialization,
        ui,
        static_fields,
        objects,
        next_object_id,
        monitors,
        contexts,
        ready,
        selected,
        remaining_quantum,
        next_thread_id,
        next_timer_sequence,
        next_request_sequence,
    })
}

fn crc32_parts(first: &[u8], second: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in first.iter().chain(second) {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            let mask = 0u32.wrapping_sub(crc & 1);
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

#[derive(Clone, Copy)]
enum RequestedFact {
    Frame(usize),
    Caller(usize),
    PendingHost,
}

fn checkpoint_method_limit(program: &IntProgram) -> usize {
    program.class_environment.bundle_limits().methods
        + program.class_environment.initializers.len()
        + program.class_environment.reflection_factories.len()
        + 6
        + if ui::uses_ui(program) {
            ui::BASE_METHOD_ALLOWANCE
        } else {
            0
        }
        + if form::uses(program) {
            form_binding::METHOD_ALLOWANCE + if list::uses(program) { 19 } else { 0 }
        } else {
            0
        }
        + if game_canvas_binding::uses(program) {
            game_canvas_binding::METHOD_ALLOWANCE
        } else {
            0
        }
        + if command::uses(program) {
            command::METHOD_ALLOWANCE + ui::COMMAND_METHOD_ALLOWANCE
        } else {
            0
        }
        + if byte_io::uses(program) {
            byte_io::METHOD_ALLOWANCE
        } else {
            0
        }
        + program
            .methods
            .iter()
            .filter(|method| byte_input::is_class(method.owner) || method.owner == ClassId::Reader)
            .count()
        + program
            .methods
            .iter()
            .filter(|method| method.owner == ClassId::DataInputStream)
            .count()
        + program
            .methods
            .iter()
            .filter(|method| {
                method.owner == ClassId::DataOutputStream
                    || method.owner == ClassId::PrintStream
                    || timer::is_class(method.owner)
                    || media::generated(method)
                    || image_stream::generated(method)
                    || boxed_integral::Kind::of_class(method.owner).is_some()
            })
            .count()
        + if java_thread::uses(program) {
            java_thread::METHOD_ALLOWANCE
        } else {
            0
        }
        + if uses_strings(program) {
            strings::MAX_CONSTRUCTOR_METHODS
        } else {
            0
        }
        + if uses_explicit_number_format_exception_constructor(program) {
            NUMBER_FORMAT_EXCEPTION_CONSTRUCTOR_METHOD_ALLOWANCE
        } else {
            0
        }
        + if string_buffer::uses(program) {
            string_buffer::METHOD_ALLOWANCE
        } else {
            0
        }
        + program
            .methods
            .iter()
            .filter(|method| {
                checked_exception::is_class(method.owner)
                    || checked_exception::is_generated_getter(method)
            })
            .count()
}

fn validate_checkpoint_state(
    program: &IntProgram,
    identity: &ProgramIdentity,
    state: CheckpointState<'_>,
) -> Result<(), CheckpointError> {
    let CheckpointState {
        static_fields,
        objects,
        frames,
        outcome,
        pending_host_call,
        next_request_sequence,
    } = state;
    let outcome_matches_pending = matches!(
        (outcome, pending_host_call),
        (MachineOutcome::Running, None)
            | (
                MachineOutcome::AwaitingHost,
                Some(PendingHostCall {
                    operation: HostOperation::Echo,
                    ..
                })
            )
    );
    if !outcome_matches_pending
        || next_request_sequence == 0
        || identity.preparation_mode != CHECKPOINT_REFERENCE_PREPARATION_MODE
        || !checkpoint_identity_within_limits(identity)
        || identity.entry_descriptor != b"()I"
        || frames.is_empty()
        || frames.len() > MAX_FRAMES
        || objects.len() > DEFAULT_HEAP_OBJECT_RECORDS
        || program.methods.len() > checkpoint_method_limit(program)
        || program.entry >= program.methods.len()
        || identity.entry_name != program.methods[program.entry].name
        || program
            .class_environment
            .class_name(program.methods[program.entry].owner)
            != Some(identity.entry_class.as_slice())
        || !program.methods[program.entry].is_static
        || identity.entry_descriptor != program.methods[program.entry].descriptor
        || program.methods[program.entry].return_type != ReturnType::Int
    {
        return Err(CheckpointError::UnsupportedState);
    }

    validate_object_graph(program, static_fields, objects, DEFAULT_HEAP_OBJECT_RECORDS)?;
    if java_thread::uses(program)
        && objects.iter().any(|object| {
            java_thread::state(program, objects, object.id)
                .is_some_and(|state| state != java_thread::NEW)
        })
    {
        return Err(CheckpointError::InvalidObjectGraph);
    }

    let mut requested_by_method = Vec::new();
    requested_by_method
        .try_reserve_exact(program.methods.len())
        .map_err(|_| CheckpointError::AllocationFailed)?;
    for _ in &program.methods {
        requested_by_method.push(Vec::<(usize, RequestedFact)>::new());
    }

    for (frame_index, frame) in frames.iter().enumerate() {
        let method = program
            .methods
            .get(frame.method)
            .ok_or(CheckpointError::InvalidFrame)?;
        if !(matches!(method.owner, ClassId::User(_))
            || byte_io::resumable_frame(method)
            || byte_input::resumable_frame(method)
            || method.owner == ClassId::Reader
            || method.owner == ClassId::DataInputStream
            || method.owner == ClassId::DataOutputStream
            || method.owner == ClassId::PrintStream
            || string_buffer::generated(method)
            || random::generated(method)
            || checked_exception::is_generated_getter(method)
            || class_reflection::is_factory(method)
            || command::resumable_frame(method)
            || form_binding::resumable_frame(method)
            || game_canvas_binding::resumable_frame(method)
            || java_thread::resumable_frame(method))
            || method.constructor
            || method.native_hook.is_some()
            || frame.constructor_super_initialized
            || frame.position >= method.instructions.len()
            || frame.locals.len() != method.max_locals
            || runtime_stack_words(&frame.stack) > method.max_stack
        {
            return Err(CheckpointError::UnsupportedState);
        }
        if frame_index == 0 {
            if frame.method != program.entry
                || frame.call_site_pc.is_some()
                || frame.invocation_receiver.is_some()
            {
                return Err(CheckpointError::InvalidFrame);
            }
        } else if frame.call_site_pc.is_none() {
            return Err(CheckpointError::InvalidFrame);
        }
        validate_frame_invocation_receiver(frame, method, program, objects)?;
        for value in frame.locals.iter().flatten().copied() {
            validate_heap_reference(value, objects)?;
        }
        for value in frame.stack.iter().copied() {
            validate_heap_reference(value, objects)?;
        }
        let requests = &mut requested_by_method[frame.method];
        requests
            .try_reserve(1)
            .map_err(|_| CheckpointError::AllocationFailed)?;
        requests.push((frame.position, RequestedFact::Frame(frame_index)));
    }

    for child_index in 1..frames.len() {
        let parent_index = child_index - 1;
        let parent = &frames[parent_index];
        let child = &frames[child_index];
        if class_init::driver(&program.methods[child.method]) {
            if !class_init::checkpoint_edge(program, parent, child) {
                return Err(CheckpointError::InvalidFrame);
            }
            continue;
        }
        let parent_method = &program.methods[parent.method];
        let call_pc = child.call_site_pc.ok_or(CheckpointError::InvalidFrame)?;
        let call_position = parent_method
            .instructions
            .binary_search_by_key(&call_pc, |instruction| instruction.pc)
            .map_err(|_| CheckpointError::InvalidFrame)?;
        if parent.position != call_position + 1
            || !checkpoint_call_matches(
                &program.methods[parent.method].instructions[call_position].op,
                parent_method.owner,
                child,
                program,
                objects,
            )
        {
            return Err(CheckpointError::InvalidFrame);
        }
        let requests = &mut requested_by_method[parent.method];
        requests
            .try_reserve(1)
            .map_err(|_| CheckpointError::AllocationFailed)?;
        requests.push((call_position, RequestedFact::Caller(child_index)));
    }

    if let Some(pending) = pending_host_call {
        if pending.sequence == 0
            || pending.sequence == u64::MAX
            || pending.sequence.checked_add(1) != Some(next_request_sequence)
            || pending.caller_method != frames.last().ok_or(CheckpointError::InvalidFrame)?.method
        {
            return Err(CheckpointError::InvalidFrame);
        }
        let frame_index = frames.len() - 1;
        let frame = &frames[frame_index];
        let method = &program.methods[frame.method];
        let call_position = method
            .instructions
            .binary_search_by_key(&pending.call_site_pc, |instruction| instruction.pc)
            .map_err(|_| CheckpointError::InvalidFrame)?;
        let continuation_pc = method
            .instructions
            .get(frame.position)
            .ok_or(CheckpointError::InvalidFrame)?
            .pc;
        if frame.position != call_position + 1
            || continuation_pc != pending.continuation_pc
            || !matches!(
                method.instructions[call_position].op,
                Op::Call(target)
                    if program.methods[target].native_hook == Some(pending.operation)
                        && program.methods[target].parameters == [ValueType::Int]
                        && program.methods[target].return_type == ReturnType::Int
            )
        {
            return Err(CheckpointError::InvalidFrame);
        }
        let requests = &mut requested_by_method[frame.method];
        requests
            .try_reserve(1)
            .map_err(|_| CheckpointError::AllocationFailed)?;
        requests.push((call_position, RequestedFact::PendingHost));
    }

    for (method_id, requests) in requested_by_method.iter().enumerate() {
        if requests.is_empty() {
            continue;
        }
        let method = &program.methods[method_id];
        let mut positions = Vec::new();
        positions
            .try_reserve_exact(requests.len())
            .map_err(|_| CheckpointError::AllocationFailed)?;
        positions.extend(requests.iter().map(|(position, _)| *position));
        let shapes = method
            .validate_at_positions_with_environment(
                &program.methods,
                &program.fields,
                &positions,
                &program.class_environment,
                &program.call_sites,
            )
            .map_err(|error| {
                if error.kind == PrepareErrorKind::AllocationFailed {
                    CheckpointError::AllocationFailed
                } else {
                    CheckpointError::InvalidFrame
                }
            })?;
        for ((position, request), shape) in requests.iter().zip(shapes.iter()) {
            match *request {
                RequestedFact::Frame(frame_index) => {
                    let frame = &frames[frame_index];
                    validate_frame_against_shape(
                        frame,
                        shape,
                        program,
                        objects,
                        (frame_index + 1 == frames.len() && pending_host_call.is_none())
                            || frames.get(frame_index + 1).is_some_and(|child| {
                                class_init::driver(&program.methods[child.method])
                            }),
                    )?;
                    image_stream::validate_frame(frame, method, objects)?;
                }
                RequestedFact::Caller(child_index) => {
                    let parent_index = child_index - 1;
                    let parent = &frames[parent_index];
                    let instruction = &program.methods[parent.method].instructions[*position];
                    if !checkpoint_call_matches(
                        &instruction.op,
                        program.methods[parent.method].owner,
                        &frames[child_index],
                        program,
                        objects,
                    ) {
                        return Err(CheckpointError::InvalidFrame);
                    }
                    let callee = &program.methods[frames[child_index].method];
                    let prefix_len = shape
                        .stack
                        .len()
                        .checked_sub(callee.parameters.len() + usize::from(!callee.is_static))
                        .ok_or(CheckpointError::InvalidFrame)?;
                    if parent.stack.len() != prefix_len {
                        return Err(CheckpointError::InvalidFrame);
                    }
                    for (actual, expected) in parent.stack.iter().zip(&shape.stack[..prefix_len]) {
                        validate_value_against_fact(*actual, *expected, program, objects)?;
                    }
                }
                RequestedFact::PendingHost => {
                    let pending = pending_host_call.ok_or(CheckpointError::InvalidFrame)?;
                    let frame = frames.last().ok_or(CheckpointError::InvalidFrame)?;
                    let instruction = &program.methods[frame.method].instructions[*position];
                    let Op::Call(target) = instruction.op else {
                        return Err(CheckpointError::InvalidFrame);
                    };
                    let callee = &program.methods[target];
                    if callee.native_hook != Some(pending.operation) {
                        return Err(CheckpointError::InvalidFrame);
                    }
                    let prefix_len = shape
                        .stack
                        .len()
                        .checked_sub(callee.parameters.len())
                        .ok_or(CheckpointError::InvalidFrame)?;
                    if frame.stack.len() != prefix_len {
                        return Err(CheckpointError::InvalidFrame);
                    }
                    for (actual, expected) in frame.stack.iter().zip(&shape.stack[..prefix_len]) {
                        validate_value_against_fact(*actual, *expected, program, objects)?;
                    }
                }
            }
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum SchedulerRequestedFact {
    Frame {
        index: usize,
        check_stack: bool,
        pending_result: bool,
    },
    Caller {
        parent: usize,
        child: usize,
    },
}

fn validate_scheduler_checkpoint_state(
    program: &IntProgram,
    identity: &ProgramIdentity,
    object_record_limit: usize,
    state: SchedulerCheckpointState<'_>,
) -> Result<(), CheckpointError> {
    let SchedulerCheckpointState {
        ui,
        static_fields,
        objects,
        monitors,
        contexts,
        ready,
        selected,
        remaining_quantum,
        next_thread_id,
        next_timer_sequence,
        next_request_sequence,
    } = state;
    let launch_constructor = program.launch_constructor();
    if identity.preparation_mode != scheduler_preparation_mode(program)
        || !checkpoint_identity_within_limits(identity)
        || launch_constructor.is_none()
            && !(2..=MAX_THREADS).contains(&identity.launch_entries.len())
        || program.entries.len() != identity.launch_entries.len()
        || contexts.len() < program.entries.len()
        || contexts.len() > MAX_THREADS
        || objects.len() > object_record_limit
        || monitors.len() != object_record_limit
        || program.methods.len() > checkpoint_method_limit(program)
        || program.fields.len() > program.class_environment.bundle_limits().fields
        || program
            .methods
            .iter()
            .any(|method| method.native_hook.is_some())
    {
        return Err(CheckpointError::UnsupportedState);
    }
    for (class_name, name, descriptor, method_id) in identity
        .launch_entries
        .iter()
        .zip(program.entries.iter().copied())
        .map(|((class_name, name, descriptor), method)| (class_name, name, descriptor, method))
    {
        let method = program
            .methods
            .get(method_id)
            .ok_or(CheckpointError::ProgramMismatch)?;
        if method.name != *name
            || method.descriptor != *descriptor
            || program.class_environment.class_name(method.owner) != Some(class_name.as_slice())
            || method.is_static == launch_constructor.is_some()
            || method.constructor != launch_constructor.is_some()
        {
            return Err(CheckpointError::ProgramMismatch);
        }
    }

    validate_object_graph(program, static_fields, objects, object_record_limit)?;
    ui::validate(ui, program, objects, contexts, next_thread_id)?;
    media::validate_callbacks(objects, contexts, program)?;
    if let Some(constructor) = launch_constructor {
        if heap_object(objects, ObjectId(1)).is_none_or(|object| object.class != constructor.owner)
        {
            return Err(CheckpointError::InvalidObjectGraph);
        }
    }

    let mut max_thread_id = 0u64;
    let mut live_count = 0usize;
    let mut blocked_count = 0usize;
    let mut aggregate_frames = 0usize;
    let mut context_ids = BTreeMap::new();
    let mut flat_frames = Vec::<&IntFrame>::new();
    flat_frames
        .try_reserve(MAX_FRAMES)
        .map_err(|_| CheckpointError::AllocationFailed)?;
    let mut frame_offsets = Vec::new();
    frame_offsets
        .try_reserve_exact(contexts.len())
        .map_err(|_| CheckpointError::AllocationFailed)?;

    let fixed_count = program.entries.len() as u64;
    let mut previous_dynamic_id = fixed_count;
    let mut live_guest_threads = BTreeMap::new();
    for (launch_index, context) in contexts.iter().enumerate() {
        let fixed_root = program.entries.get(launch_index);
        if context.id == 0
            || context.id <= fixed_count && context.id != (launch_index + 1) as u64
            || context_ids.insert(context.id, ()).is_some()
        {
            return Err(CheckpointError::InvalidEncoding);
        }
        if fixed_root.is_none() {
            if context.id <= previous_dynamic_id {
                return Err(CheckpointError::InvalidEncoding);
            }
            previous_dynamic_id = context.id;
        }
        let root = program
            .methods
            .get(context.root_method)
            .ok_or(CheckpointError::InvalidFrame)?;
        if let Some(id) = context.guest_thread {
            let thread = heap_object(objects, id).ok_or(CheckpointError::InvalidObjectGraph)?;
            if fixed_root.is_some()
                || context.terminal.is_some()
                || java_thread::state(program, objects, id) != Some(java_thread::ALIVE)
                || live_guest_threads.insert(id.0, ()).is_some()
                || java_thread::run_method(program, thread.class) != Some(context.root_method)
                || context
                    .frames
                    .first()
                    .and_then(|frame| frame.invocation_receiver)
                    != Some(id)
                || ui.is_some_and(|ui| ui.active.is_some_and(|active| active.context == context.id))
            {
                return Err(CheckpointError::InvalidObjectGraph);
            }
        }
        if ui::is_listener_callback(root)
            && (fixed_root.is_some()
                || !ui.is_some_and(|ui| {
                    ui.active.is_some_and(|active| {
                        active.context == context.id && active.delivery.is_some()
                    })
                }))
        {
            return Err(CheckpointError::InvalidFrame);
        }
        let callback = fixed_root != Some(&context.root_method);
        if callback
            && (context.id <= fixed_count
                || context.guest_thread.is_none()
                    && !is_prepared_callback(root)
                    && !timer::is_worker(root))
        {
            return Err(CheckpointError::InvalidFrame);
        }
        max_thread_id = max_thread_id.max(context.id);
        if root.constructor
            && (context.id != 1 || context.terminal != Some(SchedulerTerminalOutcome::ReturnedVoid))
        {
            return Err(CheckpointError::InvalidFrame);
        }
        if let Some(outcome) = context.terminal {
            if matches!(outcome, SchedulerTerminalOutcome::HostTerminated(_))
                && (next_request_sequence < 2
                    || !uses_session_service(program, SessionService::HostEcho))
            {
                return Err(CheckpointError::InvalidEncoding);
            }
            let void_root = root.constructor || callback;
            if matches!(outcome, SchedulerTerminalOutcome::ReturnedVoid) && !void_root
                || matches!(outcome, SchedulerTerminalOutcome::Returned(_)) && void_root
            {
                return Err(CheckpointError::InvalidFrame);
            }
            if !context.frames.is_empty() || context.blocked.is_some() {
                return Err(CheckpointError::InvalidFrame);
            }
            if let SchedulerTerminalOutcome::Uncaught(object_id) = outcome {
                let object =
                    heap_object(objects, object_id).ok_or(CheckpointError::InvalidObjectGraph)?;
                if !program.class_environment.is_throwable(object.class)
                    || !object.construction_complete
                {
                    return Err(CheckpointError::InvalidObjectGraph);
                }
            }
            frame_offsets.push(flat_frames.len());
            continue;
        }

        if context.frames.is_empty() {
            return Err(CheckpointError::InvalidFrame);
        }
        if context.blocked.is_some() {
            blocked_count += 1;
        }
        live_count += 1;
        aggregate_frames = aggregate_frames
            .checked_add(context.frames.len())
            .filter(|count| *count <= MAX_FRAMES)
            .ok_or(CheckpointError::InputTooLarge)?;
        frame_offsets.push(flat_frames.len());
        for (depth, frame) in context.frames.iter().enumerate() {
            let method = program
                .methods
                .get(frame.method)
                .ok_or(CheckpointError::InvalidFrame)?;
            if !(matches!(method.owner, ClassId::User(_))
                || is_prepared_callback(method)
                || byte_io::resumable_frame(method)
                || byte_input::resumable_frame(method)
                || method.owner == ClassId::Reader
                || method.owner == ClassId::DataInputStream
                || method.owner == ClassId::DataOutputStream
                || method.owner == ClassId::PrintStream
                || string_buffer::generated(method)
                || random::generated(method)
                || checked_exception::is_generated_getter(method)
                || class_reflection::is_factory(method)
                || command::resumable_frame(method)
                || form_binding::resumable_frame(method)
                || game_canvas_binding::resumable_frame(method)
                || java_thread::resumable_frame(method)
                || timer::resumable_frame(method)
                || media::generated(method)
                || image_stream::generated(method))
                || method.constructor
                || method.native_hook.is_some()
                || frame.constructor_super_initialized
                || frame.position >= method.instructions.len()
                || frame.locals.len() != method.max_locals
                || runtime_stack_words(&frame.stack) > method.max_stack
            {
                return Err(CheckpointError::UnsupportedState);
            }
            if depth == 0 {
                if frame.method != context.root_method || frame.call_site_pc.is_some() {
                    return Err(CheckpointError::InvalidFrame);
                }
                if callback && context.guest_thread.is_none() && !timer::is_worker(root) {
                    let class = frame
                        .invocation_receiver
                        .and_then(|id| heap_object(objects, id))
                        .map(|object| object.class)
                        .ok_or(CheckpointError::InvalidFrame)?;
                    if prepared_callback(program, class, &root.name, &root.descriptor)
                        != Some(frame.method)
                    {
                        return Err(CheckpointError::InvalidFrame);
                    }
                }
            } else if frame.call_site_pc.is_none() {
                return Err(CheckpointError::InvalidFrame);
            }
            validate_frame_invocation_receiver(frame, method, program, objects)?;
            if string_buffer::wrapper_holds_monitor(method, frame.position)
                || random::wrapper_holds_monitor(method, frame.position)
            {
                let receiver = frame
                    .invocation_receiver
                    .ok_or(CheckpointError::InvalidFrame)?;
                let monitor = object_index(objects, receiver)
                    .and_then(|index| monitors.get(index))
                    .and_then(Option::as_ref)
                    .ok_or(CheckpointError::InvalidFrame)?;
                if monitor.owner_thread != Some(context.id) || monitor.reentry_count == 0 {
                    return Err(CheckpointError::InvalidFrame);
                }
            }
            if let Some(lock_local) = reader::skip_monitor_lock_local(method, frame.position) {
                let Some(Value::Object(lock)) = frame.locals.get(lock_local).copied().flatten()
                else {
                    return Err(CheckpointError::InvalidFrame);
                };
                let monitor = object_index(objects, lock)
                    .and_then(|index| monitors.get(index))
                    .and_then(Option::as_ref)
                    .ok_or(CheckpointError::InvalidFrame)?;
                if monitor.owner_thread != Some(context.id) || monitor.reentry_count == 0 {
                    return Err(CheckpointError::InvalidFrame);
                }
            }
            for value in frame.locals.iter().flatten().copied() {
                validate_scheduler_reference(value, objects)?;
            }
            for value in frame.stack.iter().copied() {
                validate_scheduler_reference(value, objects)?;
            }
            flat_frames.push(frame);
        }
    }

    timer::validate(program, objects, contexts, next_timer_sequence)?;
    if java_thread::uses(program)
        && objects.iter().any(|object| {
            java_thread::state(program, objects, object.id) == Some(java_thread::ALIVE)
                && !live_guest_threads.contains_key(&object.id.0)
        })
    {
        return Err(CheckpointError::InvalidObjectGraph);
    }
    if next_thread_id <= max_thread_id
        || next_timer_sequence == 0
        || next_request_sequence == 0
        || next_timer_sequence != 1
            && !uses_session_service(program, SessionService::DelayNanos)
            && !thread_scheduler::uses_sleep(program)
            && !timer::uses(program)
        || next_request_sequence != 1 && !uses_session_service(program, SessionService::HostEcho)
    {
        return Err(CheckpointError::InvalidEncoding);
    }
    if let Some(selected_id) = selected {
        if remaining_quantum == 0 || remaining_quantum > SCHEDULER_QUANTUM {
            return Err(CheckpointError::InvalidEncoding);
        }
        let selected_context = contexts
            .iter()
            .find(|context| context.id == selected_id)
            .ok_or(CheckpointError::InvalidEncoding)?;
        if selected_context.terminal.is_some() || selected_context.blocked.is_some() {
            return Err(CheckpointError::InvalidEncoding);
        }
    } else if remaining_quantum != 0 {
        return Err(CheckpointError::InvalidEncoding);
    }

    let mut ready_ids = BTreeMap::new();
    for thread_id in ready {
        let context = contexts
            .iter()
            .find(|context| context.id == *thread_id)
            .ok_or(CheckpointError::InvalidEncoding)?;
        if context.terminal.is_some()
            || context.blocked.is_some()
            || Some(*thread_id) == selected
            || ready_ids.insert(*thread_id, ()).is_some()
        {
            return Err(CheckpointError::InvalidEncoding);
        }
    }
    if selected.is_some() && ready.len() + 1 + blocked_count != live_count {
        return Err(CheckpointError::InvalidEncoding);
    }
    if selected.is_none() && (!ready.is_empty() || blocked_count != live_count) {
        return Err(CheckpointError::InvalidEncoding);
    }

    let mut queued_contexts = BTreeMap::new();
    for (object_index, monitor) in monitors.iter().enumerate() {
        let Some(monitor) = monitor else {
            continue;
        };
        let object_id = objects[object_index].id;
        if objects
            .get(object_index)
            .is_none_or(|object| !object.construction_complete)
            || monitor.owner_thread.is_none()
            || monitor.reentry_count == 0
            || monitor.entry_queue.len() > contexts.len()
        {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        let owner = monitor.owner_thread.expect("checked present owner");
        let owner_context = contexts
            .iter()
            .find(|context| context.id == owner)
            .ok_or(CheckpointError::InvalidEncoding)?;
        if owner_context.terminal.is_some() {
            return Err(CheckpointError::InvalidEncoding);
        }
        for thread_id in &monitor.entry_queue {
            if *thread_id == owner || queued_contexts.insert(*thread_id, object_id).is_some() {
                return Err(CheckpointError::InvalidEncoding);
            }
            let context = contexts
                .iter()
                .find(|context| context.id == *thread_id)
                .ok_or(CheckpointError::InvalidEncoding)?;
            if context.terminal.is_some()
                || context.blocked != Some(SchedulerBlock::Monitor(object_id))
            {
                return Err(CheckpointError::InvalidEncoding);
            }
        }
    }
    let mut timer_sequences = BTreeMap::new();
    let mut host_sequences = BTreeMap::new();
    for context in contexts {
        let Some(blocked) = context.blocked else {
            continue;
        };
        let frame = context.frames.last().ok_or(CheckpointError::InvalidFrame)?;
        let method = &program.methods[frame.method];
        match blocked {
            SchedulerBlock::ClassInitialization(_) => {
                // The class-state validator checks the owner and the suspended opcode.
            }
            SchedulerBlock::Monitor(object_id) => {
                if queued_contexts.get(&context.id) != Some(&object_id) {
                    return Err(CheckpointError::InvalidEncoding);
                }
                if method.instructions[frame.position].op != Op::MonitorEnter
                    || frame.stack.last() != Some(&Value::Object(object_id))
                {
                    return Err(CheckpointError::InvalidFrame);
                }
            }
            SchedulerBlock::Timer { deadline, sequence } => {
                let timer_poll = timer::is_poll(program, frame);
                if deadline > MAX_VIRTUAL_NANOS
                    || deadline == 0 && !timer_poll
                    || sequence == 0
                    || sequence >= next_timer_sequence
                    || timer_sequences.insert(sequence, ()).is_some()
                {
                    return Err(CheckpointError::InvalidEncoding);
                }
                let session_delay = frame.position > 0
                    && method.instructions[frame.position - 1].op
                        == Op::SessionCall(SessionService::DelayNanos)
                    && frame.stack.last() == Some(&Value::Int(0));
                if !session_delay
                    && !thread_scheduler::is_sleep_continuation(program, frame)
                    && !timer_poll
                {
                    return Err(CheckpointError::InvalidFrame);
                }
            }
            SchedulerBlock::Host(pending) => {
                if pending.operation != HostOperation::Echo
                    || pending.sequence == 0
                    || pending.sequence >= next_request_sequence
                    || host_sequences.insert(pending.sequence, ()).is_some()
                {
                    return Err(CheckpointError::InvalidEncoding);
                }
                if frame.position == 0
                    || frame.method != pending.caller_method
                    || method.instructions[frame.position].pc != pending.continuation_pc
                {
                    return Err(CheckpointError::InvalidFrame);
                }
                let call = &method.instructions[frame.position - 1];
                if call.pc != pending.call_site_pc
                    || call.op != Op::SessionCall(SessionService::HostEcho)
                {
                    return Err(CheckpointError::InvalidFrame);
                }
            }
        }
    }

    let mut requested_by_method = Vec::new();
    requested_by_method
        .try_reserve_exact(program.methods.len())
        .map_err(|_| CheckpointError::AllocationFailed)?;
    for _ in &program.methods {
        requested_by_method.push(Vec::<(usize, SchedulerRequestedFact)>::new());
    }
    for (context_index, context) in contexts.iter().enumerate() {
        if context.terminal.is_some() {
            continue;
        }
        let offset = frame_offsets[context_index];
        for (depth, frame) in context.frames.iter().enumerate() {
            let flat_index = offset + depth;
            let requests = &mut requested_by_method[frame.method];
            requests
                .try_reserve(1)
                .map_err(|_| CheckpointError::AllocationFailed)?;
            let top = depth + 1 == context.frames.len();
            let pending_result = top && matches!(context.blocked, Some(SchedulerBlock::Host(_)));
            let initializing = context
                .frames
                .get(depth + 1)
                .is_some_and(|child| class_init::driver(&program.methods[child.method]));
            requests.push((
                frame.position - usize::from(pending_result),
                SchedulerRequestedFact::Frame {
                    index: flat_index,
                    check_stack: (top && !pending_result) || initializing,
                    pending_result,
                },
            ));
        }
        for child_depth in 1..context.frames.len() {
            let parent_flat = offset + child_depth - 1;
            let child_flat = offset + child_depth;
            let parent = context.frames.get(child_depth - 1).expect("parent frame");
            let child = context.frames.get(child_depth).expect("child frame");
            if class_init::driver(&program.methods[child.method]) {
                if !class_init::checkpoint_edge(program, parent, child) {
                    return Err(CheckpointError::InvalidFrame);
                }
                continue;
            }
            let parent_method = &program.methods[parent.method];
            let call_pc = child.call_site_pc.ok_or(CheckpointError::InvalidFrame)?;
            let call_position = parent_method
                .instructions
                .binary_search_by_key(&call_pc, |instruction| instruction.pc)
                .map_err(|_| CheckpointError::InvalidFrame)?;
            if parent.position != call_position + 1
                || !checkpoint_call_matches(
                    &parent_method.instructions[call_position].op,
                    parent_method.owner,
                    child,
                    program,
                    objects,
                )
            {
                return Err(CheckpointError::InvalidFrame);
            }
            let requests = &mut requested_by_method[parent.method];
            requests
                .try_reserve(1)
                .map_err(|_| CheckpointError::AllocationFailed)?;
            requests.push((
                call_position,
                SchedulerRequestedFact::Caller {
                    parent: parent_flat,
                    child: child_flat,
                },
            ));
        }
    }

    for (method_id, requests) in requested_by_method.iter().enumerate() {
        if requests.is_empty() {
            continue;
        }
        let method = &program.methods[method_id];
        let mut positions = Vec::new();
        positions
            .try_reserve_exact(requests.len())
            .map_err(|_| CheckpointError::AllocationFailed)?;
        positions.extend(requests.iter().map(|(position, _)| *position));
        let shapes = method
            .validate_at_positions_with_environment(
                &program.methods,
                &program.fields,
                &positions,
                &program.class_environment,
                &program.call_sites,
            )
            .map_err(|error| {
                if error.kind == PrepareErrorKind::AllocationFailed {
                    CheckpointError::AllocationFailed
                } else {
                    CheckpointError::InvalidFrame
                }
            })?;
        for ((position, request), shape) in requests.iter().zip(shapes.iter()) {
            match *request {
                SchedulerRequestedFact::Frame {
                    index,
                    check_stack,
                    pending_result,
                } => {
                    let frame = flat_frames[index];
                    if frame.position != *position + usize::from(pending_result) {
                        return Err(CheckpointError::InvalidFrame);
                    }
                    validate_scheduler_frame_against_shape(
                        frame,
                        shape,
                        program,
                        objects,
                        check_stack,
                    )?;
                    image_stream::validate_frame(frame, method, objects)?;
                    if pending_result {
                        let Some((VerificationValue::Int, prefix)) = shape.stack.split_last()
                        else {
                            return Err(CheckpointError::InvalidFrame);
                        };
                        if frame.stack.len() != prefix.len() {
                            return Err(CheckpointError::InvalidFrame);
                        }
                        for (actual, expected) in frame.stack.iter().zip(prefix) {
                            validate_scheduler_value_against_fact(
                                *actual, *expected, program, objects,
                            )?;
                        }
                    }
                }
                SchedulerRequestedFact::Caller { parent, child } => {
                    let caller = flat_frames[parent];
                    let callee = flat_frames[child];
                    if caller.position != *position + 1 {
                        return Err(CheckpointError::InvalidFrame);
                    }
                    let instruction = method
                        .instructions
                        .get(*position)
                        .ok_or(CheckpointError::InvalidFrame)?;
                    if !checkpoint_call_matches(
                        &instruction.op,
                        method.owner,
                        callee,
                        program,
                        objects,
                    ) {
                        return Err(CheckpointError::InvalidFrame);
                    }
                    let callee_method = &program.methods[callee.method];
                    let prefix_len = shape
                        .stack
                        .len()
                        .checked_sub(
                            callee_method.parameters.len() + usize::from(!callee_method.is_static),
                        )
                        .ok_or(CheckpointError::InvalidFrame)?;
                    if caller.stack.len() != prefix_len {
                        return Err(CheckpointError::InvalidFrame);
                    }
                    for (actual, expected) in caller.stack.iter().zip(&shape.stack[..prefix_len]) {
                        validate_scheduler_value_against_fact(
                            *actual, *expected, program, objects,
                        )?;
                    }
                }
            }
        }
    }
    Ok(())
}

fn validate_throwable_trace(
    program: &IntProgram,
    object_class: ClassId,
    trace: &[ThrowableTraceFrame],
) -> Result<(), CheckpointError> {
    if !program.class_environment.is_throwable(object_class)
        || trace.is_empty()
        || trace.len() > MAX_FRAMES
    {
        return Err(CheckpointError::InvalidObjectGraph);
    }
    for (index, frame) in trace.iter().enumerate() {
        let method = program
            .methods
            .get(frame.method_id)
            .ok_or(CheckpointError::InvalidObjectGraph)?;
        let instruction = method
            .instructions
            .iter()
            .find(|instruction| instruction.pc == frame.pc)
            .ok_or(CheckpointError::InvalidObjectGraph)?;
        let string_constructor_fault = method.constructor
            && index + 1 == trace.len()
            && matches!(
                (method.owner, instruction.op),
                (ClassId::String, Op::StringInit(_))
                    | (ClassId::StringBuffer, Op::StringBufferInit(_))
            );
        let form_fault = index + 1 == trace.len()
            && matches!(instruction.op, Op::Form(call) if call.can_throw(object_class));
        let random_fault = index + 1 == trace.len()
            && instruction.op == Op::RandomBoundCheck
            && object_class == ClassId::IllegalArgumentException;
        if !matches!(method.owner, ClassId::User(_))
            && !string_constructor_fault
            && !form_fault
            && !random_fault
            && !byte_io::generated(method)
            && !byte_input::is_class(method.owner)
            && method.owner != ClassId::Reader
            && method.owner != ClassId::DataInputStream
            && method.owner != ClassId::DataOutputStream
            && method.owner != ClassId::PrintStream
            && !string_buffer::generated(method)
            && !random::generated(method)
            && !game_canvas_binding::generated(method)
            && !java_thread::generated(method)
            && !timer::resumable_frame(method)
            && !media::generated(method)
            && !image_stream::generated(method)
            && !class_reflection::is_factory(method)
        {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        if let Some(next) = trace.get(index + 1) {
            let initializing = program.methods.get(next.method_id).is_some_and(|callee| {
                class_init::driver(callee)
                    && class_init::trigger_at(program, method, frame.pc, callee.owner, index == 0)
            });
            let links_to_next = initializing
                || match instruction.op {
                    Op::Call(target) => target == next.method_id,
                    Op::ClassCall(ClassCall::NewInstance) => {
                        class_reflection::trace_edge(program, method.owner, next.method_id)
                    }
                    Op::CallInstance(site) => program.call_sites.get(site).is_some_and(|call| {
                        call.targets
                            .iter()
                            .any(|(_, target)| *target == next.method_id)
                    }),
                    _ => false,
                };
            if !links_to_next {
                return Err(CheckpointError::InvalidObjectGraph);
            }
        } else {
            let explicit_construction = match instruction.op {
                Op::Call(target) => program
                    .methods
                    .get(target)
                    .is_some_and(|callee| callee.constructor && callee.owner == object_class),
                _ => false,
            };
            let implicit_null_fault = object_class == ClassId::NullPointerException
                && matches!(
                    instruction.op,
                    Op::Throw
                        | Op::GetField(..)
                        | Op::PutField(..)
                        | Op::CallInstance(_)
                        | Op::MidletNotify(..)
                        | Op::MonitorEnter
                        | Op::MonitorExit
                        | Op::ArrayLength
                        | Op::ArrayLoad(_)
                        | Op::ArrayStore(_)
                        | Op::ArrayCopy
                );
            let implicit_monitor_fault = object_class == ClassId::IllegalMonitorStateException
                && instruction.op == Op::MonitorExit;
            let implicit_array_fault = (object_class == ClassId::ArrayIndexOutOfBoundsException
                && matches!(instruction.op, Op::ArrayLoad(_) | Op::ArrayStore(_)))
                || (object_class == ClassId::NegativeArraySizeException
                    && matches!(
                        instruction.op,
                        Op::NewArray(_) | Op::NewTypedArray(_) | Op::NewMultiArray { .. }
                    ))
                || (object_class == ClassId::ArrayStoreException
                    && instruction.op == Op::ArrayStore(ArrayKind::Reference));
            let implicit_cast_fault = object_class == ClassId::ClassCastException
                && matches!(instruction.op, Op::CheckCast(_));
            let implicit_arithmetic_fault = object_class == ClassId::ArithmeticException
                && is_division_or_remainder(instruction.op);
            let implicit_numeric_text_fault = match instruction.op {
                Op::DoubleText(call) => call.can_throw(object_class),
                Op::BoxedIntegral(call) => call.can_throw(object_class),
                _ => false,
            };
            let implicit_lcdui_fault = match instruction.op {
                Op::Lcdui(call) => call.can_throw(object_class),
                Op::Call(target) => program
                    .methods
                    .get(target)
                    .and_then(ui::builtin_call)
                    .is_some_and(|call| LcduiCall::Ui(call).can_throw(object_class)),
                Op::CallInstance(site) => program.call_sites.get(site).is_some_and(|site| {
                    site.targets.iter().any(|(_, target)| {
                        ui::builtin_call(&program.methods[*target])
                            .is_some_and(|call| LcduiCall::Ui(call).can_throw(object_class))
                    })
                }),
                _ => false,
            };
            let implicit_string_fault = match instruction.op {
                Op::StringCall(call) => call.can_throw(object_class),
                Op::StringInit(constructor) => constructor.can_throw(object_class),
                _ => false,
            };
            let implicit_string_buffer_fault = match instruction.op {
                Op::StringBuffer(call) => call.can_throw(object_class),
                Op::StringBufferInit(constructor) => constructor.can_throw(object_class),
                _ => false,
            };
            let implicit_command_fault = match instruction.op {
                Op::CommandCall(call) => call.can_throw(object_class),
                Op::CommandInit(constructor) => constructor.can_throw(object_class),
                _ => false,
            };
            let implicit_thread_fault = match instruction.op {
                Op::JavaThread(call) => call.can_throw(object_class),
                _ => false,
            };
            let implicit_library_fault = match instruction.op {
                Op::RmsCall(call) => call.can_throw(object_class),
                Op::ClassCall(call) => call.can_throw(object_class),
                Op::TimerCall(call) => call.can_throw(object_class),
                Op::Media(call) => call.can_throw(object_class),
                _ => false,
            };
            let implicit_class_init_fault = class_init::uses(program)
                && ((object_class == ClassId::Error
                    && class_init::initializer_fault_site(method, instruction.pc))
                    || (object_class == ClassId::NoClassDefFoundError
                        && (class_init::operation_class(program, instruction.op).is_some_and(
                            |class| program.class_environment.initializers.contains_key(&class),
                        ) || (index == 0
                            && instruction.pc == 0
                            && (method.is_static || method.constructor)
                            && program
                                .class_environment
                                .initializers
                                .contains_key(&method.owner)))));
            let implicit_io_fault = match instruction.op {
                Op::ByteIo(call) => call.can_throw(object_class),
                Op::ByteIoInit(constructor) => constructor.can_throw(object_class),
                Op::ByteInputInit(constructor) => constructor.can_throw(object_class),
                Op::PrintEncode(kind) => kind.can_throw(object_class),
                Op::DataInputDecode(data_input::Decode::ModifiedUtf)
                | Op::DataOutputEncode(data_output::Encode::ModifiedUtf) => matches!(
                    object_class,
                    ClassId::UtfDataFormatException | ClassId::NullPointerException
                ),
                Op::CallInstance(site) => program.call_sites.get(site).is_some_and(|site| {
                    site.targets.iter().any(|(_, target)| {
                        byte_io::native_call(&program.methods[*target])
                            .is_some_and(|call| call.can_throw(object_class))
                    })
                }),
                _ => false,
            };
            let implicit_game_canvas_fault = match instruction.op {
                Op::GameCanvas(call) => call.can_throw(object_class),
                _ => false,
            };
            let implicit_copy_fault = instruction.op == Op::ArrayCopy
                && matches!(
                    object_class,
                    ClassId::ArrayStoreException | ClassId::IndexOutOfBoundsException
                );
            if !explicit_construction
                && !implicit_null_fault
                && !implicit_monitor_fault
                && !implicit_array_fault
                && !implicit_string_fault
                && !implicit_string_buffer_fault
                && !implicit_io_fault
                && !implicit_game_canvas_fault
                && !form_fault
                && !implicit_copy_fault
                && !implicit_lcdui_fault
                && !implicit_arithmetic_fault
                && !implicit_numeric_text_fault
                && !implicit_cast_fault
                && !implicit_command_fault
                && !implicit_thread_fault
                && !implicit_library_fault
                && !(instruction.op == Op::RandomBoundCheck
                    && object_class == ClassId::IllegalArgumentException)
                && !implicit_class_init_fault
            {
                return Err(CheckpointError::InvalidObjectGraph);
            }
        }
    }
    let callback_root = program
        .checkpoint_identity
        .as_ref()
        .is_some_and(|identity| {
            matches!(
                identity.preparation_mode,
                CHECKPOINT_SCHEDULER_PREPARATION_MODE | CHECKPOINT_MIDLET_PREPARATION_MODE
            ) && program
                .methods
                .get(trace[0].method_id)
                .is_some_and(|method| is_prepared_callback(method) || timer::is_worker(method))
        });
    if !program.entries.contains(&trace[0].method_id) && !callback_root {
        return Err(CheckpointError::InvalidObjectGraph);
    }
    Ok(())
}
fn validate_heap_counter(objects: &[ObjectRecord], next_id: u64) -> Result<(), CheckpointError> {
    if next_id == 0
        || objects.first().is_some_and(|object| object.id.0 == 0)
        || objects.windows(2).any(|pair| pair[0].id.0 >= pair[1].id.0)
        || objects.last().is_some_and(|object| object.id.0 >= next_id)
    {
        return Err(CheckpointError::InvalidObjectGraph);
    }
    Ok(())
}

fn validate_object_graph(
    program: &IntProgram,
    static_fields: &[Value],
    objects: &[ObjectRecord],
    object_record_limit: usize,
) -> Result<(), CheckpointError> {
    if objects.first().is_some_and(|object| object.id.0 == 0)
        || objects.windows(2).any(|pair| pair[0].id.0 >= pair[1].id.0)
    {
        return Err(CheckpointError::InvalidObjectGraph);
    }
    class_reflection::validate_mirrors(&program.class_environment, objects)?;
    if list::uses(program) && !list::valid_constant(program, static_fields, objects) {
        return Err(CheckpointError::InvalidObjectGraph);
    }
    if form::uses_alerts(program) && !alert_constants::valid(program, static_fields, objects) {
        return Err(CheckpointError::InvalidObjectGraph);
    }
    let expected_static_count = program
        .fields
        .iter()
        .filter(|field| field.is_static)
        .count();
    if static_fields.len() != expected_static_count {
        return Err(CheckpointError::InvalidObjectGraph);
    }
    for field in program.fields.iter().filter(|field| field.is_static) {
        let value = *static_fields
            .get(field.slot)
            .ok_or(CheckpointError::InvalidObjectGraph)?;
        validate_field_value(value, field, program, objects)?;
        if matches!(
            field.owner,
            ClassId::Thread | ClassId::BoxedLong | ClassId::BoxedInteger
        ) && field
            .constant_value
            .is_some_and(|constant| constant != value)
        {
            return Err(CheckpointError::InvalidObjectGraph);
        }
    }
    print_stream::validate_standard(program, static_fields, objects)?;
    let features = HeapFeatures::of(program);
    if !media::within_budget(objects) {
        return Err(CheckpointError::InputTooLarge);
    }
    let byte_array_output_layout_ready = program
        .class_environment
        .class(ClassId::ByteArrayOutputStream)
        .is_some_and(|class| class.declared_fields.len() == 2);
    let byte_array_input_layout_ready = byte_input::has_layout(&program.class_environment);
    let data_input_layout_ready = data_input::has_layout(&program.class_environment);
    let data_output_layout_ready = data_output::has_layout(&program.class_environment);
    let mut array_bytes = 0usize;
    let mut string_bytes = 0usize;
    let mut string_buffer_bytes = 0usize;
    let mut image_bytes = 0usize;
    for object in objects {
        if object.class == ClassId::Math
            || (object.class == ClassId::ClassCastException && !features.reference_checks)
            || (object.class == ClassId::ArithmeticException && !features.arithmetic_faults)
            || (object.class == ClassId::NumberFormatException
                && !features.allows_number_format_exception_objects())
            || (object.class == ClassId::StringBuffer && !features.string_buffers)
            || (program
                .class_environment
                .is_assignable(object.class, ClassId::Random)
                && !features.random)
            || (!features.threads
                && matches!(
                    object.class,
                    ClassId::Thread
                        | ClassId::IllegalThreadStateException
                        | ClassId::InterruptedException
                ))
        {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        if !object.construction_complete {
            return Err(CheckpointError::UnsupportedState);
        }
        if !print_stream::valid_instance(&program.class_environment, object) {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        if program
            .class_environment
            .is_assignable(object.class, ClassId::Command)
            && (!features.commands || !command::valid_object(program, object, objects))
        {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        let class = program
            .class_environment
            .class(object.class)
            .ok_or(CheckpointError::InvalidObjectGraph)?;
        if object.class == ClassId::PackageInputStream {
            if !matches!(&object.body, ObjectBody::PackageInput(state) if state.valid())
                || object.throwable_trace.is_some()
            {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            continue;
        }
        if program
            .class_environment
            .is_class_assignable(object.class, ClassId::ByteArrayOutputStream)
            && !byte_array_output_layout_ready
        {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        if !byte_array_input_layout_ready
            && program
                .class_environment
                .is_class_assignable(object.class, ClassId::ByteArrayInputStream)
        {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        if !data_input_layout_ready
            && program
                .class_environment
                .is_class_assignable(object.class, ClassId::DataInputStream)
        {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        if !data_output_layout_ready
            && program
                .class_environment
                .is_class_assignable(object.class, ClassId::DataOutputStream)
        {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        if object.class == ClassId::String {
            let ObjectBody::String { value, interned } = &object.body else {
                return Err(CheckpointError::InvalidObjectGraph);
            };
            if !features.strings || object.throwable_trace.is_some() {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            string_bytes = string_bytes
                .checked_add(value.as_units().len() * 2)
                .filter(|n| *n <= strings::MAX_STRING_BYTES)
                .ok_or(CheckpointError::InputTooLarge)?;
            if *interned && objects.iter().any(|other| other.id.0 < object.id.0 && matches!(&other.body, ObjectBody::String { value: previous, interned: true } if previous == value)) { return Err(CheckpointError::InvalidObjectGraph); }
            continue;
        }
        if object.class == ClassId::StringBuffer {
            let ObjectBody::StringBuffer(state) = &object.body else {
                return Err(CheckpointError::InvalidObjectGraph);
            };
            if !features.string_buffers
                || object.throwable_trace.is_some()
                || state.capacity < state.units.len()
                || state.capacity > string_buffer::MAX_BUFFER_BYTES / 2
            {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            string_buffer_bytes = string_buffer_bytes
                .checked_add(state.capacity * 2)
                .filter(|n| *n <= string_buffer::MAX_BUFFER_BYTES)
                .ok_or(CheckpointError::InputTooLarge)?;
            continue;
        }
        if object.class == ClassId::Display {
            let ObjectBody::Display { midlet } = object.body else {
                return Err(CheckpointError::InvalidObjectGraph);
            };
            if !features.ui
                || object.throwable_trace.is_some()
                || heap_object(objects, midlet).is_none_or(|owner| {
                    !owner.construction_complete
                        || !program
                            .class_environment
                            .is_assignable(owner.class, ClassId::Midlet)
                })
            {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            continue;
        }
        if object.class == ClassId::PcmPlayer {
            if !features.media || !media::valid_player(object, program, objects) {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            continue;
        }
        if matches!(object.body, ObjectBody::Player(_)) {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        if object.class == ClassId::RecordStore {
            if !features.rms || !rms::valid_body(object, objects) {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            continue;
        }
        if let Some(base) = form::storage_class(&program.class_environment, object.class) {
            if !features.forms || !form::valid(base, object, objects, &program.class_environment) {
                return Err(CheckpointError::InvalidObjectGraph);
            }
        } else if matches!(
            object.body,
            ObjectBody::Form(_)
                | ObjectBody::List(_)
                | ObjectBody::StringItem(_)
                | ObjectBody::TextField(_)
                | ObjectBody::ChoiceGroup(_)
                | ObjectBody::Alert(_)
        ) {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        if is_lcdui_object_class(object.class) {
            if !features.lcdui || object.throwable_trace.is_some() {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            lcdui::validate_body(object, objects, &mut image_bytes, features.fonts)?;
            continue;
        }
        if is_array_class(object.class) {
            if !features.arrays
                || (!features.char_arrays && object.class == ClassId::CharArray)
                || (!features.short_arrays && object.class == ClassId::ShortArray)
                || (!features.wide_arrays && is_wide_array(object.class))
                || (!features.boolean_arrays && object.class == ClassId::BooleanArray)
                || (!features.object_arrays && object.class == ClassId::ObjectArray)
                || (!features.typed_arrays && matches!(object.class, ClassId::TypedArray(_)))
                || object.throwable_trace.is_some()
                || !matches!(
                    (&object.body, object.class),
                    (ObjectBody::IntArray(_), ClassId::IntArray)
                        | (ObjectBody::ByteArray(_), ClassId::ByteArray)
                        | (ObjectBody::BooleanArray(_), ClassId::BooleanArray)
                        | (ObjectBody::CharArray(_), ClassId::CharArray)
                        | (ObjectBody::ShortArray(_), ClassId::ShortArray)
                        | (ObjectBody::LongArray(_), ClassId::LongArray)
                        | (ObjectBody::FloatArray(_), ClassId::FloatArray)
                        | (ObjectBody::DoubleArray(_), ClassId::DoubleArray)
                        | (
                            ObjectBody::ReferenceArray(_),
                            ClassId::ObjectArray | ClassId::TypedArray(_)
                        )
                )
                || object.array_len().is_none_or(|length| {
                    length
                        > ArrayKind::of_class(object.class)
                            .expect("validated array class")
                            .element_limit(object_record_limit)
                })
            {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            array_bytes = array_bytes
                .checked_add(
                    object
                        .array_bytes()
                        .ok_or(CheckpointError::InvalidObjectGraph)?,
                )
                .filter(|total| *total <= MAX_ARRAY_PAYLOAD_BYTES)
                .ok_or(CheckpointError::InputTooLarge)?;
            if let ObjectBody::ReferenceArray(values) = &object.body {
                let component = program
                    .class_environment
                    .reference_component(object.class)
                    .ok_or(CheckpointError::InvalidObjectGraph)?;
                for id in values.iter().copied().filter(|id| id.0 != 0) {
                    let value =
                        heap_object(objects, id).ok_or(CheckpointError::InvalidObjectGraph)?;
                    if !program
                        .class_environment
                        .is_assignable(value.class, component)
                    {
                        return Err(CheckpointError::InvalidObjectGraph);
                    }
                }
            }
            continue;
        }
        let fields = object
            .instance_fields()
            .ok_or(CheckpointError::InvalidObjectGraph)?;
        if class.is_interface || class.is_abstract || fields.len() != class.instance_layout.len() {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        if !java_thread::valid_object_state(program, object) {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        if !random::valid_object(&program.class_environment, &program.fields, object) {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        for field_id in &class.instance_layout {
            let field = program
                .fields
                .get(*field_id)
                .ok_or(CheckpointError::InvalidObjectGraph)?;
            let value = *fields
                .get(field.slot)
                .ok_or(CheckpointError::InvalidObjectGraph)?;
            validate_field_value(value, field, program, objects)?;
        }
        if program.class_environment.is_throwable(object.class) {
            let trace = object
                .throwable_trace
                .as_deref()
                .ok_or(CheckpointError::InvalidObjectGraph)?;
            validate_throwable_trace(program, object.class, trace)?;
        } else if object.throwable_trace.is_some() {
            return Err(CheckpointError::InvalidObjectGraph);
        }
    }
    Ok(())
}
fn validate_scheduler_reference(
    value: Value,
    objects: &[ObjectRecord],
) -> Result<(), CheckpointError> {
    validate_heap_reference(value, objects)
}

fn validate_scheduler_frame_against_shape(
    frame: &IntFrame,
    shape: &FrameShape,
    program: &IntProgram,
    objects: &[ObjectRecord],
    check_stack: bool,
) -> Result<(), CheckpointError> {
    if check_stack
        && (frame.stack.len() != shape.stack.len()
            || runtime_stack_words(&frame.stack) != verification_stack_words(&shape.stack))
    {
        return Err(CheckpointError::InvalidFrame);
    }
    validate_wide_local_pairs(frame, shape)?;
    if check_stack {
        for (actual, expected) in frame.stack.iter().zip(&shape.stack) {
            validate_scheduler_value_against_fact(*actual, *expected, program, objects)?;
        }
    }
    for (actual, expected) in frame.locals.iter().zip(&shape.locals) {
        match (actual, expected) {
            (None, Some(VerificationValue::WideTail)) => {}
            (None, Some(_)) | (Some(_), Some(VerificationValue::WideTail)) => {
                return Err(CheckpointError::InvalidFrame)
            }
            (Some(actual), Some(expected)) => {
                validate_scheduler_value_against_fact(*actual, *expected, program, objects)?;
            }
            (Some(actual), None) => validate_scheduler_reference(*actual, objects)?,
            (None, None) => {}
        }
    }
    Ok(())
}

fn validate_scheduler_value_against_fact(
    value: Value,
    expected: VerificationValue,
    program: &IntProgram,
    objects: &[ObjectRecord],
) -> Result<(), CheckpointError> {
    validate_scheduler_reference(value, objects)?;
    let matches = match (value, expected) {
        (Value::Int(_), VerificationValue::Int) => true,
        (Value::Long(_), VerificationValue::Long) => true,
        (Value::Float(_), VerificationValue::Float) => true,
        (Value::Double(_), VerificationValue::Double) => true,
        (Value::Null, VerificationValue::Null | VerificationValue::Reference(_)) => true,
        (Value::Object(id), VerificationValue::Reference(class)) => {
            let actual = heap_object(objects, id)
                .ok_or(CheckpointError::InvalidObjectGraph)?
                .class;
            program.class_environment.is_assignable(actual, class)
        }
        (_, VerificationValue::Uninitialized { .. } | VerificationValue::UninitializedThis(_)) => {
            return Err(CheckpointError::UnsupportedState)
        }
        _ => false,
    };
    if matches {
        Ok(())
    } else {
        Err(CheckpointError::InvalidFrame)
    }
}

fn validate_frame_against_shape(
    frame: &IntFrame,
    shape: &FrameShape,
    program: &IntProgram,
    objects: &[ObjectRecord],
    check_stack: bool,
) -> Result<(), CheckpointError> {
    if check_stack
        && (frame.stack.len() != shape.stack.len()
            || runtime_stack_words(&frame.stack) != verification_stack_words(&shape.stack))
    {
        return Err(CheckpointError::InvalidFrame);
    }
    validate_wide_local_pairs(frame, shape)?;
    if check_stack {
        for (actual, expected) in frame.stack.iter().zip(&shape.stack) {
            validate_value_against_fact(*actual, *expected, program, objects)?;
        }
    }
    for (actual, expected) in frame.locals.iter().zip(&shape.locals) {
        match (actual, expected) {
            (None, Some(VerificationValue::WideTail)) => {}
            (None, Some(_)) | (Some(_), Some(VerificationValue::WideTail)) => {
                return Err(CheckpointError::InvalidFrame)
            }
            (Some(actual), Some(expected)) => {
                validate_value_against_fact(*actual, *expected, program, objects)?;
            }
            (Some(actual), None) => validate_heap_reference(*actual, objects)?,
            (None, None) => {}
        }
    }
    Ok(())
}

fn validate_wide_local_pairs(frame: &IntFrame, shape: &FrameShape) -> Result<(), CheckpointError> {
    if frame.locals.len() != shape.locals.len() {
        return Err(CheckpointError::InvalidFrame);
    }
    for index in 0..frame.locals.len() {
        let actual = frame.locals[index];
        let expected = shape.locals[index];
        match (actual, expected) {
            (Some(value), Some(fact)) if value.is_wide() || fact.is_wide() => {
                let same_type = matches!(
                    (value, fact),
                    (Value::Long(_), VerificationValue::Long)
                        | (Value::Double(_), VerificationValue::Double)
                );
                if !same_type
                    || frame.locals.get(index + 1) != Some(&None)
                    || shape.locals.get(index + 1) != Some(&Some(VerificationValue::WideTail))
                {
                    return Err(CheckpointError::InvalidFrame);
                }
            }
            (Some(value), None) if value.is_wide() => {
                if frame.locals.get(index + 1) != Some(&None)
                    || shape.locals.get(index + 1) != Some(&None)
                {
                    return Err(CheckpointError::InvalidFrame);
                }
            }
            (None, Some(VerificationValue::WideTail)) => {
                if index == 0
                    || !matches!(
                        (frame.locals[index - 1], shape.locals[index - 1]),
                        (Some(Value::Long(_)), Some(VerificationValue::Long))
                            | (Some(Value::Double(_)), Some(VerificationValue::Double))
                    )
                {
                    return Err(CheckpointError::InvalidFrame);
                }
            }
            (Some(_), Some(VerificationValue::WideTail))
            | (None, Some(VerificationValue::Long | VerificationValue::Double)) => {
                return Err(CheckpointError::InvalidFrame)
            }
            (None, Some(_)) | (None, None) | (Some(_), None) | (Some(_), Some(_)) => {}
        }
    }
    Ok(())
}

fn validate_value_against_fact(
    value: Value,
    expected: VerificationValue,
    program: &IntProgram,
    objects: &[ObjectRecord],
) -> Result<(), CheckpointError> {
    validate_heap_reference(value, objects)?;
    let matches = match (value, expected) {
        (Value::Int(_), VerificationValue::Int) => true,
        (Value::Long(_), VerificationValue::Long) => true,
        (Value::Float(_), VerificationValue::Float) => true,
        (Value::Double(_), VerificationValue::Double) => true,
        (Value::Null, VerificationValue::Null | VerificationValue::Reference(_)) => true,
        (Value::Object(id), VerificationValue::Reference(class)) => {
            let actual = heap_object(objects, id)
                .ok_or(CheckpointError::InvalidObjectGraph)?
                .class;
            program.class_environment.is_assignable(actual, class)
        }
        (_, VerificationValue::Uninitialized { .. } | VerificationValue::UninitializedThis(_)) => {
            return Err(CheckpointError::UnsupportedState)
        }
        _ => false,
    };
    if matches {
        Ok(())
    } else {
        Err(CheckpointError::InvalidFrame)
    }
}

fn validate_field_value(
    value: Value,
    field: &FieldProgram,
    program: &IntProgram,
    objects: &[ObjectRecord],
) -> Result<(), CheckpointError> {
    if field.normalize_store_value(value) != value {
        return Err(CheckpointError::InvalidObjectGraph);
    }
    validate_typed_value(value, field.value_type, program, objects)
}

fn validate_typed_value(
    value: Value,
    expected: ValueType,
    program: &IntProgram,
    objects: &[ObjectRecord],
) -> Result<(), CheckpointError> {
    validate_heap_reference(value, objects)?;
    let matches = match (value, expected) {
        (Value::Int(_), ValueType::Int) => true,
        (Value::Long(_), ValueType::Long) => true,
        (Value::Float(_), ValueType::Float) => true,
        (Value::Double(_), ValueType::Double) => true,
        (Value::Null, ValueType::Reference(_)) => true,
        (Value::Object(id), ValueType::Reference(class)) => {
            let actual = heap_object(objects, id)
                .ok_or(CheckpointError::InvalidObjectGraph)?
                .class;
            program.class_environment.is_assignable(actual, class)
        }
        _ => false,
    };
    if matches {
        Ok(())
    } else {
        Err(CheckpointError::InvalidObjectGraph)
    }
}

fn validate_heap_reference(value: Value, objects: &[ObjectRecord]) -> Result<(), CheckpointError> {
    match value {
        Value::Int(_) | Value::Long(_) | Value::Float(_) | Value::Double(_) | Value::Null => Ok(()),
        Value::Object(id) => match heap_object(objects, id) {
            Some(object) if object.construction_complete => Ok(()),
            _ => Err(CheckpointError::InvalidObjectGraph),
        },
        Value::UninitializedObject(_) => Err(CheckpointError::UnsupportedState),
    }
}

fn is_prepared_callback(method: &MethodProgram) -> bool {
    (matches!(method.owner, ClassId::User(_))
        || method.owner == ClassId::Canvas
            && ui::is_canvas_callback((method.name.as_slice(), method.descriptor.as_slice()))
        || game_canvas_binding::is_default_paint(method))
        && !method.is_static
        && is_host_callback_access(method.access_flags)
        && !method.constructor
        && method.native_hook.is_none()
        && (is_callback_descriptor(&method.descriptor)
            || ui::is_listener_callback(method)
            || media::is_listener_callback(method))
}

fn prepared_callback(
    program: &IntProgram,
    receiver_class: ClassId,
    name: &[u8],
    descriptor: &[u8],
) -> Option<usize> {
    let environment = &program.class_environment;
    let (declaring, index) =
        select_class_implementation(environment, receiver_class, name, descriptor)?;
    let method = environment.class(declaring)?.methods[index].program_method?;
    is_prepared_callback(program.methods.get(method)?).then_some(method)
}

fn validate_frame_invocation_receiver(
    frame: &IntFrame,
    method: &MethodProgram,
    program: &IntProgram,
    objects: &[ObjectRecord],
) -> Result<(), CheckpointError> {
    if method.is_static {
        if frame.invocation_receiver.is_none() {
            return Ok(());
        }
        return Err(CheckpointError::InvalidFrame);
    }
    let id = frame
        .invocation_receiver
        .ok_or(CheckpointError::InvalidFrame)?;
    if !string_buffer::valid_wrapper_receiver(frame, method, id)
        || !random::valid_wrapper_receiver(frame, method, id)
    {
        return Err(CheckpointError::InvalidFrame);
    }
    if checked_exception::is_generated_getter(method) {
        let receiver = Value::Object(id);
        if frame.locals.first() != Some(&Some(receiver))
            || (matches!(method.instructions[frame.position].op, Op::GetField(_, _))
                && frame.stack.last() != Some(&receiver))
        {
            return Err(CheckpointError::InvalidFrame);
        }
    }
    let object = heap_object(objects, id).ok_or(CheckpointError::InvalidObjectGraph)?;
    if object.construction_complete
        && program
            .class_environment
            .is_assignable(object.class, method.owner)
    {
        Ok(())
    } else {
        Err(CheckpointError::InvalidFrame)
    }
}

fn checkpoint_call_matches(
    operation: &Op,
    caller: ClassId,
    child: &IntFrame,
    program: &IntProgram,
    objects: &[ObjectRecord],
) -> bool {
    match operation {
        Op::Call(target) => *target == child.method && child.invocation_receiver.is_none(),
        Op::ClassCall(ClassCall::NewInstance) => {
            class_reflection::checkpoint_edge(program, caller, child, objects)
        }
        Op::CallInstance(site_id) => {
            let Some(receiver_id) = child.invocation_receiver else {
                return false;
            };
            let Some(object) = heap_object(objects, receiver_id) else {
                return false;
            };
            let Some(site) = program.call_sites.get(*site_id) else {
                return false;
            };
            if !program
                .class_environment
                .is_assignable(object.class, site.owner)
            {
                return false;
            }
            match site.kind {
                CallKind::Special => site
                    .targets
                    .first()
                    .is_some_and(|(_, target)| *target == child.method),
                CallKind::Virtual | CallKind::Interface => site
                    .targets
                    .iter()
                    .any(|(class, target)| *class == object.class && *target == child.method),
            }
        }
        _ => false,
    }
}

fn reference_identity(value: Value) -> Option<ObjectId> {
    match value {
        Value::Null => None,
        Value::Object(id) => Some(id),
        Value::UninitializedObject(_)
        | Value::Int(_)
        | Value::Long(_)
        | Value::Float(_)
        | Value::Double(_) => {
            unreachable!("verified reference comparison operands")
        }
    }
}

fn promote_reference(stack: &mut [Value], id: ObjectId) {
    for value in stack {
        if *value == Value::UninitializedObject(id) {
            *value = Value::Object(id);
        }
    }
}

fn promote_frame_reference(frame: &mut IntFrame, id: ObjectId) {
    promote_reference(&mut frame.stack, id);
    for local in frame.locals.iter_mut().flatten() {
        if *local == Value::UninitializedObject(id) {
            *local = Value::Object(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optional_random_bootstrap_keeps_existing_typed_array_identity() {
        let mut environment = ClassEnvironment::one_user_class(b"TestGuest");
        assert!(environment.class(ClassId::Random).is_none());
        environment.enable_typed_arrays();
        assert_eq!(environment.typed_arrays.len(), 27);
        let array_class = environment.reference_array_of(ClassId::User(0)).unwrap();
        assert_eq!(array_class, ClassId::TypedArray(20));
        assert_eq!(class_tag(array_class), 0x0214);
        assert_eq!(
            environment.class_name(array_class),
            Some(&b"[LTestGuest;"[..])
        );

        let program = IntProgram {
            methods: Vec::new(),
            entry: 0,
            entries: Vec::new(),
            fields: vec![FieldProgram {
                owner: ClassId::User(0),
                name: b"arrays".to_vec(),
                descriptor: b"[LTestGuest;".to_vec(),
                value_type: ValueType::Reference(array_class),
                constant_value: None,
                access_flags: 0x0001,
                is_static: false,
                slot: 0,
            }],
            call_sites: Vec::new(),
            class_environment: environment,
            string_literals: Vec::new(),
            checkpoint_identity: None,
        };
        let features = HeapFeatures::of(&program);
        assert!(features.typed_arrays);
        assert!(!features.random);
        assert_eq!(features.runtime(), TYPED_ARRAY_CHECKPOINT_RUNTIME_VERSION);
        let identity = ProgramIdentity {
            preparation_mode: CHECKPOINT_REFERENCE_PREPARATION_MODE,
            entry_class: Vec::new(),
            entry_name: Vec::new(),
            entry_descriptor: Vec::new(),
            launch_entries: Vec::new(),
            callback_entries: Vec::new(),
            class_files: Vec::new(),
        };
        assert_eq!(
            legacy_scheduler_runtime_version(&program, &identity),
            SCHEDULER_TYPED_ARRAY_RUNTIME_VERSION
        );
    }

    #[test]
    fn dormant_random_class_keeps_array_identity_and_profile() {
        let mut environment = ClassEnvironment::one_user_class(b"TestGuest");
        environment.enable_random();
        environment.enable_typed_arrays();
        assert_eq!(environment.typed_arrays.len(), 27);
        let array_class = environment.reference_array_of(ClassId::User(0)).unwrap();
        assert_eq!(array_class, ClassId::TypedArray(20));

        let program = IntProgram {
            methods: Vec::new(),
            entry: 0,
            entries: Vec::new(),
            fields: vec![FieldProgram {
                owner: ClassId::User(0),
                name: b"arrays".to_vec(),
                descriptor: b"[LTestGuest;".to_vec(),
                value_type: ValueType::Reference(array_class),
                constant_value: None,
                access_flags: 0x0001,
                is_static: false,
                slot: 0,
            }],
            call_sites: Vec::new(),
            class_environment: environment.clone(),
            string_literals: Vec::new(),
            checkpoint_identity: None,
        };
        let features = HeapFeatures::of(&program);
        assert!(features.typed_arrays);
        assert!(!features.random);
        assert_eq!(features.runtime(), TYPED_ARRAY_CHECKPOINT_RUNTIME_VERSION);
        let identity = ProgramIdentity {
            preparation_mode: CHECKPOINT_REFERENCE_PREPARATION_MODE,
            entry_class: Vec::new(),
            entry_name: Vec::new(),
            entry_descriptor: Vec::new(),
            launch_entries: Vec::new(),
            callback_entries: Vec::new(),
            class_files: Vec::new(),
        };
        assert_eq!(
            legacy_scheduler_runtime_version(&program, &identity),
            SCHEDULER_TYPED_ARRAY_RUNTIME_VERSION
        );

        let mut state_fields = Vec::new();
        random::ensure_state_field(&mut environment, &mut state_fields, 0).unwrap();
        let random_program = IntProgram {
            methods: Vec::new(),
            entry: 0,
            entries: Vec::new(),
            fields: state_fields,
            call_sites: Vec::new(),
            class_environment: environment,
            string_literals: Vec::new(),
            checkpoint_identity: None,
        };
        let random_features = HeapFeatures::of(&random_program);
        assert!(random_features.random);
        assert_eq!(random_features.runtime(), RANDOM_CHECKPOINT_RUNTIME_VERSION);
        assert_eq!(
            legacy_scheduler_runtime_version(&random_program, &identity),
            SCHEDULER_RANDOM_RUNTIME_VERSION
        );
    }

    #[test]
    fn bundle_hierarchy_orders_parents_and_rejects_cycles() {
        let mut environment = ClassEnvironment::test_environment();
        let mut parent = environment.users[0].clone();
        parent.id = ClassId::User(1);
        parent.name = b"Parent".to_vec();
        environment.users[0].superclass = Some(parent.id);
        environment.users.push(parent);

        assert_eq!(bundle_hierarchy_order(&environment).unwrap(), [1, 0]);

        environment.users[1].superclass = Some(ClassId::User(0));
        assert_eq!(
            bundle_hierarchy_order(&environment).unwrap_err().kind,
            PrepareErrorKind::InvalidClassReference
        );
    }

    #[test]
    fn joining_distinct_wide_local_types_erases_both_slots() {
        let mut states = [Some(FrameShape {
            locals: vec![
                Some(VerificationValue::Long),
                Some(VerificationValue::WideTail),
            ],
            stack: Vec::new(),
            constructor_super_initialized: true,
        })];
        let incoming = FrameShape {
            locals: vec![
                Some(VerificationValue::Double),
                Some(VerificationValue::WideTail),
            ],
            stack: Vec::new(),
            constructor_super_initialized: true,
        };
        let mut pending = VecDeque::new();
        merge_successor_state(
            &[Instruction {
                pc: 0,
                op: Op::ReturnVoid,
            }],
            &mut states,
            &mut pending,
            0,
            &incoming,
            &ClassEnvironment::bootstrap(),
        )
        .unwrap();
        assert_eq!(states[0].as_ref().unwrap().locals, [None, None]);
        assert_eq!(pending.pop_front(), Some(0));
    }
    use std::fs;
    use std::io::Write;
    use std::process::Command;
    use std::time::{SystemTime, UNIX_EPOCH};

    const REFERENCE_IDENTITY: &[u8] =
        include_bytes!("../tests/fixtures/compiled/ReferenceIdentity.class");
    const THROWABLE_IDENTITY: &[u8] =
        include_bytes!("../tests/fixtures/compiled/ThrowableIdentity.class");
    const EXCEPTION_IDENTITY: &[u8] =
        include_bytes!("../tests/fixtures/compiled/ExceptionIdentity.class");
    const GUEST_STATE_GRAPH: &[u8] =
        include_bytes!("../tests/fixtures/compiled/GuestStateGraph.class");
    const CHECKPOINT_STATE: &[u8] =
        include_bytes!("../tests/fixtures/compiled/CheckpointState.class");
    const HOST_REQUEST: &[u8] = include_bytes!("../tests/fixtures/compiled/HostRequest.class");
    const NESTED_STATIC_CALLS: &[u8] =
        include_bytes!("../tests/fixtures/compiled/NestedStaticCalls.class");
    const MONITOR_PROOF: &[u8] = include_bytes!("../tests/fixtures/compiled/MonitorProof.class");
    const SERVICE_ARCHIVE: &[u8] = include_bytes!("../tests/fixtures/service-archive.jar");
    const ACCESS_CALLER: &[u8] =
        include_bytes!("../tests/fixtures/compiled/access/external/AccessCaller.class");
    const HIDDEN_BASE: &[u8] =
        include_bytes!("../tests/fixtures/compiled/access/internal/HiddenBase.class");
    const VISIBLE_CHILD: &[u8] =
        include_bytes!("../tests/fixtures/compiled/access/internal/VisibleChild.class");
    const RUNNABLE_PROOF: &[u8] = include_bytes!("../tests/fixtures/compiled/RunnableProof.class");
    const RUNNABLE_ACTION: &[u8] =
        include_bytes!("../tests/fixtures/compiled/RunnableAction.class");

    #[derive(Clone, Copy)]
    struct TestIdentityProvider {
        owner: Result<HostIdentity, HostIdentityError>,
        activation: Result<HostIdentity, HostIdentityError>,
    }

    impl HostIdentityProvider for TestIdentityProvider {
        fn reserve_owner(&mut self) -> Result<HostIdentity, HostIdentityError> {
            self.owner
        }

        fn reserve_activation(
            &mut self,
            _owner: HostIdentity,
        ) -> Result<HostIdentity, HostIdentityError> {
            self.activation
        }
    }

    fn test_provider(owner: u8, activation: u8) -> TestIdentityProvider {
        TestIdentityProvider {
            owner: Ok(HostIdentity::new([owner; 16])),
            activation: Ok(HostIdentity::new([activation; 16])),
        }
    }

    fn bundle_fixture_classes<'a>() -> Vec<ClassFile<'a>> {
        [
            include_bytes!("../tests/fixtures/compiled/BundleAction.class").as_slice(),
            include_bytes!("../tests/fixtures/compiled/BundleBase.class").as_slice(),
            include_bytes!("../tests/fixtures/compiled/BundleMiddle.class").as_slice(),
            include_bytes!("../tests/fixtures/compiled/BundleLeft.class").as_slice(),
            include_bytes!("../tests/fixtures/compiled/BundleRight.class").as_slice(),
            include_bytes!("../tests/fixtures/compiled/BundleFault.class").as_slice(),
            include_bytes!("../tests/fixtures/compiled/BundleRoot.class").as_slice(),
            include_bytes!("../tests/fixtures/compiled/BundleBackground.class").as_slice(),
        ]
        .into_iter()
        .map(|bytes| parse_class(bytes).unwrap())
        .collect()
    }

    fn rename_fixture_class(class: &mut ClassFile<'_>, old: &[u8], new: &'static [u8]) {
        let Some(Constant::Utf8(name)) = class
            .constant_pool
            .iter_mut()
            .find(|constant| matches!(constant, Constant::Utf8(name) if *name == old))
        else {
            panic!("fixture class name {old:?} is absent");
        };
        *name = new;
    }

    #[test]
    fn cldc_runnable_dispatch_executes_and_checkpoints_guest_run() {
        let class_files = [RUNNABLE_PROOF, RUNNABLE_ACTION];
        let program = IntProgram::prepare_class_bundle_from_bytes(
            &class_files,
            b"RunnableProof",
            b"dispatch",
            b"()I",
        )
        .unwrap();
        let environment = &program.class_environment;
        let runnable = environment
            .id_for_name(b"java/lang/Runnable")
            .expect("bootstrap Runnable is registered");
        let action = environment
            .id_for_name(b"RunnableAction")
            .expect("fixture implementation is in the closed bundle");
        let declaration = environment.class(runnable).expect("Runnable metadata");
        assert!(declaration.is_interface && declaration.is_abstract);
        assert_eq!(declaration.methods.len(), 1);
        assert_eq!(declaration.methods[0].name, b"run");
        assert_eq!(declaration.methods[0].descriptor, b"()V");
        assert_eq!(declaration.methods[0].access_flags, 0x0401);
        assert!(program.call_sites.iter().any(|site| {
            site.kind == CallKind::Interface
                && site.owner == runnable
                && site.name == b"run"
                && site.descriptor == b"()V"
                && site.targets.iter().any(|(class, _)| *class == action)
        }));

        let mut source = IntMachine::new(program.clone());
        let mut reached_callback = false;
        for _ in 0..100 {
            if source.frames().len() == 2
                && source.frame_owner_name(1) == Some(b"RunnableAction".as_slice())
                && source.frame_method_signature(1) == Some((b"run".as_slice(), b"()V".as_slice()))
                && source.frame_pc(1).is_some_and(|pc| pc > 0)
            {
                reached_callback = true;
                break;
            }
            assert!(matches!(source.step(), Step::Advanced { .. }));
        }
        assert!(
            reached_callback,
            "guest Runnable.run()V frame was not reached"
        );
        assert_eq!(source.frame_pc(1), Some(3));
        let image = source
            .checkpoint()
            .expect("Runnable callback frame is checkpointable");

        let mut restored = IntMachine::new(program);
        restored.restore_checkpoint(&image).unwrap();
        assert_eq!(restored.run(1_000), Some(42));
    }

    #[test]
    fn package_private_classes_and_interfaces_run_within_their_package() {
        let mut classes = bundle_fixture_classes();
        for class in &mut classes {
            if matches!(
                class.class_name_bytes(),
                Some(name) if name == b"BundleAction" || name == b"BundleBase"
            ) {
                class.access_flags &= !0x0001;
            }
        }
        let roots = [(
            b"BundleRoot".as_slice(),
            b"process".as_slice(),
            b"()I".as_slice(),
        )];
        let program = prepare_bundle_program(&classes, &roots, &[], BundleMode::Singleton).unwrap();
        assert_eq!(IntMachine::new(program).run(20_000), Some(47));
    }

    #[test]
    fn package_private_fields_use_the_declaring_runtime_package() {
        let mut classes = bundle_fixture_classes();
        let base = classes
            .iter_mut()
            .find(|class| class.class_name_bytes() == Some(b"BundleBase".as_slice()))
            .unwrap();
        for field in &mut base.fields {
            field.access_flags &= !0x0007;
        }
        let roots = [(
            b"BundleRoot".as_slice(),
            b"hiddenFieldsAndStatics".as_slice(),
            b"()I".as_slice(),
        )];
        let program = prepare_bundle_program(&classes, &roots, &[], BundleMode::Singleton).unwrap();
        assert_eq!(IntMachine::new(program).run(20_000), Some(45));

        let root = classes
            .iter_mut()
            .find(|class| class.class_name_bytes() == Some(b"BundleRoot".as_slice()))
            .unwrap();
        rename_fixture_class(root, b"BundleRoot", b"other/BundleRoot");
        let roots = [(b"other/BundleRoot".as_slice(), roots[0].1, roots[0].2)];
        assert_eq!(
            prepare_bundle_program(&classes, &roots, &[], BundleMode::Singleton)
                .unwrap_err()
                .kind,
            PrepareErrorKind::InvalidFieldReference
        );
    }

    #[test]
    fn protected_guest_fields_admit_subclasses_and_reject_unrelated_access() {
        let mut classes = bundle_fixture_classes();
        let base = classes
            .iter_mut()
            .find(|class| class.class_name_bytes() == Some(b"BundleBase".as_slice()))
            .unwrap();
        for field in &mut base.fields {
            field.access_flags = (field.access_flags & !0x0007) | 0x0004;
        }
        let left = classes
            .iter_mut()
            .find(|class| class.class_name_bytes() == Some(b"BundleLeft".as_slice()))
            .unwrap();
        // Both existing field references now resolve to the protected declarations.
        left.fields.clear();
        for class in &mut classes {
            if class
                .constant_pool
                .iter()
                .any(|entry| matches!(entry, Constant::Utf8(name) if *name == b"BundleLeft"))
            {
                rename_fixture_class(class, b"BundleLeft", b"child/BundleLeft");
            }
        }

        let roots = [(
            b"BundleRoot".as_slice(),
            b"virtual".as_slice(),
            b"()I".as_slice(),
        )];
        let program = prepare_bundle_program(&classes, &roots, &[], BundleMode::Singleton).unwrap();
        let mut vm = IntMachine::new(program);
        assert_eq!(vm.run(20_000), Some(40));
        assert_eq!(
            vm.static_field_for_class(b"BundleBase", b"count", b"I"),
            Some(Value::Int(2))
        );

        let root = classes
            .iter_mut()
            .find(|class| class.class_name_bytes() == Some(b"BundleRoot".as_slice()))
            .unwrap();
        rename_fixture_class(root, b"BundleRoot", b"unrelated/BundleRoot");
        let roots = [(
            b"unrelated/BundleRoot".as_slice(),
            b"hiddenFieldsAndStatics".as_slice(),
            b"()I".as_slice(),
        )];
        assert_eq!(
            prepare_bundle_program(&classes, &roots, &[], BundleMode::Singleton)
                .unwrap_err()
                .kind,
            PrepareErrorKind::InvalidFieldReference
        );

        let left_index = classes
            .iter()
            .position(|class| class.class_name_bytes() == Some(b"child/BundleLeft".as_slice()))
            .unwrap();
        let left = &mut classes[left_index];
        let class_index = |class: &ClassFile<'_>, name: &[u8]| {
            class.constant_pool.iter().position(|entry| {
                matches!(entry, Constant::Class { name_index } if class.utf8_bytes(*name_index) == Some(name))
            }).unwrap() as u16
        };
        let [middle_hi, middle_lo] = class_index(left, b"BundleMiddle").to_be_bytes();
        let [ctor_hi, ctor_lo] =
            method_reference_index(left, b"BundleMiddle", b"<init>", b"()V").to_be_bytes();
        let name_and_type_index = left
            .constant_pool
            .iter()
            .find_map(|entry| {
                let Constant::Fieldref {
                    name_and_type_index,
                    ..
                } = *entry
                else {
                    return None;
                };
                let Constant::NameAndType { name_index, .. } =
                    left.constant_pool[name_and_type_index as usize]
                else {
                    return None;
                };
                (left.utf8_bytes(name_index) == Some(b"item")).then_some(name_and_type_index)
            })
            .unwrap();
        let class_index = class_index(left, b"BundleBase");
        let [field_hi, field_lo] = (left.constant_pool.len() as u16).to_be_bytes();
        left.constant_pool.push(Constant::Fieldref {
            class_index,
            name_and_type_index,
        });
        // Construct a sibling and access Base.item through the sibling receiver.
        let wrong_receiver = [
            0xbb, middle_hi, middle_lo, 0x59, 0xb7, ctor_hi, ctor_lo, 0xb4, field_hi, field_lo,
            0xac,
        ];
        let mut forged_classes = classes;
        replace_method_code(
            &mut forged_classes[left_index],
            b"value",
            &wrong_receiver,
            2,
            1,
        );
        let roots = [(
            b"unrelated/BundleRoot".as_slice(),
            b"virtual".as_slice(),
            b"()I".as_slice(),
        )];
        assert_eq!(
            prepare_bundle_program(&forged_classes, &roots, &[], BundleMode::Singleton)
                .unwrap_err()
                .kind,
            PrepareErrorKind::TypeMismatch
        );
    }

    #[test]
    fn inherited_package_private_final_field_rejects_a_subclass_write() {
        let mut classes = bundle_fixture_classes();
        let base = classes
            .iter_mut()
            .find(|class| class.class_name_bytes() == Some(b"BundleBase".as_slice()))
            .unwrap();
        let base_count = base
            .fields
            .iter()
            .position(|field| base.utf8_bytes(field.name_index) == Some(b"count".as_slice()))
            .unwrap();
        base.fields[base_count].access_flags = 0x0018;

        let left = classes
            .iter_mut()
            .find(|class| class.class_name_bytes() == Some(b"BundleLeft".as_slice()))
            .unwrap();
        let left_count = left
            .fields
            .iter()
            .position(|field| left.utf8_bytes(field.name_index) == Some(b"count".as_slice()))
            .unwrap();
        // Resolve the unchanged BundleLeft.count reference to the inherited field.
        left.fields.remove(left_count);

        let roots = [(
            b"BundleRoot".as_slice(),
            b"virtual".as_slice(),
            b"()I".as_slice(),
        )];
        assert_eq!(
            prepare_bundle_program(&classes, &roots, &[], BundleMode::Singleton)
                .unwrap_err()
                .kind,
            PrepareErrorKind::InvalidFieldReference
        );
    }

    #[test]
    fn boolean_fields_normalize_writes_and_reject_noncanonical_checkpoint_values() {
        let fixture = include_bytes!("../tests/fixtures/compiled/BooleanFieldsProof.class");
        let prepare = |bytes: &[u8]| {
            IntProgram::prepare_class_bundle_from_bytes(
                &[bytes],
                b"BooleanFieldsProof",
                b"answer",
                b"()I",
            )
            .unwrap()
        };
        assert_eq!(IntMachine::new(prepare(fixture)).run(100), Some(42));

        let mut bytes = fixture.to_vec();
        // Substitute iconst_2 before putstatic and iconst_3 before putfield.
        for (store, value) in [(0xb3, 0x05), (0xb5, 0x06)] {
            let pc = bytes
                .windows(3)
                .position(|window| window == [0x04, store, 0x00])
                .expect("fixture stores iconst_1");
            bytes[pc] = value;
        }
        let program = prepare(&bytes);
        let mut source = IntMachine::new(program.clone());
        for _ in 0..100 {
            if source.frame_pc(0) == Some(32) {
                break;
            }
            assert!(matches!(source.step(), Step::Advanced { .. }));
        }
        assert_eq!(source.frame_pc(0), Some(32));
        assert_eq!(source.static_fields[0], Value::Int(0));
        assert_eq!(
            source.objects[0].instance_fields().unwrap()[0],
            Value::Int(1)
        );

        let mut resumed = IntMachine::new(program.clone());
        resumed
            .restore_checkpoint(&source.checkpoint().unwrap())
            .unwrap();
        assert_eq!(resumed.run(100), Some(22));

        let mut target = IntMachine::new(program);
        let before = target.checkpoint().unwrap();
        let identity = source.program.checkpoint_identity.clone().unwrap();
        source.static_fields[0] = Value::Int(2);
        let invalid_static = encode_checkpoint(&source, &identity).unwrap();
        source.static_fields[0] = Value::Int(0);
        source.objects[0].instance_fields_mut().unwrap()[0] = Value::Int(3);
        let invalid_instance = encode_checkpoint(&source, &identity).unwrap();
        for image in [invalid_static, invalid_instance] {
            assert_eq!(
                target.restore_checkpoint(&image),
                Err(CheckpointError::InvalidObjectGraph)
            );
            assert_eq!(target.checkpoint().unwrap(), before);
        }
    }

    #[test]
    fn narrow_scalar_fields_store_canonical_jvm_values() {
        let fixture = include_bytes!("../tests/fixtures/compiled/BooleanFieldsProof.class");
        const NAME: &[u8] = b"BooleanFieldsProof";
        const RAW: i32 = 0x0001_80ff;

        for (descriptor, expected) in [
            (b"B".as_slice(), -1),
            (b"C".as_slice(), 33_023),
            (b"S".as_slice(), -32_513),
        ] {
            let mut class = parse_class(fixture).unwrap();
            for entry in &mut class.constant_pool {
                if matches!(entry, Constant::Utf8(bytes) if *bytes == b"Z") {
                    *entry = Constant::Utf8(descriptor);
                }
            }
            let field_index = |name: &[u8]| {
                (1..class.constant_pool.len() as u16)
                    .find(|&index| {
                        field_reference(&class, index, 0) == Ok((NAME, name, descriptor))
                    })
                    .unwrap()
                    .to_be_bytes()
            };
            let [static_hi, static_lo] = field_index(b"shared");
            let [instance_hi, instance_lo] = field_index(b"enabled");
            let [class_hi, class_lo] = class.this_class.to_be_bytes();
            let [init_hi, init_lo] =
                method_reference_index(&class, NAME, b"<init>", b"()V").to_be_bytes();
            let [raw_hi, raw_lo] = (class.constant_pool.len() as u16).to_be_bytes();
            class.constant_pool.push(Constant::Integer(RAW));

            // JVM field stores take int operands; the guest deliberately omits a conversion.
            let code = [
                0xbb,
                class_hi,
                class_lo,
                0x59,
                0xb7,
                init_hi,
                init_lo,
                0x4b,
                0x13,
                raw_hi,
                raw_lo,
                0xb3,
                static_hi,
                static_lo,
                0x2a,
                0x13,
                raw_hi,
                raw_lo,
                0xb5,
                instance_hi,
                instance_lo,
                0xb2,
                static_hi,
                static_lo,
                0x2a,
                0xb4,
                instance_hi,
                instance_lo,
                0x60,
                0xac,
            ];
            let mut modified = class;
            replace_method_code(&mut modified, b"answer", &code, 2, 1);
            let roots = [(NAME, b"answer".as_slice(), b"()I".as_slice())];
            let program =
                prepare_bundle_program(&[modified], &roots, &[], BundleMode::Singleton).unwrap();
            let mut vm = IntMachine::new(program);
            assert_eq!(vm.run(100), Some(expected * 2));
            assert_eq!(vm.static_fields[0], Value::Int(expected));
            assert_eq!(
                vm.objects[0].instance_fields().unwrap()[0],
                Value::Int(expected)
            );
            assert_eq!(
                validate_object_graph(
                    &vm.program,
                    &vm.static_fields,
                    &vm.objects,
                    DEFAULT_HEAP_OBJECT_RECORDS
                ),
                Ok(())
            );
            vm.objects[0].instance_fields_mut().unwrap()[0] = Value::Int(RAW);
            assert_eq!(
                validate_object_graph(
                    &vm.program,
                    &vm.static_fields,
                    &vm.objects,
                    DEFAULT_HEAP_OBJECT_RECORDS
                ),
                Err(CheckpointError::InvalidObjectGraph)
            );
        }
    }

    #[test]
    fn checkpoint_float_tag_preserves_bits_and_requires_a_float_profile() {
        for bits in [0x8000_0000, 0x0000_0001, 0x7f80_0000, 0x7fc1_2345] {
            let value = Some(Value::Float(bits));
            let mut writer = CheckpointWriter::new(5);
            encode_value(&mut writer, value).unwrap();
            let mut old_reader = CheckpointReader::new(&writer.bytes);
            assert_eq!(
                decode_value(&mut old_reader, false),
                Err(CheckpointError::InvalidEncoding)
            );
            let mut reader = CheckpointReader::new(&writer.bytes);
            reader.floats = true;
            assert_eq!(decode_value(&mut reader, false).unwrap(), value);
        }
    }

    #[test]
    fn legacy_stack_map_float_local_matches_inferred_type() {
        let class = parse_class(include_bytes!(
            "../tests/fixtures/compiled/FloatExecutionProof.class"
        ))
        .unwrap();
        let environment = ClassEnvironment::test_environment();
        let code = Code {
            max_stack: 1,
            max_locals: 1,
            instructions: &[0x0c, 0x43, 0x22, 0xae],
            exceptions: Vec::new(),
            attributes: Vec::new(),
        };
        let method = MethodProgram::decode_typed(
            &code,
            Vec::new(),
            ReturnType::Float,
            ClassId::User(0),
            false,
            false,
            true,
        )
        .unwrap();
        for (tag, expected) in [
            (2, Ok(())),
            (1, Err(PrepareErrorKind::StackMapTypeMismatch)),
        ] {
            let info = [0, 1, 0, 2, 0, 1, tag, 0, 0];
            let frames = stack_map::decode(&info, &method, &class, &environment).unwrap();
            assert_eq!(
                method
                    .validate_with_environment(&[], &[], &environment, &[], &frames)
                    .map_err(|error| error.kind),
                expected
            );
        }
    }

    #[test]
    fn typed_array_restore_rejects_an_incompatible_element_without_mutation() {
        let class = include_bytes!("../tests/fixtures/compiled/TypedReferenceArrayProof.class");
        let program = IntProgram::prepare_class_bundle_from_bytes(
            &[class],
            b"TypedReferenceArrayProof",
            b"answer",
            b"()I",
        )
        .unwrap();
        let mut source = IntMachine::new(program.clone());
        for _ in 0..1_000 {
            if source.frame_pc(0) == Some(93) {
                break;
            }
            assert!(matches!(source.step(), Step::Advanced { .. }));
        }
        assert_eq!(source.frame_pc(0), Some(93));
        let Some(Value::Object(receiver)) = source.frames[0].locals[0] else {
            panic!("fixture receiver is missing");
        };
        let Some(Value::Object(strings)) =
            source.static_field(b"staticStrings", b"[Ljava/lang/String;")
        else {
            panic!("fixture String array is missing");
        };
        let ObjectBody::ReferenceArray(elements) =
            &mut heap_object_mut(&mut source.objects, strings).unwrap().body
        else {
            panic!("fixture field does not hold a reference array");
        };
        elements[0] = receiver;
        let forged = encode_checkpoint(
            &source,
            source.program.checkpoint_identity.as_ref().unwrap(),
        )
        .unwrap();

        let mut target = IntMachine::new(program);
        let before = target.checkpoint().unwrap();
        assert_eq!(
            target.restore_checkpoint(&forged),
            Err(CheckpointError::InvalidObjectGraph)
        );
        assert_eq!(target.checkpoint().unwrap(), before);
    }

    #[test]
    fn constant_value_initializes_scalar_fields_read_by_guest_getstatic() {
        let producer = include_bytes!("../tests/fixtures/compiled/ConstantValueProof.class");
        let reader = include_bytes!("../tests/fixtures/compiled/ConstantValueReader.class");
        let program = IntProgram::prepare_class_bundle_from_bytes(
            &[producer, reader],
            b"ConstantValueReader",
            b"answer",
            b"()I",
        )
        .unwrap();
        let mut source = IntMachine::new(program.clone());
        for _ in 0..3 {
            assert!(matches!(source.step(), Step::Advanced { .. }));
        }
        assert_eq!(source.operand_stack(), &[Value::Int(42)]);
        let image = source.checkpoint().unwrap();
        let mut restored = IntMachine::new(program);
        restored.restore_checkpoint(&image).unwrap();
        assert_eq!(restored.run(300), Some(42));
    }

    #[test]
    fn constant_value_rejects_malformed_static_metadata_and_ignores_instance_values() {
        let bytes = include_bytes!("../tests/fixtures/compiled/ConstantValueProof.class");
        let class = parse_class(bytes).unwrap();
        let original = class
            .fields
            .iter()
            .find(|field| class.utf8_bytes(field.descriptor_index) == Some(b"I"))
            .unwrap();
        assert_eq!(
            primitive_constant_value(&class, original, b"I", false).unwrap(),
            None
        );
        assert_eq!(
            primitive_constant_value(&class, original, b"I", true).unwrap(),
            Some(Value::Int(42))
        );
        assert_eq!(
            primitive_constant_value(&class, original, b"J", true)
                .unwrap_err()
                .kind,
            PrepareErrorKind::InvalidConstantReference
        );

        let mut malformed = original.clone();
        let attribute = malformed
            .attributes
            .iter()
            .find(|attribute| class.utf8_bytes(attribute.name_index) == Some(b"ConstantValue"))
            .unwrap()
            .clone();
        malformed.attributes.push(attribute);
        assert_eq!(
            primitive_constant_value(&class, &malformed, b"I", true)
                .unwrap_err()
                .kind,
            PrepareErrorKind::InvalidConstantReference
        );
    }

    #[test]
    fn package_private_class_cannot_be_a_host_entrypoint() {
        let mut classes = bundle_fixture_classes();
        let root = classes
            .iter_mut()
            .find(|class| class.class_name_bytes() == Some(b"BundleRoot".as_slice()))
            .unwrap();
        root.access_flags &= !0x0001;
        let roots = [(
            b"BundleRoot".as_slice(),
            b"process".as_slice(),
            b"()I".as_slice(),
        )];
        assert_eq!(
            prepare_bundle_program(&classes, &roots, &[], BundleMode::Singleton)
                .unwrap_err()
                .kind,
            PrepareErrorKind::UnsupportedMethod("entry class must be public")
        );
    }

    #[test]
    fn cross_package_symbolic_references_reject_package_private_classes() {
        let archive = PackageArchive::open(SERVICE_ARCHIVE).unwrap();
        let proof = archive.read("SessionServiceProof.class").unwrap().unwrap();
        let services = archive
            .read("org/j2mevm/probe/SessionServices.class")
            .unwrap()
            .unwrap();
        let proof = parse_class(&proof).unwrap();
        let mut services = parse_class(&services).unwrap();
        services.access_flags &= !0x0001;
        let classes = [proof, services];
        let roots = [
            (
                b"SessionServiceProof".as_slice(),
                b"boot".as_slice(),
                b"()I".as_slice(),
            ),
            (
                b"SessionServiceProof".as_slice(),
                b"peer".as_slice(),
                b"()I".as_slice(),
            ),
        ];
        assert_eq!(
            prepare_bundle_program(&classes, &roots, &[], BundleMode::Session)
                .unwrap_err()
                .kind,
            PrepareErrorKind::InvalidMethodReference
        );
    }

    #[test]
    fn package_private_superclass_must_be_accessible_to_subclass() {
        let base = parse_class(HIDDEN_BASE).unwrap();
        let mut child = parse_class(VISIBLE_CHILD).unwrap();
        rename_fixture_class(
            &mut child,
            b"access/internal/VisibleChild",
            b"access/external/VisibleChild",
        );
        assert_eq!(
            build_class_environment(&[base, child], false, false)
                .unwrap_err()
                .kind,
            PrepareErrorKind::InvalidClassReference
        );
    }

    #[test]
    fn package_private_interface_must_be_accessible_to_implementing_class() {
        let mut interface = parse_class(include_bytes!(
            "../tests/fixtures/compiled/BundleAction.class"
        ))
        .unwrap();
        interface.access_flags &= !0x0001;
        let base = parse_class(include_bytes!(
            "../tests/fixtures/compiled/BundleBase.class"
        ))
        .unwrap();
        let mut implementor = parse_class(include_bytes!(
            "../tests/fixtures/compiled/BundleLeft.class"
        ))
        .unwrap();
        rename_fixture_class(&mut implementor, b"BundleLeft", b"p/LeftName");
        assert_eq!(
            build_class_environment(&[interface, base, implementor], false, false)
                .unwrap_err()
                .kind,
            PrepareErrorKind::InvalidClassReference
        );
    }

    #[test]
    fn public_symbolic_owner_can_inherit_public_member_from_package_private_base() {
        let classes = [
            parse_class(HIDDEN_BASE).unwrap(),
            parse_class(VISIBLE_CHILD).unwrap(),
            parse_class(ACCESS_CALLER).unwrap(),
        ];
        let roots = [(
            b"access/external/AccessCaller".as_slice(),
            b"answer".as_slice(),
            b"()I".as_slice(),
        )];
        let program = prepare_bundle_program(&classes, &roots, &[], BundleMode::Singleton).unwrap();
        assert_eq!(IntMachine::new(program).run(100), Some(42));
    }

    fn prepare_host_request(entry: &[u8]) -> IntProgram {
        IntProgram::prepare_reference_program_from_bytes(HOST_REQUEST, entry, b"()I")
            .expect("prepare original synthetic host-request fixture")
    }

    #[derive(Debug, PartialEq, Eq)]
    struct HostMachineSnapshot {
        frames: Vec<IntFrame>,
        objects: Vec<ObjectRecord>,
        next_object_id: u64,
        static_fields: Vec<Value>,
        outcome: MachineOutcome,
        pending_host_call: Option<PendingHostCall>,
        next_request_sequence: u64,
        host_binding: HostBindingState,
    }

    fn host_state_snapshot(machine: &IntMachine) -> HostMachineSnapshot {
        HostMachineSnapshot {
            frames: machine.frames.clone(),
            objects: machine.objects.clone(),
            next_object_id: machine.next_object_id,
            static_fields: machine.static_fields.clone(),
            outcome: machine.outcome,
            pending_host_call: machine.pending_host_call,
            next_request_sequence: machine.next_request_sequence,
            host_binding: machine.host_binding,
        }
    }

    fn prepare_reference(class: &ClassFile<'_>) -> Result<IntProgram, PrepareError> {
        IntProgram::prepare_reference_program(class, b"evaluate", b"()I")
    }

    fn rename_utf8_constants(input: &[u8], original: &[u8], replacement: &[u8]) -> Vec<u8> {
        assert_eq!(original.len(), replacement.len());
        let class = crate::classfile::parse_class(input).unwrap();
        let base = input.as_ptr() as usize;
        let offsets: Vec<usize> = class
            .constant_pool
            .iter()
            .filter_map(|constant| match constant {
                Constant::Utf8(bytes) if *bytes == original => Some(bytes.as_ptr() as usize - base),
                _ => None,
            })
            .collect();
        assert!(!offsets.is_empty(), "UTF-8 constant to rename exists");
        let mut renamed = input.to_vec();
        for offset in offsets {
            renamed[offset..offset + replacement.len()].copy_from_slice(replacement);
        }
        renamed
    }

    fn verified(bytes: &[u8], stack: u16) -> Result<IntProgram, PrepareError> {
        let code = Code {
            max_stack: stack,
            max_locals: 0,
            instructions: bytes,
            exceptions: Vec::new(),
            attributes: Vec::new(),
        };
        IntProgram::verify(&code, 0)
    }

    #[test]
    fn logical_identity_survives_removal_of_earlier_storage_records() {
        let record = |id| ObjectRecord {
            id: ObjectId(id),
            class: ClassId::Object,
            construction_complete: true,
            throwable_trace: None,
            body: ObjectBody::Instance(Vec::new()),
        };
        let mut objects = vec![record(1), record(70000), record(u64::MAX - 1)];
        let retained = ObjectId(70000);
        assert_eq!(object_index(&objects, retained), Some(1));
        objects.remove(0);
        assert_eq!(object_index(&objects, retained), Some(0));
        assert_eq!(heap_object(&objects, retained).unwrap().id, retained);
        assert_eq!(
            heap_object(&objects, ObjectId(u64::MAX - 1))
                .unwrap()
                .id
                .logical_id(),
            u64::MAX - 1
        );
        assert!(heap_object(&objects, ObjectId(1)).is_none());
        assert!(heap_object(&objects, ObjectId(0)).is_none());
        assert!(heap_object(&objects, ObjectId(u64::MAX)).is_none());
    }

    #[test]
    fn method_name_admission_uses_the_historical_ascii_identifier_subset() {
        for name in [
            b"_".as_slice(),
            b"_helper",
            b"$helper",
            b"value2",
            b"assert",
            b"enum",
        ] {
            assert_eq!(method_name_kind(name, 3), Ok(MethodNameKind::Ordinary));
        }
        assert_eq!(
            method_name_kind(b"<init>", 3),
            Ok(MethodNameKind::Constructor)
        );
        assert_eq!(
            method_name_kind(b"<clinit>", 3),
            Ok(MethodNameKind::ClassInitializer)
        );
        for name in [
            b"".as_slice(),
            b"1value",
            b"bad/name",
            b"bad.name",
            b"bad;name",
            b"bad[name",
            b"bad-name",
            b"class",
            b"return",
            b"true",
            b"false",
            b"null",
        ] {
            assert_eq!(
                method_name_kind(name, 3),
                Err(error(3, PrepareErrorKind::InvalidMethodName))
            );
        }
        assert_eq!(
            method_name_kind(b"eval\x01ate", 3),
            Err(error(
                3,
                PrepareErrorKind::UnsupportedMethod(
                    "identifier-ignorable method names are outside this subset"
                )
            ))
        );
        assert_eq!(
            method_name_kind(b"cl\x01ass", 3),
            Err(error(
                3,
                PrepareErrorKind::UnsupportedMethod(
                    "identifier-ignorable method names are outside this subset"
                )
            ))
        );
        assert_eq!(
            method_name_kind(b"\xc3\xa9", 3),
            Err(error(
                3,
                PrepareErrorKind::UnsupportedMethod(
                    "non-ASCII method names are outside this subset"
                )
            ))
        );

        let ignorable_name = b"eval\x01ate";
        let bytes = rename_utf8_constants(REFERENCE_IDENTITY, b"evaluate", ignorable_name);
        let class = crate::classfile::parse_class(&bytes).unwrap();
        assert_eq!(
            IntProgram::prepare_reference_program(&class, ignorable_name, b"()I").unwrap_err(),
            error(
                0,
                PrepareErrorKind::UnsupportedMethod(
                    "identifier-ignorable method names are outside this subset"
                )
            )
        );

        let bad_entry = rename_utf8_constants(REFERENCE_IDENTITY, b"evaluate", b"bad/name");
        let class = crate::classfile::parse_class(&bad_entry).unwrap();
        let expected = error(0, PrepareErrorKind::InvalidMethodName);
        assert_eq!(
            IntProgram::prepare(&class, b"bad/name").unwrap_err(),
            expected
        );
        assert_eq!(
            IntProgram::prepare_with_calls(&class, b"bad/name", b"()I").unwrap_err(),
            expected
        );
        assert_eq!(
            IntProgram::prepare_reference_program(&class, b"bad/name", b"()I").unwrap_err(),
            expected
        );

        let bad_helper_reference = rename_utf8_constants(REFERENCE_IDENTITY, b"echo", b"b/dX");
        let class = crate::classfile::parse_class(&bad_helper_reference).unwrap();
        assert_eq!(
            prepare_reference(&class).unwrap_err(),
            error(9, PrepareErrorKind::InvalidMethodName)
        );

        let bad_w7_reference =
            rename_utf8_constants(NESTED_STATIC_CALLS, b"increment", b"bad/nameX");
        let class = crate::classfile::parse_class(&bad_w7_reference).unwrap();
        assert_eq!(
            IntProgram::prepare_with_calls(&class, b"evaluate", b"(I)I").unwrap_err(),
            error(1, PrepareErrorKind::InvalidMethodName)
        );
    }

    #[test]
    fn rejects_invalid_shapes_before_execution() {
        for (bytes, stack, expected) in [
            (&[0x60, 0xac][..], 2, PrepareErrorKind::StackUnderflow),
            (&[0x04, 0x68, 0xac][..], 2, PrepareErrorKind::StackUnderflow),
            (&[0x08, 0xac][..], 0, PrepareErrorKind::StackOverflow),
            (&[0x10][..], 1, PrepareErrorKind::TruncatedOperand),
            (&[0x11, 0x01][..], 1, PrepareErrorKind::TruncatedOperand),
            (&[0x03][..], 1, PrepareErrorKind::MissingReturn),
            (&[0xac][..], 1, PrepareErrorKind::InvalidReturnStack),
            (
                &[0x03, 0xac, 0x04][..],
                1,
                PrepareErrorKind::InstructionsAfterReturn,
            ),
            (&[0xb8][..], 1, PrepareErrorKind::UnsupportedOpcode(0xb8)),
        ] {
            assert_eq!(verified(bytes, stack).unwrap_err().kind, expected);
        }
    }

    #[test]
    fn signed_operands_arithmetic_and_budget() {
        // sipush -32768; bipush -1; isub; ireturn
        let mut vm =
            IntMachine::new(verified(&[0x11, 0x80, 0, 0x10, 0xff, 0x64, 0xac], 2).unwrap());
        assert_eq!(vm.run(2), None);
        assert_eq!(vm.operand_stack(), &[Value::Int(-32768), Value::Int(-1)]);
        assert_eq!(vm.run(2), Some(-32767));
        assert_eq!(vm.step(), Step::AlreadyReturned(-32767));
    }

    fn primitive_array_program(bytes: &[u8], max_stack: u16) -> Result<IntProgram, PrepareError> {
        let code = Code {
            max_stack,
            max_locals: 0,
            instructions: bytes,
            exceptions: Vec::new(),
            attributes: Vec::new(),
        };
        let method = MethodProgram::decode_typed(
            &code,
            Vec::new(),
            ReturnType::Int,
            ClassId::User(0),
            false,
            false,
            true,
        )?;
        method.validate(&[], &[])?;
        Ok(IntProgram {
            methods: vec![method],
            entry: 0,
            entries: vec![0],
            fields: Vec::new(),
            call_sites: Vec::new(),
            class_environment: ClassEnvironment::test_environment(),
            string_literals: Vec::new(),
            checkpoint_identity: None,
        })
    }

    #[test]
    fn byte_store_truncates_even_without_a_preceding_i2b() {
        // new byte[1]; duplicate; store 511 at index 0; load index 0; return.
        let mut vm = IntMachine::new(
            primitive_array_program(
                &[
                    0x04, 0xbc, 8, 0x59, 0x03, 0x11, 1, 255, 0x54, 0x03, 0x33, 0xac,
                ],
                4,
            )
            .unwrap(),
        );
        assert_eq!(vm.run(20), Some(-1));
        assert_eq!(vm.byte_array(ObjectId(1)), Some([-1i8].as_slice()));
        assert_eq!(vm.int_array(ObjectId(1)), None);
    }

    #[test]
    fn short_store_truncates_and_load_sign_extends() {
        // Store 16384 * 3 directly into short[1], then load and return it.
        let mut vm = IntMachine::new(
            primitive_array_program(
                &[
                    0x04, 0xbc, 9, 0x59, 0x03, 0x11, 0x40, 0, 0x06, 0x68, 0x56, 0x03, 0x35, 0xac,
                ],
                5,
            )
            .unwrap(),
        );
        assert_eq!(vm.run(20), Some(-16_384));
        assert_eq!(vm.objects[0].array_bytes(), Some(2));
        assert_eq!(
            vm.objects[0].body,
            ObjectBody::ShortArray(Box::new([-16_384]))
        );
    }

    #[test]
    fn boolean_array_uses_a_canonical_low_bit_and_round_trips() {
        for (stored, expected) in [(2u8, 0), (3, 1)] {
            let code = vec![
                0x04, 0xbc, 4, 0x59, 0x03, 0x10, stored, 0x54, 0x03, 0x33, 0xac,
            ];
            let mut vm = IntMachine::new(primitive_array_program(&code, 4).unwrap());
            assert_eq!(vm.run(20), Some(expected));
            assert_eq!(
                vm.objects[0].body,
                ObjectBody::BooleanArray(vec![expected != 0].into_boxed_slice())
            );
            assert_eq!(vm.byte_array(ObjectId(1)), None);
            assert_eq!(vm.objects[0].array_bytes(), Some(1));

            let features = HeapFeatures::of(&vm.program);
            assert!(features.boolean_arrays);
            assert_eq!(features.runtime(), BOOLEAN_ARRAY_CHECKPOINT_RUNTIME_VERSION);
            let identity = ProgramIdentity {
                preparation_mode: CHECKPOINT_REFERENCE_PREPARATION_MODE,
                entry_class: Vec::new(),
                entry_name: Vec::new(),
                entry_descriptor: Vec::new(),
                launch_entries: Vec::new(),
                callback_entries: Vec::new(),
                class_files: Vec::new(),
            };
            assert_eq!(
                scheduler_runtime_version(&vm.program, &identity),
                SCHEDULER_BOOLEAN_ARRAY_RUNTIME_VERSION
            );
            assert_eq!(class_name(ClassId::BooleanArray), Some("[Z"));
            assert_eq!(class_tag(ClassId::BooleanArray), 44);
            let mut writer = CheckpointWriter::new(100);
            encode_object_record(&mut writer, 1, &vm.objects[0], features).unwrap();
            let mut reader = CheckpointReader::new(&writer.bytes);
            let record = decode_object_record(
                &mut reader,
                1,
                &vm.program.class_environment,
                features,
                &mut HeapDecodeBudget::default(),
            )
            .unwrap();
            assert_eq!(record, vm.objects[0]);
            reader.finish().unwrap();

            let prior_profile = HeapFeatures {
                boolean_arrays: false,
                ..features
            };
            assert_eq!(
                decode_object_record(
                    &mut CheckpointReader::new(&writer.bytes),
                    1,
                    &vm.program.class_environment,
                    prior_profile,
                    &mut HeapDecodeBudget::default(),
                ),
                Err(CheckpointError::InvalidObjectGraph)
            );

            // The wire stores boolean values as exactly 0 or 1, rejecting
            // hostile noncanonical values before constructing a heap record.
            let mut malformed = Vec::new();
            malformed.extend_from_slice(&1u16.to_be_bytes());
            malformed.extend_from_slice(&44u16.to_be_bytes());
            malformed.push(1);
            malformed.extend_from_slice(&1u32.to_be_bytes());
            malformed.push(2);
            malformed.push(0);
            assert_eq!(
                decode_object_record(
                    &mut CheckpointReader::new(&malformed),
                    1,
                    &vm.program.class_environment,
                    features,
                    &mut HeapDecodeBudget::default(),
                ),
                Err(CheckpointError::InvalidObjectGraph)
            );
        }

        let mut vm = IntMachine::new(
            primitive_array_program(&[0x04, 0xbc, 4, 0x03, 0x33, 0xac], 2).unwrap(),
        );
        let source = vm.allocate_array(ClassId::BooleanArray, 3).unwrap();
        let destination = vm.allocate_array(ClassId::BooleanArray, 3).unwrap();
        let mismatched = vm.allocate_array(ClassId::ByteArray, 3).unwrap();
        let ObjectBody::BooleanArray(values) =
            &mut heap_object_mut(&mut vm.objects, source).unwrap().body
        else {
            unreachable!();
        };
        values.copy_from_slice(&[true, false, true]);
        vm.copy_array(Value::Object(source), 0, Value::Object(destination), 0, 3)
            .unwrap();
        assert_eq!(
            heap_object(&vm.objects, destination).unwrap().body,
            ObjectBody::BooleanArray(vec![true, false, true].into_boxed_slice())
        );
        assert_eq!(
            vm.copy_array(Value::Object(source), 0, Value::Object(mismatched), 0, 3),
            Err(ClassId::ArrayStoreException)
        );
    }

    #[test]
    fn char_store_truncates_and_load_zero_extends_independent_of_i2c() {
        // JVMS Second Edition caload/castore: unsigned char load, low 16-bit store.
        for (push, expected) in [
            (&[0x02][..], 65535),
            (&[0x11, 0xd8, 0x00][..], 55296),
            (&[0x03][..], 0),
        ] {
            let mut bytes = vec![0x04, 0xbc, 5, 0x59, 0x03];
            bytes.extend_from_slice(push);
            bytes.extend_from_slice(&[0x55, 0x03, 0x34, 0xac]);
            let mut vm = IntMachine::new(primitive_array_program(&bytes, 4).unwrap());
            assert_eq!(vm.run(20), Some(expected));
            assert_eq!(
                vm.char_array(ObjectId(1)),
                Some([expected as u16].as_slice())
            );
            assert_eq!(vm.byte_array(ObjectId(1)), None);
            assert_eq!(vm.objects[0].array_bytes(), Some(2));

            let features = HeapFeatures::of(&vm.program);
            assert_eq!(features.runtime(), CHAR_ARRAY_RUNTIME_VERSION);
            let mut writer = CheckpointWriter::new(100);
            encode_object_record(&mut writer, 1, &vm.objects[0], features).unwrap();
            let mut reader = CheckpointReader::new(&writer.bytes);
            let mut budget = HeapDecodeBudget::default();
            let record = decode_object_record(
                &mut reader,
                1,
                &vm.program.class_environment,
                features,
                &mut budget,
            )
            .unwrap();
            assert_eq!(record, vm.objects[0]);
            assert_eq!(budget.array_bytes, 2);
            reader.finish().unwrap();
            let old = HeapFeatures {
                byte_io: false,
                strings: false,
                char_arrays: false,
                short_arrays: false,
                wide_arrays: false,
                fonts: false,
                class_initializers: false,
                ..features
            };
            assert_eq!(
                decode_object_record(
                    &mut CheckpointReader::new(&writer.bytes),
                    1,
                    &vm.program.class_environment,
                    old,
                    &mut HeapDecodeBudget::default()
                ),
                Err(CheckpointError::InvalidObjectGraph)
            );
        }
    }

    #[test]
    fn typed_integer_ldc_forms_resolve_only_integer_constants() {
        let original = crate::classfile::parse_class(REFERENCE_IDENTITY).unwrap();
        let entry = original
            .methods
            .iter()
            .position(|method| original.utf8_bytes(method.name_index) == Some(b"evaluate"))
            .unwrap();
        for wide in [false, true] {
            let mut class = original.clone();
            if wide {
                while class.constant_pool.len() < 256 {
                    class.constant_pool.push(Constant::Integer(0));
                }
            }
            let index = class.constant_pool.len();
            class
                .constant_pool
                .push(Constant::Integer(0x81234567u32 as i32));
            let bytes = if wide {
                vec![0x13, (index >> 8) as u8, index as u8, 0xac]
            } else {
                vec![0x12, index as u8, 0xac]
            };
            assert!(wide || index <= u8::MAX as usize);
            let code = class.methods[entry].code.as_mut().unwrap();
            code.instructions = &bytes;
            code.max_stack = 1;
            code.max_locals = 0;
            code.exceptions.clear();
            code.attributes.clear();
            let mut vm = IntMachine::new(prepare_reference(&class).unwrap());
            assert_eq!(vm.run(10), Some(0x81234567u32 as i32));
            class.constant_pool[index] = Constant::Float(0);
            assert_eq!(
                prepare_reference(&class).unwrap_err().kind,
                PrepareErrorKind::TypeMismatch
            );
            class.constant_pool[index] = Constant::Unusable;
            assert_eq!(
                prepare_reference(&class).unwrap_err().kind,
                PrepareErrorKind::InvalidConstantReference
            );
        }
    }

    #[test]
    fn platform_image_and_graphics_subclassing_is_an_explicit_subset_rejection() {
        let original = crate::classfile::parse_class(REFERENCE_IDENTITY).unwrap();
        for name in [
            b"javax/microedition/lcdui/Image".as_slice(),
            b"javax/microedition/lcdui/Graphics",
        ] {
            let mut class = original.clone();
            let name_index = class.constant_pool.len() as u16;
            class.constant_pool.push(Constant::Utf8(name));
            class.super_class = class.constant_pool.len() as u16;
            class.constant_pool.push(Constant::Class { name_index });
            assert!(matches!(
                build_class_environment(&[class], false, false)
                    .unwrap_err()
                    .kind,
                PrepareErrorKind::UnsupportedMethod(_)
            ));
        }
    }

    #[test]
    fn typed_descriptors_count_argument_words_against_the_frame_bound() {
        let environment = ClassEnvironment::test_environment();
        for (component, accepted, rejected) in [("I", 64, 65), ("J", 32, 33)] {
            let signature = format!("({})I", component.repeat(accepted));
            let parsed = parse_reference_descriptor_in(signature.as_bytes(), &environment).unwrap();
            assert_eq!(parameter_local_slots(&parsed.0, false), MAX_ARGUMENT_SLOTS);
            assert!(parse_reference_descriptor(signature.as_bytes(), b"TestGuest").is_some());
            let code = Code {
                max_stack: 1,
                max_locals: MAX_ARGUMENT_SLOTS as u16,
                instructions: &[0x03, 0xac],
                exceptions: Vec::new(),
                attributes: Vec::new(),
            };
            let admission = OpcodeAdmission {
                calls: true,
                references: true,
                monitors: false,
            };
            assert!(MethodProgram::decode_typed_with_admission(
                &code,
                parsed.0.clone(),
                ReturnType::Int,
                ClassId::User(0),
                false,
                admission,
                true
            )
            .is_ok());
            assert_eq!(
                MethodProgram::decode_typed_with_admission(
                    &code,
                    parsed.0,
                    ReturnType::Int,
                    ClassId::User(0),
                    false,
                    admission,
                    false
                )
                .unwrap_err()
                .kind,
                PrepareErrorKind::InvalidLocal
            );
            let too_wide = format!("({})I", component.repeat(rejected));
            assert!(parse_reference_descriptor_in(too_wide.as_bytes(), &environment).is_none());
            assert!(parse_reference_descriptor(too_wide.as_bytes(), b"TestGuest").is_none());
        }
    }

    #[test]
    fn primitive_array_admission_rejects_mixed_kinds_and_nonarray_references() {
        for code in [
            &[0x04, 0xbc, 8, 0x03, 0x2e, 0xac][..],
            &[0x04, 0xbc, 10, 0x03, 0x33, 0xac][..],
            &[0x04, 0xbc, 5, 0x03, 0x33, 0xac][..],
            &[0x04, 0xbc, 8, 0x03, 0x34, 0xac][..],
            &[0x04, 0xbc, 5, 0x03, 0x35, 0xac][..],
            &[0x04, 0xbc, 9, 0x03, 0x34, 0xac][..],
            &[0x04, 0xbc, 10, 0x03, 0x03, 0x55, 0x03, 0xac][..],
            &[0x03, 0xbe, 0xac][..],
            &[0x04, 0xbc, 10, 0x03, 0x09, 0x4f, 0x03, 0xac][..],
        ] {
            assert_eq!(
                primitive_array_program(code, 5).unwrap_err().kind,
                PrepareErrorKind::TypeMismatch
            );
        }
        let mut boolean_length =
            IntMachine::new(primitive_array_program(&[0x04, 0xbc, 4, 0xbe, 0xac], 1).unwrap());
        assert_eq!(boolean_length.run(5), Some(1));
        let env = ClassEnvironment::bootstrap();
        for descriptor in [b"L[I;".as_slice(), b"L[B;", b"[[I"] {
            assert!(parse_field_descriptor(descriptor, &env).is_none());
        }
        assert_eq!(
            parse_field_descriptor(b"[Z", &env),
            Some(ValueType::Reference(ClassId::BooleanArray))
        );
        assert_eq!(
            class_id_for_name(b"[Z", b"TestGuest"),
            Some(ClassId::BooleanArray)
        );
        assert_eq!(
            parse_guest_field_descriptor(b"[Z", b"TestGuest"),
            Some(ValueType::Reference(ClassId::BooleanArray))
        );
        assert_eq!(
            parse_guest_field_descriptor(b"Z", b"TestGuest"),
            Some(ValueType::Int)
        );
        assert_eq!(
            parse_field_descriptor(b"[Ljava/lang/Object;", &env),
            Some(ValueType::Reference(ClassId::ObjectArray))
        );
        for descriptor in [b"(L[I;)I".as_slice(), b"()[[I"] {
            assert!(parse_reference_descriptor_in(descriptor, &env).is_none());
        }
        assert_eq!(
            parse_reference_descriptor_in(b"([Z)I", &env),
            Some((
                vec![ValueType::Reference(ClassId::BooleanArray)],
                ReturnType::Int
            ))
        );
        assert!(parse_reference_descriptor(b"([Z)I", b"TestGuest").is_some());
    }

    #[test]
    fn expanded_heap_byte_arrays_share_the_existing_payload_budget() {
        let program = primitive_array_program(&[0x04, 0xbc, 8, 0xbe, 0xac], 1).unwrap();
        let mut vm = IntMachine::without_frames_with_object_record_limit(
            program,
            EXPANDED_MIDLET_HEAP_OBJECT_RECORDS,
        );
        assert_eq!(
            vm.allocate_array(ClassId::CharArray, MAX_ARRAY_ELEMENTS + 1),
            Err(ExecutionError::ArrayLimitExceeded)
        );
        let length = 1_738_360;
        let resource = vm.allocate_array(ClassId::ByteArray, length).unwrap();
        assert_eq!(vm.byte_array(resource).unwrap().len(), length);
        vm.allocate_array(ClassId::ByteArray, MAX_ARRAY_PAYLOAD_BYTES - length)
            .unwrap();
        assert_eq!(
            vm.allocate_array(ClassId::ByteArray, 1),
            Err(ExecutionError::ArrayLimitExceeded)
        );
        assert_eq!(vm.object_count(), 2);
        assert_eq!(vm.next_object_id, 3);
    }

    #[test]
    fn char_record_budget_is_checked_before_reading_or_allocating_its_payload() {
        let program = primitive_array_program(&[0x04, 0xbc, 5, 0x03, 0x34, 0xac], 2).unwrap();
        let features = HeapFeatures::of(&program);
        for (length, used, expected) in [
            (
                MAX_ARRAY_ELEMENTS as u32 + 1,
                0,
                CheckpointError::InputTooLarge,
            ),
            (
                1,
                MAX_ARRAY_PAYLOAD_BYTES - 1,
                CheckpointError::InputTooLarge,
            ),
            (2, 0, CheckpointError::InvalidLength),
        ] {
            let mut bytes = vec![0, 1, 0, 24, 1];
            bytes.extend_from_slice(&length.to_be_bytes());
            bytes.extend_from_slice(&[0xd8, 0, 0]);
            let mut budget = HeapDecodeBudget {
                array_bytes: used,
                ..Default::default()
            };
            assert_eq!(
                decode_object_record(
                    &mut CheckpointReader::new(&bytes),
                    1,
                    &program.class_environment,
                    features,
                    &mut budget
                ),
                Err(expected)
            );
        }
    }

    #[test]
    fn array_record_decode_checks_budget_and_metadata_before_payload_allocation() {
        let env = ClassEnvironment::bootstrap();
        let record = |tag: u16, complete: u8, length: u32, payload: &[u8], trace: u8| {
            let mut bytes = Vec::new();
            bytes.extend_from_slice(&1u16.to_be_bytes());
            bytes.extend_from_slice(&tag.to_be_bytes());
            bytes.push(complete);
            bytes.extend_from_slice(&length.to_be_bytes());
            bytes.extend_from_slice(payload);
            bytes.push(trace);
            bytes
        };
        let valid = record(10, 1, 2, &[128, 255], 0);
        let mut budget = HeapDecodeBudget::default();
        let decoded = decode_object_record(
            &mut CheckpointReader::new(&valid),
            1,
            &env,
            HeapFeatures {
                floats: false,
                doubles: false,
                number_format_exceptions: false,
                typed_arrays: false,
                boolean_arrays: false,
                forms: false,
                text_fields: false,
                choices: false,
                alerts: false,
                string_buffers: false,
                random: false,
                byte_io: false,
                strings: false,
                commands: false,
                threads: false,
                char_arrays: false,
                short_arrays: false,
                wide_arrays: false,
                fonts: false,
                class_initializers: false,
                object_arrays: false,
                reference_checks: false,
                ui: false,
                arithmetic_faults: false,
                arrays: true,
                arraycopy: false,
                lcdui: false,
                rms: false,
                timers: false,
                media: false,
            },
            &mut budget,
        )
        .unwrap();
        assert_eq!(
            decoded.body,
            ObjectBody::ByteArray(vec![-128, -1].into_boxed_slice())
        );
        assert_eq!(budget.array_bytes, 2);
        for (bytes, allowed, used, expected) in [
            (valid.clone(), false, 0, CheckpointError::InvalidObjectGraph),
            (
                record(14, 1, 0, &[], 0),
                true,
                0,
                CheckpointError::InvalidObjectGraph,
            ),
            (
                record(9, 0, 0, &[], 0),
                true,
                0,
                CheckpointError::InvalidObjectGraph,
            ),
            (
                record(10, 1, 0, &[], 1),
                true,
                0,
                CheckpointError::InvalidEncoding,
            ),
            (
                record(9, 1, MAX_ARRAY_ELEMENTS as u32 + 1, &[], 0),
                true,
                0,
                CheckpointError::InputTooLarge,
            ),
            (
                record(9, 1, 2, &[], 0),
                true,
                MAX_ARRAY_PAYLOAD_BYTES - 4,
                CheckpointError::InputTooLarge,
            ),
            (
                record(9, 1, 2, &[], 0),
                true,
                0,
                CheckpointError::InvalidLength,
            ),
        ] {
            let mut budget = HeapDecodeBudget {
                array_bytes: used,
                ..Default::default()
            };
            assert_eq!(
                decode_object_record(
                    &mut CheckpointReader::new(&bytes),
                    1,
                    &env,
                    HeapFeatures {
                        floats: false,
                        doubles: false,
                        number_format_exceptions: false,
                        typed_arrays: false,
                        boolean_arrays: false,
                        forms: false,
                        text_fields: false,
                        choices: false,
                        alerts: false,
                        string_buffers: false,
                        random: false,
                        byte_io: false,
                        strings: false,
                        commands: false,
                        threads: false,
                        char_arrays: false,
                        short_arrays: false,
                        wide_arrays: false,
                        fonts: false,
                        class_initializers: false,
                        object_arrays: false,
                        reference_checks: false,
                        ui: false,
                        arithmetic_faults: false,
                        arrays: allowed,
                        arraycopy: false,
                        lcdui: false,
                        rms: false,
                        timers: false,
                        media: false,
                    },
                    &mut budget
                ),
                Err(expected)
            );
        }
    }

    #[test]
    fn integer_multiplication_wraps_to_the_low_32_bits() {
        // sipush -32768; sipush -32768; imul; iconst_3; imul; ireturn
        let code = [0x11, 0x80, 0, 0x11, 0x80, 0, 0x68, 0x06, 0x68, 0xac];
        let mut vm = IntMachine::new(verified(&code, 2).unwrap());
        assert_eq!(vm.run(3), None);
        assert_eq!(vm.operand_stack(), &[Value::Int(1 << 30)]);
        assert_eq!(vm.run(3), Some(-(1 << 30)));
    }

    #[test]
    fn independently_owned_invocation_state() {
        let program = verified(&[0x05, 0x06, 0x60, 0xac], 2).unwrap();
        let mut first = IntMachine::new(program.clone());
        let second = IntMachine::new(program);
        assert_eq!(first.step(), Step::Advanced { next_pc: 1 });
        assert_eq!(first.operand_stack(), &[Value::Int(2)]);
        assert_eq!(second.pc(), 0);
        assert_eq!(second.operand_stack(), &[] as &[Value]);
        assert_eq!(first.run(3), Some(5));
    }

    fn class_index(class: &ClassFile<'_>, name: &[u8]) -> u16 {
        class
            .constant_pool
            .iter()
            .enumerate()
            .find_map(|(index, constant)| match constant {
                Constant::Class { name_index } if class.utf8_bytes(*name_index) == Some(name) => {
                    Some(index as u16)
                }
                _ => None,
            })
            .expect("class reference in original fixture")
    }

    fn method_reference_index(
        class: &ClassFile<'_>,
        owner: &[u8],
        name: &[u8],
        descriptor: &[u8],
    ) -> u16 {
        class
            .constant_pool
            .iter()
            .enumerate()
            .find_map(|(index, constant)| {
                let Constant::Methodref {
                    class_index,
                    name_and_type_index,
                } = constant
                else {
                    return None;
                };
                let Constant::NameAndType {
                    name_index,
                    descriptor_index,
                } = &class.constant_pool[*name_and_type_index as usize]
                else {
                    return None;
                };
                (referenced_class_name(class, *class_index, 0).is_ok_and(|value| value == owner)
                    && class.utf8_bytes(*name_index) == Some(name)
                    && class.utf8_bytes(*descriptor_index) == Some(descriptor))
                .then_some(index as u16)
            })
            .expect("required method reference in original fixture")
    }

    fn object_constructor_index(class: &ClassFile<'_>) -> u16 {
        method_reference_index(class, b"java/lang/Object", b"<init>", b"()V")
    }

    fn replace_evaluate_code<'a>(
        class: &mut ClassFile<'a>,
        bytes: &'a [u8],
        max_stack: u16,
        max_locals: u16,
    ) {
        replace_method_code(class, b"evaluate", bytes, max_stack, max_locals);
    }

    fn replace_method_code<'a>(
        class: &mut ClassFile<'a>,
        name: &[u8],
        bytes: &'a [u8],
        max_stack: u16,
        max_locals: u16,
    ) {
        let index = class
            .methods
            .iter()
            .position(|method| class.utf8_bytes(method.name_index) == Some(name))
            .expect("method in original fixture");
        let code = class.methods[index]
            .code
            .as_mut()
            .expect("evaluate Code attribute");
        code.instructions = bytes;
        code.max_stack = max_stack;
        code.max_locals = max_locals;
    }

    #[test]
    fn empty_dispatch_still_checks_the_receiver_and_invocation_kind() {
        let mut entry = crate::classfile::parse_class(include_bytes!(
            "../tests/fixtures/compiled/EmptyDispatchProof.class"
        ))
        .unwrap();
        let owner = crate::classfile::parse_class(include_bytes!(
            "../tests/fixtures/compiled/EmptyVirtual.class"
        ))
        .unwrap();
        let interface = crate::classfile::parse_class(include_bytes!(
            "../tests/fixtures/compiled/EmptyInterface.class"
        ))
        .unwrap();
        let body = entry
            .methods
            .iter()
            .find(|method| entry.utf8_bytes(method.name_index) == Some(b"virtualCall"))
            .unwrap()
            .code
            .as_ref()
            .unwrap();
        let mut code = body.instructions.to_vec();
        assert_eq!(code[3], 0x2a);
        code[3] = 0x03;
        let (max_stack, max_locals) = (body.max_stack, body.max_locals);
        replace_method_code(&mut entry, b"virtualCall", &code, max_stack, max_locals);
        let roots = [(
            b"EmptyDispatchProof".as_slice(),
            b"answer".as_slice(),
            b"()I".as_slice(),
        )];
        let error = prepare_bundle_program(
            &[entry.clone(), owner.clone(), interface.clone()],
            &roots,
            &[],
            BundleMode::Singleton,
        )
        .unwrap_err();
        assert_eq!(
            error,
            PrepareError {
                pc: 7,
                kind: PrepareErrorKind::TypeMismatch
            }
        );

        let class_index = (1..entry.constant_pool.len() as u16)
            .find(|&index| referenced_class_name(&entry, index, 0).ok() == Some(b"EmptyVirtual"))
            .unwrap();
        let name_and_type_index = entry
            .constant_pool
            .iter()
            .position(|constant| {
                matches!(constant, Constant::NameAndType { name_index, descriptor_index }
                if entry.utf8_bytes(*name_index) == Some(b"<init>")
                    && entry.utf8_bytes(*descriptor_index) == Some(b"()V"))
            })
            .unwrap() as u16;
        let [high, low] = (entry.constant_pool.len() as u16).to_be_bytes();
        entry.constant_pool.push(Constant::Methodref {
            class_index,
            name_and_type_index,
        });
        let constructor = [0x2a, 0xb6, high, low, 0x09, 0xad];
        replace_method_code(&mut entry, b"virtualCall", &constructor, 2, 1);
        let error = prepare_bundle_program(
            &[entry, owner, interface],
            &roots,
            &[],
            BundleMode::Singleton,
        )
        .unwrap_err();
        assert_eq!(
            error,
            PrepareError {
                pc: 1,
                kind: PrepareErrorKind::InvalidMethodReference
            }
        );
    }

    #[test]
    fn direct_math_constant_reads_are_exact_and_writes_are_rejected() {
        let bytes = include_bytes!("../tests/fixtures/compiled/MathProof.class");
        let class = crate::classfile::parse_class(bytes).unwrap();
        let owner = (1..class.constant_pool.len() as u16)
            .find(|&index| referenced_class_name(&class, index, 0).ok() == Some(math::CLASS_NAME))
            .unwrap();
        let roots = [(
            b"MathProof".as_slice(),
            b"answer".as_slice(),
            b"()I".as_slice(),
        )];
        for (name, bits) in [
            (b"E".as_slice(), 0x4005_bf0a_8b14_5769),
            (b"PI".as_slice(), 0x4009_21fb_5444_2d18),
        ] {
            let mut class = class.clone();
            let name_index = class.constant_pool.len() as u16;
            class.constant_pool.extend([
                Constant::Utf8(name),
                Constant::Utf8(b"D"),
                Constant::NameAndType {
                    name_index,
                    descriptor_index: name_index + 1,
                },
                Constant::Fieldref {
                    class_index: owner,
                    name_and_type_index: name_index + 2,
                },
            ]);
            let [high, low] = (name_index + 3).to_be_bytes();
            let code = [0xb2, high, low, 0x8e, 0xac];
            replace_method_code(&mut class, b"answer", &code, 2, 0);
            let program =
                prepare_bundle_program(&[class.clone()], &roots, &[], BundleMode::Singleton)
                    .unwrap();
            let mut vm = IntMachine::new(program);
            assert_eq!(vm.step(), Step::Advanced { next_pc: 3 });
            assert_eq!(vm.operand_stack(), &[Value::Double(bits)]);

            let write = [0x0e, 0xb3, high, low, 0x03, 0xac];
            replace_method_code(&mut class, b"answer", &write, 2, 0);
            assert_eq!(
                prepare_bundle_program(&[class], &roots, &[], BundleMode::Singleton)
                    .unwrap_err()
                    .kind,
                PrepareErrorKind::InvalidFieldReference
            );
        }
    }

    #[test]
    fn object_constructor_runs_as_a_frame_and_promotes_the_same_aliases() {
        let class = crate::classfile::parse_class(REFERENCE_IDENTITY).unwrap();
        let program = prepare_reference(&class).unwrap();
        let mut vm = IntMachine::new(program.clone());

        assert_eq!(vm.step(), Step::Advanced { next_pc: 3 }); // new Object
        let Value::UninitializedObject(id) = vm.operand_stack()[0] else {
            panic!("new must create an uninitialized VM-owned object")
        };
        assert_eq!(vm.object_count(), 1);
        assert!(!heap_object(&vm.objects, id).unwrap().construction_complete);
        assert_eq!(vm.throwable_message(id), None);

        assert_eq!(vm.step(), Step::Advanced { next_pc: 4 }); // dup
        assert_eq!(vm.operand_stack(), &[Value::UninitializedObject(id); 2]);
        assert_eq!(vm.step(), Step::Advanced { next_pc: 0 }); // invokespecial enters ctor frame
        assert_eq!(vm.frames.len(), 2);
        let constructor = &program.methods[vm.frames[1].method];
        assert_eq!(constructor.owner, ClassId::Object);
        assert!(constructor.constructor);
        assert_eq!(vm.frames[1].locals[0], Some(Value::UninitializedObject(id)));
        assert_eq!(vm.step(), Step::Advanced { next_pc: 7 }); // Object.<init> return
        assert_eq!(vm.frames.len(), 1);
        assert!(heap_object(&vm.objects, id).unwrap().construction_complete);
        assert_eq!(vm.throwable_message(id), None);
        assert_eq!(vm.operand_stack(), &[Value::Object(id)]);

        assert_eq!(vm.step(), Step::Advanced { next_pc: 8 }); // astore_0
        assert_eq!(vm.step(), Step::Advanced { next_pc: 9 }); // aload_0
        assert_eq!(vm.step(), Step::Advanced { next_pc: 0 }); // invokestatic enters echo
        let echo = &program.methods[vm.frames[1].method];
        assert_eq!(echo.owner, ClassId::User(0));
        assert_eq!(echo.parameters, [ValueType::Reference(ClassId::Object)]);
        assert_eq!(echo.return_type, ReturnType::Reference(ClassId::Object));
        assert_eq!(vm.frames[1].locals[0], Some(Value::Object(id)));
        assert_eq!(vm.step(), Step::Advanced { next_pc: 1 }); // aload_0
        assert_eq!(vm.operand_stack(), &[Value::Object(id)]);
        assert_eq!(vm.step(), Step::Advanced { next_pc: 12 }); // areturn to evaluate
        assert_eq!(vm.operand_stack(), &[Value::Object(id)]);
    }

    #[test]
    fn throwable_constructor_chain_separates_super_return_from_object_completion() {
        let class = crate::classfile::parse_class(THROWABLE_IDENTITY).unwrap();
        let program = prepare_reference(&class).unwrap();
        let mut vm = IntMachine::new(program.clone());

        assert_eq!(vm.step(), Step::Advanced { next_pc: 0 }); // makeThrowable enters
        let entry_method = vm.frames[0].method;
        let helper_method = vm.frames[1].method;
        assert_eq!(vm.frame_pc(0), Some(3)); // continuation after call
        assert_eq!(vm.frames[1].call_site_pc, Some(0)); // original invokestatic PC
        assert_eq!(vm.step(), Step::Advanced { next_pc: 3 }); // new Throwable
        let Value::UninitializedObject(id) = vm.operand_stack()[0] else {
            panic!("Throwable new must create a VM-owned uninitialized instance")
        };
        assert_eq!(
            heap_object(&vm.objects, id).unwrap().class,
            ClassId::Throwable
        );
        assert!(!heap_object(&vm.objects, id).unwrap().construction_complete);
        assert_eq!(vm.throwable_message(id), None);
        assert_eq!(vm.step(), Step::Advanced { next_pc: 4 }); // dup

        let expected_trace = [
            ThrowableTraceFrame {
                method_id: entry_method,
                pc: vm.frames[1].call_site_pc.unwrap(),
            },
            ThrowableTraceFrame {
                method_id: helper_method,
                pc: vm.pc(),
            },
        ];
        assert_eq!(expected_trace[0].pc, 0);
        assert_eq!(expected_trace[1].pc, 4);
        assert_eq!(
            vm.step(),
            Step::Advanced { next_pc: 0 } // Throwable.<init> enters
        );
        assert_eq!(vm.frames.len(), 3);
        let throwable_constructor = &program.methods[vm.frames[2].method];
        assert_eq!(throwable_constructor.owner, ClassId::Throwable);
        assert!(throwable_constructor.constructor);
        assert_eq!(vm.frames[2].locals[0], Some(Value::UninitializedObject(id)));
        assert_eq!(
            heap_object(&vm.objects, id)
                .unwrap()
                .throwable_trace
                .as_deref(),
            Some(expected_trace.as_slice())
        );
        assert_eq!(vm.throwable_trace(id), None); // hidden until full construction
        assert_eq!(vm.throwable_message(id), None); // likewise not observable yet

        assert_eq!(vm.step(), Step::Advanced { next_pc: 1 }); // Throwable aload_0
        assert_eq!(
            vm.frames[2].operand_stack(),
            &[Value::UninitializedObject(id)]
        );
        assert_eq!(vm.step(), Step::Advanced { next_pc: 0 }); // Object.<init> enters
        assert_eq!(vm.frames.len(), 4);
        let object_constructor = &program.methods[vm.frames[3].method];
        assert_eq!(object_constructor.owner, ClassId::Object);
        assert!(object_constructor.constructor);
        assert_eq!(vm.frames[3].locals[0], Some(Value::UninitializedObject(id)));

        assert_eq!(vm.step(), Step::Advanced { next_pc: 4 }); // Object super returns
        assert_eq!(vm.frames.len(), 3);
        assert_eq!(vm.frames[2].locals[0], Some(Value::Object(id)));
        assert_eq!(
            vm.frames[1].operand_stack(),
            &[Value::UninitializedObject(id)]
        );
        assert!(!heap_object(&vm.objects, id).unwrap().construction_complete);
        assert_eq!(vm.throwable_message(id), None);

        assert_eq!(vm.step(), Step::Advanced { next_pc: 7 }); // Throwable ctor returns
        assert_eq!(vm.frames.len(), 2);
        assert_eq!(vm.operand_stack(), &[Value::Object(id)]);
        assert!(heap_object(&vm.objects, id).unwrap().construction_complete);
        assert_eq!(vm.throwable_message(id), Some(Value::Null));
        let saved_trace = vm.throwable_trace(id).unwrap().to_vec();
        assert_eq!(saved_trace, expected_trace);

        assert_eq!(vm.step(), Step::Advanced { next_pc: 3 }); // helper areturn
        assert_eq!(vm.operand_stack(), &[Value::Object(id)]);
        assert_eq!(vm.run(256), Some(0));
        assert_eq!(vm.object_count(), 2);
        assert_eq!(vm.throwable_trace(id), Some(saved_trace.as_slice()));
        assert_eq!(vm.throwable_message(id), Some(Value::Null));
    }

    #[test]
    fn exception_handler_transfer_uses_instruction_entry_locals() {
        let mut environment = ClassEnvironment::one_user_class(b"example/Base");
        environment.users.push(ClassInfo {
            id: ClassId::User(1),
            name: b"example/Child".to_vec(),
            access_flags: 0x0001,
            superclass: Some(ClassId::User(0)),
            interfaces: Vec::new(),
            is_interface: false,
            is_abstract: false,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods: Vec::new(),
        });
        environment
            .by_name
            .insert(b"example/Child".to_vec(), ClassId::User(1));
        let method = MethodProgram {
            instructions: vec![
                Instruction {
                    pc: 0,
                    op: Op::LoadReference(0),
                },
                Instruction {
                    pc: 1,
                    op: Op::StoreReference(2),
                },
                Instruction {
                    pc: 2,
                    op: Op::LoadReference(1),
                },
                Instruction {
                    pc: 3,
                    op: Op::StoreReference(2),
                },
                Instruction {
                    pc: 4,
                    op: Op::Push(0),
                },
                Instruction {
                    pc: 5,
                    op: Op::ReturnInt,
                },
                Instruction {
                    pc: 6,
                    op: Op::StoreReference(3),
                },
                Instruction {
                    pc: 7,
                    op: Op::LoadReference(2),
                },
                Instruction { pc: 8, op: Op::Pop },
                Instruction {
                    pc: 9,
                    op: Op::Push(1),
                },
                Instruction {
                    pc: 10,
                    op: Op::ReturnInt,
                },
            ],
            code_len: 11,
            max_stack: 1,
            max_locals: 4,
            parameters: vec![
                ValueType::Reference(ClassId::User(1)),
                ValueType::Reference(ClassId::User(0)),
            ],
            return_type: ReturnType::Int,
            owner: ClassId::User(0),
            access_flags: 0x0009,
            is_static: true,
            constructor: false,
            name: Vec::new(),
            descriptor: Vec::new(),
            exception_handlers: vec![ExceptionHandlerProgram {
                start_pc: 3,
                end_pc: 4,
                handler_index: 6,
                catch_class: Some(ClassId::Throwable),
            }],
            native_hook: None,
            switches: Vec::new(),
        };
        // The protected store widens local 2 only on normal completion. The
        // handler sees the instruction-entry state, as in CLDC typechecker §3.2.5.
        let inferred = method
            .validate_at_positions_with_environment(&[], &[], &[6], &environment, &[])
            .unwrap();
        assert_eq!(
            inferred[0].locals[2],
            Some(VerificationValue::Reference(ClassId::User(1)))
        );
        assert_eq!(
            inferred[0].stack,
            [VerificationValue::Reference(ClassId::Throwable)]
        );
    }

    #[test]
    fn exception_dispatch_clears_the_entire_operand_stack() {
        let class = crate::classfile::parse_class(EXCEPTION_IDENTITY).unwrap();
        let mut program = prepare_reference(&class).unwrap();
        let throwable_constructor = program
            .methods
            .iter()
            .position(|method| method.owner == ClassId::Throwable && method.constructor)
            .expect("bootstrap Throwable constructor exists");
        program.methods[0] = MethodProgram {
            instructions: vec![
                Instruction {
                    pc: 0,
                    op: Op::AllocateObject(ClassId::Throwable),
                },
                Instruction {
                    pc: 1,
                    op: Op::Duplicate,
                },
                Instruction {
                    pc: 2,
                    op: Op::Call(throwable_constructor),
                },
                Instruction {
                    pc: 3,
                    op: Op::StoreReference(0),
                },
                Instruction {
                    pc: 4,
                    op: Op::Push(77),
                },
                Instruction {
                    pc: 5,
                    op: Op::LoadReference(0),
                },
                Instruction {
                    pc: 6,
                    op: Op::Throw,
                },
                Instruction {
                    pc: 7,
                    op: Op::StoreReference(1),
                },
                Instruction {
                    pc: 8,
                    op: Op::Push(0),
                },
                Instruction {
                    pc: 9,
                    op: Op::ReturnInt,
                },
            ],
            code_len: 10,
            max_stack: 2,
            max_locals: 2,
            parameters: Vec::new(),
            return_type: ReturnType::Int,
            owner: ClassId::User(0),
            access_flags: 0x0009,
            is_static: true,
            constructor: false,
            name: Vec::new(),
            descriptor: Vec::new(),
            exception_handlers: vec![ExceptionHandlerProgram {
                start_pc: 6,
                end_pc: 7,
                handler_index: 7,
                catch_class: Some(ClassId::Throwable),
            }],
            native_hook: None,
            switches: Vec::new(),
        };
        let methods = program.methods.clone();
        for method in &methods {
            method.validate(&methods, &program.fields).unwrap();
        }
        let mut vm = IntMachine::new(program);

        for _ in 0..30 {
            if vm.frame_pc(0) == Some(7) {
                break;
            }
            assert!(matches!(vm.step(), Step::Advanced { .. }));
        }
        assert_eq!(vm.frame_pc(0), Some(7));
        let Value::Object(id) = vm.frames()[0].locals()[0].unwrap() else {
            panic!("expected initialized Throwable in local 0")
        };
        assert_eq!(vm.operand_stack(), &[Value::Object(id)]);
        assert_eq!(vm.frames()[0].locals()[1], None);
        assert_eq!(vm.run(10), Some(0));
        assert_eq!(vm.frames().len(), 0);
    }

    #[test]
    fn reference_verification_rejects_int_use_early_identity_use_and_double_init() {
        let mut wrong_type = crate::classfile::parse_class(REFERENCE_IDENTITY).unwrap();
        let echo_index = wrong_type
            .methods
            .iter()
            .position(|method| wrong_type.utf8_bytes(method.name_index) == Some(b"echo".as_slice()))
            .unwrap();
        wrong_type.methods[echo_index]
            .code
            .as_mut()
            .unwrap()
            .instructions = &[0x1a, 0xac]; // iload_0; ireturn on a reference parameter
        assert_eq!(
            prepare_reference(&wrong_type).unwrap_err().kind,
            PrepareErrorKind::TypeMismatch
        );

        let mut early_use = crate::classfile::parse_class(REFERENCE_IDENTITY).unwrap();
        let object_class = class_index(&early_use, b"java/lang/Object");
        let bytes = [
            0xbb,
            (object_class >> 8) as u8,
            object_class as u8,
            0x59, // dup
            0xa5,
            0x00,
            0x05, // compare uninitialized aliases
            0x03,
            0xac,
            0x03,
            0xac,
        ];
        replace_evaluate_code(&mut early_use, &bytes, 2, 1);
        assert_eq!(
            prepare_reference(&early_use).unwrap_err(),
            error(4, PrepareErrorKind::TypeMismatch)
        );

        let mut double_init = crate::classfile::parse_class(REFERENCE_IDENTITY).unwrap();
        let object_class = class_index(&double_init, b"java/lang/Object");
        let constructor = object_constructor_index(&double_init);
        let bytes = [
            0xbb,
            (object_class >> 8) as u8,
            object_class as u8,
            0x59,
            0xb7,
            (constructor >> 8) as u8,
            constructor as u8,
            0xb7,
            (constructor >> 8) as u8,
            constructor as u8,
            0x03,
            0xac,
        ];
        replace_evaluate_code(&mut double_init, &bytes, 2, 1);
        assert_eq!(
            prepare_reference(&double_init).unwrap_err(),
            error(7, PrepareErrorKind::InvalidConstructor)
        );
    }

    #[test]
    fn reference_experiment_rejects_bootstrap_object_shadowing_and_wrong_superclass() {
        let class = crate::classfile::parse_class(REFERENCE_IDENTITY).unwrap();
        let object = class_index(&class, b"java/lang/Object");
        let entry = class_index(&class, b"ReferenceIdentity");

        let mut shadow = class.clone();
        shadow.this_class = object;
        assert_eq!(
            prepare_reference(&shadow).unwrap_err().kind,
            PrepareErrorKind::InvalidClassReference
        );

        for name in [
            b"[I".as_slice(),
            b"[B",
            b"java/lang/IndexOutOfBoundsException",
            b"java/lang/ArrayIndexOutOfBoundsException",
            b"java/lang/NegativeArraySizeException",
            b"java/lang/ArrayStoreException",
            b"java/lang/System",
            b"javax/microedition/lcdui/Image",
            b"javax/microedition/lcdui/Graphics",
            b"java/lang/IllegalArgumentException",
            b"java/lang/IllegalStateException",
            b"java/lang/ArithmeticException",
        ] {
            let mut shadow = class.clone();
            let Constant::Class { name_index } = shadow.constant_pool[entry as usize] else {
                unreachable!()
            };
            shadow.constant_pool[name_index as usize] = Constant::Utf8(name);
            assert_eq!(
                prepare_reference(&shadow).unwrap_err().kind,
                PrepareErrorKind::InvalidClassReference
            );
            assert_eq!(
                build_class_environment(&[shadow], false, false)
                    .unwrap_err()
                    .kind,
                PrepareErrorKind::InvalidClassReference
            );
        }
        let mut wrong_superclass = class;
        wrong_superclass.super_class = entry;
        assert_eq!(
            prepare_reference(&wrong_superclass).unwrap_err().kind,
            PrepareErrorKind::InvalidClassReference
        );

        let throwable_class = crate::classfile::parse_class(THROWABLE_IDENTITY).unwrap();
        let throwable = class_index(&throwable_class, b"java/lang/Throwable");
        let mut throwable_shadow = throwable_class.clone();
        throwable_shadow.this_class = throwable;
        assert_eq!(
            prepare_reference(&throwable_shadow).unwrap_err().kind,
            PrepareErrorKind::InvalidClassReference
        );
        let mut wrong_bootstrap_parent = throwable_class;
        wrong_bootstrap_parent.super_class = throwable;
        assert_eq!(
            prepare_reference(&wrong_bootstrap_parent).unwrap_err().kind,
            PrepareErrorKind::InvalidClassReference
        );
    }

    #[test]
    fn throwable_constructor_rejects_uninitialized_escape_and_wrong_owner() {
        let class = crate::classfile::parse_class(THROWABLE_IDENTITY).unwrap();
        assert!(matches!(
            IntProgram::prepare_reference_program(
                &class,
                b"makeThrowable",
                b"()Ljava/lang/Object;"
            )
            .unwrap_err()
            .kind,
            PrepareErrorKind::UnsupportedMethod(_)
        ));
        assert!(matches!(
            IntProgram::prepare_reference_program(
                &class,
                b"echo",
                b"(Ljava/lang/Object;)Ljava/lang/Object;"
            )
            .unwrap_err()
            .kind,
            PrepareErrorKind::UnsupportedMethod(_)
        ));
        let echo = method_reference_index(
            &class,
            b"ThrowableIdentity",
            b"echo",
            b"(Ljava/lang/Object;)Ljava/lang/Object;",
        );
        let mut escape = class.clone();
        let make_throwable = escape
            .methods
            .iter()
            .position(|method| {
                escape.utf8_bytes(method.name_index) == Some(b"makeThrowable".as_slice())
            })
            .unwrap();
        let mut escape_code = escape.methods[make_throwable]
            .code
            .as_ref()
            .unwrap()
            .instructions
            .to_vec();
        escape_code[4] = 0xb8; // invokestatic echo consumes an uninitialized receiver
        escape_code[5..7].copy_from_slice(&echo.to_be_bytes());
        replace_method_code(&mut escape, b"makeThrowable", &escape_code, 2, 0);
        assert_eq!(
            prepare_reference(&escape).unwrap_err(),
            error(4, PrepareErrorKind::TypeMismatch)
        );

        let object_init = object_constructor_index(&class);
        let mut wrong_owner = class.clone();
        let mut wrong_owner_code = wrong_owner.methods[make_throwable]
            .code
            .as_ref()
            .unwrap()
            .instructions
            .to_vec();
        wrong_owner_code[5..7].copy_from_slice(&object_init.to_be_bytes());
        replace_method_code(&mut wrong_owner, b"makeThrowable", &wrong_owner_code, 2, 0);
        assert_eq!(
            prepare_reference(&wrong_owner).unwrap_err(),
            error(4, PrepareErrorKind::InvalidConstructor)
        );
    }

    #[test]
    fn object_limit_failure_leaves_the_failing_new_transition_atomic() {
        let mut class = crate::classfile::parse_class(REFERENCE_IDENTITY).unwrap();
        let object_class = class_index(&class, b"java/lang/Object");
        let constructor = object_constructor_index(&class);
        let mut bytes = Vec::new();
        // Distinct live locals keep every successful allocation reachable at the cap.
        for local in 0..MAX_OBJECTS {
            bytes.extend_from_slice(&[
                0xbb,
                (object_class >> 8) as u8,
                object_class as u8,
                0x59,
                0xb7,
                (constructor >> 8) as u8,
                constructor as u8,
            ]);
            if local < 4 {
                bytes.push(0x4b + local as u8); // astore_0 .. astore_3
            } else {
                bytes.extend_from_slice(&[0x3a, local as u8]); // astore index
            }
        }
        let failing_new_pc = bytes.len();
        bytes.extend_from_slice(&[
            0xbb,
            (object_class >> 8) as u8,
            object_class as u8,
            0x59,
            0xb7,
            (constructor >> 8) as u8,
            constructor as u8,
            0x57,
            0x03,
            0xac,
        ]);
        replace_evaluate_code(&mut class, &bytes, 2, MAX_OBJECTS as u16);
        let program = prepare_reference(&class).unwrap();
        let mut vm = IntMachine::new(program);

        while vm.pc() != failing_new_pc {
            assert!(matches!(
                vm.step(),
                Step::Advanced { .. } | Step::GarbageCollected { .. }
            ));
        }
        assert_eq!(vm.object_count(), MAX_OBJECTS);
        assert_eq!(vm.next_object_id, MAX_OBJECTS as u64 + 1);
        assert_eq!(vm.pc(), failing_new_pc);
        assert_eq!(vm.operand_stack(), &[] as &[Value]);
        assert_eq!(
            &vm.locals()[..MAX_OBJECTS],
            &(0..MAX_OBJECTS)
                .map(|index| Some(Value::Object(ObjectId(index as u64 + 1))))
                .collect::<Vec<_>>(),
        );
        let before_pc = vm.pc();
        let before_stack = vm.operand_stack().to_vec();
        let before_locals = vm.locals().to_vec();
        let before_object_count = vm.object_count();
        let before_next_object_id = vm.next_object_id;

        assert_eq!(vm.step(), Step::Failed(ExecutionError::ObjectLimitExceeded));
        assert_eq!(vm.pc(), before_pc);
        assert_eq!(vm.operand_stack(), before_stack);
        assert_eq!(vm.locals(), before_locals);
        assert_eq!(vm.object_count(), before_object_count);
        assert_eq!(vm.next_object_id, before_next_object_id);
        assert_eq!(vm.failure(), Some(ExecutionError::ObjectLimitExceeded));
    }

    #[test]
    fn guest_object_limit_failure_leaves_the_failing_new_transition_atomic() {
        let mut entry_instructions = Vec::new();
        for local in 0..MAX_OBJECTS {
            for op in [
                Op::AllocateObject(ClassId::User(0)),
                Op::Duplicate,
                Op::Call(2),
                Op::StoreReference(local),
            ] {
                let pc = entry_instructions.len();
                entry_instructions.push(Instruction { pc, op });
            }
        }
        let failing_new_pc = entry_instructions.len();
        for op in [
            Op::AllocateObject(ClassId::User(0)),
            Op::Duplicate,
            Op::Call(2),
            Op::Pop,
            Op::Push(0),
            Op::ReturnInt,
        ] {
            let pc = entry_instructions.len();
            entry_instructions.push(Instruction { pc, op });
        }
        let methods = vec![
            MethodProgram {
                code_len: entry_instructions.len(),
                instructions: entry_instructions,
                max_stack: 2,
                max_locals: MAX_OBJECTS,
                parameters: Vec::new(),
                return_type: ReturnType::Int,
                owner: ClassId::User(0),
                access_flags: 0x0009,
                is_static: true,
                constructor: false,
                name: b"evaluate".to_vec(),
                descriptor: b"()I".to_vec(),
                exception_handlers: Vec::new(),
                native_hook: None,
                switches: Vec::new(),
            },
            MethodProgram {
                instructions: vec![Instruction {
                    pc: 0,
                    op: Op::ReturnVoid,
                }],
                code_len: 1,
                max_stack: 0,
                max_locals: 1,
                parameters: Vec::new(),
                return_type: ReturnType::Void,
                owner: ClassId::Object,
                access_flags: 0x0001,
                is_static: false,
                constructor: true,
                name: b"<init>".to_vec(),
                descriptor: b"()V".to_vec(),
                exception_handlers: Vec::new(),
                native_hook: None,
                switches: Vec::new(),
            },
            MethodProgram {
                instructions: vec![
                    Instruction {
                        pc: 0,
                        op: Op::LoadReference(0),
                    },
                    Instruction {
                        pc: 1,
                        op: Op::Call(1),
                    },
                    Instruction {
                        pc: 2,
                        op: Op::ReturnVoid,
                    },
                ],
                code_len: 3,
                max_stack: 1,
                max_locals: 1,
                parameters: Vec::new(),
                return_type: ReturnType::Void,
                owner: ClassId::User(0),
                access_flags: 0x0001,
                is_static: false,
                constructor: true,
                name: b"<init>".to_vec(),
                descriptor: b"()V".to_vec(),
                exception_handlers: Vec::new(),
                native_hook: None,
                switches: Vec::new(),
            },
        ];
        for method in &methods {
            method.validate(&methods, &[]).unwrap();
        }
        let mut vm = IntMachine::new(IntProgram {
            methods,
            entry: 0,
            entries: vec![0],
            fields: Vec::new(),
            call_sites: Vec::new(),
            class_environment: ClassEnvironment::test_environment(),
            string_literals: Vec::new(),
            checkpoint_identity: None,
        });

        while vm.frames().len() != 1 || vm.frame_pc(0) != Some(failing_new_pc) {
            assert!(matches!(
                vm.step(),
                Step::Advanced { .. } | Step::GarbageCollected { .. }
            ));
        }
        let frames_before = vm.frames().to_vec();
        let objects_before = vm.objects.clone();
        assert_eq!(
            &vm.frames()[0].locals()[..MAX_OBJECTS],
            &(0..MAX_OBJECTS)
                .map(|index| Some(Value::Object(ObjectId(index as u64 + 1))))
                .collect::<Vec<_>>(),
        );
        assert_eq!(vm.object_count(), MAX_OBJECTS);
        assert_eq!(vm.next_object_id, MAX_OBJECTS as u64 + 1);
        let next_object_id_before = vm.next_object_id;
        assert_eq!(vm.step(), Step::Failed(ExecutionError::ObjectLimitExceeded));
        assert_eq!(vm.frames(), frames_before);
        assert_eq!(vm.frame_pc(0), Some(failing_new_pc));
        assert_eq!(vm.objects, objects_before);
        assert_eq!(vm.object_count(), MAX_OBJECTS);
        assert_eq!(vm.next_object_id, next_object_id_before);
    }

    #[test]
    fn constructor_completion_uses_immutable_receiver_after_local_zero_changes() {
        let methods = vec![
            MethodProgram {
                instructions: vec![
                    Instruction {
                        pc: 0,
                        op: Op::AllocateObject(ClassId::User(0)),
                    },
                    Instruction {
                        pc: 1,
                        op: Op::Duplicate,
                    },
                    Instruction {
                        pc: 2,
                        op: Op::Call(2),
                    },
                    Instruction {
                        pc: 3,
                        op: Op::PutStatic(0),
                    },
                    Instruction {
                        pc: 4,
                        op: Op::AllocateObject(ClassId::User(0)),
                    },
                    Instruction {
                        pc: 5,
                        op: Op::Duplicate,
                    },
                    Instruction {
                        pc: 6,
                        op: Op::Call(2),
                    },
                    Instruction {
                        pc: 7,
                        op: Op::GetStatic(0),
                    },
                    Instruction {
                        pc: 8,
                        op: Op::ReferenceCompareBranch(Comparison::Equal, 11),
                    },
                    Instruction {
                        pc: 9,
                        op: Op::Push(0),
                    },
                    Instruction {
                        pc: 10,
                        op: Op::ReturnInt,
                    },
                    Instruction {
                        pc: 11,
                        op: Op::Push(1),
                    },
                    Instruction {
                        pc: 12,
                        op: Op::ReturnInt,
                    },
                ],
                code_len: 13,
                max_stack: 2,
                max_locals: 0,
                parameters: Vec::new(),
                return_type: ReturnType::Int,
                owner: ClassId::User(0),
                access_flags: 0x0009,
                is_static: true,
                constructor: false,
                name: b"evaluate".to_vec(),
                descriptor: b"()I".to_vec(),
                exception_handlers: Vec::new(),
                native_hook: None,
                switches: Vec::new(),
            },
            MethodProgram {
                instructions: vec![Instruction {
                    pc: 0,
                    op: Op::ReturnVoid,
                }],
                code_len: 1,
                max_stack: 0,
                max_locals: 1,
                parameters: Vec::new(),
                return_type: ReturnType::Void,
                owner: ClassId::Object,
                access_flags: 0x0001,
                is_static: false,
                constructor: true,
                name: b"<init>".to_vec(),
                descriptor: b"()V".to_vec(),
                exception_handlers: Vec::new(),
                native_hook: None,
                switches: Vec::new(),
            },
            MethodProgram {
                instructions: vec![
                    Instruction {
                        pc: 0,
                        op: Op::LoadReference(0),
                    },
                    Instruction {
                        pc: 1,
                        op: Op::Call(1),
                    },
                    Instruction {
                        pc: 2,
                        op: Op::GetStatic(0),
                    },
                    Instruction {
                        pc: 3,
                        op: Op::StoreReference(0),
                    },
                    Instruction {
                        pc: 4,
                        op: Op::ReturnVoid,
                    },
                ],
                code_len: 5,
                max_stack: 1,
                max_locals: 1,
                parameters: Vec::new(),
                return_type: ReturnType::Void,
                owner: ClassId::User(0),
                access_flags: 0x0001,
                is_static: false,
                constructor: true,
                name: b"<init>".to_vec(),
                descriptor: b"()V".to_vec(),
                exception_handlers: Vec::new(),
                native_hook: None,
                switches: Vec::new(),
            },
        ];
        let fields = vec![FieldProgram {
            owner: ClassId::User(0),
            name: b"other".to_vec(),
            descriptor: b"LGuestStateGraph;".to_vec(),
            value_type: ValueType::Reference(ClassId::User(0)),
            constant_value: None,
            access_flags: 0x0002,
            is_static: true,
            slot: 0,
        }];
        for method in &methods {
            method.validate(&methods, &fields).unwrap();
        }
        let program = IntProgram {
            methods,
            entry: 0,
            entries: vec![0],
            fields,
            call_sites: Vec::new(),
            class_environment: ClassEnvironment::test_environment(),
            string_literals: Vec::new(),
            checkpoint_identity: None,
        };
        let mut vm = IntMachine::new(program);

        assert_eq!(vm.run(64), Some(0));
        assert_eq!(vm.object_count(), 2);
        assert!(vm.objects.iter().all(|object| object.construction_complete));
        let Value::Object(first) = vm.static_field(b"other", b"LGuestStateGraph;").unwrap() else {
            panic!("static field retains the first completed object")
        };
        assert!(first.0 > 0 && heap_object(&vm.objects, first).is_some());
    }

    #[test]
    fn null_guest_field_receivers_dispatch_npe_without_field_mutation() {
        let method = MethodProgram {
            instructions: vec![
                Instruction {
                    pc: 0,
                    op: Op::PushNull,
                },
                Instruction {
                    pc: 1,
                    op: Op::GetField(0, ClassId::User(0)),
                },
                Instruction {
                    pc: 2,
                    op: Op::ReturnInt,
                },
            ],
            code_len: 3,
            max_stack: 1,
            max_locals: 0,
            parameters: Vec::new(),
            return_type: ReturnType::Int,
            owner: ClassId::User(0),
            access_flags: 0x0009,
            is_static: true,
            constructor: false,
            name: b"evaluate".to_vec(),
            descriptor: b"()I".to_vec(),
            exception_handlers: Vec::new(),
            native_hook: None,
            switches: Vec::new(),
        };
        let fields = vec![FieldProgram {
            owner: ClassId::User(0),
            name: b"payload".to_vec(),
            descriptor: b"I".to_vec(),
            value_type: ValueType::Int,
            constant_value: None,
            access_flags: 0x0002,
            is_static: false,
            slot: 0,
        }];
        method
            .validate(std::slice::from_ref(&method), &fields)
            .unwrap();
        let mut vm = IntMachine::new(IntProgram {
            methods: vec![method],
            entry: 0,
            entries: vec![0],
            fields,
            call_sites: Vec::new(),
            class_environment: ClassEnvironment::test_environment(),
            string_literals: Vec::new(),
            checkpoint_identity: None,
        });
        assert_eq!(vm.step(), Step::Advanced { next_pc: 1 });
        assert_eq!(vm.operand_stack(), &[Value::Null]);
        let statics_before = vm.static_fields.clone();

        assert!(matches!(vm.step(), Step::Uncaught(_)));
        assert_eq!(vm.frames(), &[]);
        assert_eq!(vm.static_fields, statics_before);
        let exception = vm.uncaught_exception().expect("guest NPE outcome");
        assert_eq!(
            vm.exception_class_name(exception),
            Some("java.lang.NullPointerException")
        );

        let put_method = MethodProgram {
            instructions: vec![
                Instruction {
                    pc: 0,
                    op: Op::PushNull,
                },
                Instruction {
                    pc: 1,
                    op: Op::Push(7),
                },
                Instruction {
                    pc: 2,
                    op: Op::PutField(0, ClassId::User(0)),
                },
                Instruction {
                    pc: 3,
                    op: Op::Push(0),
                },
                Instruction {
                    pc: 4,
                    op: Op::ReturnInt,
                },
            ],
            code_len: 5,
            max_stack: 2,
            max_locals: 0,
            parameters: Vec::new(),
            return_type: ReturnType::Int,
            owner: ClassId::User(0),
            access_flags: 0x0009,
            is_static: true,
            constructor: false,
            name: b"evaluate".to_vec(),
            descriptor: b"()I".to_vec(),
            exception_handlers: Vec::new(),
            native_hook: None,
            switches: Vec::new(),
        };
        put_method
            .validate(std::slice::from_ref(&put_method), &vm.program.fields)
            .unwrap();
        let mut put_vm = IntMachine::new(IntProgram {
            methods: vec![put_method],
            entry: 0,
            entries: vec![0],
            fields: vm.program.fields.clone(),
            call_sites: Vec::new(),
            class_environment: ClassEnvironment::test_environment(),
            string_literals: Vec::new(),
            checkpoint_identity: None,
        });
        assert_eq!(put_vm.step(), Step::Advanced { next_pc: 1 });
        assert_eq!(put_vm.step(), Step::Advanced { next_pc: 2 });
        assert_eq!(put_vm.operand_stack(), &[Value::Null, Value::Int(7)]);
        assert!(matches!(put_vm.step(), Step::Uncaught(_)));
        assert_eq!(put_vm.frames(), &[]);
        assert_eq!(
            put_vm.objects.len(),
            1,
            "only the implicit NPE is allocated"
        );
        assert_eq!(put_vm.objects[0].class, ClassId::NullPointerException);
        assert!(put_vm.objects[0].instance_fields().unwrap().is_empty());
        let exception = put_vm.uncaught_exception().expect("guest NPE outcome");
        assert_eq!(
            put_vm.exception_class_name(exception),
            Some("java.lang.NullPointerException")
        );
    }
    #[test]
    fn guest_constructor_and_field_admission_reject_unsupported_shapes() {
        let mut no_super = crate::classfile::parse_class(GUEST_STATE_GRAPH).unwrap();
        replace_method_code(&mut no_super, b"<init>", b"\xb1", 0, 1);
        assert_eq!(
            prepare_reference(&no_super).unwrap_err(),
            error(0, PrepareErrorKind::InvalidConstructor)
        );

        let mut direct_throw = crate::classfile::parse_class(GUEST_STATE_GRAPH).unwrap();
        replace_method_code(&mut direct_throw, b"<init>", b"\x2a\xbf", 1, 1);
        assert_eq!(
            prepare_reference(&direct_throw).unwrap_err(),
            error(
                1,
                PrepareErrorKind::UnsupportedMethod(
                    "direct athrow in guest constructor unsupported"
                )
            )
        );

        let mut abstract_guest = crate::classfile::parse_class(GUEST_STATE_GRAPH).unwrap();
        abstract_guest.access_flags = (abstract_guest.access_flags & !0x0010) | 0x0400;
        assert_eq!(
            prepare_reference(&abstract_guest).unwrap_err(),
            error(
                0,
                PrepareErrorKind::UnsupportedMethod("abstract guest allocation unsupported")
            )
        );

        let mut too_many_fields = crate::classfile::parse_class(GUEST_STATE_GRAPH).unwrap();
        let template = too_many_fields.fields[0].clone();
        while too_many_fields.fields.len() <= MAX_FIELDS {
            too_many_fields.fields.push(template.clone());
        }
        assert_eq!(
            prepare_reference(&too_many_fields).unwrap_err().kind,
            PrepareErrorKind::UnsupportedMethod("field count limit")
        );

        let before_super = MethodProgram {
            instructions: vec![
                Instruction {
                    pc: 0,
                    op: Op::LoadReference(0),
                },
                Instruction {
                    pc: 1,
                    op: Op::GetField(0, ClassId::User(0)),
                },
                Instruction {
                    pc: 2,
                    op: Op::NullBranch(true, 4),
                },
                Instruction {
                    pc: 3,
                    op: Op::ReturnVoid,
                },
                Instruction {
                    pc: 4,
                    op: Op::ReturnVoid,
                },
            ],
            code_len: 5,
            max_stack: 1,
            max_locals: 1,
            parameters: Vec::new(),
            return_type: ReturnType::Void,
            owner: ClassId::User(0),
            access_flags: 0x0001,
            is_static: false,
            constructor: true,
            name: b"<init>".to_vec(),
            descriptor: b"()V".to_vec(),
            exception_handlers: Vec::new(),
            native_hook: None,
            switches: Vec::new(),
        };
        let instance_field = [FieldProgram {
            owner: ClassId::User(0),
            name: b"payload".to_vec(),
            descriptor: b"I".to_vec(),
            value_type: ValueType::Int,
            constant_value: None,
            access_flags: 0x0002,
            is_static: false,
            slot: 0,
        }];
        assert_eq!(
            before_super
                .validate(std::slice::from_ref(&before_super), &instance_field)
                .unwrap_err(),
            error(1, PrepareErrorKind::TypeMismatch)
        );

        let skipped_super = MethodProgram {
            instructions: vec![
                Instruction {
                    pc: 0,
                    op: Op::GetStatic(0),
                },
                Instruction {
                    pc: 1,
                    op: Op::StoreReference(0),
                },
                Instruction {
                    pc: 2,
                    op: Op::ReturnVoid,
                },
            ],
            code_len: 3,
            max_stack: 1,
            max_locals: 1,
            parameters: Vec::new(),
            return_type: ReturnType::Void,
            owner: ClassId::User(0),
            access_flags: 0x0001,
            is_static: false,
            constructor: true,
            name: b"<init>".to_vec(),
            descriptor: b"()V".to_vec(),
            exception_handlers: Vec::new(),
            native_hook: None,
            switches: Vec::new(),
        };
        let static_reference_field = [FieldProgram {
            owner: ClassId::User(0),
            name: b"root".to_vec(),
            descriptor: b"LGuestStateGraph;".to_vec(),
            value_type: ValueType::Reference(ClassId::User(0)),
            constant_value: None,
            access_flags: 0x0002,
            is_static: true,
            slot: 0,
        }];
        assert_eq!(
            skipped_super
                .validate(
                    std::slice::from_ref(&skipped_super),
                    &static_reference_field
                )
                .unwrap_err(),
            error(2, PrepareErrorKind::InvalidConstructor)
        );
    }

    #[test]
    fn uncaught_helper_exception_unwinds_the_constructor_and_its_caller() {
        let methods = vec![
            MethodProgram {
                instructions: vec![
                    Instruction {
                        pc: 0,
                        op: Op::AllocateObject(ClassId::User(0)),
                    },
                    Instruction {
                        pc: 1,
                        op: Op::Duplicate,
                    },
                    Instruction {
                        pc: 2,
                        op: Op::Call(2),
                    },
                    Instruction {
                        pc: 3,
                        op: Op::StoreReference(0),
                    },
                    Instruction {
                        pc: 4,
                        op: Op::Push(0),
                    },
                    Instruction {
                        pc: 5,
                        op: Op::ReturnInt,
                    },
                ],
                code_len: 6,
                max_stack: 2,
                max_locals: 1,
                parameters: Vec::new(),
                return_type: ReturnType::Int,
                owner: ClassId::User(0),
                access_flags: 0x0009,
                is_static: true,
                constructor: false,
                name: b"evaluate".to_vec(),
                descriptor: b"()I".to_vec(),
                exception_handlers: Vec::new(),
                native_hook: None,
                switches: Vec::new(),
            },
            MethodProgram {
                instructions: vec![Instruction {
                    pc: 0,
                    op: Op::ReturnVoid,
                }],
                code_len: 1,
                max_stack: 0,
                max_locals: 1,
                parameters: Vec::new(),
                return_type: ReturnType::Void,
                owner: ClassId::Object,
                access_flags: 0x0001,
                is_static: false,
                constructor: true,
                name: b"<init>".to_vec(),
                descriptor: b"()V".to_vec(),
                exception_handlers: Vec::new(),
                native_hook: None,
                switches: Vec::new(),
            },
            MethodProgram {
                instructions: vec![
                    Instruction {
                        pc: 0,
                        op: Op::LoadReference(0),
                    },
                    Instruction {
                        pc: 1,
                        op: Op::Call(1),
                    },
                    Instruction {
                        pc: 2,
                        op: Op::Call(3),
                    },
                    Instruction {
                        pc: 3,
                        op: Op::ReturnVoid,
                    },
                ],
                code_len: 4,
                max_stack: 1,
                max_locals: 1,
                parameters: Vec::new(),
                return_type: ReturnType::Void,
                owner: ClassId::User(0),
                access_flags: 0x0001,
                is_static: false,
                constructor: true,
                name: b"<init>".to_vec(),
                descriptor: b"()V".to_vec(),
                exception_handlers: Vec::new(),
                native_hook: None,
                switches: Vec::new(),
            },
            MethodProgram {
                instructions: vec![
                    Instruction {
                        pc: 0,
                        op: Op::AllocateObject(ClassId::Throwable),
                    },
                    Instruction {
                        pc: 1,
                        op: Op::Duplicate,
                    },
                    Instruction {
                        pc: 2,
                        op: Op::Call(4),
                    },
                    Instruction {
                        pc: 3,
                        op: Op::Throw,
                    },
                ],
                code_len: 4,
                max_stack: 2,
                max_locals: 0,
                parameters: Vec::new(),
                return_type: ReturnType::Void,
                owner: ClassId::User(0),
                access_flags: 0x0009,
                is_static: true,
                constructor: false,
                name: b"raise".to_vec(),
                descriptor: b"()V".to_vec(),
                exception_handlers: Vec::new(),
                native_hook: None,
                switches: Vec::new(),
            },
            MethodProgram {
                instructions: vec![
                    Instruction {
                        pc: 0,
                        op: Op::LoadReference(0),
                    },
                    Instruction {
                        pc: 1,
                        op: Op::Call(1),
                    },
                    Instruction {
                        pc: 2,
                        op: Op::ReturnVoid,
                    },
                ],
                code_len: 3,
                max_stack: 1,
                max_locals: 1,
                parameters: Vec::new(),
                return_type: ReturnType::Void,
                owner: ClassId::Throwable,
                access_flags: 0x0001,
                is_static: false,
                constructor: true,
                name: b"<init>".to_vec(),
                descriptor: b"()V".to_vec(),
                exception_handlers: Vec::new(),
                native_hook: None,
                switches: Vec::new(),
            },
        ];
        for method in &methods {
            method.validate(&methods, &[]).unwrap();
        }
        let mut vm = IntMachine::new(IntProgram {
            methods,
            entry: 0,
            entries: vec![0],
            fields: Vec::new(),
            call_sites: Vec::new(),
            class_environment: ClassEnvironment::test_environment(),
            string_literals: Vec::new(),
            checkpoint_identity: None,
        });

        for _ in 0..64 {
            if vm.frames.last().is_some_and(|frame| frame.method == 3) && vm.pc() == 3 {
                break;
            }
            assert!(matches!(vm.step(), Step::Advanced { .. }));
        }
        assert_eq!(vm.frames.last().unwrap().method, 3);
        assert_eq!(vm.pc(), 3);
        assert_eq!(
            vm.frames[0].stack,
            [Value::UninitializedObject(ObjectId(1))]
        );
        assert!(!vm.objects[0].construction_complete);
        assert!(vm.objects[1].construction_complete);
        assert_eq!(vm.step(), Step::Uncaught(ObjectId(2)));
        assert!(vm.frames.is_empty());
        assert_eq!(vm.object_count(), 2);
        let thrown = vm.uncaught_exception().expect("helper's Throwable escapes");
        assert!(
            heap_object(&vm.objects, thrown)
                .unwrap()
                .construction_complete
        );
    }

    #[test]
    fn integer_zero_branch_forms_are_enabled_only_for_reference_programs() {
        let bytes = [0x03, 0x99, 0x00, 0x05, 0x04, 0xac, 0x03, 0xac];
        let code = Code {
            max_stack: 1,
            max_locals: 0,
            instructions: &bytes,
            exceptions: Vec::new(),
            attributes: Vec::new(),
        };
        let legacy = MethodProgram::decode_typed(
            &code,
            Vec::new(),
            ReturnType::Int,
            ClassId::User(0),
            false,
            false,
            false,
        )
        .unwrap_err();
        assert_eq!(legacy, error(1, PrepareErrorKind::UnsupportedOpcode(0x99)));

        let method = MethodProgram::decode_typed(
            &code,
            Vec::new(),
            ReturnType::Int,
            ClassId::User(0),
            false,
            true,
            true,
        )
        .unwrap();
        method.validate(std::slice::from_ref(&method), &[]).unwrap();
        assert_eq!(
            IntMachine::new(IntProgram {
                methods: vec![method],
                entry: 0,
                entries: vec![0],
                fields: Vec::new(),
                call_sites: Vec::new(),
                class_environment: ClassEnvironment::test_environment(),
                string_literals: Vec::new(),
                checkpoint_identity: None,
            })
            .run(10),
            Some(0)
        );

        let invalid_target = [0x03, 0x99, 0x00, 0x01, 0x04, 0xac];
        let bad_code = Code {
            max_stack: 1,
            max_locals: 0,
            instructions: &invalid_target,
            exceptions: Vec::new(),
            attributes: Vec::new(),
        };
        assert_eq!(
            MethodProgram::decode_typed(
                &bad_code,
                Vec::new(),
                ReturnType::Int,
                ClassId::User(0),
                false,
                true,
                true,
            )
            .unwrap_err(),
            error(1, PrepareErrorKind::InvalidBranchTarget)
        );
        for opcode in 0x99..=0x9e {
            let bytes = [0x03, opcode, 0x00, 0x03, 0x04, 0xac];
            let branch_code = Code {
                max_stack: 1,
                max_locals: 0,
                instructions: &bytes,
                exceptions: Vec::new(),
                attributes: Vec::new(),
            };
            let method = MethodProgram::decode_typed(
                &branch_code,
                Vec::new(),
                ReturnType::Int,
                ClassId::User(0),
                false,
                true,
                true,
            )
            .unwrap();
            method.validate(std::slice::from_ref(&method), &[]).unwrap();
            assert_eq!(
                MethodProgram::decode(&branch_code, 0, false).unwrap_err(),
                error(1, PrepareErrorKind::UnsupportedOpcode(opcode))
            );
        }

        let signed_less = [
            0x10, 0xff, 0x9b, 0x00, 0x07, 0x04, 0xa7, 0x00, 0x04, 0x03, 0xac,
        ];
        let code = Code {
            max_stack: 1,
            max_locals: 0,
            instructions: &signed_less,
            exceptions: Vec::new(),
            attributes: Vec::new(),
        };
        let method = MethodProgram::decode_typed(
            &code,
            Vec::new(),
            ReturnType::Int,
            ClassId::User(0),
            false,
            false,
            true,
        )
        .unwrap();
        method.validate(std::slice::from_ref(&method), &[]).unwrap();
        assert_eq!(
            IntMachine::new(IntProgram {
                methods: vec![method],
                entry: 0,
                entries: vec![0],
                fields: Vec::new(),
                call_sites: Vec::new(),
                class_environment: ClassEnvironment::test_environment(),
                string_literals: Vec::new(),
                checkpoint_identity: None,
            })
            .run(10),
            Some(0)
        );
    }

    #[test]
    fn public_resolution_cannot_admit_a_protected_dispatch_target() {
        let jar = PackageArchive::open(include_bytes!("../tests/fixtures/protected-callbacks.jar"))
            .unwrap();
        let base_bytes = jar.read("ProtectedCallbackBase.class").unwrap().unwrap();
        let child_bytes = jar.read("ProtectedCallbackProof.class").unwrap().unwrap();
        let mut base = crate::classfile::parse_class(&base_bytes).unwrap();
        let mut child = crate::classfile::parse_class(&child_bytes).unwrap();
        let declaration = base
            .methods
            .iter()
            .position(|method| base.utf8_bytes(method.name_index) == Some(b"enter"))
            .unwrap();
        base.methods[declaration].access_flags = 0x0401;
        let reference = child
            .constant_pool
            .iter()
            .position(|constant| {
                let Constant::Methodref {
                    name_and_type_index,
                    ..
                } = constant
                else {
                    return false;
                };
                let Constant::NameAndType { name_index, .. } =
                    child.constant_pool[usize::from(*name_and_type_index)]
                else {
                    return false;
                };
                child.utf8_bytes(name_index) == Some(b"enter")
            })
            .unwrap();
        let superclass = child.super_class;
        let Constant::Methodref { class_index, .. } = &mut child.constant_pool[reference] else {
            unreachable!()
        };
        // Resolve the call through a public abstract base declaration, then
        // select the concrete child's protected implementation.
        *class_index = superclass;
        assert_eq!(
            prepare_bundle_program(
                &[base, child],
                &[(b"ProtectedCallbackProof", b"callProtected", b"()I")],
                &[],
                BundleMode::Singleton,
            )
            .unwrap_err()
            .kind,
            PrepareErrorKind::UnsupportedMethod("protected guest invocation unsupported")
        );
    }

    #[test]
    fn checkpoint_reuses_current_verifier_facts_without_argument_history() {
        let program =
            IntProgram::prepare_reference_program_from_bytes(CHECKPOINT_STATE, b"evaluate", b"()I")
                .unwrap();
        let caller = &program.methods[program.entry];
        let call_position = caller
            .instructions
            .iter()
            .position(|instruction| instruction.pc == 30)
            .unwrap();
        let continuation_position = caller
            .instructions
            .iter()
            .position(|instruction| instruction.pc == 33)
            .unwrap();
        let shapes = caller
            .validate_at_positions(
                &program.methods,
                &program.fields,
                &[call_position, continuation_position],
            )
            .unwrap();
        assert_eq!(
            shapes[0].stack,
            [VerificationValue::Int, VerificationValue::Int]
        );
        assert_eq!(shapes[0].locals[1], None);
        assert_eq!(
            shapes[1].stack,
            [VerificationValue::Int, VerificationValue::Int]
        );

        let mut machine = IntMachine::new(program);
        for _ in 0..100 {
            if machine.frames().len() == 2
                && machine.frame_method_signature(1)
                    == Some((b"helper".as_slice(), b"(I)I".as_slice()))
                && machine.frame_pc(1) == Some(2)
            {
                break;
            }
            assert!(matches!(machine.step(), Step::Advanced { .. }));
        }
        assert_eq!(machine.frame_pc(0), Some(33));
        assert_eq!(machine.frames()[0].operand_stack(), &[Value::Int(5)]);
        assert_eq!(machine.frames()[0].locals()[1], Some(Value::Int(99)));
        assert_eq!(machine.frames()[1].locals(), &[Some(Value::Int(3))]);
        machine
            .checkpoint()
            .expect("stale local and changed callee argument are valid");
    }

    #[test]
    fn native_echo_suspends_at_call_and_preserves_the_stack_prefix() {
        let mut machine = IntMachine::new(prepare_host_request(b"evaluate"));
        assert_eq!(machine.run(100), None);
        assert_eq!(machine.frame_pc(0), Some(3));
        let before = host_state_snapshot(&machine);
        assert_eq!(
            machine.step(),
            Step::HostPrecondition(HostPreconditionFailure::ActivationRequired)
        );
        assert_eq!(host_state_snapshot(&machine), before);

        let mut provider = test_provider(1, 2);
        assert_eq!(machine.bind_host(&mut provider), Ok(None));
        let Step::HostRequested(request) = machine.step() else {
            panic!("native invocation must suspend and return one request")
        };
        assert_eq!(request.operation, HostOperation::Echo);
        assert_eq!(request.argument, 7);
        assert_eq!(machine.frame_pc(0), Some(6));
        assert_eq!(machine.operand_stack(), &[Value::Int(5)]);
        assert_eq!(machine.step(), Step::AwaitingHost);
        assert_eq!(machine.run(100), None);
        assert_eq!(machine.pending_host_request(), Some(request));
        let before_mismatch = host_state_snapshot(&machine);
        assert_eq!(
            machine.complete_host_request(request.token, 8),
            Err(HostEventError::MismatchedEchoResult)
        );
        assert_eq!(host_state_snapshot(&machine), before_mismatch);
        machine
            .complete_host_request(request.token, 7)
            .expect("matching echo result resumes the saved call");
        assert_eq!(machine.frame_pc(0), Some(6));
        assert_eq!(machine.operand_stack(), &[Value::Int(5), Value::Int(7)]);
        assert_eq!(machine.run(10), Some(12));
    }

    #[test]
    fn native_hook_admission_distinguishes_invalid_and_unsupported_flags() {
        let original = crate::classfile::parse_class(HOST_REQUEST).unwrap();
        let hook_index = original
            .methods
            .iter()
            .position(|method| original.utf8_bytes(method.name_index) == Some(b"hostEcho"))
            .unwrap();

        let mut ignored_reserved = original.clone();
        ignored_reserved.methods[hook_index].access_flags |= 0x0040;
        assert!(
            IntProgram::prepare_reference_program(&ignored_reserved, b"evaluate", b"()I").is_ok()
        );

        for extra_flag in [0x0001, 0x0010, 0x0020, 0x0800] {
            let mut unsupported = original.clone();
            unsupported.methods[hook_index].access_flags |= extra_flag;
            assert!(matches!(
                IntProgram::prepare_reference_program(&unsupported, b"evaluate", b"()I"),
                Err(PrepareError {
                    kind: PrepareErrorKind::UnsupportedNativeMethod(
                        "flags outside host-hook subset"
                    ),
                    ..
                })
            ));
        }

        let mut conflicting_visibility = original.clone();
        conflicting_visibility.methods[hook_index].access_flags |= 0x0003;
        assert_eq!(
            IntProgram::prepare_reference_program(&conflicting_visibility, b"evaluate", b"()I")
                .unwrap_err()
                .kind,
            PrepareErrorKind::InvalidMethodAccessFlags
        );

        let mut abstract_native = original.clone();
        abstract_native.methods[hook_index].access_flags |= 0x0400;
        assert_eq!(
            IntProgram::prepare_reference_program(&abstract_native, b"evaluate", b"()I")
                .unwrap_err()
                .kind,
            PrepareErrorKind::InvalidMethodAccessFlags
        );

        let mut native_with_code = original;
        native_with_code.methods[hook_index].code = Some(Code {
            max_stack: 0,
            max_locals: 1,
            instructions: &[],
            exceptions: Vec::new(),
            attributes: Vec::new(),
        });
        assert_eq!(
            IntProgram::prepare_reference_program(&native_with_code, b"evaluate", b"()I")
                .unwrap_err()
                .kind,
            PrepareErrorKind::InvalidNativeMethod
        );

        let ordinary_code = [0x10, 9, 0xac];
        let mut ordinary_named_hook = crate::classfile::parse_class(HOST_REQUEST).unwrap();
        let ordinary_hook_index = ordinary_named_hook
            .methods
            .iter()
            .position(|method| {
                ordinary_named_hook.utf8_bytes(method.name_index) == Some(b"hostEcho")
            })
            .unwrap();
        ordinary_named_hook.methods[ordinary_hook_index].access_flags &= !0x0100;
        ordinary_named_hook.methods[ordinary_hook_index].code = Some(Code {
            max_stack: 1,
            max_locals: 1,
            instructions: &ordinary_code,
            exceptions: Vec::new(),
            attributes: Vec::new(),
        });
        let ordinary_program =
            IntProgram::prepare_reference_program(&ordinary_named_hook, b"evaluate", b"()I")
                .unwrap();
        assert_eq!(IntMachine::new(ordinary_program).run(20), Some(14));
    }

    #[test]
    fn callback_owner_activation_and_sequence_are_checked_independently() {
        let mut machine = IntMachine::new(prepare_host_request(b"twice"));
        let mut provider = test_provider(11, 12);
        machine.bind_host(&mut provider).unwrap();
        assert_eq!(machine.run(100), None);
        let first = machine.pending_host_request().unwrap();
        assert_eq!(first.token.sequence(), 1);
        machine.complete_host_request(first.token, 7).unwrap();
        assert_eq!(machine.run(100), None);
        let second = machine.pending_host_request().unwrap();
        assert_eq!(second.token.owner(), first.token.owner());
        assert_eq!(second.token.activation(), first.token.activation());
        assert_eq!(second.token.sequence(), 2);

        let before = host_state_snapshot(&machine);
        let wrong_owner = HostToken {
            owner: HostIdentity::new([99; 16]),
            activation: second.token.activation,
            sequence: second.token.sequence,
        };
        let wrong_activation = HostToken {
            owner: second.token.owner,
            activation: HostIdentity::new([98; 16]),
            sequence: second.token.sequence,
        };
        assert_eq!(
            machine.complete_host_request(wrong_owner, 7),
            Err(HostEventError::StaleToken)
        );
        assert_eq!(
            machine.complete_host_request(wrong_activation, 7),
            Err(HostEventError::StaleToken)
        );
        assert_eq!(
            machine.complete_host_request(first.token, 7),
            Err(HostEventError::StaleToken),
            "sequence 1 cannot satisfy sequence 2"
        );
        assert_eq!(host_state_snapshot(&machine), before);
        machine.complete_host_request(second.token, 7).unwrap();
        assert_eq!(machine.run(10), Some(14));
        assert_eq!(
            machine.complete_host_request(second.token, 7),
            Err(HostEventError::NoPendingRequest)
        );
    }

    #[test]
    fn detached_fork_drops_callback_authority_and_rebind_reissues_only_pure_calls() {
        let mut original = IntMachine::new(prepare_host_request(b"evaluate"));
        let mut original_provider = test_provider(21, 22);
        original.bind_host(&mut original_provider).unwrap();
        assert_eq!(original.run(100), None);
        let original_request = original.pending_host_request().unwrap();

        let mut detached = original.fork_detached();
        assert_ne!(
            detached, original,
            "active authority participates in equality"
        );
        assert_eq!(detached.pending_host_request(), None);
        assert_eq!(
            detached.complete_host_request(original_request.token, 7),
            Err(HostEventError::NoCallbackAuthority)
        );
        let mut detached_provider = test_provider(23, 24);
        let rebound = detached
            .bind_host(&mut detached_provider)
            .unwrap()
            .expect("pure pending call is reissued on binding");
        assert_ne!(rebound.token, original_request.token);
        assert_eq!(original.pending_host_request(), Some(original_request));

        original
            .complete_host_request(original_request.token, 7)
            .unwrap();
        detached.complete_host_request(rebound.token, 7).unwrap();
        assert_eq!(original.run(10), Some(12));
        assert_eq!(detached.run(10), Some(12));

        let mut unsupported = IntMachine::new(prepare_host_request(b"evaluateUnsupported"));
        let mut unsupported_provider = test_provider(31, 32);
        unsupported.bind_host(&mut unsupported_provider).unwrap();
        assert_eq!(unsupported.run(100), None);
        let mut detached_unsupported = unsupported.fork_detached();
        let mut forbidden_provider = test_provider(33, 34);
        assert_eq!(
            detached_unsupported.bind_host(&mut forbidden_provider),
            Err(HostBindingError::UnsupportedPendingResource)
        );
        assert_eq!(detached_unsupported.pending_host_request(), None);
        assert_eq!(
            unsupported.checkpoint(),
            Err(CheckpointError::UnsupportedWhileActive)
        );
    }

    #[test]
    fn retired_host_binding_rejects_late_callbacks_without_mutation() {
        let mut machine = IntMachine::new(prepare_host_request(b"evaluate"));
        let mut provider = test_provider(25, 26);
        machine.bind_host(&mut provider).unwrap();
        assert_eq!(machine.run(100), None);
        let request = machine.pending_host_request().unwrap();

        machine.retire_host().unwrap();
        assert_eq!(machine.pending_host_request(), None);
        let mut fork = machine.fork_detached();
        assert_eq!(fork, machine, "forking a retired machine preserves closure");
        assert_eq!(
            fork.bind_host(&mut provider),
            Err(HostBindingError::Retired)
        );
        let before = host_state_snapshot(&machine);
        assert_eq!(
            machine.complete_host_request(request.token, 7),
            Err(HostEventError::NoCallbackAuthority)
        );
        assert_eq!(host_state_snapshot(&machine), before);
        assert_eq!(
            machine.bind_host(&mut provider),
            Err(HostBindingError::Retired)
        );
        assert_eq!(host_state_snapshot(&machine), before);
    }

    #[test]
    fn exhausted_sequence_and_missing_binding_are_nonterminal_stops() {
        let mut missing = IntMachine::new(prepare_host_request(b"evaluate"));
        assert_eq!(missing.run(100), None);
        let pc = missing.frame_pc(0);
        assert_eq!(
            missing.step(),
            Step::HostPrecondition(HostPreconditionFailure::ActivationRequired)
        );
        assert_eq!(missing.frame_pc(0), pc);
        assert_eq!(missing.outcome, MachineOutcome::Running);

        let mut exhausted = IntMachine::new(prepare_host_request(b"evaluate"));
        let mut provider = test_provider(41, 42);
        exhausted.bind_host(&mut provider).unwrap();
        while exhausted.frame_pc(0) != Some(3) {
            assert!(matches!(exhausted.step(), Step::Advanced { .. }));
        }
        exhausted.next_request_sequence = u64::MAX;
        let before = host_state_snapshot(&exhausted);
        assert_eq!(
            exhausted.step(),
            Step::HostPrecondition(HostPreconditionFailure::RequestSequenceExhausted)
        );
        assert_eq!(exhausted.run(100), None);
        assert_eq!(host_state_snapshot(&exhausted), before);
        assert_eq!(exhausted.outcome, MachineOutcome::Running);
    }

    #[test]
    fn pending_echo_checkpoint_reissues_under_a_fresh_identity() {
        let mut source = IntMachine::new(prepare_host_request(b"evaluate"));
        let mut source_provider = test_provider(51, 52);
        source.bind_host(&mut source_provider).unwrap();
        assert_eq!(source.run(100), None);
        let source_request = source.pending_host_request().unwrap();
        let image = source
            .checkpoint()
            .expect("pure pending request is eligible");

        let mut target = IntMachine::new(prepare_host_request(b"evaluate"));
        let before = host_state_snapshot(&target);
        assert_eq!(
            target.restore_checkpoint(&image),
            Err(CheckpointError::IdentityReservationRequired)
        );
        assert_eq!(host_state_snapshot(&target), before);
        let mut target_provider = test_provider(53, 54);
        let restored_request = target
            .restore_checkpoint_with_provider(&image, &mut target_provider)
            .unwrap()
            .expect("restore reissues host request");
        assert_eq!(restored_request.operation, HostOperation::Echo);
        assert_eq!(restored_request.argument, 7);
        assert_eq!(
            restored_request.token.sequence(),
            source_request.token.sequence()
        );
        assert_ne!(restored_request.token, source_request.token);
        assert_eq!(target.frame_pc(0), Some(6));
        assert_eq!(target.operand_stack(), &[Value::Int(5)]);
        target
            .complete_host_request(restored_request.token, 7)
            .unwrap();
        assert_eq!(target.run(10), Some(12));
    }

    #[test]
    fn pending_echo_checkpoint_preserves_long_caller_prefix() {
        let mut source = IntMachine::new(prepare_host_request(b"longPrefix"));
        let mut source_provider = test_provider(55, 56);
        source.bind_host(&mut source_provider).unwrap();
        assert_eq!(source.run(100), None);
        let source_request = source.pending_host_request().unwrap();
        assert_eq!(source_request.operation, HostOperation::Echo);
        assert_eq!(source.operand_stack(), &[Value::Long(5)]);
        let image = source
            .checkpoint()
            .expect("pending echo with a long caller prefix is eligible");

        let mut target = IntMachine::new(prepare_host_request(b"longPrefix"));
        let mut target_provider = test_provider(57, 58);
        let restored_request = target
            .restore_checkpoint_with_provider(&image, &mut target_provider)
            .unwrap()
            .expect("restore reissues host request with refreshed identity");
        assert_ne!(restored_request.token, source_request.token);
        assert_eq!(target.operand_stack(), &[Value::Long(5)]);
        target
            .complete_host_request(restored_request.token, 7)
            .unwrap();
        assert_eq!(target.run(10), Some(12));
    }

    fn verify_typed_test_code(
        instructions: &[u8],
        max_stack: u16,
        max_locals: u16,
        parameters: Vec<ValueType>,
        return_type: ReturnType,
    ) -> Result<(), PrepareError> {
        let code = Code {
            max_stack,
            max_locals,
            instructions,
            exceptions: Vec::new(),
            attributes: Vec::new(),
        };
        let method = MethodProgram::decode_typed(
            &code,
            parameters,
            return_type,
            ClassId::User(0),
            false,
            false,
            true,
        )?;
        method.validate(&[], &[])
    }

    #[test]
    fn wide_load_and_store_keep_each_typed_local_layout() {
        for (initial, store, load, discard, slots) in [
            (0x03, 0x36, 0x15, 0x57, 1), // int
            (0x09, 0x37, 0x16, 0x58, 2), // long
            (0x0b, 0x38, 0x17, 0x57, 1), // float
            (0x0e, 0x39, 0x18, 0x58, 2), // double
            (0x01, 0x3a, 0x19, 0x57, 1), // reference
        ] {
            let bytes = [
                initial, 0xc4, store, 0x01, 0x00, 0xc4, load, 0x01, 0x00, discard, 0x03, 0xac,
            ];
            verify_typed_test_code(&bytes, slots, 256 + slots, Vec::new(), ReturnType::Int)
                .unwrap();
            assert_eq!(
                verify_typed_test_code(&bytes, slots, 255 + slots, Vec::new(), ReturnType::Int),
                Err(error(1, PrepareErrorKind::InvalidLocal))
            );
        }
    }

    #[test]
    fn wide_operands_are_checked_and_never_branch_targets() {
        for bytes in [&[0xc4][..], &[0xc4, 0x15, 0x01], &[0xc4, 0x84, 0, 0, 0xff]] {
            assert_eq!(
                verify_typed_test_code(bytes, 1, 1, Vec::new(), ReturnType::Int),
                Err(error(0, PrepareErrorKind::TruncatedOperand))
            );
        }
        for embedded in [0x10, 0xa9, 0xc4] {
            let bytes = [0xc4, embedded, 0, 0, 0x03, 0xac];
            assert_eq!(
                verify_typed_test_code(&bytes, 1, 1, Vec::new(), ReturnType::Int),
                Err(error(0, PrepareErrorKind::UnsupportedOpcode(0xc4)))
            );
        }
        for target in 4..=8 {
            let bytes = [0xa7, 0, target, 0xc4, 0x84, 0, 0, 0, 1, 0x03, 0xac];
            assert_eq!(
                verify_typed_test_code(&bytes, 1, 1, Vec::new(), ReturnType::Int),
                Err(error(0, PrepareErrorKind::InvalidBranchTarget))
            );
        }
    }

    #[test]
    fn dangling_graphics_callback_arguments_do_not_consume_activation_identity() {
        let archive = PackageArchive::open(include_bytes!(
            "../tests/fixtures/lcdui-callback-arguments-45_3.jar"
        ))
        .unwrap();
        let program = IntProgram::prepare_constructor_bundle_from_archive(
            &archive,
            b"DrawingCallbackProof",
            &[CallbackEntry {
                receiver_class: b"DrawingCallbackProof",
                name: b"paint",
                descriptor: b"(Ljavax/microedition/lcdui/Graphics;)V",
            }],
        )
        .unwrap();
        let mut vm = SchedulerMachine::new(program).unwrap();
        assert_eq!(vm.run(1_000), SchedulerRunStop::Complete);
        let receiver = vm.launch_receiver().unwrap();
        let fork = vm.engine.fork_detached();
        assert_eq!(
            vm.engine.resolve_host_handle(receiver),
            Some(receiver.object_id)
        );
        assert_eq!(fork.resolve_host_handle(receiver), None);
        assert_eq!(
            fork, vm.engine,
            "timeline scope does not change VM equality"
        );
        let graphics = vm
            .instance_object_field(
                receiver,
                b"graphics",
                b"Ljavax/microedition/lcdui/Graphics;",
            )
            .unwrap();
        let image = vm
            .instance_object_field(receiver, b"image", b"Ljavax/microedition/lcdui/Image;")
            .unwrap();
        let before = vm.checkpoint().unwrap();
        for handle in [receiver, image] {
            assert_eq!(
                vm.activate_typed_callback(
                    0,
                    receiver,
                    b"paint",
                    CallbackArgument::Graphics(handle)
                ),
                Err(SchedulerActivationError::InvalidArgument),
            );
            assert_eq!(vm.checkpoint().unwrap(), before);
            assert_eq!(
                vm.spawn_callback(receiver, b"paint", CallbackArgument::Graphics(handle)),
                Err(SchedulerActivationError::InvalidArgument),
            );
            assert_eq!(vm.checkpoint().unwrap(), before);
        }
        assert_eq!(
            vm.spawn_callback(receiver, b"paint", CallbackArgument::Graphics(graphics)),
            Ok(2)
        );
    }

    #[test]
    fn unary_integer_operations_keep_java_narrowing_and_negation() {
        for (bytes, expected) in [
            (&[0x02, 0x92, 0xac][..], 65535),
            (&[0x11, 0x80, 0x00, 0x92, 0xac][..], 32768),
            (&[0x11, 0x80, 0x00, 0x93, 0xac][..], -32768),
            (&[0x11, 0x01, 0xff, 0x93, 0xac][..], 511),
            (&[0x11, 0x01, 0xff, 0x91, 0xac][..], -1),
            (&[0x10, 0xf3, 0x74, 0xac][..], 13),
        ] {
            let mut vm = IntMachine::new(primitive_array_program(bytes, 1).unwrap());
            assert_eq!(vm.run(10), Some(expected));
        }
    }

    #[test]
    fn arithmetic_verifier_rejects_wrong_categories_and_short_stack() {
        for bytes in [
            &[0x0a, 0x0a, 0x6c, 0xac][..],
            &[0x0a, 0x04, 0x6d, 0x88, 0xac][..],
            &[0x0a, 0x92, 0xac][..],
            &[0x01, 0x74, 0xac][..],
        ] {
            assert_eq!(
                verify_typed_test_code(bytes, 4, 0, Vec::new(), ReturnType::Int)
                    .unwrap_err()
                    .kind,
                PrepareErrorKind::TypeMismatch,
            );
        }
        assert_eq!(
            verify_typed_test_code(&[0x04, 0x70, 0xac], 2, 0, Vec::new(), ReturnType::Int)
                .unwrap_err()
                .kind,
            PrepareErrorKind::StackUnderflow,
        );
        assert_eq!(
            verify_typed_test_code(
                &[0x0a, 0x0a, 0x69, 0x88, 0xac],
                3,
                0,
                Vec::new(),
                ReturnType::Int,
            )
            .unwrap_err()
            .kind,
            PrepareErrorKind::StackOverflow,
        );
    }

    #[test]
    fn zero_divisor_allocation_limit_preserves_the_faulting_transition() {
        for bytes in [
            &[0x04, 0x03, 0x6c, 0xac][..],
            &[0x04, 0x03, 0x70, 0xac][..],
            &[0x0a, 0x09, 0x6d, 0x88, 0xac][..],
            &[0x0a, 0x09, 0x71, 0x88, 0xac][..],
        ] {
            let mut program = primitive_array_program(bytes, 4).unwrap();
            program.methods[0].max_locals = MAX_OBJECTS;
            program.methods[0]
                .validate(&program.methods, &program.fields)
                .unwrap();
            let mut vm = IntMachine::new(program);
            assert!(matches!(vm.step(), Step::Advanced { .. }));
            assert!(matches!(vm.step(), Step::Advanced { .. }));
            // Valid local references keep the synthetic heap records live at the faulting opcode.
            vm.objects = (0..MAX_OBJECTS)
                .map(|index| ObjectRecord {
                    id: ObjectId(index as u64 + 1),
                    class: ClassId::Object,
                    construction_complete: true,
                    throwable_trace: None,
                    body: ObjectBody::Instance(Vec::new()),
                })
                .collect();
            vm.next_object_id = MAX_OBJECTS as u64 + 1;
            for (index, local) in vm.frames[0].locals.iter_mut().enumerate() {
                *local = Some(Value::Object(ObjectId(index as u64 + 1)));
            }
            let frames = vm.frames.clone();
            let objects = vm.objects.clone();
            let next_object_id = vm.next_object_id;
            assert_eq!(vm.step(), Step::Failed(ExecutionError::ObjectLimitExceeded));
            assert_eq!(vm.frames, frames);
            assert_eq!(vm.objects, objects);
            assert_eq!(vm.next_object_id, next_object_id);
        }
    }

    #[test]
    fn arithmetic_fault_trace_requires_the_original_division_instruction() {
        for bytes in [
            &[0x04, 0x03, 0x6c, 0xac][..],
            &[0x04, 0x03, 0x70, 0xac][..],
            &[0x0a, 0x09, 0x6d, 0x88, 0xac][..],
            &[0x0a, 0x09, 0x71, 0x88, 0xac][..],
        ] {
            let mut vm = IntMachine::new(primitive_array_program(bytes, 4).unwrap());
            assert!(matches!(vm.step(), Step::Advanced { .. }));
            assert!(matches!(vm.step(), Step::Advanced { .. }));
            assert_eq!(vm.step(), Step::Uncaught(ObjectId(1)));
            assert_eq!(
                vm.exception_class_name(ObjectId(1)),
                Some("java.lang.ArithmeticException")
            );
            assert_eq!(
                validate_object_graph(&vm.program, &[], &vm.objects, DEFAULT_HEAP_OBJECT_RECORDS),
                Ok(())
            );
            let trace = vm.objects[0].throwable_trace.as_mut().unwrap();
            assert_eq!(trace.last().unwrap().pc, 2);
            trace.last_mut().unwrap().pc = 0;
            assert_eq!(
                validate_object_graph(&vm.program, &[], &vm.objects, DEFAULT_HEAP_OBJECT_RECORDS),
                Err(CheckpointError::InvalidObjectGraph),
                "a pushed constant cannot be an arithmetic fault origin",
            );
        }
    }

    #[test]
    fn constructor_resolution_requires_its_exact_declared_void_signature() {
        let archive = PackageArchive::open(include_bytes!(
            "../tests/fixtures/constructor-arguments-45_3.jar"
        ))
        .unwrap();
        let bytes = [
            "ConstructorBase.class",
            "ConstructorDerived.class",
            "ConstructorFailure.class",
            "ConstructorProof.class",
        ]
        .map(|name| archive.read(name).unwrap().unwrap());
        let original = bytes
            .iter()
            .map(|bytes| parse_class(bytes).unwrap())
            .collect::<Vec<_>>();
        let roots = [(
            b"ConstructorProof".as_slice(),
            b"constructorArgumentsRoot".as_slice(),
            b"()I".as_slice(),
        )];
        prepare_bundle_program(&original, &roots, &[], BundleMode::Singleton).unwrap();
        let mut missing_overload = original.clone();
        let base = &mut missing_overload[0];
        let replacement = base
            .methods
            .iter()
            .find(|method| base.utf8_bytes(method.name_index) == Some(b"<init>".as_slice()))
            .unwrap()
            .descriptor_index;
        let Constant::Methodref {
            name_and_type_index,
            ..
        } = base.constant_pool[object_constructor_index(base) as usize]
        else {
            panic!("Object constructor reference");
        };
        let Constant::NameAndType {
            descriptor_index, ..
        } = &mut base.constant_pool[name_and_type_index as usize]
        else {
            panic!("constructor name and type");
        };
        *descriptor_index = replacement;
        assert_eq!(
            prepare_bundle_program(&missing_overload, &roots, &[], BundleMode::Singleton)
                .unwrap_err()
                .kind,
            PrepareErrorKind::UnresolvedMethod,
            "Object.<init>(IJObject)V must not fall back to Object.<init>()V"
        );
        let mut nonvoid = original;
        let derived = &mut nonvoid[1];
        let replacement = derived
            .methods
            .iter()
            .find(|method| derived.utf8_bytes(method.name_index) == Some(b"value".as_slice()))
            .unwrap()
            .descriptor_index;
        let constructor = derived
            .methods
            .iter()
            .position(|method| {
                derived.utf8_bytes(method.name_index) == Some(b"<init>".as_slice())
                    && derived.utf8_bytes(method.descriptor_index) == Some(b"()V".as_slice())
            })
            .unwrap();
        derived.methods[constructor].descriptor_index = replacement;
        assert!(
            matches!(
                prepare_bundle_program(&nonvoid, &roots, &[], BundleMode::Singleton)
                    .unwrap_err()
                    .kind,
                PrepareErrorKind::UnsupportedMethod(_)
            ),
            "a constructor cannot return an int"
        );
    }

    #[test]
    fn switch_verification_requires_an_int_key_and_checks_every_case() {
        for bytes in [
            vec![
                0x03, 0xaa, 0, 0, 0, 0, 0, 27, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 23, 0, 0, 0, 25,
                0x04, 0xac, 0x05, 0xac, 0x06, 0xac,
            ],
            vec![
                0x03, 0xab, 0, 0, 0, 0, 0, 31, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 27, 0, 0, 0, 1, 0,
                0, 0, 29, 0x04, 0xac, 0x05, 0xac, 0x06, 0xac,
            ],
        ] {
            for (key, expected) in [(0x03, 1), (0x04, 2), (0x02, 3)] {
                let mut code = bytes.clone();
                code[0] = key;
                let mut vm = IntMachine::new(primitive_array_program(&code, 1).unwrap());
                assert_eq!(vm.run(20), Some(expected));
            }
            for key in [0x01, 0x09] {
                let mut code = bytes.clone();
                code[0] = key;
                assert_eq!(
                    primitive_array_program(&code, 2).unwrap_err().kind,
                    PrepareErrorKind::TypeMismatch
                );
            }
            let mut invalid_case = bytes;
            let case_one = invalid_case.len() - 4;
            invalid_case[case_one] = 0x01;
            assert_eq!(
                primitive_array_program(&invalid_case, 1).unwrap_err().kind,
                PrepareErrorKind::TypeMismatch,
                "the nonselected case must still be verified"
            );
        }
        let code = Code {
            max_stack: 1,
            max_locals: 1,
            instructions: &[
                0x01, 0x4b, 0x03, 0xaa, 0xff, 0xff, 0xff, 0xfd, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0,
                21, 0, 0, 0, 23, 0x04, 0xac, 0x05, 0xac,
            ],
            exceptions: Vec::new(),
            attributes: Vec::new(),
        };
        let mut method = MethodProgram::decode_typed(
            &code,
            Vec::new(),
            ReturnType::Int,
            ClassId::User(0),
            false,
            false,
            true,
        )
        .unwrap();
        method.validate(&[], &[]).unwrap();
        method.instructions[0].op = Op::AllocateObject(ClassId::Object);
        assert_eq!(
            method.validate(&[], &[]).unwrap_err().kind,
            PrepareErrorKind::InvalidConstructor,
            "a switch backedge must not carry an uninitialized object"
        );
    }

    #[test]
    fn reference_checks_validate_operands_targets_and_instruction_boundaries() {
        let original = crate::classfile::parse_class(REFERENCE_IDENTITY).unwrap();
        let object = class_index(&original, b"java/lang/Object").to_be_bytes();
        let guest = class_index(&original, original.class_name_bytes().unwrap()).to_be_bytes();
        let constructor = object_constructor_index(&original).to_be_bytes();
        let prepare = |class: ClassFile<'_>, bundle| {
            if bundle {
                let roots = [(
                    class.class_name_bytes().unwrap(),
                    b"evaluate".as_slice(),
                    b"()I".as_slice(),
                )];
                prepare_bundle_program(&[class], &roots, &[], BundleMode::Singleton)
            } else {
                prepare_reference(&class)
            }
        };
        for bundle in [false, true] {
            let mut valid = original.clone();
            let code = [
                0x01, 0xc0, object[0], object[1], 0xc1, object[0], object[1], 0xac,
            ];
            replace_evaluate_code(&mut valid, &code, 1, 0);
            assert_eq!(
                IntMachine::new(prepare(valid, bundle).unwrap()).run(20),
                Some(0)
            );
            for opcode in [0xc0, 0xc1] {
                for (code, stack, expected) in [
                    (
                        vec![0x03, opcode, object[0], object[1], 0x57, 0x03, 0xac],
                        1,
                        PrepareErrorKind::TypeMismatch,
                    ),
                    (
                        vec![0x09, opcode, object[0], object[1], 0x57, 0x03, 0xac],
                        2,
                        PrepareErrorKind::TypeMismatch,
                    ),
                    (
                        vec![
                            0xbb, guest[0], guest[1], opcode, object[0], object[1], 0x57, 0x03,
                            0xac,
                        ],
                        1,
                        PrepareErrorKind::TypeMismatch,
                    ),
                    (
                        vec![0x01, opcode, 0, 0, 0x57, 0x03, 0xac],
                        1,
                        PrepareErrorKind::InvalidClassReference,
                    ),
                    (
                        vec![
                            0x01,
                            opcode,
                            constructor[0],
                            constructor[1],
                            0x57,
                            0x03,
                            0xac,
                        ],
                        1,
                        PrepareErrorKind::InvalidClassReference,
                    ),
                ] {
                    let mut class = original.clone();
                    replace_evaluate_code(&mut class, &code, stack, 0);
                    assert_eq!(prepare(class, bundle).unwrap_err().kind, expected);
                }
                let mut truncated = original.clone();
                let code = [0x01, opcode, object[0]];
                replace_evaluate_code(&mut truncated, &code, 1, 0);
                assert!(prepare(truncated, bundle).is_err());
                let mut bad_branch = original.clone();
                let code = [
                    0x01, 0xa7, 0, 4, opcode, object[0], object[1], 0x57, 0x03, 0xac,
                ];
                replace_evaluate_code(&mut bad_branch, &code, 1, 0);
                assert!(
                    prepare(bad_branch, bundle).is_err(),
                    "branch must not enter a type-check operand"
                );
            }
        }
    }

    #[test]
    fn class_cast_records_and_fault_origins_require_the_prepared_capability() {
        let mut class = crate::classfile::parse_class(REFERENCE_IDENTITY).unwrap();
        let guest = class_index(&class, class.class_name_bytes().unwrap()).to_be_bytes();
        let code = [0x04, 0xbc, 10, 0xc0, guest[0], guest[1], 0x57, 0x03, 0xac];
        replace_evaluate_code(&mut class, &code, 1, 0);
        let mut vm = IntMachine::new(prepare_reference(&class).unwrap());
        assert_eq!(vm.run(20), None);
        let fault = vm.uncaught_exception().unwrap();
        assert_eq!(
            vm.exception_class_name(fault),
            Some("java.lang.ClassCastException")
        );
        assert_eq!(
            validate_object_graph(&vm.program, &[], &vm.objects, DEFAULT_HEAP_OBJECT_RECORDS),
            Ok(())
        );
        let mut exhausted_program = vm.program.clone();
        let entry_method = exhausted_program.entry;
        exhausted_program.methods[entry_method].max_locals = MAX_OBJECTS - 1;
        exhausted_program.methods[entry_method]
            .validate(&exhausted_program.methods, &exhausted_program.fields)
            .unwrap();
        let mut exhausted = IntMachine::new(exhausted_program);
        assert!(matches!(exhausted.step(), Step::Advanced { .. }));
        assert!(matches!(exhausted.step(), Step::Advanced { .. }));
        let Value::Object(array_id) = exhausted.operand_stack()[0] else {
            panic!("the int array remains rooted on the checkcast operand stack")
        };
        let mut objects = Vec::with_capacity(MAX_OBJECTS);
        objects.push(exhausted.objects[0].clone());
        objects.extend((2..=MAX_OBJECTS).map(|id| ObjectRecord {
            id: ObjectId(id as u64),
            class: ClassId::Object,
            construction_complete: true,
            throwable_trace: None,
            body: ObjectBody::Instance(Vec::new()),
        }));
        exhausted.objects = objects;
        exhausted.next_object_id = MAX_OBJECTS as u64 + 1;
        // Local slots root IDs 2..64 while the cast array remains on the operand stack.
        for (index, local) in exhausted.frames[0].locals.iter_mut().enumerate() {
            *local = Some(Value::Object(ObjectId(index as u64 + 2)));
        }
        assert_eq!(array_id, ObjectId(1));
        assert_eq!(exhausted.object_count(), MAX_OBJECTS);
        assert_eq!(exhausted.next_object_id, MAX_OBJECTS as u64 + 1);
        let frames = exhausted.frames.clone();
        let objects = exhausted.objects.clone();
        let next_object_id = exhausted.next_object_id;
        assert_eq!(
            exhausted.step(),
            Step::Failed(ExecutionError::ObjectLimitExceeded)
        );
        assert_eq!(exhausted.frames, frames);
        assert_eq!(exhausted.objects, objects);
        assert_eq!(exhausted.next_object_id, next_object_id);
        let old_features = HeapFeatures {
            byte_io: false,
            strings: false,
            char_arrays: false,
            short_arrays: false,
            wide_arrays: false,
            fonts: false,
            class_initializers: false,
            reference_checks: false,
            ..HeapFeatures::of(&vm.program)
        };
        let bytes = [0, 1, 0, 23, 1];
        assert_eq!(
            decode_object_record(
                &mut CheckpointReader::new(&bytes),
                1,
                &vm.program.class_environment,
                old_features,
                &mut HeapDecodeBudget::default()
            ),
            Err(CheckpointError::InvalidObjectGraph),
        );
        assert_eq!(
            encode_object_record(
                &mut CheckpointWriter::new(100),
                1,
                heap_object(&vm.objects, fault).unwrap(),
                old_features
            ),
            Err(CheckpointError::UnsupportedState)
        );
        let trace = heap_object_mut(&mut vm.objects, fault)
            .unwrap()
            .throwable_trace
            .as_mut()
            .unwrap();
        assert_eq!(trace.last().unwrap().pc, 3);
        trace.last_mut().unwrap().pc = 0;
        assert_eq!(
            validate_object_graph(&vm.program, &[], &vm.objects, DEFAULT_HEAP_OBJECT_RECORDS),
            Err(CheckpointError::InvalidObjectGraph)
        );
    }

    #[test]
    fn arithmetic_exception_records_require_the_prepared_capability() {
        let bytes = [0, 1, 0, 19, 1]; // complete ArithmeticException record prefix
        let mut budget = HeapDecodeBudget::default();
        let environment = ClassEnvironment::test_environment();
        let features = HeapFeatures {
            floats: false,
            doubles: false,
            number_format_exceptions: false,
            typed_arrays: false,
            boolean_arrays: false,
            forms: false,
            text_fields: false,
            choices: false,
            alerts: false,
            string_buffers: false,
            random: false,
            byte_io: false,
            strings: false,
            commands: false,
            threads: false,
            char_arrays: false,
            short_arrays: false,
            wide_arrays: false,
            fonts: false,
            class_initializers: false,
            object_arrays: false,
            reference_checks: false,
            ui: false,
            arithmetic_faults: false,
            arrays: false,
            arraycopy: false,
            lcdui: false,
            rms: false,
            timers: false,
            media: false,
        };
        assert_eq!(
            decode_object_record(
                &mut CheckpointReader::new(&bytes),
                1,
                &environment,
                features,
                &mut budget,
            ),
            Err(CheckpointError::InvalidObjectGraph),
            "reject the class before reading an object body",
        );
        let object = ObjectRecord {
            id: ObjectId(1),
            class: ClassId::ArithmeticException,
            construction_complete: true,
            throwable_trace: None,
            body: ObjectBody::Instance(Vec::new()),
        };
        assert_eq!(
            encode_object_record(&mut CheckpointWriter::new(100), 1, &object, features),
            Err(CheckpointError::UnsupportedState),
        );
    }

    #[test]
    fn bitwise_verifier_checks_categories_and_long_shift_word_budget() {
        for opcode in [0x78, 0x7a, 0x7c, 0x7e, 0x80, 0x82] {
            verify_typed_test_code(
                &[0x04, 0x05, opcode, 0xac],
                2,
                0,
                Vec::new(),
                ReturnType::Int,
            )
            .unwrap();
        }
        for opcode in [0x7f, 0x81, 0x83] {
            verify_typed_test_code(
                &[0x09, 0x0a, opcode, 0x88, 0xac],
                4,
                0,
                Vec::new(),
                ReturnType::Int,
            )
            .unwrap();
        }
        for opcode in [0x79, 0x7b, 0x7d] {
            verify_typed_test_code(
                &[0x0a, 0x04, opcode, 0x88, 0xac],
                3,
                0,
                Vec::new(),
                ReturnType::Int,
            )
            .unwrap();
        }
        for (bytes, stack) in [
            (&[0x0a, 0x04, 0x7e, 0xac][..], 3),       // long cannot feed iand
            (&[0x0a, 0x04, 0x7f, 0x88, 0xac][..], 3), // land needs two longs
            (&[0x04, 0x0a, 0x79, 0x88, 0xac][..], 3), // reversed long shift types
            (&[0x0a, 0x0a, 0x79, 0x88, 0xac][..], 4), // distance is int, not long
        ] {
            assert_eq!(
                verify_typed_test_code(bytes, stack, 0, Vec::new(), ReturnType::Int)
                    .unwrap_err()
                    .kind,
                PrepareErrorKind::TypeMismatch,
            );
        }
        assert_eq!(
            verify_typed_test_code(
                &[0x0a, 0x04, 0x79, 0x88, 0xac],
                2,
                0,
                Vec::new(),
                ReturnType::Int,
            )
            .unwrap_err()
            .kind,
            PrepareErrorKind::StackOverflow,
            "a long value and int distance consume three operand words",
        );
        assert_eq!(
            verify_typed_test_code(&[0x04, 0x7e, 0xac], 2, 0, Vec::new(), ReturnType::Int)
                .unwrap_err()
                .kind,
            PrepareErrorKind::StackUnderflow,
        );
    }

    #[test]
    fn legacy_preparers_keep_typed_opcodes_outside_their_subset() {
        for opcode in (0x78..=0x83).chain([
            0x5a, 0x5b, 0x5d, 0x5e, 0x5f, 0x69, 0x6c, 0x6d, 0x70, 0x71, 0x74, 0x92, 0x93, 0xaa,
            0xab, 0xc0, 0xc1,
        ]) {
            let code = Code {
                max_stack: 4,
                max_locals: 0,
                instructions: &[opcode],
                exceptions: Vec::new(),
                attributes: Vec::new(),
            };
            for calls in [false, true] {
                assert_eq!(
                    MethodProgram::decode(&code, 0, calls).unwrap_err().kind,
                    PrepareErrorKind::UnsupportedOpcode(opcode),
                );
            }
        }
    }

    #[test]
    fn stack_permutations_preserve_order_for_each_jvms_category_form() {
        const A: Value = Value::Int(1);
        const B: Value = Value::Int(2);
        const C: Value = Value::Int(3);
        const D: Value = Value::Int(4);
        const W: Value = Value::Long(1);
        const X: Value = Value::Double(1.0f64.to_bits());
        let cases: &[(u8, &[u8], &[Value])] = &[
            (0x5a, &[4, 5], &[B, A, B]),
            (0x5b, &[4, 5, 6], &[C, A, B, C]),
            (0x5b, &[0x0a, 4], &[A, W, A]),
            (0x5d, &[4, 5, 6], &[B, C, A, B, C]),
            (0x5d, &[4, 0x0f], &[X, A, X]),
            (0x5e, &[4, 5, 6, 7], &[C, D, A, B, C, D]),
            (0x5e, &[4, 5, 0x0a], &[W, A, B, W]),
            (0x5e, &[0x0a, 4, 5], &[A, B, W, A, B]),
            (0x5e, &[0x0a, 0x0f], &[X, W, X]),
            (0x5f, &[4, 5], &[B, A]),
        ];
        let class = parse_class(include_bytes!(
            "../tests/fixtures/compiled/StackOpsProof.class"
        ))
        .unwrap();
        let entry = class
            .methods
            .iter()
            .position(|method| class.utf8_bytes(method.name_index) == Some(b"answer"))
            .unwrap();
        for &(opcode, prefix, expected) in cases {
            let mut bytes = vec![0x02]; // Keep an unrelated operand underneath the permutation.
            bytes.extend_from_slice(prefix);
            bytes.push(opcode);
            let stop = bytes.len();
            bytes.extend(
                expected
                    .iter()
                    .rev()
                    .map(|value| if value.is_wide() { 0x58 } else { 0x57 }),
            );
            bytes.push(0xac); // Return the low sentinel.
            let mut class = class.clone();
            let code = class.methods[entry].code.as_mut().unwrap();
            code.instructions = &bytes;
            code.max_stack = 7;
            let program = prepare_bundle_program(
                &[class],
                &[(b"StackOpsProof", b"answer", b"()I")],
                &[],
                BundleMode::Singleton,
            )
            .unwrap();
            let mut vm = IntMachine::new(program);
            for _ in 0..stop {
                assert!(matches!(vm.step(), Step::Advanced { .. }));
            }
            assert_eq!(vm.operand_stack()[0], Value::Int(-1));
            assert_eq!(&vm.operand_stack()[1..], expected, "opcode 0x{opcode:02x}");
            assert_eq!(vm.run(16), Some(-1));
        }
    }

    #[test]
    fn stack_permutation_verifier_rejects_partial_words_underflow_and_overflow() {
        let cases: &[(&[u8], u16, PrepareErrorKind)] = &[
            (&[0x0a, 0x04, 0x5a], 4, PrepareErrorKind::TypeMismatch),
            (&[0x04, 0x0a, 0x5b], 4, PrepareErrorKind::TypeMismatch),
            (&[0x04, 0x04, 0x5b], 4, PrepareErrorKind::StackUnderflow),
            (&[0x0a, 0x04, 0x5d], 4, PrepareErrorKind::TypeMismatch),
            (&[0x0a, 0x0a, 0x5d], 4, PrepareErrorKind::TypeMismatch),
            (&[0x04, 0x0a, 0x5e], 4, PrepareErrorKind::StackUnderflow),
            (&[0x0a, 0x04, 0x0a, 0x5e], 6, PrepareErrorKind::TypeMismatch),
            (&[0x04, 0x0f, 0x5f], 4, PrepareErrorKind::TypeMismatch),
            (&[0x04, 0x05, 0x5a], 2, PrepareErrorKind::StackOverflow),
        ];
        for (prefix, limit, expected) in cases {
            let mut bytes = prefix.to_vec();
            bytes.push(0xac);
            let error =
                verify_typed_test_code(&bytes, *limit, 0, Vec::new(), ReturnType::Int).unwrap_err();
            assert_eq!(error.pc, prefix.len() - 1);
            assert_eq!(error.kind, *expected, "{prefix:02x?}");
        }
    }

    #[test]
    fn long_verifier_rejects_category_mismatch_and_local_pair_damage() {
        assert_eq!(
            verify_typed_test_code(&[0x0a, 0x59, 0x88, 0xac], 2, 0, Vec::new(), ReturnType::Int)
                .unwrap_err()
                .kind,
            PrepareErrorKind::TypeMismatch,
            "dup cannot copy a category-2 value"
        );

        let category_join = [
            0x03, 0x99, 0x00, 0x07, // ifeq selects the int path at pc 8
            0x09, 0xa7, 0x00, 0x04, // long path jumps to the shared return
            0x03, 0xac,
        ];
        assert_eq!(
            verify_typed_test_code(&category_join, 2, 0, Vec::new(), ReturnType::Int)
                .unwrap_err()
                .kind,
            PrepareErrorKind::TypeMismatch,
            "control-flow joins cannot merge an int and a long"
        );

        assert_eq!(
            verify_typed_test_code(
                &[0x20, 0xad],
                2,
                4,
                vec![ValueType::Int, ValueType::Long],
                ReturnType::Long,
            )
            .unwrap_err()
            .kind,
            PrepareErrorKind::UninitializedLocal,
            "the upper local word cannot be loaded as a long head"
        );

        assert_eq!(
            verify_typed_test_code(
                &[0x09, 0x3f, 0x04, 0x3c, 0x1e, 0xad],
                2,
                2,
                Vec::new(),
                ReturnType::Long,
            )
            .unwrap_err()
            .kind,
            PrepareErrorKind::UninitializedLocal,
            "writing into a long tail invalidates its pair"
        );
    }

    #[test]
    fn failed_activation_reservation_preserves_a_bound_target_and_old_callback() {
        let mut source = IntMachine::new(prepare_host_request(b"evaluate"));
        let mut source_provider = test_provider(61, 62);
        source.bind_host(&mut source_provider).unwrap();
        assert_eq!(source.run(100), None);
        let image = source.checkpoint().unwrap();

        for activation_result in [
            Err(HostIdentityError::Unavailable),
            Ok(HostIdentity::new([72; 16])),
        ] {
            let mut target = IntMachine::new(prepare_host_request(b"evaluate"));
            while target.frame_pc(0) != Some(3) {
                assert!(matches!(target.step(), Step::Advanced { .. }));
            }
            let old_owner = HostIdentity::new([71; 16]);
            let old_activation = HostIdentity::new([72; 16]);
            let mut initial = TestIdentityProvider {
                owner: Ok(old_owner),
                activation: Ok(old_activation),
            };
            target.bind_host(&mut initial).unwrap();
            let before = host_state_snapshot(&target);
            let mut reservation = TestIdentityProvider {
                owner: Err(HostIdentityError::Unavailable),
                activation: activation_result,
            };
            let expected = if activation_result.is_err() {
                CheckpointError::IdentityUnavailable
            } else {
                CheckpointError::IdentityCollision
            };
            assert_eq!(
                target.restore_checkpoint_with_provider(&image, &mut reservation),
                Err(expected)
            );
            assert_eq!(host_state_snapshot(&target), before);

            let Step::HostRequested(request) = target.step() else {
                panic!("old binding must remain usable after failed restore")
            };
            assert_eq!(request.token.owner(), old_owner);
            assert_eq!(request.token.activation(), old_activation);
            target.complete_host_request(request.token, 7).unwrap();
            assert_eq!(target.run(10), Some(12));
        }
    }

    #[test]
    fn active_unsupported_request_blocks_restore_before_program_identity() {
        let mut echo = IntMachine::new(prepare_host_request(b"evaluate"));
        let mut echo_provider = test_provider(81, 82);
        echo.bind_host(&mut echo_provider).unwrap();
        assert_eq!(echo.run(100), None);
        let echo_image = echo.checkpoint().unwrap();

        let mut active = IntMachine::new(prepare_host_request(b"evaluateUnsupported"));
        let mut active_provider = test_provider(83, 84);
        active.bind_host(&mut active_provider).unwrap();
        assert_eq!(active.run(100), None);
        let request = active.pending_host_request().unwrap();
        assert_eq!(request.operation, HostOperation::UnsupportedResource);
        let before = host_state_snapshot(&active);
        let mut failed_provider = TestIdentityProvider {
            owner: Err(HostIdentityError::Unavailable),
            activation: Err(HostIdentityError::Unavailable),
        };
        assert_eq!(
            active.restore_checkpoint_with_provider(&echo_image, &mut failed_provider),
            Err(CheckpointError::BusyTarget),
            "target-busy precondition precedes the different selected entry identity"
        );
        assert_eq!(host_state_snapshot(&active), before);
        assert_eq!(
            active.checkpoint(),
            Err(CheckpointError::UnsupportedWhileActive)
        );
        active.cancel_host_request(request.token).unwrap();
        assert_eq!(
            active.host_terminal_outcome(),
            Some(HostTerminalOutcome::Cancelled)
        );
        assert_eq!(
            active.cancel_host_request(request.token),
            Err(HostEventError::NoPendingRequest)
        );
        assert_eq!(active.run(10), None);

        let mut failed = IntMachine::new(prepare_host_request(b"evaluateUnsupported"));
        let mut failed_provider = test_provider(85, 86);
        failed.bind_host(&mut failed_provider).unwrap();
        assert_eq!(failed.run(100), None);
        let failed_request = failed.pending_host_request().unwrap();
        let wrong_token = HostToken {
            sequence: failed_request.token.sequence() + 1,
            ..failed_request.token
        };
        let before = host_state_snapshot(&failed);
        assert_eq!(
            failed.fail_host_request(wrong_token, 23),
            Err(HostEventError::StaleToken)
        );
        assert_eq!(host_state_snapshot(&failed), before);
        failed.fail_host_request(failed_request.token, 23).unwrap();
        assert_eq!(
            failed.host_terminal_outcome(),
            Some(HostTerminalOutcome::Failed(23))
        );
        assert_eq!(
            failed.fail_host_request(failed_request.token, 23),
            Err(HostEventError::NoPendingRequest)
        );
    }

    #[test]
    fn successful_same_target_restore_rotates_activation_without_reusing_old_token() {
        let mut machine = IntMachine::new(prepare_host_request(b"evaluate"));
        let owner = HostIdentity::new([91; 16]);
        let old_activation = HostIdentity::new([92; 16]);
        let mut initial = TestIdentityProvider {
            owner: Ok(owner),
            activation: Ok(old_activation),
        };
        machine.bind_host(&mut initial).unwrap();
        assert_eq!(machine.run(100), None);
        let old_request = machine.pending_host_request().unwrap();
        let image = machine.checkpoint().unwrap();
        machine.complete_host_request(old_request.token, 7).unwrap();
        assert_eq!(machine.frame_pc(0), Some(6));

        let new_activation = HostIdentity::new([93; 16]);
        let mut rotation = TestIdentityProvider {
            owner: Err(HostIdentityError::Unavailable),
            activation: Ok(new_activation),
        };
        let request = machine
            .restore_checkpoint_with_provider(&image, &mut rotation)
            .unwrap()
            .expect("pending call is reissued under the rotated activation");
        assert_eq!(request.token.owner(), owner);
        assert_eq!(request.token.activation(), new_activation);
        assert_eq!(request.token.sequence(), old_request.token.sequence());
        assert_eq!(
            machine.complete_host_request(old_request.token, 7),
            Err(HostEventError::StaleToken)
        );
        machine.complete_host_request(request.token, 7).unwrap();
        assert_eq!(machine.run(10), Some(12));
    }

    #[test]
    fn invalid_pending_callsite_restore_preserves_state_and_live_binding() {
        let mut source = IntMachine::new(prepare_host_request(b"evaluate"));
        let mut source_provider = test_provider(111, 112);
        source.bind_host(&mut source_provider).unwrap();
        assert_eq!(source.run(100), None);
        let mut invalid = source.checkpoint().unwrap();
        let call_site = pending_call_site_offset(&invalid);
        invalid[call_site..call_site + 2].copy_from_slice(&u16::MAX.to_be_bytes());
        let checksum = crc32_parts(&invalid[..16], &invalid[20..]);
        invalid[16..20].copy_from_slice(&checksum.to_be_bytes());

        let mut target = IntMachine::new(prepare_host_request(b"evaluate"));
        while target.frame_pc(0) != Some(3) {
            assert!(matches!(target.step(), Step::Advanced { .. }));
        }
        let owner = HostIdentity::new([113; 16]);
        let activation = HostIdentity::new([114; 16]);
        let mut initial = TestIdentityProvider {
            owner: Ok(owner),
            activation: Ok(activation),
        };
        target.bind_host(&mut initial).unwrap();
        let before = host_state_snapshot(&target);
        let mut no_reservation = TestIdentityProvider {
            owner: Err(HostIdentityError::Unavailable),
            activation: Err(HostIdentityError::Unavailable),
        };
        assert_eq!(
            target.restore_checkpoint_with_provider(&invalid, &mut no_reservation),
            Err(CheckpointError::InvalidFrame)
        );
        assert_eq!(host_state_snapshot(&target), before);
        let Step::HostRequested(request) = target.step() else {
            panic!("failed restore must preserve old bound execution")
        };
        assert_eq!(request.token.owner(), owner);
        assert_eq!(request.token.activation(), activation);
        target.complete_host_request(request.token, 7).unwrap();
        assert_eq!(target.run(10), Some(12));
    }

    #[test]
    fn host_request_process_worker() {
        let Ok(role) = std::env::var("KILOX_W15_ROLE") else {
            return;
        };
        let image_path = std::env::var_os("KILOX_W15_IMAGE").unwrap();
        let alternate_path = std::env::var_os("KILOX_W15_ALTERNATE").unwrap();
        let token_path = std::env::var_os("KILOX_W15_TOKEN").unwrap();
        let report_path = std::env::var_os("KILOX_W15_REPORT").unwrap();
        match role.as_str() {
            "A" => {
                let mut machine = IntMachine::new(prepare_host_request(b"evaluate"));
                let mut provider = test_provider(101, 102);
                machine.bind_host(&mut provider).unwrap();
                assert_eq!(machine.run(100), None);
                let request = machine.pending_host_request().unwrap();
                assert_eq!(request.argument, 7);
                let image = machine.checkpoint().unwrap();
                let mut file = fs::File::create(&image_path).unwrap();
                file.write_all(&image).unwrap();
                file.sync_all().unwrap();
                drop(file);
                fs::write(token_path, encode_test_token(request.token)).unwrap();
                machine.complete_host_request(request.token, 7).unwrap();
                fs::write(report_path, continue_host_request(&mut machine)).unwrap();
            }
            "B" => {
                let mut machine = IntMachine::new(prepare_host_request(b"evaluate"));
                let mut provider = test_provider(103, 104);
                let request = machine
                    .restore_checkpoint_with_provider(&fs::read(image_path).unwrap(), &mut provider)
                    .unwrap()
                    .unwrap();
                let old = decode_test_token(&fs::read(token_path).unwrap());
                assert_ne!(old.owner(), request.token.owner());
                let before = host_state_snapshot(&machine);
                assert_eq!(
                    machine.complete_host_request(old, 7),
                    Err(HostEventError::StaleToken)
                );
                let owner_only = HostToken {
                    owner: old.owner,
                    activation: request.token.activation,
                    sequence: request.token.sequence,
                };
                assert_eq!(
                    machine.complete_host_request(owner_only, 7),
                    Err(HostEventError::StaleToken)
                );
                assert_eq!(host_state_snapshot(&machine), before);
                machine.complete_host_request(request.token, 7).unwrap();
                let report = continue_host_request(&mut machine);
                assert_eq!(
                    machine.complete_host_request(request.token, 7),
                    Err(HostEventError::NoPendingRequest)
                );
                fs::write(report_path, report).unwrap();
            }
            "C" => {
                let mut machine = IntMachine::new(prepare_host_request(b"evaluate"));
                let mut provider = test_provider(105, 106);
                let request = machine
                    .restore_checkpoint_with_provider(
                        &fs::read(alternate_path).unwrap(),
                        &mut provider,
                    )
                    .unwrap()
                    .unwrap();
                assert_eq!(request.argument, 8);
                machine.complete_host_request(request.token, 8).unwrap();
                fs::write(report_path, continue_host_request(&mut machine)).unwrap();
            }
            _ => panic!("unknown worker role"),
        }
    }

    #[test]
    fn host_echo_checkpoint_continues_after_producer_process_exits() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after Unix epoch")
            .as_nanos();
        let directory =
            std::env::temp_dir().join(format!("kilox-w15-host-{}-{nonce}", std::process::id()));
        fs::create_dir(&directory).unwrap();
        let image = directory.join("image.bin");
        let alternate = directory.join("alternate.bin");
        let token = directory.join("old-token.bin");
        let report_a = directory.join("a.txt");
        let report_b = directory.join("b.txt");
        let report_c = directory.join("c.txt");

        let a = run_host_worker("A", &image, &alternate, &token, &report_a);
        assert!(
            a.status.success(),
            "A failed: {}",
            String::from_utf8_lossy(&a.stderr)
        );
        let baseline = fs::read_to_string(&report_a).unwrap();
        assert!(baseline.contains("result=12\n"));
        let mut changed = fs::read(&image).unwrap();
        set_pending_argument(&mut changed, 8);
        fs::write(&alternate, changed).unwrap();

        // `output` waits for successful process exit before the next process
        // is created. The supervisor itself owns no VM.
        let b = run_host_worker("B", &image, &alternate, &token, &report_b);
        assert!(
            b.status.success(),
            "B failed: {}",
            String::from_utf8_lossy(&b.stderr)
        );
        assert_eq!(fs::read_to_string(&report_b).unwrap(), baseline);

        let c = run_host_worker("C", &image, &alternate, &token, &report_c);
        assert!(
            c.status.success(),
            "C failed: {}",
            String::from_utf8_lossy(&c.stderr)
        );
        let report_c = fs::read_to_string(&report_c).unwrap();
        assert!(report_c.contains("result=13\n"));
        let _ = fs::remove_dir_all(directory);
    }

    fn run_host_worker(
        role: &str,
        image: &std::path::Path,
        alternate: &std::path::Path,
        token: &std::path::Path,
        report: &std::path::Path,
    ) -> std::process::Output {
        Command::new(std::env::current_exe().unwrap())
            .arg("--exact")
            .arg("execution::tests::host_request_process_worker")
            .arg("--nocapture")
            .env("KILOX_W15_ROLE", role)
            .env("KILOX_W15_IMAGE", image)
            .env("KILOX_W15_ALTERNATE", alternate)
            .env("KILOX_W15_TOKEN", token)
            .env("KILOX_W15_REPORT", report)
            .output()
            .expect("launch independent worker process")
    }

    fn continue_host_request(machine: &mut IntMachine) -> String {
        let mut trace = Vec::new();
        for _ in 0..32 {
            let depth = machine.frames.len().checked_sub(1).expect("active frame");
            let method = machine.frame_method_signature(depth).unwrap();
            let method_name = std::str::from_utf8(method.0).unwrap().to_owned();
            let pc = machine.frame_pc(depth).unwrap();
            match machine.step() {
                Step::GarbageCollected { .. } => continue,
                Step::Advanced { .. } => trace.push(format!("{method_name}@{pc}")),
                Step::Returned(value) => {
                    trace.push(format!("{method_name}@{pc}"));
                    return format!("trace={}\nresult={value}\n", trace.join(","));
                }
                other => panic!("unexpected host continuation step: {other:?}"),
            }
        }
        panic!("host fixture did not finish within its small step bound")
    }

    fn encode_test_token(token: HostToken) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(40);
        bytes.extend_from_slice(token.owner.as_bytes());
        bytes.extend_from_slice(token.activation.as_bytes());
        bytes.extend_from_slice(&token.sequence.to_be_bytes());
        bytes
    }

    fn decode_test_token(bytes: &[u8]) -> HostToken {
        assert_eq!(bytes.len(), 40);
        HostToken {
            owner: HostIdentity(bytes[..16].try_into().unwrap()),
            activation: HostIdentity(bytes[16..32].try_into().unwrap()),
            sequence: u64::from_be_bytes(bytes[32..40].try_into().unwrap()),
        }
    }

    fn set_pending_argument(image: &mut [u8], value: i32) {
        let mut cursor = 20;
        skip_test_identity(image, &mut cursor);
        assert_eq!(image[cursor], 1, "pending outcome");
        cursor += 1 + 8;
        assert_eq!(image[cursor], 1, "hostEcho operation");
        cursor += 1 + 8;
        image[cursor..cursor + 4].copy_from_slice(&value.to_be_bytes());
        let checksum = crc32_parts(&image[..16], &image[20..]);
        image[16..20].copy_from_slice(&checksum.to_be_bytes());
    }

    fn pending_call_site_offset(image: &[u8]) -> usize {
        let mut cursor = 20;
        skip_test_identity(image, &mut cursor);
        assert_eq!(image[cursor], 1);
        cursor += 1 + 8 + 1 + 8 + 4;
        cursor
    }

    fn skip_test_identity(image: &[u8], cursor: &mut usize) {
        *cursor += 1;
        let root_count = read_test_u16(image, cursor);
        for _ in 0..root_count {
            for _ in 0..3 {
                let len = read_test_u16(image, cursor);
                *cursor += len;
            }
        }
        let class_count = read_test_u16(image, cursor);
        for _ in 0..class_count {
            let len = read_test_u32(image, cursor);
            *cursor += len;
        }
    }

    fn read_test_u16(bytes: &[u8], cursor: &mut usize) -> usize {
        let value = u16::from_be_bytes(bytes[*cursor..*cursor + 2].try_into().unwrap()) as usize;
        *cursor += 2;
        value
    }

    fn read_test_u32(bytes: &[u8], cursor: &mut usize) -> usize {
        let value = u32::from_be_bytes(bytes[*cursor..*cursor + 4].try_into().unwrap()) as usize;
        *cursor += 4;
        value
    }

    fn owned_monitor_machine(roots: &[(&[u8], &[u8])], reentry_count: u32) -> SchedulerMachine {
        let program =
            IntProgram::prepare_scheduler_program_from_bytes(MONITOR_PROOF, roots).unwrap();
        let mut machine = SchedulerMachine::new(program).unwrap();
        let fields = machine
            .engine
            .program
            .fields
            .iter()
            .filter(|field| !field.is_static)
            .map(|field| default_value(field.value_type))
            .collect();
        machine.engine.objects.push(ObjectRecord {
            id: ObjectId(1),
            class: ClassId::User(0),
            construction_complete: true,
            throwable_trace: None,
            body: ObjectBody::Instance(fields),
        });
        machine.engine.next_object_id = 2;
        machine.monitors[0] = Some(MonitorRecord {
            owner_thread: Some(1),
            reentry_count,
            entry_queue: VecDeque::new(),
        });
        machine
    }

    fn set_selected_frame_at_op(
        machine: &mut SchedulerMachine,
        op: Op,
        stack: Vec<Value>,
    ) -> usize {
        let method_id = machine.contexts[0].frames[0].method;
        let position = machine.engine.program.methods[method_id]
            .instructions
            .iter()
            .position(|instruction| instruction.op == op)
            .expect("fixture method contains requested instruction");
        let frame = &mut machine.contexts[0].frames[0];
        frame.position = position;
        frame.stack = stack;
        method_id
    }

    fn assert_scheduler_failure_preserved_state(
        machine: &mut SchedulerMachine,
        method_id: usize,
        pc: usize,
        reason: ExecutionError,
    ) {
        let frame_before = machine.contexts[0].frames.clone();
        let objects_before = machine.engine.objects.clone();
        let statics_before = machine.engine.static_fields.clone();
        let monitors_before = machine.monitors.clone();
        let ready_before = machine.ready.clone();
        let selected_before = machine.selected;
        let quantum_before = machine.remaining_quantum;
        let expected = SchedulerFailure {
            thread_id: 1,
            method_id,
            pc,
            reason,
        };

        assert_eq!(machine.step(), SchedulerStep::ExecutionFailed(expected));
        assert_eq!(machine.contexts[0].frames, frame_before);
        assert_eq!(machine.engine.objects, objects_before);
        assert_eq!(machine.engine.static_fields, statics_before);
        assert_eq!(machine.monitors, monitors_before);
        assert_eq!(machine.ready, ready_before);
        assert_eq!(machine.selected, selected_before);
        assert_eq!(machine.remaining_quantum, quantum_before);
        assert_eq!(machine.step(), SchedulerStep::AlreadyFailed(expected));
    }

    #[test]
    fn monitor_terminal_refusal_and_reentry_overflow_leave_guest_state_unchanged() {
        let return_roots = &[
            (b"busy".as_slice(), b"()I".as_slice()),
            (b"contender", b"()I"),
        ];
        let mut returning = owned_monitor_machine(return_roots, 1);
        let method_id =
            set_selected_frame_at_op(&mut returning, Op::ReturnInt, vec![Value::Int(7)]);
        let pc = returning.engine.program.methods[method_id].instructions
            [returning.contexts[0].frames[0].position]
            .pc;
        assert_scheduler_failure_preserved_state(
            &mut returning,
            method_id,
            pc,
            ExecutionError::UnsupportedMonitorTermination,
        );

        let entry_roots = &[(b"owner".as_slice(), b"()I".as_slice()), (b"busy", b"()I")];
        let mut reentering = owned_monitor_machine(entry_roots, u32::MAX);
        let method_id = set_selected_frame_at_op(
            &mut reentering,
            Op::MonitorEnter,
            vec![Value::Object(ObjectId(1))],
        );
        let pc = reentering.engine.program.methods[method_id].instructions
            [reentering.contexts[0].frames[0].position]
            .pc;
        assert_scheduler_failure_preserved_state(
            &mut reentering,
            method_id,
            pc,
            ExecutionError::MonitorReentryLimitExceeded,
        );
    }

    #[test]
    fn uncaught_null_throw_while_holding_monitor_fails_before_exception_allocation() {
        let roots = &[(b"fail".as_slice(), b"()I".as_slice()), (b"busy", b"()I")];
        let mut machine = owned_monitor_machine(roots, 1);
        let method_id = set_selected_frame_at_op(&mut machine, Op::Throw, vec![Value::Null]);
        let pc = machine.engine.program.methods[method_id].instructions
            [machine.contexts[0].frames[0].position]
            .pc;
        assert_scheduler_failure_preserved_state(
            &mut machine,
            method_id,
            pc,
            ExecutionError::UnsupportedMonitorTermination,
        );
        assert_eq!(machine.engine.objects.len(), 1);
    }
}
