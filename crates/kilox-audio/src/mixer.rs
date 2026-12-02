// SPDX-License-Identifier: GPL-3.0-only
//! Real-time mixer state, Catmull-Rom PCM resampler with 8 kHz LPF, streaming MP3,
//! smooth gain ramping, and unified SF2 MIDI voice management.

use std::sync::{Arc, Mutex, MutexGuard};

use crate::aac_voice::{AacFingerprint, ActiveAac};
use crate::live_midi::ActiveLiveMidi;
use crate::mp3_voice::{ActiveMp3, Mp3Fingerprint};
use crate::smf_sequencer::{ParsedSmf, SmfSequencer};
use crate::{
    AacVoiceInput, LiveMidiVoiceInput, MidiVoiceInput, Mp3VoiceInput, PcmVoiceInput, SoundBank,
};

const MAX_PAUSED_MIDI: usize = 4;
const MIDI_RESUME_TOLERANCE_NANOS: u64 = 250_000_000;
const SOFT_CLIP_KNEE: f32 = 0.85;
const GAIN_RAMP_SECONDS: f32 = 0.004; // 4 ms smooth volume ramp

#[inline]
pub(crate) fn speed_ratio(speed_milli: u32) -> f64 {
    if speed_milli == 0 || speed_milli == 100_000 {
        1.0
    } else {
        (f64::from(speed_milli) / 100_000.0).clamp(0.25, 4.0)
    }
}

#[inline]
pub(crate) fn pitch_ratio(pitch_milli: i32) -> f64 {
    if pitch_milli == 0 {
        1.0
    } else {
        2.0_f64.powf(f64::from(pitch_milli.clamp(-12_000, 12_000)) / 12_000.0)
    }
}

#[inline]
pub(crate) fn speed_pitch_ratio(speed_milli: u32, pitch_milli: i32) -> f64 {
    speed_ratio(speed_milli) * pitch_ratio(pitch_milli)
}

/// 4-tap Catmull-Rom cubic Hermite interpolation (`y1` at `t=0`, `y2` at `t=1`).
#[inline]
pub(crate) fn cubic_hermite(y0: f32, y1: f32, y2: f32, y3: f32, t: f32) -> f32 {
    let a0 = -0.5 * y0 + 1.5 * y1 - 1.5 * y2 + 0.5 * y3;
    let a1 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
    let a2 = -0.5 * y0 + 0.5 * y2;
    ((a0 * t + a1) * t + a2) * t + y1
}

/// Smooth per-sample linear gain slewing to prevent clicks and zipper noise on volume changes.
#[derive(Clone, Copy)]
pub(crate) struct GainRamp {
    current: f32,
    target: f32,
}

impl GainRamp {
    pub(crate) fn new(initial: f32) -> Self {
        let clamped = initial.clamp(0.0, 1.0);
        Self {
            current: clamped,
            target: clamped,
        }
    }

    pub(crate) fn set_target(&mut self, next: f32) {
        self.target = next.clamp(0.0, 1.0);
    }

    #[inline]
    pub(crate) fn step_for_rate(output_rate_hz: u32) -> f32 {
        1.0 / (output_rate_hz as f32 * GAIN_RAMP_SECONDS).max(1.0)
    }

    #[inline]
    pub(crate) fn next(&mut self, max_step: f32) -> f32 {
        let diff = self.target - self.current;
        if diff.abs() <= max_step {
            self.current = self.target;
        } else {
            self.current += max_step.copysign(diff);
        }
        self.current
    }

    #[inline]
    pub(crate) fn is_silent(&self) -> bool {
        self.current <= 0.0 && self.target <= 0.0
    }
}

/// Gentle 1-pole low-pass filter smoothing upsampled low-rate PCM (<= 11.025 kHz, e.g. AMR-NB).
#[derive(Clone, Copy)]
struct LowPass1Pole {
    alpha: f32,
    z_l: f32,
    z_r: f32,
    initialized: bool,
}

