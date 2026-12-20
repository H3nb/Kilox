// SPDX-License-Identifier: MPL-2.0

use kilox::execution::{SchedulerRunStop, MAX_RUN_STEPS};
use kilox::session::{DeviceProfile, MidletError, MidletFault, MidletRuntime, MidletState};
use kilox_audio::AudioMixer;
use kilox_host::Surface;

use super::{BootPhase, KiloxEngine};
use crate::types::{EngineConfig, FfiError, RunStatus, DEFAULT_AUDIO_SAMPLE_RATE_HZ};

const DEFAULT_BOOT_BUDGET: usize = 2_000_000;
const DEFAULT_FRAME_BUDGET: usize = 250_000;

impl KiloxEngine {
    /// Creates and boots the first MIDlet (`MIDlet-1`) from a JAR and optional JAD.
    #[doc(hidden)]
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
    #[doc(hidden)]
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
    #[doc(hidden)]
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
        let custom_renderer_3d = config.renderer_3d.is_some();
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
        if let Some(http_transport) = config.http_transport {
            runtime.set_http_transport_box(http_transport);
        }
        if let Some(socket_transport) = config.socket_transport {
            runtime.set_socket_transport_box(socket_transport);
        }
        let sample_rate_hz = config.audio_sample_rate_hz.clamp(8_000, 192_000);
        Ok(Self::assemble(
            runtime,
            sample_rate_hz,
            config.sound_bank,
            config.midi_config,
            custom_renderer_3d,
        ))
    }

    pub(super) fn assemble(
        runtime: MidletRuntime,
        sample_rate_hz: u32,
        bank: Option<crate::SoundBank>,
        midi_config: crate::MidiSynthConfig,
        custom_renderer_3d: bool,
    ) -> Self {
        let mixer = AudioMixer::new_buffered_with_midi_config(sample_rate_hz, bank, midi_config);
        let renderer = mixer.renderer();
        Self {
            #[cfg(feature = "workbench")]
            workbench: Default::default(),
            midi_config,
            runtime,
            mixer,
            renderer,
            consumer: Default::default(),
            events: Default::default(),
            boot_budget: DEFAULT_BOOT_BUDGET,
            frame_budget: DEFAULT_FRAME_BUDGET,
            sample_rate_hz,
            custom_renderer_3d,
            generation_base: 1,
            audio_players: Vec::new(),
            paused_audio_failures: Vec::new(),
            boot_phase: BootPhase::Construct,
            restore_audio_warning: None,
        }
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
        self.advance_boot(dt_nanos).map(|tick| tick.execution)
    }

    pub(super) fn advance_boot(&mut self, dt_nanos: u64) -> Result<crate::FrameStep, FfiError> {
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
        let tick = self.finish_tick(status)?;
        if status == RunStatus::Complete {
            self.boot_phase = BootPhase::Ready;
        }
        Ok(tick)
    }

    /// Sets the instruction budget per startup hook per [`Self::boot`] call, at least one step.
    pub fn set_boot_budget(&mut self, budget: usize) {
        self.boot_budget = budget.max(1);
    }

    pub(super) fn run_slices(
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
}
