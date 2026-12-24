// SPDX-License-Identifier: MPL-2.0

mod audio;
mod events;
mod input;
#[cfg(feature = "workbench")]
mod workbench;
pub use events::{HostEvent, PlatformTicket};
mod ui;
mod video;
mod voices;
pub use audio::AudioPuller;
pub use ui::{CommandInfo, ScreenRevision, UiSnapshot};
mod boot;

use kilox::execution::HostObjectHandle;
use kilox::session::BootPhase;
use kilox::session::{MidletRuntime, RecordStorage};
use kilox_audio::{AudioMixer, AudioRenderer, PlaybackFailure};
use kilox_host::{
    DeviceFeedback, HostClipboard, HttpTransport, PlatformRequest, PlatformRequestError,
    PlatformRequestPolicy, SocketTransport, Surface,
};

use crate::types::{EngineState, FfiError, FrameStep};

/// Single-instance, `'static + Send` Kilox runtime and software audio facade.
pub struct KiloxEngine {
    pub(super) runtime: MidletRuntime,
    pub(super) mixer: AudioMixer,
    renderer: AudioRenderer,
    consumer: std::sync::Weak<()>,
    events: events::Events,
    boot_budget: usize,
    frame_budget: usize,
    sample_rate_hz: u32,
    custom_renderer_3d: bool,
    generation_base: u64,
    #[cfg(feature = "workbench")]
    workbench: workbench::State,
    midi_config: crate::MidiSynthConfig,
    audio_players: Vec<HostObjectHandle>,
    paused_audio_failures: Vec<PlaybackFailure>,
    boot_phase: BootPhase,
    restore_audio_warning: Option<FfiError>,
}