impl LowPass1Pole {
    fn for_rates(source_rate_hz: u32, output_rate_hz: u32) -> Option<Self> {
        if source_rate_hz > 11_025 || output_rate_hz < source_rate_hz.saturating_mul(2) {
            return None;
        }
        let cutoff = (0.45 * source_rate_hz as f32).min(0.45 * output_rate_hz as f32);
        let rc = 1.0 / (std::f32::consts::TAU * cutoff.max(100.0));
        let dt = 1.0 / output_rate_hz as f32;
        let alpha = (dt / (rc + dt)).clamp(0.05, 1.0);
        Some(Self {
            alpha,
            z_l: 0.0,
            z_r: 0.0,
            initialized: false,
        })
    }

    #[inline]
    fn filter(&mut self, l: f32, r: f32) -> (f32, f32) {
        if !self.initialized {
            self.z_l = l;
            self.z_r = r;
            self.initialized = true;
            return (l, r);
        }
        self.z_l += self.alpha * (l - self.z_l);
        self.z_r += self.alpha * (r - self.z_r);
        (self.z_l, self.z_r)
    }
}

fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[inline]
pub(crate) fn soft_clip(sample: f32) -> f32 {
    if !sample.is_finite() {
        return 0.0;
    }
    let abs = sample.abs();
    if abs <= SOFT_CLIP_KNEE {
        sample
    } else {
        let headroom = 1.0 - SOFT_CLIP_KNEE;
        let shaped = SOFT_CLIP_KNEE + headroom * ((abs - SOFT_CLIP_KNEE) / headroom).tanh();
        shaped.copysign(sample)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct PcmFingerprint {
    sample_rate_hz: u32,
    channels: u16,
    len: usize,
    edge_samples: [i16; 2],
}

impl PcmFingerprint {
    fn of(voice: &PcmVoiceInput<'_>) -> Self {
        let first = voice.samples.first().copied().unwrap_or(0);
        let last = voice.samples.last().copied().unwrap_or(0);
        Self {
            sample_rate_hz: voice.sample_rate_hz,
            channels: voice.channels,
            len: voice.samples.len(),
            edge_samples: [first, last],
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct MidiFingerprint {
    len: usize,
    duration_nanos: u64,
    fnv64: u64,
}

impl MidiFingerprint {
    fn of(voice: &MidiVoiceInput<'_>) -> Self {
        let hash = if voice.content_hash != 0 {
            voice.content_hash
        } else {
            let mut h = 0xcbf2_9ce4_8422_2325u64;
            for &byte in voice.smf_bytes {
                h ^= u64::from(byte);
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
            h
        };
        Self {
            len: voice.smf_bytes.len(),
            duration_nanos: voice.duration_nanos,
            fnv64: hash,
        }
    }
}

struct ActivePcm {
    handle: u64,
    fingerprint: PcmFingerprint,
    samples: Arc<[i16]>,
    cursor_fp: f64,
    last_vm_frame: usize,
    last_vm_remaining: i32,
    remaining_passes: i32,
    gain: GainRamp,
    speed_milli: u32,
    pitch_milli: i32,
    lpf: Option<LowPass1Pole>,
    finished: bool,
}

impl ActivePcm {
    fn frames(&self) -> usize {
        self.samples.len() / usize::from(self.fingerprint.channels.max(1))
    }

    fn update_from(&mut self, voice: &PcmVoiceInput<'_>) {
        self.gain
            .set_target(voice.volume.clamp(0, 100) as f32 / 100.0);
        self.speed_milli = if voice.speed_milli == 0 {
            100_000
        } else {
            voice.speed_milli
        };
        self.pitch_milli = voice.pitch_milli.clamp(-12_000, 12_000);
        let remaining_changed = voice.remaining_passes != self.last_vm_remaining;
        if remaining_changed {
            self.remaining_passes = voice.remaining_passes;
        }
        let frames = self.frames();
        if frames == 0 {
            self.finished = true;
            return;
        }
        let drift = (self.cursor_fp as isize - voice.frame as isize).unsigned_abs();
        let threshold = (self.fingerprint.sample_rate_hz as usize / 10).max(256);
        let wrapped_new_pass = remaining_changed && voice.frame < self.last_vm_frame;
        if (!wrapped_new_pass && drift > threshold)
            || (self.finished && (voice.frame < self.last_vm_frame || remaining_changed))
        {
            self.cursor_fp = (voice.frame.min(frames - 1)) as f64;
            self.remaining_passes = voice.remaining_passes;
            self.finished = false;
        }
        self.last_vm_frame = voice.frame;
        self.last_vm_remaining = voice.remaining_passes;
    }

    #[inline]
    fn sample_pair(&self, frame: usize, channels: usize) -> (f32, f32) {
        if channels == 1 {
            let s = f32::from(self.samples[frame]);
            (s, s)
        } else {
            (
                f32::from(self.samples[frame * 2]),
                f32::from(self.samples[frame * 2 + 1]),
            )
        }
    }

    #[inline]
    fn neighbor_index(&self, base: isize, frames: usize, loops: bool) -> usize {
        if base < 0 {
            if loops {
                ((base % frames as isize) + frames as isize) as usize % frames
            } else {
                0
            }
        } else if (base as usize) >= frames {
            if loops {
                (base as usize) % frames
            } else {
                frames - 1
            }
        } else {
            base as usize
        }
    }

    fn mix_into(&mut self, output_rate_hz: u32, left: &mut [f32], right: &mut [f32]) {
        if self.finished || self.gain.is_silent() || self.remaining_passes == 0 {
            return;
        }
        let channels = usize::from(self.fingerprint.channels);
        let frames = self.frames();
        if !matches!(channels, 1 | 2) || frames == 0 {
            self.finished = true;
            return;
        }
        let step = (f64::from(self.fingerprint.sample_rate_hz) / f64::from(output_rate_hz))
            * speed_pitch_ratio(self.speed_milli, self.pitch_milli);
        let slew = GainRamp::step_for_rate(output_rate_hz);
        let norm = 1.0 / 32_768.0;

        for (l_slot, r_slot) in left.iter_mut().zip(right.iter_mut()) {
            let cur_idx = self.cursor_fp.floor() as usize;
            if cur_idx >= frames {
                if self.remaining_passes == -1 {
                    self.cursor_fp %= frames as f64;
                } else if self.remaining_passes > 1 {
                    self.remaining_passes -= 1;
                    self.cursor_fp %= frames as f64;
                } else {
                    self.finished = true;
                    break;
                }
            }
            let loops = self.remaining_passes == -1 || self.remaining_passes > 1;
            let idx1 = (self.cursor_fp.floor() as usize).min(frames - 1);
            let frac = (self.cursor_fp - idx1 as f64) as f32;
            let idx0 = self.neighbor_index(idx1 as isize - 1, frames, loops);
            let idx2 = self.neighbor_index(idx1 as isize + 1, frames, loops);
            let idx3 = self.neighbor_index(idx1 as isize + 2, frames, loops);

            let (l0, r0) = self.sample_pair(idx0, channels);
            let (l1, r1) = self.sample_pair(idx1, channels);
            let (l2, r2) = self.sample_pair(idx2, channels);
            let (l3, r3) = self.sample_pair(idx3, channels);

            let mut l = cubic_hermite(l0, l1, l2, l3, frac) * norm;
            let mut r = cubic_hermite(r0, r1, r2, r3, frac) * norm;
            if let Some(ref mut lpf) = self.lpf {
                (l, r) = lpf.filter(l, r);
            }
            let g = self.gain.next(slew);
            *l_slot += l * g;
            *r_slot += r * g;

            self.cursor_fp += step;
            if self.cursor_fp >= frames as f64 {
                if self.remaining_passes == -1 {
                    self.cursor_fp %= frames as f64;
                } else if self.remaining_passes > 1 {
                    self.remaining_passes -= 1;
                    self.cursor_fp %= frames as f64;
                } else {
                    self.finished = true;
                    break;
                }
            }
        }
    }
}

struct ActiveMidi {
    handle: u64,
    fingerprint: MidiFingerprint,
    sequencer: SmfSequencer,
    last_vm_remaining: i32,
    remaining_passes: i32,
    gain: GainRamp,
    speed_milli: u32,
    pitch_milli: i32,
    last_position_nanos: u64,
    synth_sample_rate: u32,
    finished: bool,
}

impl ActiveMidi {
    fn new(
        voice: &MidiVoiceInput<'_>,
        fingerprint: MidiFingerprint,
        bank: &SoundBank,
        output_rate_hz: u32,
    ) -> Option<Self> {
        let smf = Arc::new(ParsedSmf::parse(voice.smf_bytes)?);
        let synth_rate = output_rate_hz.clamp(16_000, 192_000);
        let speed_milli = if voice.speed_milli == 0 {
            100_000
        } else {
            voice.speed_milli
        };
        let infinite = voice.remaining_passes == -1;
        let mut sequencer =
            SmfSequencer::new(smf, bank, synth_rate, infinite, speed_ratio(speed_milli))?;
        if voice.position_nanos > 20_000_000 {
            sequencer.seek_nanos(voice.position_nanos);
        }
        sequencer.push_live_events(voice.live_events);
        Some(Self {
            handle: voice.handle,
            fingerprint,
            sequencer,
            last_vm_remaining: voice.remaining_passes,
            remaining_passes: voice.remaining_passes,
            gain: GainRamp::new(voice.volume.clamp(0, 100) as f32 / 100.0),
            speed_milli,
            pitch_milli: voice.pitch_milli.clamp(-12_000, 12_000),
            last_position_nanos: voice.position_nanos,
            synth_sample_rate: synth_rate,
            finished: false,
        })
    }

    fn can_resume_from_pause(&self, voice: &MidiVoiceInput<'_>) -> bool {
        let pos_delta = self.last_position_nanos.abs_diff(voice.position_nanos);
        !self.finished && pos_delta <= MIDI_RESUME_TOLERANCE_NANOS
    }

    fn update_metadata(&mut self, voice: &MidiVoiceInput<'_>) {
        self.gain
            .set_target(voice.volume.clamp(0, 100) as f32 / 100.0);
        let next_speed = if voice.speed_milli == 0 {
            100_000
        } else {
            voice.speed_milli
        };
        if next_speed != self.speed_milli {
            self.speed_milli = next_speed;
            self.sequencer.set_speed(speed_ratio(next_speed));
        }
        self.pitch_milli = voice.pitch_milli.clamp(-12_000, 12_000);

        let infinite_now = voice.remaining_passes == -1;
        let infinite_prev = self.last_vm_remaining == -1;
        if infinite_now != infinite_prev {
            self.sequencer.set_looping(infinite_now);
        }
        let seeked_backward = voice.position_nanos + 50_000_000 < self.last_position_nanos
            && self.last_position_nanos + 50_000_000 < voice.duration_nanos;
        let seeked_forward = voice.position_nanos > self.last_position_nanos + 500_000_000;
        let restarted = self.finished
            && (voice.position_nanos < self.last_position_nanos
                || voice.remaining_passes != self.last_vm_remaining);
        if seeked_backward || seeked_forward || restarted {
            self.sequencer.seek_nanos(voice.position_nanos);
            self.finished = false;
        }
        if voice.remaining_passes != self.last_vm_remaining {
            self.remaining_passes = voice.remaining_passes;
            self.last_vm_remaining = voice.remaining_passes;
        }
        self.last_position_nanos = voice.position_nanos;
        self.sequencer.push_live_events(voice.live_events);
    }

    fn mix_into(
        &mut self,
        output_rate_hz: u32,
        scratch_left: &mut Vec<f32>,
        scratch_right: &mut Vec<f32>,
        out_left: &mut [f32],
        out_right: &mut [f32],
    ) {
        if self.finished {
            return;
        }
        let infinite = self.remaining_passes == -1;
        if !infinite && self.sequencer.end_of_sequence() {
            if self.remaining_passes > 1 {
                self.remaining_passes -= 1;
                self.sequencer.restart();
            } else {
                self.finished = true;
                return;
            }
        }
        let out_frames = out_left.len();
        let slew = GainRamp::step_for_rate(output_rate_hz);
        if self.synth_sample_rate == output_rate_hz && self.pitch_milli == 0 {
            if scratch_left.len() < out_frames {
                scratch_left.resize(out_frames, 0.0);
                scratch_right.resize(out_frames, 0.0);
            }
            let sl = &mut scratch_left[..out_frames];
            let sr = &mut scratch_right[..out_frames];
            self.sequencer.render(sl, sr);
            for ((dl, dr), (&l, &r)) in out_left
                .iter_mut()
                .zip(out_right.iter_mut())
                .zip(sl.iter().zip(sr.iter()))
            {
                let g = self.gain.next(slew);
                if g > 0.0 {
                    *dl += l * g;
                    *dr += r * g;
                }
            }
        } else {
            let ratio = (f64::from(self.synth_sample_rate) / f64::from(output_rate_hz))
                * pitch_ratio(self.pitch_milli);
            let synth_frames = ((out_frames as f64) * ratio).ceil().max(1.0) as usize;
            if scratch_left.len() < synth_frames {
                scratch_left.resize(synth_frames, 0.0);
                scratch_right.resize(synth_frames, 0.0);
            }
            let sl = &mut scratch_left[..synth_frames];
            let sr = &mut scratch_right[..synth_frames];
            self.sequencer.render(sl, sr);
            for frame in 0..out_frames {
                let g = self.gain.next(slew);
                if g > 0.0 {
                    let pos = (frame as f64) * ratio;
                    let idx0 = (pos.floor() as usize).min(synth_frames - 1);
                    let idx1 = (idx0 + 1).min(synth_frames - 1);
                    let frac = (pos - idx0 as f64) as f32;
                    let l = sl[idx0] + (sl[idx1] - sl[idx0]) * frac;
                    let r = sr[idx0] + (sr[idx1] - sr[idx0]) * frac;
                    out_left[frame] += l * g;
                    out_right[frame] += r * g;
                }
            }
        }
    }
}

pub(crate) struct MixerState {
    output_sample_rate_hz: u32,
    pcm: Vec<ActivePcm>,
    midi: Vec<ActiveMidi>,
    paused_midi: Vec<ActiveMidi>,
    mp3: Vec<ActiveMp3>,
    aac: Vec<ActiveAac>,
    live_midi: Vec<ActiveLiveMidi>,
    mix_left: Vec<f32>,
    mix_right: Vec<f32>,
    voice_left: Vec<f32>,
    voice_right: Vec<f32>,
}

impl MixerState {
    pub(crate) fn new(output_sample_rate_hz: u32) -> Self {
        Self {
            output_sample_rate_hz,
            pcm: Vec::new(),
            midi: Vec::new(),
            paused_midi: Vec::new(),
            mp3: Vec::new(),
            aac: Vec::new(),
            live_midi: Vec::new(),
            mix_left: Vec::new(),
            mix_right: Vec::new(),
            voice_left: Vec::new(),
            voice_right: Vec::new(),
        }
    }

    fn park_midi(&mut self, voice: ActiveMidi) {
        if voice.finished {
            return;
        }
        if let Some(slot) = self
            .paused_midi
            .iter_mut()
            .find(|p| p.handle == voice.handle && p.fingerprint == voice.fingerprint)
        {
            *slot = voice;
            return;
        }
        if self.paused_midi.len() >= MAX_PAUSED_MIDI {
            self.paused_midi.remove(0);
        }
        self.paused_midi.push(voice);
    }

    fn render_stereo(&mut self, frames: usize) {
        self.mix_left.clear();
        self.mix_left.resize(frames, 0.0);
        self.mix_right.clear();
        self.mix_right.resize(frames, 0.0);
        if self.voice_left.len() < frames {
            self.voice_left.resize(frames, 0.0);
            self.voice_right.resize(frames, 0.0);
        }

        let rate = self.output_sample_rate_hz;
        for voice in &mut self.pcm {
            voice.mix_into(
                rate,
                &mut self.mix_left[..frames],
                &mut self.mix_right[..frames],
            );
        }
        for voice in &mut self.mp3 {
            voice.mix_into(
                rate,
                &mut self.mix_left[..frames],
                &mut self.mix_right[..frames],
            );
        }
        for voice in &mut self.aac {
            voice.mix_into(
                rate,
                &mut self.mix_left[..frames],
                &mut self.mix_right[..frames],
            );
        }
        for voice in &mut self.midi {
            voice.mix_into(
                rate,
                &mut self.voice_left,
                &mut self.voice_right,
                &mut self.mix_left[..frames],
                &mut self.mix_right[..frames],
            );
        }
        for voice in &mut self.live_midi {
            voice.mix_into(
                rate,
                &mut self.voice_left,
                &mut self.voice_right,
                &mut self.mix_left[..frames],
                &mut self.mix_right[..frames],
            );
        }
    }
}

pub(crate) struct SyncBatch<'a> {
    pub(crate) pcm: &'a [PcmVoiceInput<'a>],
    pub(crate) midi: &'a [MidiVoiceInput<'a>],
    pub(crate) mp3: &'a [Mp3VoiceInput<'a>],
    pub(crate) aac: &'a [AacVoiceInput<'a>],
    pub(crate) live_midi: &'a [LiveMidiVoiceInput<'a>],
}

