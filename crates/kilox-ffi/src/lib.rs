// SPDX-License-Identifier: GPL-3.0-only
//! Safe, host-neutral embedding facade for Kilox.
//!
//! Designed as a thin, `'static + Send`, zero-filesystem boundary ready to be
//! exposed through UniFFI (Kotlin/Swift), `wasm-bindgen`, or C-ABI shims.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

use std::fmt;

pub use kilox::session::DeviceProfile;
pub use kilox::snapshot::{SnapshotError, SNAPSHOT_SCHEMA_VERSION};
pub use kilox_audio::SoundBank;
pub use kilox_host::{
    DeviceFeedback, HostClipboard, MemoryVfs, MultiPointerInput, VfsAccess, VfsLimits, VfsRoot,
    VirtualFileSystem, DEFAULT_ROOT_QUOTA_BYTES,
};

use kilox::execution::{
    ExecutionError, HostObjectHandle, SchedulerActivationError, SchedulerHostPrecondition,
    SchedulerRunStop, MAX_RUN_STEPS,
};
use kilox::session::{
    MidletError, MidletFault, MidletLimits, MidletRuntime, MidletState, RecordSlotError,
    RecordStorage, TimelineError,
};
use kilox_audio::{
    AudioError, AudioMixer, AudioRenderer, MidiVoiceInput, PcmVoiceInput, PlaybackFailure,
};
use kilox_host::{
    KeyInput, PlatformRequest, PlatformRequestError, PlatformRequestPolicy, Point, PointerInput,
    Renderer3d, Surface, SurfaceError, TimedInput,
};

const DEFAULT_BOOT_BUDGET: usize = 500_000;
const DEFAULT_FRAME_BUDGET: usize = 250_000;
const DEFAULT_AUDIO_SAMPLE_RATE_HZ: u32 = 44_100;

/// Host configuration installed before any guest bytecode executes.
#[non_exhaustive]
pub struct EngineConfig {
    /// Archive and heap ceilings. The default uses the desktop `Large` heap preset.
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
    /// Mixer output rate in Hz, with a minimum of 8,000.
    pub audio_sample_rate_hz: u32,
    /// Optional durable storage to load before startup.
    pub record_storage: Option<Box<dyn RecordStorage>>,
    /// Optional in-memory SoundFont for MIDI playback.
    pub sound_bank: Option<SoundBank>,
    /// Optional 3D backend. The VM otherwise uses its software renderer.
    pub renderer_3d: Option<Box<dyn Renderer3d>>,
    /// Optional host callback for Nokia `DeviceControl` light and vibration feedback.
    pub device_feedback: Option<Box<dyn DeviceFeedback>>,
    /// Optional host callback for Nokia `Clipboard.copyToClipboard`.
    pub clipboard: Option<Box<dyn HostClipboard>>,
    /// Optional virtual filesystem for sandboxed JSR-75 `FileConnection`.
    pub vfs: Option<Box<dyn VirtualFileSystem>>,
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
            record_storage: None,
            sound_bank: None,
            renderer_3d: None,
            device_feedback: None,
            clipboard: None,
            vfs: None,
        }
    }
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

/// Summary returned by [`KiloxEngine::step_frame`].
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
    /// Whether any guest audio voice is currently active.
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
    /// Durable RMS storage attachment error.
    Storage(RecordSlotError),
    /// SoundFont or software audio mixer error.
    Audio(AudioError),
    /// The VM could not queue a terminal audio playback failure for the guest.
    PlaybackReport(ExecutionError),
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
            Self::InvalidLocale => f.write_str("invalid MIDP locale"),
            Self::Storage(err) => write!(f, "record storage error: {err:?}"),
            Self::Audio(err) => write!(f, "audio error: {err}"),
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