impl KiloxEngine {
    /// Installs the policy for guest `platformRequest` calls, including during startup.
    pub fn set_platform_request_policy(&mut self, policy: impl PlatformRequestPolicy + 'static) {
        self.events.queued_platform = false;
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

    /// Installs an explicit host-provided HTTP transport for `HttpConnection`.
    pub fn set_http_transport(&mut self, transport: impl HttpTransport + 'static) {
        self.runtime.set_http_transport(transport);
    }

    /// Removes any attached HTTP transport.
    pub fn clear_http_transport(&mut self) {
        self.runtime.clear_http_transport();
    }

    /// Installs an explicit host-provided client socket transport for `socket://host:port`.
    pub fn set_socket_transport(&mut self, transport: impl SocketTransport + 'static) {
        self.runtime.set_socket_transport(transport);
    }

    /// Removes any attached socket transport.
    pub fn clear_socket_transport(&mut self) {
        self.runtime.clear_socket_transport();
    }

    /// Returns the latest guest platform request awaiting an after-exit decision.
    pub fn pending_platform_request(&self) -> Option<&PlatformRequest> {
        self.runtime.pending_platform_request()
    }

    /// Legacy synchronous polling only. Raw guest sequences cannot identify a
    /// session across restores. Use [Self::pending_platform_ticket] and
    /// [Self::respond_platform_request] for deferred responses.
    pub fn acknowledge_platform_request(
        &mut self,
        sequence: u64,
        accepted: bool,
    ) -> Result<Option<PlatformRequest>, PlatformRequestError> {
        if self.events.restored_once || self.events.queued_platform {
            return Err(PlatformRequestError::StaleRequest);
        }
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

    /// Exports committed records in the package-bound host storage format.
    /// A lowercase package digest plus .rms is a host filename convention.
    pub fn export_rms_bytes(&self) -> Result<Vec<u8>, FfiError> {
        self.runtime.export_rms_bytes().map_err(FfiError::Storage)
    }

    /// Replaces records only on a freshly prepared, unattached engine before
    /// boot, pause or restore. Invalid imports leave current records intact.
    pub fn import_rms_bytes(&mut self, bytes: &[u8]) -> Result<(), FfiError> {
        self.runtime
            .import_rms_bytes(bytes)
            .map_err(FfiError::Storage)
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

    /// Runs one host tick. During startup this performs one [Self::boot] call,
    /// otherwise one [Self::step_frame]. The tick completing startup does not
    /// also step a frame. Inspect [Self::is_booting] even when the state is Active.
    /// After a wait, return to the host and supply elapsed time on the next tick.
    pub fn advance(&mut self, dt_nanos: u64) -> Result<FrameStep, FfiError> {
        if self.is_booting() {
            self.advance_boot(dt_nanos)
        } else {
            self.step_frame(dt_nanos)
        }
    }

    /// True after destruction and any pending cleanup hook have both finished.
    pub fn is_finished(&self) -> bool {
        self.runtime.state() == Some(kilox::session::MidletState::Destroyed)
            && self.runtime.pending_operation().is_none()
    }

    /// Advances the virtual clock by `dt_nanos`, runs within the frame budget,
    /// and synchronizes active audio voices into the software mixer.
    pub fn step_frame(&mut self, dt_nanos: u64) -> Result<FrameStep, FfiError> {
        self.check_booted()?;
        self.flush_audio_failures()?;
        let execution = self.run_slices(dt_nanos, self.frame_budget, false)?;
        self.finish_tick(execution)
    }

    fn finish_tick(&mut self, execution: crate::RunStatus) -> Result<FrameStep, FfiError> {
        self.expire_editor();
        let has_active_audio = self.sync_audio()?;
        let (width, height) = self.logical_size();
        Ok(FrameStep {
            state: EngineState::from(self.runtime.state()),
            execution,
            width,
            height,
            has_active_audio,
        })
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

    /// Effective stereo output rate after clamping to 8,000..=192,000 Hz.
    pub fn audio_sample_rate(&self) -> u32 {
        self.sample_rate_hz
    }

    /// Reports host attachments and selected features without triggering a readback.
    pub fn capabilities(&self) -> crate::Capabilities {
        crate::Capabilities {
            device_profile: self.runtime.device_profile(),
            aac: cfg!(feature = "aac"),
            bundled_soundfont: cfg!(feature = "default-soundfont"),
            sound_bank_selected: self.mixer.has_sound_bank(),
            custom_renderer_3d: self.custom_renderer_3d,
            cpu_frame_available: self.framebuffer_surface().is_some(),
            services: self.runtime.session().host_services(),
        }
    }

    /// CPU frame dimensions, or (0, 0) when unavailable. Use [Self::logical_size]
    /// for layout and input mapping.
    #[doc(hidden)]
    pub fn framebuffer_dimensions(&self) -> (u32, u32) {
        self.runtime
            .session()
            .presented_surface()
            .map(Surface::dimensions)
            .unwrap_or((0, 0))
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
            .save_frontend_snapshot_into(self.boot_phase, out)
            .map_err(FfiError::Snapshot)
    }

    /// Restores a previously saved engine state atomically.
    ///
    /// Rejects corrupt, truncated, mismatched-version, mismatched-package, or
    /// mismatched-program snapshots without modifying the live engine. On
    /// success, resets derived host audio/3D caches and re-synchronizes audio.
    /// A host audio failure after commit leaves the restore successful. Check
    /// [Self::take_restore_audio_warning] before the next successful restore.
    pub fn load_state(&mut self, bytes: &[u8]) -> Result<(), FfiError> {
        self.restore_with_audio(bytes, Self::sync_audio)
    }

    /// Takes any audio resynchronization error from the last committed restore.
    pub fn take_restore_audio_warning(&mut self) -> Option<FfiError> {
        self.restore_audio_warning.take()
    }

    pub(super) fn restore_with_audio(
        &mut self,
        bytes: &[u8],
        sync: impl FnOnce(&mut Self) -> Result<bool, FfiError>,
    ) -> Result<(), FfiError> {
        self.restore_filtered(bytes, |_| true, sync)
    }

    fn restore_filtered(
        &mut self,
        bytes: &[u8],
        accept: impl FnOnce(BootPhase) -> bool,
        sync: impl FnOnce(&mut Self) -> Result<bool, FfiError>,
    ) -> Result<(), FfiError> {
        let next_generation = self.frame_generation().wrapping_add(1);
        self.boot_phase = self
            .runtime
            .restore_frontend_snapshot(bytes, accept)
            .map_err(FfiError::Snapshot)?;
        self.generation_base = next_generation;
        self.events.restored();
        #[cfg(feature = "workbench")]
        {
            self.workbench.watch_epoch = self.workbench.watch_epoch.wrapping_add(1);
        }
        self.mixer.reset_voices();
        self.audio_players.clear();
        self.paused_audio_failures.clear();
        self.restore_audio_warning = sync(self).err();
        Ok(())
    }
}
