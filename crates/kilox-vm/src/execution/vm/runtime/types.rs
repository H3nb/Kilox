// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::records::RecordError;

pub static NEXT_HOST_OBJECT_SCOPE: AtomicU64 = AtomicU64::new(1);

pub fn next_host_object_scope() -> Result<u64, ExecutionError> {
    NEXT_HOST_OBJECT_SCOPE
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
            current.checked_add(1)
        })
        .map_err(|_| ExecutionError::InternalInvariant("host object scope space exhausted"))
}

pub fn is_system_arraycopy(owner: &[u8], name: &[u8], descriptor: &[u8]) -> bool {
    owner == SYSTEM_CLASS_NAME && name == b"arraycopy" && descriptor == SYSTEM_ARRAYCOPY_DESCRIPTOR
}

pub fn is_system_gc(owner: &[u8], name: &[u8], descriptor: &[u8]) -> bool {
    (owner, name, descriptor) == (b"java/lang/System".as_slice(), b"gc", b"()V")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BundleMode {
    Singleton,
    Scheduler,
    Session,
    ConstructorSession,
    MidletSession,
}

#[derive(Clone, Copy)]
pub struct BundleLimits {
    pub classes: usize,
    pub class_bytes: usize,
    pub fields: usize,
    pub methods: usize,
}

impl BundleLimits {
    pub fn for_midlet(midlet: bool) -> Self {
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
                class_bytes: MAX_CLASS_INPUT_BYTES,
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
    pub fn into_owned(self, scope: u64) -> Result<OwnedCallbackArgument, SchedulerActivationError> {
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
pub enum OwnedCallbackArgument {
    None,
    Int(i32),
    Boolean(bool),
    IntPair(i32, i32),
    Graphics(ObjectId),
    GraphicsSize(ObjectId, i32, i32),
    Command(ObjectId, ObjectId),
    Item(ObjectId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionService {
    SetPixel,
    PutRecordInt,
    GetRecordInt,
    ReadResourceByte,
    CloseResource,
    DelayNanos,
    HostEcho,
}

impl SessionService {
    pub fn resolve(class: &[u8], name: &[u8], descriptor: &[u8]) -> Option<Self> {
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

    pub fn argument_count(self) -> usize {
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

pub trait SessionServiceHandler {
    fn now_nanos(&self) -> u64;
    fn key_repeat_supported(&self) -> bool {
        false
    }
    fn pointer_supported(&self) -> bool {
        true
    }
    /// Whether Nokia multipoint touch and gesture recognition are supported on this device profile.
    fn multitouch_supported(&self) -> bool {
        false
    }
    /// Optional host callback for Nokia `DeviceControl` light and vibration feedback.
    fn device_feedback(&self) -> Option<&dyn kilox_host::DeviceFeedback> {
        None
    }
    /// Optional host callback for Nokia `Clipboard.copyToClipboard`.
    fn host_clipboard(&self) -> Option<&dyn kilox_host::HostClipboard> {
        None
    }
    /// Returns the MIDP permission status without requesting user interaction.
    fn check_permission(&self, _permission: &[u16]) -> i32 {
        0
    }
    /// AAC playback support declared by the host. Unspecified hosts can consume
    /// exported AAC voices themselves.
    fn aac_playback_supported(&self) -> Option<bool> {
        None
    }
    /// Whether a host audio-capture adapter is attached (`supports.audio.capture`).
    fn audio_capture_supported(&self) -> bool {
        false
    }
    /// Whether a host camera/video-capture adapter is attached (`supports.video.capture`).
    fn video_capture_supported(&self) -> bool {
        false
    }
    /// Whether a host media recording backend is attached (`supports.recording`).
    fn media_recording_supported(&self) -> bool {
        false
    }
    fn audio_decoder(&self) -> Option<&dyn kilox_host::audio::AudioDecoder> {
        None
    }
    /// Optional host-provided virtual filesystem for JSR-75 `FileConnection`.
    fn vfs(&self) -> Option<&dyn kilox_host::VirtualFileSystem> {
        None
    }
    /// Mutable access to the optional host-provided virtual filesystem.
    fn vfs_mut(&mut self) -> Option<&mut dyn kilox_host::VirtualFileSystem> {
        None
    }
    fn http_request(
        &mut self,
        _request: &kilox_host::HttpRequest,
    ) -> Result<kilox_host::HttpResponse, kilox_host::HttpTransportError> {
        Err(kilox_host::HttpTransportError::Denied)
    }
    /// The result borrows session state and uses Java modified UTF-8.
    fn system_property(&self, _key: &[u16]) -> Option<&[u8]> {
        None
    }
    fn current_time_millis(&self) -> Option<i64> {
        None
    }
    fn ui_input(&self) -> Option<kilox_host::InputEvent> {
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
    fn rms_records(&self) -> Option<&crate::records::SessionRecords> {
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

    fn app_property(&self, _key: &[u16]) -> Option<&str> {
        None
    }

    fn platform_request(
        &mut self,
        _url: &[u16],
    ) -> Result<Option<kilox_host::PlatformRequestDisposition>, ExecutionError> {
        Ok(None)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MidletNotification {
    Paused,
    Destroyed,
    ResumeRequested,
}

impl MidletNotification {
    pub fn resolve(name: &[u8], descriptor: &[u8]) -> Option<Self> {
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

pub fn is_midlet_app_property(name: &[u8], descriptor: &[u8]) -> bool {
    name == b"getAppProperty" && descriptor == b"(Ljava/lang/String;)Ljava/lang/String;"
}

pub fn is_midlet_platform_request(name: &[u8], descriptor: &[u8]) -> bool {
    name == b"platformRequest" && descriptor == b"(Ljava/lang/String;)Z"
}

pub fn references_midlet_platform_request(classes: &[ClassFile<'_>]) -> bool {
    classes.iter().any(|class| {
        class.constant_pool.iter().any(|constant| {
            let Constant::NameAndType {
                name_index,
                descriptor_index,
            } = constant
            else {
                return false;
            };
            class.utf8_bytes(*name_index) == Some(b"platformRequest")
                && class.utf8_bytes(*descriptor_index) == Some(b"(Ljava/lang/String;)Z")
        })
    })
}

pub enum SessionCallOutcome {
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
    /// A linker or verifier invariant failed after validation.
    InternalInvariant(&'static str),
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
pub struct HostIdentity(pub [u8; 16]);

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
    pub owner: HostIdentity,
    pub activation: HostIdentity,
    pub sequence: u64,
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
    Execution(ExecutionError),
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

pub enum RmsMutation<'a> {
    Create(&'a str),
    DeleteStore(&'a str),
    Add(&'a str, &'a [u8]),
    Set(&'a str, u32, &'a [u8]),
    DeleteRecord(&'a str, u32),
}

pub enum RmsServiceError {
    Unavailable,
    Record(RecordError),
    Commit,
}

impl OwnedCallbackArgument {
    #[doc(hidden)]
    pub fn into_frame_arguments(self) -> (&'static [u8], [Value; 3], usize) {
        match self {
            Self::None => (b"()V", [Value::Null; 3], 0),
            Self::Int(value) => (b"(I)V", [Value::Int(value), Value::Null, Value::Null], 1),
            Self::Boolean(value) => (
                b"(Z)V",
                [Value::Int(i32::from(value)), Value::Null, Value::Null],
                1,
            ),
            Self::IntPair(first, second) => (
                b"(II)V",
                [Value::Int(first), Value::Int(second), Value::Null],
                2,
            ),
            Self::Graphics(id) => (
                b"(Ljavax/microedition/lcdui/Graphics;)V",
                [Value::Object(id), Value::Null, Value::Null],
                1,
            ),
            Self::GraphicsSize(id, width, height) => (
                b"(Ljavax/microedition/lcdui/Graphics;II)V",
                [Value::Object(id), Value::Int(width), Value::Int(height)],
                3,
            ),
            Self::Item(id) => (
                b"(Ljavax/microedition/lcdui/Item;)V",
                [Value::Object(id), Value::Null, Value::Null],
                1,
            ),
            Self::Command(command, canvas) => (
                b"(Ljavax/microedition/lcdui/Command;Ljavax/microedition/lcdui/Displayable;)V",
                [Value::Object(command), Value::Object(canvas), Value::Null],
                2,
            ),
        }
    }
}