/// Single-instance, `'static + Send` Kilox runtime and software audio facade.
pub struct KiloxEngine {
    runtime: MidletRuntime,
    mixer: AudioMixer,
    renderer: AudioRenderer,
    boot_budget: usize,
    frame_budget: usize,
    sample_rate_hz: u32,
    audio_players: Vec<HostObjectHandle>,
    paused_audio_failures: Vec<PlaybackFailure>,
    boot_phase: BootPhase,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BootPhase {
    Construct,
    Start,
    Ready,
}

impl BootPhase {
    fn to_byte(self) -> u8 {
        match self {
            Self::Construct => 0,
            Self::Start => 1,
            Self::Ready => 2,
        }
    }

    fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Construct),
            1 => Some(Self::Start),
            2 => Some(Self::Ready),
            _ => None,
        }
    }
}

impl KiloxEngine {
    /// Creates and boots the first MIDlet (`MIDlet-1`) from a JAR and optional JAD.
    pub fn create_runtime(
        jar_bytes: &[u8],
        jad_bytes: Option<&[u8]>,
        width: u32,
        height: u32,
    ) -> Result<Self, FfiError> {
        Self::create_runtime_with_options(
            jar_bytes,
            jad_bytes,
            1,
            width,
            height,
            DEFAULT_AUDIO_SAMPLE_RATE_HZ,
            DeviceProfile::Generic,
        )
    }

    /// Creates and boots a numbered MIDlet with explicit audio sample rate and device profile.
    pub fn create_runtime_with_options(
        jar_bytes: &[u8],
        jad_bytes: Option<&[u8]>,
        midlet_number: u16,
        width: u32,
        height: u32,
        audio_sample_rate_hz: u32,
        device_profile: DeviceProfile,
    ) -> Result<Self, FfiError> {
        let mut engine = Self::prepare_runtime(
            jar_bytes,
            jad_bytes,
            midlet_number,
            width,
            height,
            EngineConfig {
                device_profile,
                audio_sample_rate_hz,
                ..EngineConfig::default()
            },
        )?;
        engine.boot_immediately()?;
        Ok(engine)
    }

    /// Creates and boots a MIDlet directly by internal class name (e.g. `b"MyMidlet"`).
    pub fn create_runtime_for_class(
        jar_bytes: &[u8],
        class_name: &[u8],
        width: u32,
        height: u32,
    ) -> Result<Self, FfiError> {
        let mut engine = Self::prepare_runtime_for_class(
            jar_bytes,
            class_name,
            width,
            height,
            EngineConfig::default(),
        )?;
        engine.boot_immediately()?;
        Ok(engine)
    }

    /// Prepares a numbered MIDlet from a JAR and optional JAD without running guest code.
    pub fn prepare_runtime(
        jar_bytes: &[u8],
        jad_bytes: Option<&[u8]>,
        midlet_number: u16,
        width: u32,
        height: u32,
        config: EngineConfig,
    ) -> Result<Self, FfiError> {
        let surface = Surface::new(width, height, 0xff00_0000).map_err(FfiError::Surface)?;
        let runtime = MidletRuntime::new_from_package_with_limits(
            jar_bytes,
            jad_bytes,
            midlet_number,
            surface,
            config.limits,
        )
        .map_err(FfiError::Midlet)?;
        Self::configure(runtime, config)
    }

    /// Prepares a MIDlet by internal class name without running guest code.
    pub fn prepare_runtime_for_class(
        jar_bytes: &[u8],
        class_name: &[u8],
        width: u32,
        height: u32,
        config: EngineConfig,
    ) -> Result<Self, FfiError> {
        let surface = Surface::new(width, height, 0xff00_0000).map_err(FfiError::Surface)?;
        let runtime = MidletRuntime::new_with_limits(jar_bytes, class_name, surface, config.limits)
            .map_err(FfiError::Midlet)?;
        Self::configure(runtime, config)
    }

