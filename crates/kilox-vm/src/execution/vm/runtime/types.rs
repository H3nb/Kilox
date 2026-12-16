// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use std::any::Any;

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
    pub(super) fn into_owned(
        self,
        scope: u64,
        environment: &ClassEnvironment,
    ) -> Result<OwnedCallbackArgument, SchedulerActivationError> {
        Ok(match self {
            Self::None => OwnedCallbackArgument::None,
            Self::Int(value) => OwnedCallbackArgument::Int(value),
            Self::Boolean(value) => OwnedCallbackArgument::Boolean(value),
            Self::IntPair(first, second) => OwnedCallbackArgument::IntPair(first, second),
            Self::Graphics(handle) if handle.scope == scope => {
                let descriptor = environment
                    .profile_factory
                    .bootstrap()
                    .graphics_callback_descriptor()
                    .ok_or(SchedulerActivationError::InvalidArgument)?;
                OwnedCallbackArgument::Reference(descriptor, handle.object_id)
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
    Reference(&'static [u8], ObjectId),
    ReferenceAndInts(&'static [u8], ObjectId, i32, i32),
    ReferencePair(&'static [u8], ObjectId, ObjectId),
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
    /// Whether the host supports multipoint touch.
    fn multitouch_supported(&self) -> bool {
        false
    }
    /// Optional host device feedback for lights and vibration.
    fn device_feedback(&self) -> Option<&dyn kilox_host::DeviceFeedback> {
        None
    }
    /// Optional host clipboard access.
    fn host_clipboard(&self) -> Option<&dyn kilox_host::HostClipboard> {
        None
    }
    /// Returns the application permission status without requesting user interaction.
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
    /// Optional host-provided virtual filesystem.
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
    /// Reports whether the attached HTTP transport supports non-blocking `start`/`poll`/`cancel`.
    fn http_supports_async(&self) -> bool {
        false
    }
    /// Starts a non-blocking HTTP request associated with the given guest connection `ObjectId`.
    fn http_start(
        &mut self,
        _connection: ObjectId,
        _request: &kilox_host::HttpRequest,
    ) -> Result<(), kilox_host::HttpTransportError> {
        Err(kilox_host::HttpTransportError::Denied)
    }
    /// Polls a non-blocking HTTP request associated with the given guest connection `ObjectId`.
    fn http_poll(&mut self, _connection: ObjectId) -> kilox_host::HttpPollResult {
        kilox_host::HttpPollResult::Ready(Err(kilox_host::HttpTransportError::Denied))
    }
    /// Cancels any pending non-blocking HTTP request for the given guest connection `ObjectId`.
    fn http_cancel(&mut self, _connection: ObjectId) {}
    /// Mutable access to the optional host-provided HTTP transport.
    fn http_transport_mut(&mut self) -> Option<&mut dyn kilox_host::HttpTransport> {
        None
    }
    /// Reports `Some(true)` when an attached HTTP transport supports `https://`,
    /// `Some(false)` when attached without TLS, or `None` when no HTTP transport is attached.
    fn http_supports_https(&self) -> Option<bool> {
        None
    }
    /// Optional host-provided client stream socket transport (`socket://host:port`).
    fn socket_transport(&self) -> Option<&dyn kilox_host::SocketTransport> {
        None
    }
    /// Mutable access to the optional host-provided client stream socket transport.
    fn socket_transport_mut(&mut self) -> Option<&mut dyn kilox_host::SocketTransport> {
        None
    }
    /// The result borrows session state and uses Java modified UTF-8.
    fn system_property(&self, _key: &[u16]) -> Option<&[u8]> {
        None
    }
    fn current_time_millis(&self) -> Option<i64> {
        None
    }
    /// Opt-in early stop in `run_with_session` when the sole runnable thread
    /// spins on `System.currentTimeMillis()` + `Thread.yield()`.
    fn stop_on_clock_spin(&self) -> bool {
        false
    }
    fn ui_input(&self) -> Option<kilox_host::InputEvent> {
        None
    }
    fn consume_ui_input(&mut self) {}
    fn resource_size(&self, _path: &str) -> Option<usize> {
        None
    }
    /// Inspect a bounded resource for allocation preflight. Implementations
    /// may hand the validated bytes to the matching read during dispatch.
    /// Failed reads are reported by dispatch in the usual exception order.
    fn preflight_resource(&self, path: String, limit: usize, inspect: &mut dyn FnMut(&[u8])) {
        if let Ok(Some(bytes)) = self.read_resource(&path, limit) {
            inspect(&bytes);
        }
    }
    fn read_resource(
        &self,
        _path: &str,
        _limit: usize,
    ) -> Result<Option<std::borrow::Cow<'_, [u8]>>, ExecutionError> {
        Err(ExecutionError::SessionServiceUnavailable)
    }
    /// Read-only session state supplied by the active profile's host.
    fn profile_state(&self) -> Option<&dyn Any> {
        None
    }

    /// Direct access when the host does not require a durable commit.
    fn profile_state_mut(&mut self) -> Option<&mut dyn Any> {
        None
    }

    /// Persist a staged copy of profile state before replacing the live state.
    fn commit_profile_state(&mut self, _candidate: &mut dyn Any) -> Result<(), ExecutionError> {
        Err(ExecutionError::SessionServiceUnavailable)
    }

    fn call(
        &mut self,
        service: SessionService,
        arguments: [i32; 3],
    ) -> Result<SessionCallOutcome, ExecutionError>;

    fn notify_application(
        &mut self,
        _notification: ApplicationNotification,
    ) -> Result<(), ExecutionError> {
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
#[non_exhaustive]
pub enum ApplicationNotification {
    Paused,
    Destroyed,
    ResumeRequested,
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
            Self::Reference(descriptor, id) => {
                (descriptor, [Value::Object(id), Value::Null, Value::Null], 1)
            }
            Self::ReferenceAndInts(descriptor, id, first, second) => (
                descriptor,
                [Value::Object(id), Value::Int(first), Value::Int(second)],
                3,
            ),
            Self::ReferencePair(descriptor, first, second) => (
                descriptor,
                [Value::Object(first), Value::Object(second), Value::Null],
                2,
            ),
        }
    }
}
