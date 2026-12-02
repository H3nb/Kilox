// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use std::cell::{Cell, RefCell};
use std::io::{self, SeekFrom};
use std::rc::Rc;

// Original synthetic tone (no recordings). FFmpeg N-123778-g3b55818764:
// ffmpeg -f lavfi -i sine=frequency=440:sample_rate=44100:duration=0.08 -ac 1
//   -c:a libmp3lame -b:a 64k -write_xing 0 -id3v2_version 0 -map_metadata -1 sine-440.mp3
const TONE: &[u8] = include_bytes!("../../tests/fixtures/sine-440.mp3");

#[derive(Clone, Copy)]
enum InputMode {
    Normal,
    Empty,
    ReadError,
    SeekError,
}

#[derive(Debug, PartialEq, Eq)]
enum Access {
    Read,
    Seek,
}

struct InstrumentedInput {
    cursor: Cursor<&'static [u8]>,
    mode: Rc<Cell<InputMode>>,
    accesses: Rc<RefCell<Vec<Access>>>,
}

impl InstrumentedInput {
    fn record(&self, access: Access) {
        let mut accesses = self.accesses.borrow_mut();
        if !matches!(self.mode.get(), InputMode::Normal) {
            assert!(
                accesses.len() < 8,
                "refill repeated input I/O without producing PCM"
            );
        }
        accesses.push(access);
    }
}

impl Read for InstrumentedInput {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.record(Access::Read);
        match self.mode.get() {
            InputMode::Normal => self.cursor.read(buffer),
            InputMode::Empty | InputMode::SeekError => Ok(0),
            InputMode::ReadError => Err(io::Error::other("test read failure")),
        }
    }
}

impl Seek for InstrumentedInput {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.record(Access::Seek);
        if matches!(self.mode.get(), InputMode::SeekError) {
            return Err(io::Error::other("test seek failure"));
        }
        self.cursor.seek(position)
    }
}

#[test]
fn bounds_reads_and_rewinds_at_eof_and_distinguishes_io_failures() {
    for (mode, passes, expected, accesses) in [
        (
            InputMode::Empty,
            -1,
            StreamEnd::Failed(PlaybackFailureKind::NoSamplesAfterRewind),
            &[Access::Read, Access::Seek, Access::Read][..],
        ),
        (
            InputMode::Empty,
            i32::MAX,
            StreamEnd::Failed(PlaybackFailureKind::NoSamplesAfterRewind),
            &[Access::Read, Access::Seek, Access::Read],
        ),
        (InputMode::Empty, 1, StreamEnd::EndOfMedia, &[Access::Read]),
        (
            InputMode::ReadError,
            -1,
            StreamEnd::Failed(PlaybackFailureKind::ReadFailed),
            &[Access::Read],
        ),
        (
            InputMode::SeekError,
            -1,
            StreamEnd::Failed(PlaybackFailureKind::RewindFailed),
            &[Access::Read, Access::Seek],
        ),
    ] {
        let input = InstrumentedInput {
            cursor: Cursor::new(TONE),
            mode: Rc::new(Cell::new(InputMode::Normal)),
            accesses: Rc::new(RefCell::new(Vec::new())),
        };
        let input_mode = Rc::clone(&input.mode);
        let observed = Rc::clone(&input.accesses);
        let mut reader = Reader::new(input).unwrap();
        input_mode.set(mode);
        observed.borrow_mut().clear();
        let mut remaining = passes;
        assert_eq!(
            read_chunk(
                &mut reader,
                &mut [0.0; MAX_SAMPLES_PER_FRAME],
                1,
                &mut remaining
            ),
            Err(expected)
        );
        assert_eq!(remaining, passes);
        assert_eq!(*observed.borrow(), accesses);
    }
}

#[test]
fn short_mpeg_clip_loops_with_identical_pcm_and_restarts_after_eof() {
    let mut input = Mp3VoiceInput {
        handle: 1,
        mp3_bytes: TONE,
        content_hash: 0,
        sample_rate_hz: 44_100,
        channels: 1,
        position_nanos: 0,
        duration_nanos: 130_500_000,
        remaining_passes: 1,
        volume: 100,
        speed_milli: 100_000,
        pitch_milli: 0,
    };
    let prepare =
        |voice: &Mp3VoiceInput<'_>| ActiveMp3::new(voice, Mp3Fingerprint::of(voice)).unwrap();
    let mut once = prepare(&input);
    let frames = usize::try_from(once.reader.total_samples().unwrap()).unwrap();
    let mut reference = vec![0.0; frames];
    let mut mono_right = vec![0.0; frames];
    once.mix_into(44_100, &mut reference, &mut mono_right);
    assert!(reference.iter().any(|sample| sample.abs() > 0.05));
    assert_eq!(reference, mono_right);
    let mut tail_left = [0.0; 1];
    let mut tail_right = [0.0; 1];
    once.mix_into(44_100, &mut tail_left, &mut tail_right);
    assert_eq!(once.end, Some(StreamEnd::EndOfMedia));
    assert_eq!(once.take_failure(), None);
    assert_eq!((tail_left, tail_right), ([0.0], [0.0]));

    input.position_nanos = 10_000_000;
    once.update_from(&input);
    input.position_nanos = 0;
    once.update_from(&input);
    let mut resumed = vec![0.0; frames];
    mono_right.fill(0.0);
    once.mix_into(44_100, &mut resumed, &mut mono_right);
    assert_eq!(resumed, reference);

    for (passes, expected_passes, expected_end) in [
        (2, 1, Some(StreamEnd::EndOfMedia)),
        (i32::MAX, i32::MAX - 2, None),
        (-1, -1, None),
    ] {
        input.remaining_passes = passes;
        let mut voice = prepare(&input);
        let mut left = vec![0.0; 2 * frames + 1];
        let mut right = left.clone();
        let split = frames + 17;
        voice.mix_into(44_100, &mut left[..split], &mut right[..split]);
        voice.mix_into(44_100, &mut left[split..], &mut right[split..]);
        assert_eq!(&left[..frames], reference);
        assert_eq!(&left[frames..2 * frames], reference);
        assert_eq!(left, right);
        assert_eq!(voice.end, expected_end);
        assert_eq!(voice.remaining_passes, expected_passes);
    }
}