    fn configure(mut runtime: MidletRuntime, config: EngineConfig) -> Result<Self, FfiError> {
        runtime.set_device_profile(config.device_profile);
        runtime.set_key_repeat_supported(config.key_repeat_supported);
        runtime
            .set_locale(config.locale.as_deref())
            .map_err(|_| FfiError::InvalidLocale)?;
        if let Some(millis) = config.initial_wall_clock_millis {
            runtime.set_wall_clock_millis(millis);
        }
        runtime.set_aac_playback_supported(cfg!(feature = "aac"));
        if let Some(storage) = config.record_storage {
            runtime
                .attach_record_storage(storage)
                .map_err(FfiError::Storage)?;
        }
        if let Some(renderer) = config.renderer_3d {
            runtime.set_renderer_3d(renderer);
        }
        if let Some(feedback) = config.device_feedback {
            runtime.set_device_feedback_box(feedback);
        }
        if let Some(clipboard) = config.clipboard {
            runtime.set_clipboard_box(clipboard);
        }
        if let Some(vfs) = config.vfs {
            runtime.set_vfs_box(vfs);
        }
        let sample_rate_hz = config.audio_sample_rate_hz.max(8_000);
        let mixer = AudioMixer::new_buffered(sample_rate_hz, config.sound_bank);
        let renderer = mixer.renderer();
        Ok(Self {
            runtime,
            mixer,
            renderer,
            boot_budget: DEFAULT_BOOT_BUDGET,
            frame_budget: DEFAULT_FRAME_BUDGET,
            sample_rate_hz,
            audio_players: Vec::new(),
            paused_audio_failures: Vec::new(),
            boot_phase: BootPhase::Construct,
        })
    }

    fn boot_immediately(&mut self) -> Result<(), FfiError> {
        match self.boot(0)? {
            RunStatus::Complete => Ok(()),
            RunStatus::BudgetExhausted => Err(FfiError::BootIncomplete),
            RunStatus::Quiescent | RunStatus::Paused => Err(FfiError::BootWaiting),
        }
    }

    /// Runs startup after host configuration, advancing virtual time once by `dt_nanos`.
    ///
    /// The constructor and first AMS activation each have their own startup budget.
    /// Call again after a budget stop or when the host can advance time for a waiting
    /// guest. Ordinary frame stepping becomes available once startup is complete.
    pub fn boot(&mut self, dt_nanos: u64) -> Result<RunStatus, FfiError> {
        if self.boot_phase == BootPhase::Ready {
            return Ok(RunStatus::Complete);
        }
        self.flush_audio_failures()?;
        let mut status = self.run_slices(dt_nanos, self.boot_budget, true)?;
        if self.boot_phase == BootPhase::Construct
            && status == RunStatus::Complete
            && self.runtime.state() == Some(MidletState::Paused)
        {
            self.runtime.request_start().map_err(FfiError::Midlet)?;
            self.boot_phase = BootPhase::Start;
            status = self.run_slices(0, self.boot_budget, true)?;
        }
        self.sync_audio()?;
        if status == RunStatus::Complete {
            self.boot_phase = BootPhase::Ready;
        }
        Ok(status)
    }

    /// Sets the instruction budget per startup hook per [`Self::boot`] call, at least one step.
    pub fn set_boot_budget(&mut self, budget: usize) {
        self.boot_budget = budget.max(1);
    }

    fn run_slices(
        &mut self,
        elapsed_nanos: u64,
        mut budget: usize,
        stop_after_hook: bool,
    ) -> Result<RunStatus, FfiError> {
        let mut slice = budget.min(MAX_RUN_STEPS);
        // Drive once so further slices see the same clock and input frontier.
        let mut stop = self
            .runtime
            .drive(elapsed_nanos, slice)
            .map_err(FfiError::Midlet)?;
        loop {
            let status = match stop {
                SchedulerRunStop::Complete => RunStatus::Complete,
                SchedulerRunStop::Quiescent => RunStatus::Quiescent,
                SchedulerRunStop::Paused => return Ok(RunStatus::Paused),
                SchedulerRunStop::BudgetExhausted => RunStatus::BudgetExhausted,
                SchedulerRunStop::HostPrecondition(error) => {
                    return Err(FfiError::HostPrecondition(error))
                }
                SchedulerRunStop::ExecutionFailed(error) => {
                    return Err(FfiError::Midlet(MidletError::Fault(
                        MidletFault::Execution(error),
                    )));
                }
            };
            if stop_after_hook && self.runtime.pending_operation().is_none() {
                return Ok(RunStatus::Complete);
            }
            budget -= slice;
            if status != RunStatus::BudgetExhausted || budget == 0 {
                return Ok(status);
            }
            slice = budget.min(MAX_RUN_STEPS);
            stop = self.runtime.run(slice).map_err(FfiError::Midlet)?;
        }
    }

