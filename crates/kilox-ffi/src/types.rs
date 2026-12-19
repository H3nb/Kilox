// SPDX-License-Identifier: MPL-2.0

use std::fmt;

use kilox::execution::{ExecutionError, SchedulerHostPrecondition};
use kilox::session::{
    DeviceProfile, MidletError, MidletLimits, MidletState, RecordSlotError, RecordStorage,
    TimelineError,
};
use kilox::snapshot::SnapshotError;
use kilox_audio::{AudioError, SoundBank};
use kilox_host::{
    DeviceFeedback, HostClipboard, HttpTransport, Renderer3d, SocketTransport, SurfaceError,
    VirtualFileSystem,
};

pub(super) const DEFAULT_AUDIO_SAMPLE_RATE_HZ: u32 = 44_100;

/// Host configuration installed before any guest bytecode executes.
#[non_exhaustive]
pub struct EngineConfig {
    /// Archive, heap, and RMS ceilings. The default uses the frontend `Large` heap and RMS presets.
    pub limits: MidletLimits,
    /// Identity supplied to guest system property queries.
    pub device_profile: DeviceProfile,
    /// Whether the host supplies held-key repeats through `send_key_repeat`.
    pub key_repeat_supported: bool,
    /// Initial signed Unix epoch milliseconds. The guest defaults to epoch zero.
    pub initial_wall_clock_millis: Option<i64>,
    /// MIDP locale. Absent or ASCII-blank values use `en-US`. Underscores become
    /// hyphens and language/country codes use MIDP casing. Malformed values
    /// return [`FfiError::InvalidLocale`] during preparation.
    pub locale: Option<String>,
    /// Requested output rate in Hz, clamped to 8,000..=192,000 (default 44,100).
    pub audio_sample_rate_hz: u32,
    /// Synthesizer polyphony and effects, including the low-spec preset.
    pub midi_config: crate::MidiSynthConfig,
    /// Optional durable storage to load before startup.
    pub record_storage: Option<Box<dyn RecordStorage>>,
    /// SoundFont selected by the host for MIDI synthesis. The default is
    /// None, even with the default-soundfont feature. Other PCM sources
    /// remain available without a bank. Prepare the bank off the audio thread.
    pub sound_bank: Option<SoundBank>,
    /// Optional 3D backend. The VM otherwise uses its software renderer.
    pub renderer_3d: Option<Box<dyn Renderer3d>>,
    /// Optional host callback for Nokia `DeviceControl` light and vibration feedback.
    pub device_feedback: Option<Box<dyn DeviceFeedback>>,
    /// Optional host callback for Nokia `Clipboard.copyToClipboard`.
    pub clipboard: Option<Box<dyn HostClipboard>>,
    /// Optional virtual filesystem for sandboxed JSR-75 `FileConnection`.
    pub vfs: Option<Box<dyn VirtualFileSystem>>,
    /// Optional host-provided HTTP transport for `HttpConnection`.
    pub http_transport: Option<Box<dyn HttpTransport>>,
    /// Optional host-provided client socket transport for `socket://host:port`.
    pub socket_transport: Option<Box<dyn SocketTransport>>,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            limits: MidletLimits::frontend_defaults(),
            device_profile: DeviceProfile::default(),
            key_repeat_supported: true,
            initial_wall_clock_millis: None,
            locale: None,
            audio_sample_rate_hz: DEFAULT_AUDIO_SAMPLE_RATE_HZ,
            midi_config: Default::default(),
            record_storage: None,
            sound_bank: None,
            renderer_3d: None,
            device_feedback: None,
            clipboard: None,
            vfs: None,
            http_transport: None,
            socket_transport: None,
        }
    }
}

/// Current SDK features and host configuration. Query again after changing services.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Capabilities {
    pub device_profile: DeviceProfile,
    /// AAC playback advertised to the guest by this build.
    pub aac: bool,
    /// This build includes an optional SoundFont.
    pub bundled_soundfont: bool,
    /// The mixer has a bank selected. This does not guarantee audible samples.
    pub sound_bank_selected: bool,
    /// A host renderer was installed instead of the default software renderer.
    pub custom_renderer_3d: bool,
    /// A completed CPU surface is currently borrowable without readback.
    pub cpu_frame_available: bool,
    pub services: crate::HostServices,
}

