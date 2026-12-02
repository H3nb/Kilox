// SPDX-License-Identifier: GPL-3.0-only
//! Safe, host-neutral embedding facade for Kilox.
//!
//! Designed as a thin, `'static + Send`, zero-filesystem boundary ready to be
//! exposed through UniFFI (Kotlin/Swift), `wasm-bindgen`, or C-ABI shims.

#![forbid(unsafe_code)]

use std::fmt;

use kilox::session::{
    DeviceProfile, MidletError, MidletLimits, MidletRuntime, MidletState, RecordSlotError,
    RecordStorage, TimelineError,
};
use kilox_audio::{
    AudioError, AudioMixer, AudioRenderer, MidiVoiceInput, PcmVoiceInput, SoundBank,
};
use kilox_host::{KeyInput, Point, PointerInput, Surface, SurfaceError, TimedInput};

const DEFAULT_BOOT_BUDGET: usize = 500_000;
const DEFAULT_FRAME_BUDGET: usize = 250_000;
const DEFAULT_AUDIO_SAMPLE_RATE_HZ: u32 = 44_100;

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

/// Summary returned by [`KiloxEngine::step_frame`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameStep {
    /// Current MIDlet lifecycle state after stepping.
    pub state: EngineState,
    /// Logical framebuffer width in pixels.
    pub width: u32,
    /// Logical framebuffer height in pixels.
    pub height: u32,
    /// Whether any guest audio voice (PCM or MIDI) is currently active.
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
    /// Durable RMS storage attachment error.
    Storage(RecordSlotError),
    /// SoundFont or software audio mixer error.
    Audio(AudioError),
    /// MIDlet constructor did not finish within the startup step budget.
    BootIncomplete,
}

impl fmt::Display for FfiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Surface(err) => write!(f, "surface error: {err}"),
            Self::Midlet(err) => write!(f, "MIDlet runtime error: {err:?}"),
            Self::Timeline(err) => write!(f, "timeline/input error: {err:?}"),
            Self::Storage(err) => write!(f, "record storage error: {err:?}"),
            Self::Audio(err) => write!(f, "audio error: {err}"),
            Self::BootIncomplete => f.write_str("MIDlet did not finish startup within budget"),
        }
    }
}

impl std::error::Error for FfiError {}