    /// Installs the policy for guest `platformRequest` calls, including during startup.
    pub fn set_platform_request_policy(&mut self, policy: impl PlatformRequestPolicy + 'static) {
        self.runtime.set_platform_request_policy(policy);
    }

    /// Installs an optional host callback for Nokia `DeviceControl` light and vibration feedback.
    pub fn set_device_feedback(&mut self, feedback: impl DeviceFeedback + 'static) {
        self.runtime.set_device_feedback(feedback);
    }

    /// Removes any attached device feedback callback.
    pub fn clear_device_feedback(&mut self) {
        self.runtime.clear_device_feedback();
    }

    /// Installs an optional host callback for Nokia `Clipboard.copyToClipboard`.
    pub fn set_clipboard(&mut self, clipboard: impl HostClipboard + 'static) {
        self.runtime.set_clipboard(clipboard);
    }

    /// Removes any attached clipboard callback.
    pub fn clear_clipboard(&mut self) {
        self.runtime.clear_clipboard();
    }

    /// Returns the latest guest platform request awaiting an after-exit decision.
    pub fn pending_platform_request(&self) -> Option<&PlatformRequest> {
        self.runtime.pending_platform_request()
    }

    /// Records the host decision on a request returned by [`Self::pending_platform_request`].
    pub fn acknowledge_platform_request(
        &mut self,
        sequence: u64,
        accepted: bool,
    ) -> Result<Option<PlatformRequest>, PlatformRequestError> {
        self.runtime
            .acknowledge_platform_request(sequence, accepted)
    }

    /// Queues the MIDlet's AMS activation hook. Drive it with [`Self::step_frame`].
    pub fn request_midlet_start(&mut self) -> Result<(), FfiError> {
        self.check_booted()?;
        self.runtime.request_start().map_err(FfiError::Midlet)
    }

    /// Queues the MIDlet's AMS pause hook while leaving emulation running.
    pub fn request_midlet_pause(&mut self) -> Result<(), FfiError> {
        self.check_booted()?;
        self.runtime.request_pause().map_err(FfiError::Midlet)
    }

    /// Queues the MIDlet's AMS destruction hook. Drive it with [`Self::step_frame`].
    pub fn request_midlet_destroy(&mut self, unconditional: bool) -> Result<(), FfiError> {
        self.check_booted()?;
        self.runtime
            .request_destroy(unconditional)
            .map_err(FfiError::Midlet)
    }

    fn check_booted(&self) -> Result<(), FfiError> {
        if self.boot_phase == BootPhase::Ready {
            Ok(())
        } else {
            Err(FfiError::NotBooted)
        }
    }

    /// Configures the maximum VM instruction budget executed per [`step_frame`](Self::step_frame).
    pub fn set_frame_budget(&mut self, budget: usize) {
        self.frame_budget = budget.max(1);
    }

    /// Attaches a host-provided durable RMS record storage backend.
    pub fn set_record_storage(
        &mut self,
        storage: Box<dyn RecordStorage>,
    ) -> Result<bool, FfiError> {
        self.runtime
            .attach_record_storage(storage)
            .map_err(FfiError::Storage)
    }

    /// Loads an in-memory SoundFont SF2 bank for MIDI synthesis.
    pub fn set_sound_bank_bytes(&mut self, sf2_bytes: &[u8]) -> Result<(), FfiError> {
        let bank = SoundBank::from_bytes(sf2_bytes).map_err(FfiError::Audio)?;
        self.flush_audio_failures()?;
        self.mixer = AudioMixer::new_buffered(self.sample_rate_hz, Some(bank));
        self.renderer = self.mixer.renderer();
        Ok(())
    }

