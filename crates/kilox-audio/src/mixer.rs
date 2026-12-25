// SPDX-License-Identifier: MPL-2.0
//! Real-time mixer state, Catmull-Rom PCM resampler with 8 kHz LPF, streaming MP3,
//! smooth gain ramping, and unified SF2 MIDI voice management.

mod dsp;
mod ready_pcm;
mod streams;
mod sync;
mod voices;

use std::sync::{Arc, Mutex};

use crate::live_midi::ActiveLiveMidi;
use crate::MidiSynthConfig;
use ready_pcm::ReadyPcm;
pub(crate) use streams::BufferedStreams;
use streams::Streams;

pub(crate) use self::dsp::{cubic_hermite, pitch_ratio, soft_clip, speed_pitch_ratio, GainRamp};
use self::dsp::{mono_i16, to_i16};
pub(crate) use self::sync::{
    delivered_midi_sequence, remove_bank, replace_bank, reset_voices, set_midi_config, sync_voices,
    take_playback_failures, SyncBatch,
};
use self::voices::{ActiveMidi, ActivePcm};

const MAX_PAUSED_MIDI: usize = 4;
const MIX_BLOCK_FRAMES: usize = 256;
const MIDI_RESUME_TOLERANCE_NANOS: u64 = 250_000_000;

pub(crate) struct MixerState {
    output_sample_rate_hz: u32,
    midi_config: MidiSynthConfig,
    pcm: Vec<ActivePcm>,
    midi: Vec<ActiveMidi>,
    paused_midi: Vec<ActiveMidi>,
    streams: Streams,
    buffered_streams: Vec<ReadyPcm>,
    live_midi: Vec<ActiveLiveMidi>,
    live_midi_suspended: bool,
    mix_left: [f32; MIX_BLOCK_FRAMES],
    mix_right: [f32; MIX_BLOCK_FRAMES],
}

impl MixerState {
    pub(crate) fn new(output_sample_rate_hz: u32, midi_config: MidiSynthConfig) -> Self {
        Self {
            output_sample_rate_hz,
            midi_config,
            pcm: Vec::new(),
            midi: Vec::new(),
            paused_midi: Vec::new(),
            streams: Streams::default(),
            buffered_streams: Vec::new(),
            live_midi: Vec::new(),
            live_midi_suspended: false,
            mix_left: [0.0; MIX_BLOCK_FRAMES],
            mix_right: [0.0; MIX_BLOCK_FRAMES],
        }
    }

    fn park_midi(&mut self, voice: ActiveMidi) -> Option<ActiveMidi> {
        if voice.finished {
            return Some(voice);
        }
        if let Some(slot) = self
            .paused_midi
            .iter_mut()
            .find(|p| p.handle == voice.handle && p.fingerprint == voice.fingerprint)
        {
            return Some(std::mem::replace(slot, voice));
        }
        let evicted = if self.paused_midi.len() >= MAX_PAUSED_MIDI {
            Some(self.paused_midi.remove(0))
        } else {
            None
        };
        self.paused_midi.push(voice);
        evicted
    }

    fn begin_pull(&mut self) {
        self.streams.begin_pull();
        for voice in &mut self.midi {
            voice.begin_pull();
        }
        if !self.live_midi_suspended {
            for voice in &mut self.live_midi {
                voice.begin_pull();
            }
        }
    }

    fn render_stereo(&mut self, frames: usize) {
        self.mix_left[..frames].fill(0.0);
        self.mix_right[..frames].fill(0.0);
        let rate = self.output_sample_rate_hz;
        for voice in &mut self.pcm {
            voice.mix_into(
                rate,
                &mut self.mix_left[..frames],
                &mut self.mix_right[..frames],
            );
        }
        self.streams.render(
            rate,
            &mut self.mix_left[..frames],
            &mut self.mix_right[..frames],
        );
        for pcm in &self.buffered_streams {
            pcm.mix(&mut self.mix_left[..frames], &mut self.mix_right[..frames]);
        }
        for voice in &mut self.midi {
            voice.mix_into(
                rate,
                &mut self.mix_left[..frames],
                &mut self.mix_right[..frames],
            );
        }
        if !self.live_midi_suspended {
            for voice in &mut self.live_midi {
                voice.mix_into(
                    rate,
                    &mut self.mix_left[..frames],
                    &mut self.mix_right[..frames],
                );
            }
        }
    }
}

/// Thread-safe audio stream renderer consumed by host audio output callbacks.
#[derive(Clone)]
pub struct AudioRenderer {
    state: Arc<Mutex<MixerState>>,
}

impl AudioRenderer {
    pub(crate) fn new(state: Arc<Mutex<MixerState>>) -> Self {
        Self { state }
    }

    /// Renders interleaved `f32` audio samples across the supplied channels.
    pub fn render_interleaved_f32(&self, output: &mut [f32], channels: usize) {
        self.render(
            output,
            channels,
            0.0,
            |left, right| (left + right) * 0.5,
            |sample| sample,
        );
    }

    /// Renders interleaved signed PCM samples across the supplied channels.
    pub fn render_interleaved_i16(&self, output: &mut [i16], channels: usize) {
        self.render(output, channels, 0, mono_i16, to_i16);
    }

    /// Renders interleaved unsigned PCM with 32768 as the center value.
    pub fn render_interleaved_u16(&self, output: &mut [u16], channels: usize) {
        let unsigned = |sample| (i32::from(sample) + 32768) as u16;
        self.render(
            output,
            channels,
            32768,
            |l, r| unsigned(mono_i16(l, r)),
            |s| unsigned(to_i16(s)),
        );
    }

    fn render<T: Copy>(
        &self,
        output: &mut [T],
        channels: usize,
        silence: T,
        mono: impl Fn(f32, f32) -> T,
        convert: impl Fn(f32) -> T,
    ) {
        if channels == 0 {
            return;
        }
        let whole_samples = output.len() / channels * channels;
        let (output, tail) = output.split_at_mut(whole_samples);
        tail.fill(silence);
        if output.is_empty() {
            return;
        }
        let mut guard = match self.state.try_lock() {
            Ok(guard) => guard,
            Err(std::sync::TryLockError::Poisoned(err)) => err.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => {
                output.fill(silence);
                return;
            }
        };
        guard.begin_pull();
        let mut rest = output;
        while !rest.is_empty() {
            let frames = (rest.len() / channels).min(MIX_BLOCK_FRAMES);
            let (block, next) = rest.split_at_mut(frames * channels);
            guard.render_stereo(frames);
            for (index, dst) in block.chunks_exact_mut(channels).enumerate() {
                let left = soft_clip(guard.mix_left[index]);
                let right = soft_clip(guard.mix_right[index]);
                if channels == 1 {
                    dst[0] = mono(left, right);
                } else {
                    dst[0] = convert(left);
                    dst[1] = convert(right);
                    dst[2..].fill(silence);
                }
            }
            rest = next;
        }
    }
}