pub(crate) fn sync_voices(
    state: &Arc<Mutex<MixerState>>,
    output_rate_hz: u32,
    bank: Option<&SoundBank>,
    batch: SyncBatch<'_>,
) {
    let SyncBatch {
        pcm: pcm_inputs,
        midi: midi_inputs,
        mp3: mp3_inputs,
        aac: aac_inputs,
        live_midi: live_midi_inputs,
    } = batch;
    if pcm_inputs.is_empty()
        && midi_inputs.is_empty()
        && mp3_inputs.is_empty()
        && aac_inputs.is_empty()
        && live_midi_inputs.is_empty()
    {
        let mut guard = lock_unpoisoned(state);
        guard.pcm.clear();
        guard.mp3.clear();
        guard.aac.clear();
        guard.live_midi.clear();
        let active_midi = std::mem::take(&mut guard.midi);
        for voice in active_midi {
            guard.park_midi(voice);
        }
        return;
    }

    let pcm_fingerprints: Vec<PcmFingerprint> = pcm_inputs.iter().map(PcmFingerprint::of).collect();
    let midi_fingerprints: Vec<MidiFingerprint> =
        midi_inputs.iter().map(MidiFingerprint::of).collect();
    let mp3_fingerprints: Vec<Mp3Fingerprint> = mp3_inputs.iter().map(Mp3Fingerprint::of).collect();
    let aac_fingerprints: Vec<AacFingerprint> = aac_inputs.iter().map(AacFingerprint::of).collect();

    // Identify brand-new voices so parsing and synth construction run off-lock.
    // Seeks on existing SMF voices now execute in-place in O(events) without rebuilding.
    let (new_pcm_indices, new_midi_indices, new_mp3_indices, new_aac_indices, new_live_indices) = {
        let guard = lock_unpoisoned(state);
        let new_pcm: Vec<usize> = pcm_inputs
            .iter()
            .zip(&pcm_fingerprints)
            .enumerate()
            .filter_map(|(idx, (v, &fp))| {
                (!guard
                    .pcm
                    .iter()
                    .any(|active| active.handle == v.handle && active.fingerprint == fp))
                .then_some(idx)
            })
            .collect();
        let new_midi: Vec<usize> = midi_inputs
            .iter()
            .zip(&midi_fingerprints)
            .enumerate()
            .filter_map(|(idx, (v, &fp))| {
                let in_active = guard
                    .midi
                    .iter()
                    .any(|active| active.handle == v.handle && active.fingerprint == fp);
                let in_paused = guard
                    .paused_midi
                    .iter()
                    .any(|paused| paused.handle == v.handle && paused.fingerprint == fp);
                (!in_active && !in_paused).then_some(idx)
            })
            .collect();
        let new_mp3: Vec<usize> = mp3_inputs
            .iter()
            .zip(&mp3_fingerprints)
            .enumerate()
            .filter_map(|(idx, (v, &fp))| {
                (!guard
                    .mp3
                    .iter()
                    .any(|active| active.handle == v.handle && active.fingerprint == fp))
                .then_some(idx)
            })
            .collect();
        let new_aac: Vec<usize> = aac_inputs
            .iter()
            .zip(&aac_fingerprints)
            .enumerate()
            .filter_map(|(idx, (v, &fp))| {
                (!guard
                    .aac
                    .iter()
                    .any(|active| active.handle == v.handle && active.fingerprint == fp))
                .then_some(idx)
            })
            .collect();
        let new_live: Vec<usize> = live_midi_inputs
            .iter()
            .enumerate()
            .filter_map(|(idx, v)| {
                (!guard
                    .live_midi
                    .iter()
                    .any(|active| active.handle == v.handle))
                .then_some(idx)
            })
            .collect();
        (new_pcm, new_midi, new_mp3, new_aac, new_live)
    };

    let mut prepared_pcm = Vec::with_capacity(new_pcm_indices.len());
    for idx in new_pcm_indices {
        let voice = &pcm_inputs[idx];
        prepared_pcm.push(ActivePcm {
            handle: voice.handle,
            fingerprint: pcm_fingerprints[idx],
            samples: Arc::from(voice.samples),
            cursor_fp: voice.frame as f64,
            last_vm_frame: voice.frame,
            last_vm_remaining: voice.remaining_passes,
            remaining_passes: voice.remaining_passes,
            gain: GainRamp::new(voice.volume.clamp(0, 100) as f32 / 100.0),
            speed_milli: if voice.speed_milli == 0 {
                100_000
            } else {
                voice.speed_milli
            },
            pitch_milli: voice.pitch_milli.clamp(-12_000, 12_000),
            lpf: LowPass1Pole::for_rates(voice.sample_rate_hz, output_rate_hz),
            finished: false,
        });
    }

    let mut prepared_midi = Vec::with_capacity(new_midi_indices.len());
    let mut prepared_live = Vec::with_capacity(new_live_indices.len());
    if let Some(bank) = bank {
        for idx in new_midi_indices {
            if let Some(active) = ActiveMidi::new(
                &midi_inputs[idx],
                midi_fingerprints[idx],
                bank,
                output_rate_hz,
            ) {
                prepared_midi.push(active);
            }
        }
        for idx in new_live_indices {
            if let Some(active) = ActiveLiveMidi::new(&live_midi_inputs[idx], bank, output_rate_hz)
            {
                prepared_live.push(active);
            }
        }
    }

    let mut prepared_mp3 = Vec::with_capacity(new_mp3_indices.len());
    for idx in new_mp3_indices {
        if let Some(active) = ActiveMp3::new(&mp3_inputs[idx], mp3_fingerprints[idx]) {
            prepared_mp3.push(active);
        }
    }

    let mut prepared_aac = Vec::with_capacity(new_aac_indices.len());
    for idx in new_aac_indices {
        if let Some(active) = ActiveAac::new(&aac_inputs[idx], aac_fingerprints[idx]) {
            prepared_aac.push(active);
        }
    }

    let mut guard = lock_unpoisoned(state);
    guard.pcm.retain(|active| {
        pcm_inputs
            .iter()
            .zip(&pcm_fingerprints)
            .any(|(v, &fp)| v.handle == active.handle && fp == active.fingerprint)
    });
    for active in &mut guard.pcm {
        if let Some(v) = pcm_inputs.iter().find(|v| v.handle == active.handle) {
            active.update_from(v);
        }
    }
    for item in prepared_pcm {
        if !guard.pcm.iter().any(|a| a.handle == item.handle) {
            guard.pcm.push(item);
        }
    }

    // Park removed MIDI voices instead of destroying them so pause/resume is instant.
    let existing_midi = std::mem::take(&mut guard.midi);
    for active in existing_midi {
        let still_active = midi_inputs
            .iter()
            .zip(&midi_fingerprints)
            .any(|(v, &fp)| v.handle == active.handle && fp == active.fingerprint);
        if still_active {
            guard.midi.push(active);
        } else {
            guard.park_midi(active);
        }
    }
    // Restore any matching paused MIDI voices (instant resume or instant in-place seek).
    for (v, &fp) in midi_inputs.iter().zip(&midi_fingerprints) {
        if guard.midi.iter().any(|a| a.handle == v.handle) {
            continue;
        }
        if let Some(pos) = guard
            .paused_midi
            .iter()
            .position(|p| p.handle == v.handle && p.fingerprint == fp)
        {
            let mut resumed = guard.paused_midi.remove(pos);
            if !resumed.can_resume_from_pause(v) {
                resumed.sequencer.seek_nanos(v.position_nanos);
                resumed.finished = false;
            }
            guard.midi.push(resumed);
        }
    }
    for item in prepared_midi {
        guard
            .paused_midi
            .retain(|p| !(p.handle == item.handle && p.fingerprint == item.fingerprint));
        if let Some(slot) = guard.midi.iter_mut().find(|a| a.handle == item.handle) {
            *slot = item;
        } else {
            guard.midi.push(item);
        }
    }
    for active in &mut guard.midi {
        if let Some(v) = midi_inputs.iter().find(|v| v.handle == active.handle) {
            active.update_metadata(v);
        }
    }

    guard.mp3.retain(|active| {
        mp3_inputs
            .iter()
            .zip(&mp3_fingerprints)
            .any(|(v, &fp)| v.handle == active.handle && fp == active.fingerprint)
    });
    for active in &mut guard.mp3 {
        if let Some(v) = mp3_inputs.iter().find(|v| v.handle == active.handle) {
            active.update_from(v);
        }
    }
    for item in prepared_mp3 {
        if !guard.mp3.iter().any(|a| a.handle == item.handle) {
            guard.mp3.push(item);
        }
    }

    guard.aac.retain(|active| {
        aac_inputs
            .iter()
            .zip(&aac_fingerprints)
            .any(|(v, &fp)| v.handle == active.handle && fp == active.fingerprint)
    });
    for active in &mut guard.aac {
        if let Some(v) = aac_inputs.iter().find(|v| v.handle == active.handle) {
            active.update_from(v);
        }
    }
    for item in prepared_aac {
        if !guard.aac.iter().any(|a| a.handle == item.handle) {
            guard.aac.push(item);
        }
    }

    guard
        .live_midi
        .retain(|active| live_midi_inputs.iter().any(|v| v.handle == active.handle));
    for active in &mut guard.live_midi {
        if let Some(v) = live_midi_inputs.iter().find(|v| v.handle == active.handle) {
            active.update_from(v);
        }
    }
    for item in prepared_live {
        if !guard.live_midi.iter().any(|a| a.handle == item.handle) {
            guard.live_midi.push(item);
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

    /// Renders interleaved `f32` audio samples (`-1.0..=1.0`) across `channels` (1 or 2+).
    pub fn render_interleaved_f32(&self, output: &mut [f32], channels: usize) {
        if channels == 0 || output.is_empty() {
            return;
        }
        let frames = output.len() / channels;
        if frames == 0 {
            output.fill(0.0);
            return;
        }
        let mut guard = match self.state.try_lock() {
            Ok(guard) => guard,
            Err(std::sync::TryLockError::Poisoned(err)) => err.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => {
                output.fill(0.0);
                return;
            }
        };
        guard.render_stereo(frames);
        write_stereo_channels(
            &guard.mix_left[..frames],
            &guard.mix_right[..frames],
            output,
            channels,
        );
    }

    /// Renders interleaved signed 16-bit PCM samples across `channels`.
    pub fn render_interleaved_i16(&self, output: &mut [i16], channels: usize) {
        if channels == 0 || output.is_empty() {
            return;
        }
        let frames = output.len() / channels;
        if frames == 0 {
            output.fill(0);
            return;
        }
        let mut guard = match self.state.try_lock() {
            Ok(guard) => guard,
            Err(std::sync::TryLockError::Poisoned(err)) => err.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => {
                output.fill(0);
                return;
            }
        };
        guard.render_stereo(frames);
        for frame in 0..frames {
            let l = (soft_clip(guard.mix_left[frame]) * 32_767.0) as i16;
            let r = (soft_clip(guard.mix_right[frame]) * 32_767.0) as i16;
            let base = frame * channels;
            if channels == 1 {
                output[base] = ((i32::from(l) + i32::from(r)) / 2) as i16;
            } else {
                output[base] = l;
                output[base + 1] = r;
                for extra in &mut output[base + 2..base + channels] {
                    *extra = 0;
                }
            }
        }
    }
}

fn write_stereo_channels(left: &[f32], right: &[f32], output: &mut [f32], channels: usize) {
    for (frame, (&l, &r)) in left.iter().zip(right.iter()).enumerate() {
        let base = frame * channels;
        let cl = soft_clip(l);
        let cr = soft_clip(r);
        if channels == 1 {
            output[base] = (cl + cr) * 0.5;
        } else {
            output[base] = cl;
            output[base + 1] = cr;
            for extra in &mut output[base + 2..base + channels] {
                *extra = 0.0;
            }
        }
    }
}