    /// Advances the virtual clock by `dt_nanos`, runs within the frame budget,
    /// and synchronizes active audio voices into the software mixer.
    pub fn step_frame(&mut self, dt_nanos: u64) -> Result<FrameStep, FfiError> {
        self.check_booted()?;
        self.flush_audio_failures()?;
        let execution = self.run_slices(dt_nanos, self.frame_budget, false)?;
        let has_active_audio = self.sync_audio()?;
        let (width, height) = self.framebuffer_dimensions();
        Ok(FrameStep {
            state: EngineState::from(self.runtime.state()),
            execution,
            width,
            height,
            has_active_audio,
        })
    }

    /// Enqueues a logical J2ME key press or release at the current virtual clock instant.
    pub fn send_key(&mut self, key_code: i32, pressed: bool) -> Result<(), FfiError> {
        let now = self.runtime.session().timeline().now_nanos();
        let key = if pressed {
            KeyInput::Pressed(key_code)
        } else {
            KeyInput::Released(key_code)
        };
        self.runtime
            .enqueue_input(TimedInput { at_nanos: now, key })
            .map_err(FfiError::Timeline)
    }

    /// Enqueues a host repeat for a key that is still held.
    pub fn send_key_repeat(&mut self, key_code: i32) -> Result<(), FfiError> {
        let at_nanos = self.runtime.session().timeline().now_nanos();
        self.runtime
            .enqueue_input(TimedInput {
                at_nanos,
                key: KeyInput::Repeated(key_code),
            })
            .map_err(FfiError::Timeline)
    }

    /// Activates a command on the foreground screen by zero-based visible slot.
    /// Returns `false` when there is no matching command that can be dispatched.
    pub fn activate_visible_command(&mut self, slot: usize) -> Result<bool, FfiError> {
        let scheduler = self.runtime.session().scheduler();
        let Some(displayable) = scheduler.current_displayable() else {
            return Ok(false);
        };
        let Some(command) = scheduler
            .visible_commands()
            .nth(slot)
            .map(|command| command.handle)
        else {
            return Ok(false);
        };
        match self.runtime.activate_command(displayable, command) {
            Ok(()) => Ok(true),
            Err(MidletError::Activation(SchedulerActivationError::InvalidContext)) => Ok(false),
            Err(error) => Err(FfiError::Midlet(error)),
        }
    }

    /// Enqueues a logical pointer press, drag, or release at `(x, y)`.
    pub fn send_pointer(&mut self, x: i32, y: i32, action: PointerAction) -> Result<(), FfiError> {
        let now = self.runtime.session().timeline().now_nanos();
        let point = Point { x, y };
        let pointer = match action {
            PointerAction::Pressed => PointerInput::Pressed(point),
            PointerAction::Dragged => PointerInput::Dragged(point),
            PointerAction::Released => PointerInput::Released(point),
        };
        self.runtime
            .enqueue_pointer(now, pointer)
            .map_err(FfiError::Timeline)
    }

    /// Enqueues a logical multi-touch pointer transition for `pointer_id` at `(x, y)`.
    ///
    /// Pointer `0` also drives standard MIDP `Canvas.pointer*` callbacks, while all
    /// pointers drive Nokia `MultipointTouch` and `GestureRegistrationManager` on
    /// `DeviceProfile::NokiaTouch`.
    pub fn send_multi_pointer(
        &mut self,
        pointer_id: i32,
        x: i32,
        y: i32,
        action: PointerAction,
    ) -> Result<(), FfiError> {
        let now = self.runtime.session().timeline().now_nanos();
        let point = Point { x, y };
        let pointer = match action {
            PointerAction::Pressed => PointerInput::Pressed(point),
            PointerAction::Dragged => PointerInput::Dragged(point),
            PointerAction::Released => PointerInput::Released(point),
        };
        self.runtime
            .enqueue_multi_pointer(
                now,
                MultiPointerInput {
                    pointer_id,
                    pointer,
                },
            )
            .map_err(FfiError::Timeline)
    }

    /// Pauses VM execution and silences active audio playback.
    pub fn pause(&mut self) {
        self.runtime.pause();
        self.paused_audio_failures
            .extend(self.mixer.suspend_voices());
    }

