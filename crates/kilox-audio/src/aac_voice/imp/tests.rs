// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use std::io;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Arc;
use symphonia::core::audio::{
    AsAudioBufferRef, AudioBuffer, AudioBufferRef, Channels, Signal, SignalSpec,
};
use symphonia::core::codecs::{CodecDescriptor, CodecParameters, FinalizeResult};
use symphonia::core::errors::Result as DecoderResult;
use symphonia::core::formats::{Cue, SeekedTo, Track};
use symphonia::core::meta::{Metadata, MetadataLog};

// Original synthetic tone (no recordings). FFmpeg N-123778-g3b55818764:
// ffmpeg -f lavfi -i sine=frequency=440:sample_rate=44100:duration=0.08 -ac 1
//   -c:a aac -aac_pns 0 -b:a 64k -movflags +faststart -map_metadata -1 sine-440.m4a
const TONE: &[u8] = include_bytes!("../../../tests/fixtures/sine-440.m4a");
const SAMPLE_RATE: u32 = 44_100;

const EMPTY: u8 = 0;
const QUIET: u8 = 1;
const LOUD: u8 = 2;
const BAD_PACKET: u8 = 3;
const RESET: u8 = 4;
const OTHER_TRACK: u8 = 5;
const BAD_STREAM: u8 = 6;

#[derive(Default)]
struct Calls {
    reads: AtomicUsize,
    rewinds: AtomicUsize,
    resets: AtomicUsize,
}

struct ScriptedFormat {
    packets: Vec<u8>,
    index: usize,
    track_id: u32,
    max_reads: usize,
    calls: Arc<Calls>,
    metadata: MetadataLog,
}

impl FormatReader for ScriptedFormat {
    fn try_new(_: MediaSourceStream, _: &FormatOptions) -> DecoderResult<Self> {
        unreachable!("test stream constructed directly")
    }

    fn cues(&self) -> &[Cue] {
        &[]
    }

    fn metadata(&mut self) -> Metadata<'_> {
        self.metadata.metadata()
    }

    fn seek(&mut self, _: SeekMode, _: SeekTo) -> DecoderResult<SeekedTo> {
        self.calls.rewinds.fetch_add(1, Relaxed);
        self.index = 0;
        Ok(SeekedTo {
            track_id: self.track_id,
            required_ts: 0,
            actual_ts: 0,
        })
    }

    fn tracks(&self) -> &[Track] {
        &[]
    }

    fn next_packet(&mut self) -> DecoderResult<Packet> {
        let reads = self.calls.reads.fetch_add(1, Relaxed);
        assert!(
            reads < self.max_reads,
            "callback exceeded scripted packet work"
        );
        let Some(&kind) = self.packets.get(self.index) else {
            return Err(io::Error::from(ErrorKind::UnexpectedEof).into());
        };
        self.index += 1;
        if kind == BAD_STREAM {
            return Err(SymphoniaError::DecodeError("test demuxer failure"));
        }
        let track_id = self.track_id + u32::from(kind == OTHER_TRACK);
        Ok(Packet::new_from_slice(
            track_id,
            self.index as u64,
            1,
            &[kind],
        ))
    }

    fn into_inner(self: Box<Self>) -> MediaSourceStream {
        unreachable!("test stream has no backing source")
    }
}

struct ScriptedDecoder {
    params: CodecParameters,
    buffer: AudioBuffer<f32>,
    calls: Arc<Calls>,
}

impl Decoder for ScriptedDecoder {
    fn try_new(_: &CodecParameters, _: &DecoderOptions) -> DecoderResult<Self> {
        unreachable!("test decoder constructed directly")
    }

    fn supported_codecs() -> &'static [CodecDescriptor] {
        &[]
    }

    fn reset(&mut self) {
        self.calls.resets.fetch_add(1, Relaxed);
    }

    fn codec_params(&self) -> &CodecParameters {
        &self.params
    }

    fn decode(&mut self, packet: &Packet) -> DecoderResult<AudioBufferRef<'_>> {
        self.buffer.clear();
        match packet.buf()[0] {
            EMPTY => {}
            value @ (QUIET | LOUD) => {
                self.buffer.render_silence(Some(1));
                self.buffer.chan_mut(0)[0] = f32::from(value) * 0.25;
            }
            BAD_PACKET => return Err(SymphoniaError::DecodeError("test codec failure")),
            RESET => return Err(SymphoniaError::ResetRequired),
            value => panic!("unexpected packet {value}"),
        }
        Ok(self.last_decoded())
    }

    fn finalize(&mut self) -> FinalizeResult {
        FinalizeResult::default()
    }

    fn last_decoded(&self) -> AudioBufferRef<'_> {
        self.buffer.as_audio_buffer_ref()
    }
}

