// SPDX-License-Identifier: GPL-3.0-only
//! Real-time streaming MPEG audio (MP3/MP2/MP1) voice backed by `nanomp3`.

use std::io::Cursor;
use std::sync::Arc;

use nanomp3::{Channels, Reader, MAX_SAMPLES_PER_FRAME};

use crate::mixer::{cubic_hermite, speed_pitch_ratio, GainRamp};
use crate::Mp3VoiceInput;

const NANOS_PER_SECOND: u128 = 1_000_000_000;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Mp3Fingerprint {
    len: usize,
    duration_nanos: u64,
    fnv64: u64,
}

impl Mp3Fingerprint {
    pub(crate) fn of(voice: &Mp3VoiceInput<'_>) -> Self {
        let hash = if voice.content_hash != 0 {
            voice.content_hash
        } else {
            fnv64_fallback(voice.mp3_bytes)
        };
        Self {
            len: voice.mp3_bytes.len(),
            duration_nanos: voice.duration_nanos,
            fnv64: hash,
        }
    }
}

fn fnv64_fallback(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

pub(crate) struct ActiveMp3 {
    pub(crate) handle: u64,
    pub(crate) fingerprint: Mp3Fingerprint,
    reader: Reader<Cursor<Arc<[u8]>>, f32>,
    source_rate_hz: u32,
    channels: usize,
    chunk: [f32; MAX_SAMPLES_PER_FRAME],
    chunk_frames: usize,
    chunk_cursor_fp: f64,
    prev_frame: (f32, f32),
    have_prev: bool,
    last_vm_remaining: i32,
    remaining_passes: i32,
    gain: GainRamp,
    speed_milli: u32,
    pitch_milli: i32,
    last_position_nanos: u64,
    finished: bool,
}

impl ActiveMp3 {
    pub(crate) fn new(voice: &Mp3VoiceInput<'_>, fingerprint: Mp3Fingerprint) -> Option<Self> {
        let owned: Arc<[u8]> = Arc::from(voice.mp3_bytes);
        let mut reader = Reader::<Cursor<Arc<[u8]>>, f32>::new(Cursor::new(owned)).ok()?;
        let source_rate_hz = reader.sample_rate();
        let channels = match reader.channels()? {
            Channels::Mono => 1usize,
            Channels::Stereo => 2usize,
        };
        if source_rate_hz == 0 {
            return None;
        }
        if voice.position_nanos > 20_000_000 {
            let target_sample = (u128::from(voice.position_nanos) * u128::from(source_rate_hz)
                / NANOS_PER_SECOND) as u64;
            let _ = reader.seek(target_sample);
        }
        Some(Self {
            handle: voice.handle,
            fingerprint,
            reader,
            source_rate_hz,
            channels,
            chunk: [0.0; MAX_SAMPLES_PER_FRAME],
            chunk_frames: 0,
            chunk_cursor_fp: 0.0,
            prev_frame: (0.0, 0.0),
            have_prev: false,
            last_vm_remaining: voice.remaining_passes,
            remaining_passes: voice.remaining_passes,
            gain: GainRamp::new(voice.volume.clamp(0, 100) as f32 / 100.0),
            speed_milli: if voice.speed_milli == 0 {
                100_000
            } else {
                voice.speed_milli
            },
            pitch_milli: voice.pitch_milli.clamp(-12_000, 12_000),
            last_position_nanos: voice.position_nanos,
            finished: false,
        })
    }

    pub(crate) fn update_from(&mut self, voice: &Mp3VoiceInput<'_>) {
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
            self.last_vm_remaining = voice.remaining_passes;
        }
        let seeked_backward = voice.position_nanos + 50_000_000 < self.last_position_nanos
            && self.last_position_nanos + 50_000_000 < voice.duration_nanos;
        let seeked_forward = voice.position_nanos > self.last_position_nanos + 250_000_000;
        let restarted =
            self.finished && (voice.position_nanos < self.last_position_nanos || remaining_changed);
        if seeked_backward || seeked_forward || restarted {
            let target_sample = (u128::from(voice.position_nanos) * u128::from(self.source_rate_hz)
                / NANOS_PER_SECOND) as u64;
            if self.reader.seek(target_sample).is_ok() {
                self.chunk_frames = 0;
                self.chunk_cursor_fp = 0.0;
                self.have_prev = false;
                self.finished = false;
            }
        }
        self.last_position_nanos = voice.position_nanos;
    }

    fn refill_chunk(&mut self) -> bool {
        if self.chunk_frames > 0 {
            self.prev_frame = self.frame_at(self.chunk_frames - 1);
            self.have_prev = true;
            self.chunk_cursor_fp -= self.chunk_frames as f64;
            if self.chunk_cursor_fp < 0.0 {
                self.chunk_cursor_fp = 0.0;
            }
        }
        loop {
            match self.reader.read(&mut self.chunk) {
                Ok(samples) if samples >= self.channels => {
                    self.chunk_frames = samples / self.channels;
                    return true;
                }
                Ok(_) | Err(_) => {
                    if self.remaining_passes == -1 {
                        if self.reader.seek(0).is_err() {
                            self.finished = true;
                            return false;
                        }
                    } else if self.remaining_passes > 1 {
                        self.remaining_passes -= 1;
                        if self.reader.seek(0).is_err() {
                            self.finished = true;
                            return false;
                        }
                    } else {
                        self.chunk_frames = 0;
                        self.finished = true;
                        return false;
                    }
                }
            }
        }
    }

    #[inline]
    fn frame_at(&self, index: usize) -> (f32, f32) {
        if self.channels == 1 {
            let s = self.chunk[index];
            (s, s)
        } else {
            let base = index * 2;
            (self.chunk[base], self.chunk[base + 1])
        }
    }

    pub(crate) fn mix_into(&mut self, output_rate_hz: u32, left: &mut [f32], right: &mut [f32]) {
        if self.finished || self.remaining_passes == 0 {
            return;
        }
        let step = (f64::from(self.source_rate_hz) / f64::from(output_rate_hz))
            * speed_pitch_ratio(self.speed_milli, self.pitch_milli);
        let slew = GainRamp::step_for_rate(output_rate_hz);

        for (l_slot, r_slot) in left.iter_mut().zip(right.iter_mut()) {
            while self.chunk_frames == 0 || self.chunk_cursor_fp >= self.chunk_frames as f64 {
                if !self.refill_chunk() {
                    return;
                }
            }
            let idx1 = self.chunk_cursor_fp.floor() as usize;
            let frac = (self.chunk_cursor_fp - idx1 as f64) as f32;
            let f1 = self.frame_at(idx1);
            let f0 = if idx1 > 0 {
                self.frame_at(idx1 - 1)
            } else if self.have_prev {
                self.prev_frame
            } else {
                f1
            };
            let f2 = if idx1 + 1 < self.chunk_frames {
                self.frame_at(idx1 + 1)
            } else {
                f1
            };
            let f3 = if idx1 + 2 < self.chunk_frames {
                self.frame_at(idx1 + 2)
            } else {
                f2
            };
            let g = self.gain.next(slew);
            if g > 0.0 {
                let l = cubic_hermite(f0.0, f1.0, f2.0, f3.0, frac);
                let r = cubic_hermite(f0.1, f1.1, f2.1, f3.1, frac);
                *l_slot += l * g;
                *r_slot += r * g;
            }
            self.chunk_cursor_fp += step;
        }
    }
}