    /// Resumes VM execution after [`pause`](Self::pause).
    pub fn resume(&mut self) {
        self.runtime.resume();
    }

    /// Returns the current logical framebuffer pixels in row-major `0xAARRGGBB` format.
    pub fn framebuffer_argb(&self) -> &[u32] {
        self.framebuffer_surface()
            .map(Surface::pixels)
            .unwrap_or(&[])
    }

    /// Borrows the last completed CPU frame when available without a readback.
    pub fn framebuffer_surface(&self) -> Option<&Surface> {
        self.runtime.session().presented_surface()
    }

    /// Returns the logical framebuffer `(width, height)` in pixels.
    pub fn framebuffer_dimensions(&self) -> (u32, u32) {
        self.runtime
            .session()
            .presented_surface()
            .map(Surface::dimensions)
            .unwrap_or((0, 0))
    }

    /// Renders interleaved stereo `i16` PCM audio into `out_interleaved_stereo`.
    ///
    /// Returns the number of stereo frames written (`out_interleaved_stereo.len() / 2`).
    pub fn pull_audio_pcm(&mut self, out_interleaved_stereo: &mut [i16]) -> usize {
        self.renderer
            .render_interleaved_i16(out_interleaved_stereo, 2);
        out_interleaved_stereo.len() / 2
    }

    /// Returns the SHA-256 package digest identifying the loaded JAR.
    pub fn package_digest(&self) -> &[u8; 32] {
        self.runtime.package_digest()
    }

    /// Returns whether startup (`<init>` + first `startApp`) is still in progress.
    pub fn is_booting(&self) -> bool {
        self.boot_phase != BootPhase::Ready
    }

    /// Captures a complete binary save state of this engine (VM heap, threads,
    /// UI framebuffer, RMS records, virtual clock, lifecycle, and boot phase).
    pub fn save_state(&mut self) -> Result<Vec<u8>, FfiError> {
        let mut out = Vec::new();
        self.save_state_into(&mut out)?;
        Ok(out)
    }

    /// Captures a complete binary save state into a caller-reusable buffer.
    pub fn save_state_into(&mut self, out: &mut Vec<u8>) -> Result<(), FfiError> {
        self.runtime
            .save_engine_snapshot_into(self.boot_phase.to_byte(), out)
            .map_err(FfiError::Snapshot)
    }

    /// Restores a previously saved engine state atomically.
    ///
    /// Rejects corrupt, truncated, mismatched-version, mismatched-package, or
    /// mismatched-program snapshots without modifying the live engine. On
    /// success, resets derived host audio/3D caches and re-synchronizes audio.
    pub fn load_state(&mut self, bytes: &[u8]) -> Result<(), FfiError> {
        let tag = self
            .runtime
            .restore_engine_snapshot(bytes, |byte| BootPhase::from_byte(byte).is_some())
            .map_err(FfiError::Snapshot)?;
        let phase =
            BootPhase::from_byte(tag).ok_or(FfiError::Snapshot(SnapshotError::CorruptData))?;
        self.boot_phase = phase;
        self.mixer.reset_voices();
        self.audio_players.clear();
        self.paused_audio_failures.clear();
        let _ = self.sync_audio()?;
        Ok(())
    }

    fn flush_audio_failures(&mut self) -> Result<(), FfiError> {
        self.runtime.acknowledge_midi_delivery(|player| {
            self.mixer.delivered_midi_sequence(player.logical_id())
        });
        let pending = std::mem::take(&mut self.paused_audio_failures);
        self.report_audio_failures(&[], pending)?;
        if self.audio_players.is_empty() {
            return Ok(());
        }
        self.report_audio_failures(&[], self.mixer.take_playback_failures())
    }

    fn report_audio_failures(
        &mut self,
        current: &[HostObjectHandle],
        failures: Vec<PlaybackFailure>,
    ) -> Result<(), FfiError> {
        for failure in failures {
            if let Some(&player) = current
                .iter()
                .chain(&self.audio_players)
                .find(|player| player.logical_id() == failure.handle)
            {
                self.runtime
                    .report_audio_playback_failure(player)
                    .map_err(FfiError::PlaybackReport)?;
            }
        }
        Ok(())
    }