fn tone_input(remaining_passes: i32) -> AacVoiceInput<'static> {
    AacVoiceInput {
        handle: 1,
        aac_bytes: TONE,
        content_hash: 0,
        sample_rate_hz: SAMPLE_RATE,
        channels: 1,
        is_isobmff: true,
        position_nanos: 0,
        duration_nanos: 80_000_000,
        remaining_passes,
        volume: 100,
        speed_milli: 100_000,
        pitch_milli: 0,
    }
}

fn prepare(input: &AacVoiceInput<'_>) -> ActiveAac {
    ActiveAac::new(input, AacFingerprint::of(input)).unwrap()
}

fn scripted(
    input: &AacVoiceInput<'_>,
    packets: Vec<u8>,
    index: usize,
    max_reads: usize,
) -> (ActiveAac, Arc<Calls>) {
    let mut voice = prepare(input);
    let calls = Arc::new(Calls::default());
    voice.format = Box::new(ScriptedFormat {
        packets,
        index,
        track_id: voice.track_id,
        max_reads,
        calls: Arc::clone(&calls),
        metadata: MetadataLog::default(),
    });
    voice.decoder = Box::new(ScriptedDecoder {
        params: CodecParameters::new(),
        buffer: AudioBuffer::new(1, SignalSpec::new(SAMPLE_RATE, Channels::FRONT_LEFT)),
        calls: Arc::clone(&calls),
    });
    (voice, calls)
}

pub(crate) fn failing_aac_voice() -> ActiveAac {
    scripted(&tone_input(-1), vec![BAD_STREAM], 0, 1).0
}

#[test]
fn ends_an_empty_rewound_pass_even_when_it_spans_callbacks() {
    let skipped = MAX_SKIPPED_PACKETS_PER_MIX;
    for passes in [-1, i32::MAX, 2] {
        let packets = [OTHER_TRACK, EMPTY]
            .into_iter()
            .cycle()
            .take(skipped + 1)
            .collect();
        let (mut voice, calls) = scripted(&tone_input(passes), packets, skipped + 1, skipped + 3);
        let mut left = [0.0; 4];
        let mut right = [0.0; 4];
        voice.mix_into(SAMPLE_RATE, &mut left, &mut right);
        assert_eq!(calls.reads.load(Relaxed), skipped + 1);
        assert_eq!(calls.rewinds.load(Relaxed), 1);
        assert_eq!(voice.end, None);
        voice.mix_into(SAMPLE_RATE, &mut left, &mut right);
        assert_eq!(
            voice.end,
            Some(StreamEnd::Failed(PlaybackFailureKind::NoSamplesAfterRewind))
        );
        voice.mix_into(SAMPLE_RATE, &mut left, &mut right);
        assert_eq!(calls.reads.load(Relaxed), skipped + 3);
        assert_eq!(calls.rewinds.load(Relaxed), 1);
        assert_eq!(calls.resets.load(Relaxed), 1);
        assert_eq!((left, right), ([0.0; 4], [0.0; 4]));
    }
}

#[test]
fn skipped_packets_yield_and_resume_without_losing_fractional_position() {
    let skipped = MAX_SKIPPED_PACKETS_PER_MIX;
    let mut input = tone_input(1);
    input.speed_milli = 150_000;
    let mut packets = vec![QUIET];
    packets.extend(
        [EMPTY, OTHER_TRACK, BAD_PACKET, RESET]
            .into_iter()
            .cycle()
            .take(skipped),
    );
    packets.push(LOUD);
    let (mut voice, calls) = scripted(&input, packets, 0, skipped + 3);
    let mut left = [0.0; 3];
    let mut right = [0.0; 3];
    voice.mix_into(SAMPLE_RATE, &mut left[..2], &mut right[..2]);
    assert_eq!(left[..2], [0.25, 0.0]);
    assert_eq!(calls.reads.load(Relaxed), skipped + 1);
    assert_eq!(voice.end, None);
    assert_eq!(voice.chunk_cursor_fp, 0.5);
    voice.mix_into(SAMPLE_RATE, &mut left[2..], &mut right[2..]);
    assert_eq!(left[2], 0.515625);
    assert_eq!(left, right);
    assert_eq!(calls.rewinds.load(Relaxed), 0);
    assert_eq!(calls.resets.load(Relaxed), skipped / 4);
    assert_eq!(voice.remaining_passes, 1);
}

