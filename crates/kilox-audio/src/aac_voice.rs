// SPDX-License-Identifier: GPL-3.0-only
//! Optional real-time streaming AAC (MP4/M4A/3GPP/ADTS) voice backed by `symphonia` (`feature = "aac"`).

use crate::AacVoiceInput;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct AacFingerprint {
    len: usize,
    duration_nanos: u64,
    fnv64: u64,
}

impl AacFingerprint {
    pub(crate) fn of(voice: &AacVoiceInput<'_>) -> Self {
        let hash = if voice.content_hash != 0 {
            voice.content_hash
        } else {
            fnv64_fallback(voice.aac_bytes)
        };
        Self {
            len: voice.aac_bytes.len(),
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

#[cfg(feature = "aac")]
mod imp {
    use std::io::{Cursor, ErrorKind};

    use symphonia::core::audio::{Channels, SampleBuffer, SignalSpec};
    use symphonia::core::codecs::{Decoder, DecoderOptions, CODEC_TYPE_AAC};
    use symphonia::core::errors::Error as SymphoniaError;
    use symphonia::core::formats::{FormatOptions, FormatReader, Packet, SeekMode, SeekTo};
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;
    use symphonia::core::units::Time;

    use super::AacFingerprint;
    use crate::mixer::{cubic_hermite, speed_pitch_ratio, GainRamp};
    use crate::playback_failure::StreamEnd;
    use crate::{AacVoiceInput, PlaybackFailureKind};

    // Reserve callback work for other voices when this stream cannot supply PCM yet.
    const MAX_SKIPPED_PACKETS_PER_MIX: usize = 32;

    pub(crate) struct ActiveAac {
        pub(crate) handle: u64,
        pub(crate) fingerprint: AacFingerprint,
        format: Box<dyn FormatReader>,
        decoder: Box<dyn Decoder>,
        track_id: u32,
        source_rate_hz: u32,
        channels: usize,
        sample_buf: Option<SampleBuffer<f32>>,
        chunk: Vec<f32>,
        chunk_frames: usize,
        chunk_cursor_fp: f64,
        prev_frame: (f32, f32),
        have_prev: bool,
        awaiting_loop_samples: bool,
        last_vm_remaining: i32,
        remaining_passes: i32,
        gain: GainRamp,
        speed_milli: u32,
        pitch_milli: i32,
        last_position_nanos: u64,
        end: Option<StreamEnd>,
        skip_budget: usize,
    }

    impl ActiveAac {
        pub(crate) fn take_failure(&mut self) -> Option<PlaybackFailureKind> {
            self.end.as_mut()?.take_failure()
        }

        pub(crate) fn new(voice: &AacVoiceInput<'_>, fingerprint: AacFingerprint) -> Option<Self> {
            let owned = voice.aac_bytes.to_vec();
            let mss = MediaSourceStream::new(Box::new(Cursor::new(owned)), Default::default());
            let mut hint = Hint::new();
            if voice.is_isobmff {
                hint.with_extension("m4a");
            } else {
                hint.with_extension("aac");
            }
            let probed = symphonia::default::get_probe()
                .format(
                    &hint,
                    mss,
                    &FormatOptions::default(),
                    &MetadataOptions::default(),
                )
                .ok()?;
            let mut format = probed.format;
            let track = format
                .tracks()
                .iter()
                .find(|t| t.codec_params.codec == CODEC_TYPE_AAC)
                .or_else(|| format.default_track())?;
            let track_id = track.id;
            let source_rate_hz = track
                .codec_params
                .sample_rate
                .filter(|&r| r > 0)
                .unwrap_or(voice.sample_rate_hz.max(8_000));
            let channels = track
                .codec_params
                .channels
                .map(|c| c.count())
                .unwrap_or_else(|| usize::from(voice.channels.clamp(1, 2)))
                .clamp(1, 2);
            let mut decoder = symphonia::default::get_codecs()
                .make(&track.codec_params, &DecoderOptions::default())
                .ok()?;

            if voice.position_nanos > 20_000_000 {
                let secs = voice.position_nanos / 1_000_000_000;
                let frac = (voice.position_nanos % 1_000_000_000) as f64 / 1_000_000_000.0;
                if format
                    .seek(
                        SeekMode::Coarse,
                        SeekTo::Time {
                            time: Time::new(secs, frac),
                            track_id: Some(track_id),
                        },
                    )
                    .is_ok()
                {
                    decoder.reset();
                }
            }

            Some(Self {
                handle: voice.handle,
                fingerprint,
                format,
                decoder,
                track_id,
                source_rate_hz,
                channels,
                // Symphonia 0.5.5 AAC-LC supplies at most 1024 samples per channel.
                sample_buf: Some(SampleBuffer::new(
                    1024,
                    SignalSpec::new(source_rate_hz, Channels::FRONT_LEFT | Channels::FRONT_RIGHT),
                )),
                chunk: Vec::with_capacity(1024 * 2),
                chunk_frames: 0,
                chunk_cursor_fp: 0.0,
                prev_frame: (0.0, 0.0),
                have_prev: false,
                awaiting_loop_samples: false,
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
                end: None,
                skip_budget: MAX_SKIPPED_PACKETS_PER_MIX,
            })
        }

        pub(crate) fn update_from(&mut self, voice: &AacVoiceInput<'_>) -> bool {
            if self.end.as_ref().is_some_and(StreamEnd::is_failure) {
                return false;
            }
            self.gain
                .set_target(voice.volume.clamp(0, 100) as f32 / 100.0);
            self.speed_milli = if voice.speed_milli == 0 {
                100_000
            } else {
                voice.speed_milli
            };
            self.pitch_milli = voice.pitch_milli.clamp(-12_000, 12_000);
            let mut repositioned = false;
            let remaining_changed = voice.remaining_passes != self.last_vm_remaining;
            if remaining_changed {
                self.remaining_passes = voice.remaining_passes;
                self.last_vm_remaining = voice.remaining_passes;
            }
            let seeked_backward = voice.position_nanos + 50_000_000 < self.last_position_nanos
                && self.last_position_nanos + 50_000_000 < voice.duration_nanos;
            let seeked_forward = voice.position_nanos > self.last_position_nanos + 250_000_000;
            let restarted = self.end.is_some()
                && (voice.position_nanos < self.last_position_nanos || remaining_changed);
            if seeked_backward || seeked_forward || restarted {
                let secs = voice.position_nanos / 1_000_000_000;
                let frac = (voice.position_nanos % 1_000_000_000) as f64 / 1_000_000_000.0;
                if self
                    .format
                    .seek(
                        SeekMode::Coarse,
                        SeekTo::Time {
                            time: Time::new(secs, frac),
                            track_id: Some(self.track_id),
                        },
                    )
                    .is_ok()
                {
                    self.decoder.reset();
                    self.chunk_frames = 0;
                    self.chunk_cursor_fp = 0.0;
                    self.have_prev = false;
                    self.awaiting_loop_samples = false;
                    self.end = None;
                    repositioned = true;
                }
            }
            self.last_position_nanos = voice.position_nanos;
            repositioned
        }

        fn rewind_after_eof(&mut self) -> Result<(), StreamEnd> {
            if self.awaiting_loop_samples {
                return Err(StreamEnd::Failed(PlaybackFailureKind::NoSamplesAfterRewind));
            }
            if self.remaining_passes != -1 && self.remaining_passes <= 1 {
                return Err(StreamEnd::EndOfMedia);
            }
            self.format
                .seek(
                    SeekMode::Coarse,
                    SeekTo::Time {
                        time: Time::new(0, 0.0),
                        track_id: Some(self.track_id),
                    },
                )
                .map_err(|_| StreamEnd::Failed(PlaybackFailureKind::RewindFailed))?;
            self.decoder.reset();
            self.awaiting_loop_samples = true;
            if self.remaining_passes > 1 {
                self.remaining_passes -= 1;
            }
            Ok(())
        }

        fn decode_packet(&mut self, packet: &Packet) -> Result<bool, StreamEnd> {
            let decoded = match self.decoder.decode(packet) {
                Ok(decoded) => decoded,
                Err(SymphoniaError::DecodeError(_) | SymphoniaError::IoError(_)) => {
                    return Ok(false);
                }
                Err(SymphoniaError::ResetRequired) => {
                    self.decoder.reset();
                    return Ok(false);
                }
                Err(_) => return Err(StreamEnd::Failed(PlaybackFailureKind::DecodeFailed)),
            };
            let frames = decoded.frames();
            if frames == 0 {
                return Ok(false);
            }
            let spec = *decoded.spec();
            let ch = spec.channels.count().max(1);
            self.source_rate_hz = spec.rate.max(8_000);
            let needed = frames.saturating_mul(ch);
            let buf = self
                .sample_buf
                .get_or_insert_with(|| SampleBuffer::<f32>::new(decoded.capacity() as u64, spec));
            if buf.capacity() < needed {
                *buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
            }
            buf.copy_interleaved_ref(decoded);
            let samples = buf.samples();
            self.chunk.clear();
            if ch == 1 {
                self.channels = 1;
                self.chunk.extend_from_slice(samples);
            } else {
                self.channels = 2;
                self.chunk.reserve(frames * 2);
                for frame in samples.chunks_exact(ch) {
                    self.chunk.push(frame[0]);
                    self.chunk.push(frame[1]);
                }
            }
            self.chunk_frames = frames;
            self.awaiting_loop_samples = false;
            Ok(true)
        }

        fn refill_chunk(&mut self, skip_budget: &mut usize) -> Result<bool, StreamEnd> {
            if self.chunk_frames > 0 {
                self.prev_frame = self.frame_at(self.chunk_frames - 1);
                self.have_prev = true;
                self.chunk_cursor_fp -= self.chunk_frames as f64;
                self.chunk_cursor_fp = self.chunk_cursor_fp.max(0.0);
                self.chunk_frames = 0;
            }
            while *skip_budget > 0 {
                match self.format.next_packet() {
                    Ok(packet) if packet.track_id() == self.track_id => {
                        if self.decode_packet(&packet)? {
                            return Ok(true);
                        }
                    }
                    Ok(_) => {}
                    Err(SymphoniaError::IoError(error))
                        if error.kind() == ErrorKind::UnexpectedEof =>
                    {
                        // The demuxers use this error at EOF and for short reads.
                        self.rewind_after_eof()?;
                        continue;
                    }
                    Err(_) => return Err(StreamEnd::Failed(PlaybackFailureKind::ReadFailed)),
                }
                *skip_budget -= 1;
            }
            // Yield this voice while retaining the next packet and fractional source cursor.
            Ok(false)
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

        pub(crate) fn begin_pull(&mut self) {
            self.skip_budget = MAX_SKIPPED_PACKETS_PER_MIX;
        }

        pub(crate) fn mix_into(
            &mut self,
            output_rate_hz: u32,
            left: &mut [f32],
            right: &mut [f32],
        ) -> usize {
            self.begin_pull();
            self.mix_chunk(output_rate_hz, left, right)
        }

        pub(crate) fn mix_chunk(
            &mut self,
            output_rate_hz: u32,
            left: &mut [f32],
            right: &mut [f32],
        ) -> usize {
            if self.end.is_some() || self.remaining_passes == 0 {
                return 0;
            }
            let slew = GainRamp::step_for_rate(output_rate_hz);

            let frames = left.len().min(right.len());
            for (index, (l_slot, r_slot)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
                while self.chunk_frames == 0 || self.chunk_cursor_fp >= self.chunk_frames as f64 {
                    let mut remaining = self.skip_budget;
                    let refill = self.refill_chunk(&mut remaining);
                    self.skip_budget = remaining;
                    match refill {
                        Ok(true) => {}
                        Ok(false) => return index,
                        Err(end) => {
                            self.end = Some(end);
                            return index;
                        }
                    }
                }
                let step = (f64::from(self.source_rate_hz) / f64::from(output_rate_hz))
                    * speed_pitch_ratio(self.speed_milli, self.pitch_milli);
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
            frames
        }
    }

    #[cfg(test)]
    pub(crate) mod tests;
}

#[cfg(not(feature = "aac"))]
mod imp {
    use super::AacFingerprint;
    use crate::AacVoiceInput;

    pub(crate) struct ActiveAac {
        pub(crate) handle: u64,
        pub(crate) fingerprint: AacFingerprint,
    }

    impl ActiveAac {
        pub(crate) fn new(
            _voice: &AacVoiceInput<'_>,
            _fingerprint: AacFingerprint,
        ) -> Option<Self> {
            None
        }

        pub(crate) fn update_from(&mut self, _voice: &AacVoiceInput<'_>) -> bool {
            false
        }

        pub(crate) fn begin_pull(&mut self) {}

        pub(crate) fn mix_chunk(
            &mut self,
            _output_rate_hz: u32,
            _left: &mut [f32],
            _right: &mut [f32],
        ) -> usize {
            0
        }

        pub(crate) fn mix_into(
            &mut self,
            _output_rate_hz: u32,
            _left: &mut [f32],
            _right: &mut [f32],
        ) -> usize {
            0
        }
    }
}

#[cfg(all(test, feature = "aac"))]
pub(crate) use imp::tests::failing_aac_voice;
pub(crate) use imp::ActiveAac;
