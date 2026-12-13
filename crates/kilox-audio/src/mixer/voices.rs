// SPDX-License-Identifier: GPL-3.0-only

use std::sync::Arc;

use crate::live_midi::SourcePhase;
use crate::smf_sequencer::{ParsedSmf, SmfSequencer};
use crate::{MidiSynthConfig, MidiVoiceInput, PcmVoiceInput, SoundBank};

use super::dsp::{
    cubic_hermite, pitch_ratio, speed_pitch_ratio, speed_ratio, GainRamp, LowPass1Pole,
};
use super::MIDI_RESUME_TOLERANCE_NANOS;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct PcmFingerprint {
    pub(super) sample_rate_hz: u32,
    pub(super) channels: u16,
    pub(super) len: usize,
    pub(super) edge_samples: [i16; 2],
}

impl PcmFingerprint {
    pub(super) fn of(voice: &PcmVoiceInput<'_>) -> Self {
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
pub(super) struct MidiFingerprint {
    pub(super) len: usize,
    pub(super) duration_nanos: u64,
    pub(super) fnv64: u64,
}

impl MidiFingerprint {
    pub(super) fn of(voice: &MidiVoiceInput<'_>) -> Self {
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

pub(super) struct ActivePcm {
    pub(super) handle: u64,
    pub(super) fingerprint: PcmFingerprint,
    pub(super) samples: Arc<[i16]>,
    pub(super) cursor_fp: f64,
    pub(super) last_vm_frame: usize,
    pub(super) last_vm_remaining: i32,
    pub(super) remaining_passes: i32,
    pub(super) gain: GainRamp,
    pub(super) speed_milli: u32,
    pub(super) pitch_milli: i32,
    pub(super) lpf: Option<LowPass1Pole>,
    pub(super) finished: bool,
}

impl ActivePcm {
    pub(super) fn frames(&self) -> usize {
        self.samples.len() / usize::from(self.fingerprint.channels.max(1))
    }

    pub(super) fn update_from(&mut self, voice: &PcmVoiceInput<'_>) {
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
    pub(super) fn sample_pair(&self, frame: usize, channels: usize) -> (f32, f32) {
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
    pub(super) fn neighbor_index(&self, base: isize, frames: usize, loops: bool) -> usize {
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

    pub(super) fn mix_into(&mut self, output_rate_hz: u32, left: &mut [f32], right: &mut [f32]) {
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

        if step == 1.0 && self.cursor_fp >= 0.0 && self.cursor_fp.fract() == 0.0 {
            let mut idx = self.cursor_fp as usize;
            for (l_slot, r_slot) in left.iter_mut().zip(right.iter_mut()) {
                if idx >= frames {
                    if self.remaining_passes == -1 {
                        idx %= frames;
                    } else if self.remaining_passes > 1 {
                        self.remaining_passes -= 1;
                        idx %= frames;
                    } else {
                        self.finished = true;
                        break;
                    }
                }
                let (l1, r1) = self.sample_pair(idx, channels);
                let mut l = l1 * norm;
                let mut r = r1 * norm;
                if let Some(ref mut lpf) = self.lpf {
                    (l, r) = lpf.filter(l, r);
                }
                let g = self.gain.next(slew);
                *l_slot += l * g;
                *r_slot += r * g;

                idx += 1;
                if idx >= frames {
                    if self.remaining_passes == -1 {
                        idx %= frames;
                    } else if self.remaining_passes > 1 {
                        self.remaining_passes -= 1;
                        idx %= frames;
                    } else {
                        self.finished = true;
                        break;
                    }
                }
            }
            self.cursor_fp = idx as f64;
            return;
        }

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
            let idx1 = (self.cursor_fp.floor() as usize).min(frames - 1);
            let frac = (self.cursor_fp - idx1 as f64) as f32;
            let (idx0, idx2, idx3) = if idx1 >= 1 && idx1 + 2 < frames {
                (idx1 - 1, idx1 + 1, idx1 + 2)
            } else {
                let loops = self.remaining_passes == -1 || self.remaining_passes > 1;
                (
                    self.neighbor_index(idx1 as isize - 1, frames, loops),
                    self.neighbor_index(idx1 as isize + 1, frames, loops),
                    self.neighbor_index(idx1 as isize + 2, frames, loops),
                )
            };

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

pub(super) struct ActiveMidi {
    pub(super) handle: u64,
    pub(super) fingerprint: MidiFingerprint,
    pub(super) sequencer: SmfSequencer,
    pub(super) source: SourcePhase,
    pub(super) last_vm_remaining: i32,
    pub(super) remaining_passes: i32,
    pub(super) gain: GainRamp,
    pub(super) speed_milli: u32,
    pub(super) pitch_milli: i32,
    pub(super) last_position_nanos: u64,
    pub(super) synth_sample_rate: u32,
    pub(super) finished: bool,
}

impl ActiveMidi {
    pub(super) fn new(
        voice: &MidiVoiceInput<'_>,
        fingerprint: MidiFingerprint,
        bank: &SoundBank,
        output_rate_hz: u32,
        midi_config: MidiSynthConfig,
    ) -> Option<Self> {
        let smf = Arc::new(ParsedSmf::parse(voice.smf_bytes)?);
        let synth_rate = output_rate_hz.clamp(16_000, 192_000);
        let speed_milli = if voice.speed_milli == 0 {
            100_000
        } else {
            voice.speed_milli
        };
        let infinite = voice.remaining_passes == -1;
        let mut sequencer = SmfSequencer::new(
            smf,
            bank,
            synth_rate,
            infinite,
            speed_ratio(speed_milli),
            midi_config,
        )?;
        if voice.position_nanos > 20_000_000 {
            sequencer.seek_nanos(voice.position_nanos);
        }
        sequencer.push_live_events(voice.live_events);
        Some(Self {
            handle: voice.handle,
            fingerprint,
            sequencer,
            source: SourcePhase::default(),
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

    pub(super) fn can_resume_from_pause(&self, voice: &MidiVoiceInput<'_>) -> bool {
        let pos_delta = self.last_position_nanos.abs_diff(voice.position_nanos);
        !self.finished && pos_delta <= MIDI_RESUME_TOLERANCE_NANOS
    }

    pub(super) fn update_metadata(&mut self, voice: &MidiVoiceInput<'_>) {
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
        let restarted = (self.finished || self.sequencer.end_of_sequence())
            && (voice.position_nanos < self.last_position_nanos
                || voice.remaining_passes != self.last_vm_remaining);
        if seeked_backward || seeked_forward || restarted {
            self.seek(voice.position_nanos);
            self.finished = false;
        }
        if voice.remaining_passes != self.last_vm_remaining {
            self.remaining_passes = voice.remaining_passes;
            self.last_vm_remaining = voice.remaining_passes;
        }
        self.last_position_nanos = voice.position_nanos;
        self.sequencer.push_live_events(voice.live_events);
    }

    pub(super) fn seek(&mut self, position: u64) {
        self.sequencer.seek_nanos(position);
        self.source = SourcePhase::default();
    }

    pub(super) fn begin_pull(&mut self) {
        if self.finished {
            return;
        }
        let infinite = self.remaining_passes == -1;
        if !infinite && self.sequencer.end_of_sequence() {
            if self.remaining_passes > 1 {
                self.remaining_passes -= 1;
                self.sequencer.restart();
            } else {
                self.sequencer.begin_tail();
                if self.sequencer.tail_finished() {
                    self.finished = true;
                    return;
                }
            }
        }
        self.sequencer.deliver_live_events();
    }

    pub(super) fn mix_into(&mut self, output_rate_hz: u32, left: &mut [f32], right: &mut [f32]) {
        if !self.finished {
            let ratio = (f64::from(self.synth_sample_rate) / f64::from(output_rate_hz))
                * pitch_ratio(self.pitch_milli);
            self.source.mix(
                ratio,
                GainRamp::step_for_rate(output_rate_hz),
                &mut self.gain,
                left,
                right,
                |left, right| self.sequencer.render(left, right),
            );
        }
    }
}