#[test]
fn demuxer_failure_is_terminal_without_rewinding() {
    let (mut voice, calls) = scripted(&tone_input(-1), vec![QUIET, BAD_STREAM], 0, 2);
    let mut left = [0.0; 2];
    let mut right = [0.0; 2];
    voice.mix_into(SAMPLE_RATE, &mut left, &mut right);
    assert_eq!(
        voice.end,
        Some(StreamEnd::Failed(PlaybackFailureKind::ReadFailed))
    );
    assert_eq!(left, [0.25, 0.0]);
    assert_eq!(left, right);
    assert_eq!(calls.rewinds.load(Relaxed), 0);
    assert_eq!(voice.take_failure(), Some(PlaybackFailureKind::ReadFailed));
    let mut updated = tone_input(-1);
    updated.position_nanos = 300_000_000;
    voice.update_from(&updated);
    left.fill(0.0);
    right.fill(0.0);
    voice.mix_into(SAMPLE_RATE, &mut left, &mut right);
    assert_eq!(left, [0.0; 2]);
    assert_eq!(left, right);
    assert_eq!(voice.take_failure(), None);
    assert_eq!(calls.reads.load(Relaxed), 2);
    assert_eq!(calls.rewinds.load(Relaxed), 0);
}

#[test]
fn truncated_aac_is_rejected_during_preparation() {
    let mut input = tone_input(1);
    input.aac_bytes = &TONE[..TONE.len() - 1];
    assert!(ActiveAac::new(&input, AacFingerprint::of(&input)).is_none());
}

#[test]
fn short_aac_clip_loops_with_identical_pcm_and_can_restart() {
    let mut input = tone_input(1);
    let mut once = prepare(&input);
    let mut reference = Vec::new();
    let mut skip_budget = MAX_SKIPPED_PACKETS_PER_MIX;
    for _ in 0..16 {
        match once.refill_chunk(&mut skip_budget) {
            Ok(true) => {
                reference.extend_from_slice(&once.chunk);
                once.chunk_cursor_fp = once.chunk_frames as f64;
            }
            Err(StreamEnd::EndOfMedia) => break,
            other => panic!("unexpected refill {other:?}"),
        }
    }
    assert!(reference.iter().any(|sample| sample.abs() > 0.05));
    let frames = reference.len();
    assert_eq!(frames, 5 * 1024, "five AAC-LC packets in the fixture");

    for (passes, expected_end) in [
        (1, Some(StreamEnd::EndOfMedia)),
        (2, Some(StreamEnd::EndOfMedia)),
        (-1, None),
    ] {
        input.remaining_passes = passes;
        let mut voice = prepare(&input);
        let mut left = vec![0.0; 2 * frames + 1];
        let mut right = left.clone();
        let split = frames + 17;
        voice.mix_into(SAMPLE_RATE, &mut left[..split], &mut right[..split]);
        voice.mix_into(SAMPLE_RATE, &mut left[split..], &mut right[split..]);
        assert!(left[..frames] == reference, "initial pass PCM changed");
        if passes == 1 {
            assert!(left[frames..].iter().all(|&sample| sample == 0.0));
            input.position_nanos = 10_000_000;
            voice.update_from(&input);
            input.position_nanos = 0;
            voice.update_from(&input);
            left.fill(0.0);
            right.fill(0.0);
            voice.mix_into(SAMPLE_RATE, &mut left, &mut right);
            assert!(left[..frames] == reference, "restarted PCM changed");
            assert!(left[frames..].iter().all(|&sample| sample == 0.0));
        } else {
            assert!(
                left[frames..2 * frames] == reference,
                "second pass PCM changed"
            );
        }
        assert_eq!(left, right);
        assert_eq!(voice.end, expected_end);
    }
}