    fn sync_audio(&mut self) -> Result<bool, FfiError> {
        if self.runtime.session().is_paused() {
            self.report_audio_failures(&[], self.mixer.suspend_voices())?;
            self.audio_players.clear();
            return Ok(false);
        }
        let mut players = Vec::new();
        let pcm: Vec<PcmVoiceInput<'_>> = self
            .runtime
            .session()
            .playing_audio()
            .map(|voice| PcmVoiceInput {
                handle: voice.player.logical_id(),
                sample_rate_hz: voice.sample_rate_hz,
                channels: voice.channels,
                samples: voice.samples,
                frame: voice.frame,
                remaining_passes: voice.remaining_passes,
                volume: voice.volume,
                speed_milli: voice.speed_milli,
                pitch_milli: voice.pitch_milli,
            })
            .collect();
        let midi: Vec<MidiVoiceInput<'_>> = self
            .runtime
            .session()
            .playing_midi()
            .map(|voice| MidiVoiceInput {
                handle: voice.player.logical_id(),
                smf_bytes: voice.smf_bytes,
                content_hash: voice.content_hash,
                position_nanos: voice.position_nanos,
                duration_nanos: voice.duration_nanos,
                remaining_passes: voice.remaining_passes,
                volume: voice.volume,
                speed_milli: voice.speed_milli,
                pitch_milli: voice.pitch_milli,
                live_events: voice.live_events,
            })
            .collect();
        let mp3: Vec<kilox_audio::Mp3VoiceInput<'_>> = self
            .runtime
            .session()
            .playing_mp3()
            .map(|voice| {
                players.push(voice.player);
                kilox_audio::Mp3VoiceInput {
                    handle: voice.player.logical_id(),
                    mp3_bytes: voice.mp3_bytes,
                    content_hash: voice.content_hash,
                    sample_rate_hz: voice.sample_rate_hz,
                    channels: voice.channels,
                    position_nanos: voice.position_nanos,
                    duration_nanos: voice.duration_nanos,
                    remaining_passes: voice.remaining_passes,
                    volume: voice.volume,
                    speed_milli: voice.speed_milli,
                    pitch_milli: voice.pitch_milli,
                }
            })
            .collect();
        let aac: Vec<kilox_audio::AacVoiceInput<'_>> = self
            .runtime
            .session()
            .playing_aac()
            .map(|voice| {
                players.push(voice.player);
                kilox_audio::AacVoiceInput {
                    handle: voice.player.logical_id(),
                    aac_bytes: voice.aac_bytes,
                    content_hash: voice.content_hash,
                    sample_rate_hz: voice.sample_rate_hz,
                    channels: voice.channels,
                    is_isobmff: voice.is_isobmff,
                    position_nanos: voice.position_nanos,
                    duration_nanos: voice.duration_nanos,
                    remaining_passes: voice.remaining_passes,
                    volume: voice.volume,
                    speed_milli: voice.speed_milli,
                    pitch_milli: voice.pitch_milli,
                }
            })
            .collect();
        let live_midi: Vec<kilox_audio::LiveMidiVoiceInput<'_>> = self
            .runtime
            .session()
            .playing_live_midi()
            .map(|voice| kilox_audio::LiveMidiVoiceInput {
                handle: voice.player.logical_id(),
                events: voice.events,
                volume: voice.volume,
                pitch_milli: voice.pitch_milli,
            })
            .collect();
        let uncompressed_active = !pcm.is_empty() || !midi.is_empty() || !live_midi.is_empty();
        let failures = self
            .mixer
            .sync_voices_report_failures(&pcm, &midi, &mp3, &aac, &live_midi);
        let compressed_active = if failures.is_empty() {
            !players.is_empty()
        } else {
            self.report_audio_failures(&players, failures)?;
            self.runtime.session().playing_mp3().next().is_some()
                || self.runtime.session().playing_aac().next().is_some()
        };
        self.audio_players = players;
        Ok(uncompressed_active || compressed_active)
    }
}

#[cfg(test)]
mod tests;