/// Pointer transition kind forwarded from a host frontend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PointerAction {
    /// Touch or mouse button pressed at `(x, y)`.
    Pressed,
    /// Active touch or mouse pointer dragged to `(x, y)`.
    Dragged,
    /// Touch or mouse button released at `(x, y)`.
    Released,
}

/// High-level MIDlet lifecycle state reported after each frame step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum EngineState {
    /// Constructor has not completed yet.
    Booting,
    /// MIDlet is paused.
    Paused,
    /// MIDlet is active and running.
    Active,
    /// MIDlet has exited cleanly or been destroyed.
    Destroyed,
}

impl From<Option<MidletState>> for EngineState {
    fn from(value: Option<MidletState>) -> Self {
        match value {
            None => Self::Booting,
            Some(MidletState::Paused) => Self::Paused,
            Some(MidletState::Active) => Self::Active,
            Some(MidletState::Destroyed) => Self::Destroyed,
            Some(_) => Self::Active,
        }
    }
}

/// Why a budgeted call returned to the embedding host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RunStatus {
    /// Startup finished, or there are no remaining guest contexts for this frame.
    Complete,
    /// The guest has blocked contexts and no code is currently runnable.
    Quiescent,
    /// The configured execution budget was used. Another call can continue.
    BudgetExhausted,
    /// Emulation is paused by the host.
    Paused,
}

/// Summary returned by [`crate::KiloxEngine::advance`] or [`crate::KiloxEngine::step_frame`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameStep {
    /// Current MIDlet lifecycle state after stepping.
    pub state: EngineState,
    /// Scheduler status after the frame's execution budget.
    pub execution: RunStatus,
    /// Logical framebuffer width in pixels.
    pub width: u32,
    /// Logical framebuffer height in pixels.
    pub height: u32,
    /// Reports active guest voices at synchronization, including MIDI without
    /// a bank. PCM can still be silent. Pull samples to measure the output.
    pub has_active_audio: bool,
}

/// Errors returned by the Kilox embedding facade.
#[derive(Debug)]
#[non_exhaustive]
pub enum FfiError {
    /// Invalid framebuffer dimensions or pixel buffer allocation failure.
    Surface(SurfaceError),
    /// MIDlet package validation, boot, or execution error.
    Midlet(MidletError),
    /// Guest input queue or virtual clock error.
    Timeline(TimelineError),
    /// The requested host locale cannot be represented as an ASCII MIDP locale.
    InvalidLocale,
    /// Icon retrieval was given a different JAR.
    PackageMismatch,
    /// Durable RMS storage attachment error.
    Storage(RecordSlotError),
    /// SoundFont or software audio mixer error.
    Audio(AudioError),
    /// The VM could not queue a terminal audio playback failure for the guest.
    PlaybackReport(ExecutionError),
    /// Explicit CPU readback failed. The host can retry or present the resident frame.
    Readback(ExecutionError),
    /// Convenience startup used its execution budget before finishing.
    BootIncomplete,
    /// Convenience startup needs another host call to continue.
    BootWaiting,
    /// The scheduler could not execute an operation without the required host state.
    HostPrecondition(SchedulerHostPrecondition),
    /// The engine has been prepared and still needs to complete startup.
    NotBooted,
    /// Save-state encoding or restore failed; the running engine was not modified.
    Snapshot(SnapshotError),
}

impl fmt::Display for FfiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Surface(err) => write!(f, "surface error: {err}"),
            Self::Midlet(err) => write!(f, "MIDlet runtime error: {err:?}"),
            Self::Timeline(err) => write!(f, "timeline/input error: {err:?}"),
            Self::PackageMismatch => f.write_str("JAR differs from inspected package"),
            Self::InvalidLocale => f.write_str("invalid MIDP locale"),
            Self::Storage(err) => write!(f, "record storage error: {err:?}"),
            Self::Audio(err) => write!(f, "audio error: {err}"),
            Self::Readback(err) => write!(f, "frame readback failed: {err:?}"),
            Self::PlaybackReport(err) => {
                write!(f, "could not deliver audio playback failure: {err:?}")
            }
            Self::BootIncomplete => f.write_str("MIDlet did not finish startup within budget"),
            Self::BootWaiting => f.write_str("MIDlet startup is waiting for guest progress"),
            Self::HostPrecondition(err) => write!(f, "VM host precondition failed: {err:?}"),
            Self::NotBooted => f.write_str("MIDlet has not completed startup"),
            Self::Snapshot(err) => write!(f, "snapshot error: {err}"),
        }
    }
}

impl std::error::Error for FfiError {}