/// Single-instance, `'static + Send` Kilox runtime and software audio facade.
pub struct KiloxEngine {
    runtime: MidletRuntime,
    mixer: AudioMixer,
    renderer: AudioRenderer,
    frame_budget: usize,
    sample_rate_hz: u32,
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
        let surface = Surface::new(width, height, 0xff00_0000).map_err(FfiError::Surface)?;
        let limits = MidletLimits::default();
        let mut runtime = MidletRuntime::new_from_package_with_limits(
            jar_bytes,
            jad_bytes,
            midlet_number,
            surface,
            limits,
        )
        .map_err(FfiError::Midlet)?;
        runtime.set_device_profile(device_profile);
        Self::boot_and_wrap(runtime, audio_sample_rate_hz)
    }

    /// Creates and boots a MIDlet directly by internal class name (e.g. `b"MyMidlet"`).
    pub fn create_runtime_for_class(
        jar_bytes: &[u8],
        class_name: &[u8],
        width: u32,
        height: u32,
    ) -> Result<Self, FfiError> {
        let surface = Surface::new(width, height, 0xff00_0000).map_err(FfiError::Surface)?;
        let limits = MidletLimits::default();
        let runtime = MidletRuntime::new_with_limits(jar_bytes, class_name, surface, limits)
            .map_err(FfiError::Midlet)?;
        Self::boot_and_wrap(runtime, DEFAULT_AUDIO_SAMPLE_RATE_HZ)
    }

    fn boot_and_wrap(
        mut runtime: MidletRuntime,
        audio_sample_rate_hz: u32,
    ) -> Result<Self, FfiError> {
        runtime.run(DEFAULT_BOOT_BUDGET).map_err(FfiError::Midlet)?;
        match runtime.state() {
            Some(MidletState::Paused) => {
                runtime.request_start().map_err(FfiError::Midlet)?;
                runtime.run(DEFAULT_BOOT_BUDGET).map_err(FfiError::Midlet)?;
            }
            Some(MidletState::Active | MidletState::Destroyed) => {}
            None => return Err(FfiError::BootIncomplete),
            Some(_) => {}
        }
        let mixer = AudioMixer::new(audio_sample_rate_hz, None);
        let renderer = mixer.renderer();
        let sample_rate_hz = audio_sample_rate_hz.max(8_000);
        Ok(Self {
            runtime,
            mixer,
            renderer,
            frame_budget: DEFAULT_FRAME_BUDGET,
            sample_rate_hz,
        })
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
        self.mixer = AudioMixer::new(self.sample_rate_hz, Some(bank));
        self.renderer = self.mixer.renderer();
        Ok(())
    }

    /// Advances the virtual clock by `dt_nanos`, executes one bounded frame slice,
    /// and synchronizes active audio voices into the software mixer.
    pub fn step_frame(&mut self, dt_nanos: u64) -> Result<FrameStep, FfiError> {
        if self.runtime.state() != Some(MidletState::Destroyed) {
            self.runtime
                .drive(dt_nanos, self.frame_budget)
                .map_err(FfiError::Midlet)?;
        }
        let has_active_audio = self.sync_audio();
        let (width, height) = self.framebuffer_dimensions();
        Ok(FrameStep {
            state: EngineState::from(self.runtime.state()),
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

    /// Pauses VM execution and silences active audio playback.
    pub fn pause(&mut self) {
        self.runtime.pause();
        self.mixer.clear();
    }

    /// Resumes VM execution after [`pause`](Self::pause).
    pub fn resume(&mut self) {
        self.runtime.resume();
    }

    /// Returns the current logical framebuffer pixels in row-major `0xAARRGGBB` format.
    pub fn framebuffer_argb(&self) -> &[u32] {
        self.runtime
            .session()
            .presented_surface()
            .map(Surface::pixels)
            .unwrap_or(&[])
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

    fn sync_audio(&self) -> bool {
        if self.runtime.session().is_paused() {
            self.mixer.clear();
            return false;
        }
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
            .map(|voice| kilox_audio::Mp3VoiceInput {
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
            })
            .collect();
        let aac: Vec<kilox_audio::AacVoiceInput<'_>> = self
            .runtime
            .session()
            .playing_aac()
            .map(|voice| kilox_audio::AacVoiceInput {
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
        let active = !pcm.is_empty()
            || !midi.is_empty()
            || !mp3.is_empty()
            || !aac.is_empty()
            || !live_midi.is_empty();
        self.mixer
            .sync_voices_with_aac(&pcm, &midi, &mp3, &aac, &live_midi);
        active
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CANVAS_JAR: &[u8] = include_bytes!("../../../tests/fixtures/canvas-scene-45_3.jar");

    #[test]
    fn kilox_engine_is_send_and_static() {
        fn assert_send_static<T: Send + 'static>() {}
        assert_send_static::<KiloxEngine>();
    }

    #[test]
    fn end_to_end_ffi_smoke_steps_frames_input_and_audio() {
        let mut engine =
            KiloxEngine::create_runtime_for_class(CANVAS_JAR, b"CanvasSceneMidlet", 120, 160)
                .expect("engine should boot CanvasSceneMidlet");

        assert_eq!(engine.framebuffer_dimensions(), (120, 160));
        assert_eq!(engine.framebuffer_argb().len(), 120 * 160);

        engine.send_key(-5, true).unwrap();
        engine.send_key(-5, false).unwrap();
        engine.send_pointer(24, 32, PointerAction::Pressed).unwrap();
        engine.send_pointer(30, 40, PointerAction::Dragged).unwrap();
        engine
            .send_pointer(30, 40, PointerAction::Released)
            .unwrap();

        let step = engine.step_frame(16_666_667).unwrap();
        assert_eq!(step.width, 120);
        assert_eq!(step.height, 160);
        assert_ne!(step.state, EngineState::Booting);

        let mut pcm = [0i16; 256];
        let frames = engine.pull_audio_pcm(&mut pcm);
        assert_eq!(frames, 128);

        // Verify engine can be moved across threads cleanly.
        let handle = std::thread::spawn(move || {
            let next = engine.step_frame(16_666_667).unwrap();
            next.width == 120 && next.height == 160
        });
        assert!(handle.join().unwrap());
    }
}
