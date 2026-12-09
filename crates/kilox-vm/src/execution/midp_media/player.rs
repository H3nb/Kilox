// SPDX-License-Identifier: GPL-3.0-only
//! MIDP Player clock and recoverable PCM state.

use kilox_host::audio::{AacClip, MidiClip, Mp3Clip, PcmClip};

use super::events::{Events, Kind};
use super::midi_device::MidiDeviceState;
use crate::execution::{ExecutionError, ObjectId, MAX_VIRTUAL_NANOS};

pub(super) const DEFAULT_RATE_MILLI: i32 = 100_000;
pub(super) const MIN_RATE_MILLI: i32 = 25_000;
pub(super) const MAX_RATE_MILLI: i32 = 400_000;
pub(super) const DEFAULT_TEMPO_MILLI: i32 = 120_000;
pub(super) const MIN_TEMPO_MILLI: i32 = 10_000;
pub(super) const MAX_TEMPO_MILLI: i32 = 300_000;
pub(super) const MIN_PITCH_MILLI: i32 = -12_000;
pub(super) const MAX_PITCH_MILLI: i32 = 12_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) enum MediaClip {
    Wave(PcmClip),
    Amr(PcmClip),
    ToneSequence(PcmClip),
    Midi(MidiClip),
    Mp3(Mp3Clip),
    Aac(AacClip),
    MidiDevice,
}

impl MediaClip {
    pub fn duration(&self) -> u64 {
        match self {
            Self::Wave(clip) | Self::Amr(clip) | Self::ToneSequence(clip) => clip.duration(),
            Self::Midi(clip) => clip.duration_nanos,
            Self::Mp3(clip) => clip.duration_nanos,
            Self::Aac(clip) => clip.duration_nanos,
            Self::MidiDevice => 0,
        }
    }

    pub fn audio_bytes(&self) -> usize {
        match self {
            Self::Wave(clip) | Self::Amr(clip) | Self::ToneSequence(clip) => clip.samples.len() * 2,
            Self::Midi(clip) => clip.bytes.len(),
            Self::Mp3(clip) => clip.bytes.len(),
            Self::Aac(clip) => clip.bytes.len(),
            Self::MidiDevice => 0,
        }
    }

    pub fn content_type(&self) -> &'static str {
        match self {
            Self::Wave(_) => super::WAV,
            Self::Amr(_) => super::AMR,
            Self::ToneSequence(_) => super::TONE_SEQ,
            Self::Midi(_) | Self::MidiDevice => super::MIDI,
            Self::Mp3(_) => super::MP3,
            Self::Aac(_) => super::AAC,
        }
    }

    pub fn pcm_clip(&self) -> Option<&PcmClip> {
        match self {
            Self::Wave(clip) | Self::Amr(clip) | Self::ToneSequence(clip) => Some(clip),
            Self::Midi(_) | Self::Mp3(_) | Self::Aac(_) | Self::MidiDevice => None,
        }
    }

    pub fn is_tone_sequence(&self) -> bool {
        matches!(self, Self::ToneSequence(_))
    }

    pub fn is_midi_device(&self) -> bool {
        matches!(self, Self::MidiDevice)
    }

    pub fn supports_tempo(&self) -> bool {
        matches!(
            self,
            Self::Midi(_) | Self::ToneSequence(_) | Self::MidiDevice
        )
    }

    pub fn supports_midi_control(&self) -> bool {
        matches!(self, Self::Midi(_) | Self::MidiDevice)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(in crate::execution) enum Phase {
    Closed,
    Unrealized,
    Realized,
    Prefetched,
    Started,
}

impl Phase {
    pub(super) fn guest_code(self) -> i32 {
        match self {
            Self::Closed => 0,
            Self::Unrealized => 100,
            Self::Realized => 200,
            Self::Prefetched => 300,
            Self::Started => 400,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) struct Player {
    pub(in crate::execution) phase: Phase,
    pub source: Option<ObjectId>,
    pub(in crate::execution) clip: Option<MediaClip>,
    pub position: u64,
    pub anchor: u64,
    pub loops: i32,
    pub remaining: i32,
    pub volume: i32,
    pub muted: bool,
    pub rate_milli: i32,
    pub tempo_milli: i32,
    pub pitch_milli: i32,
    pub stop_time: Option<u64>,
    pub metadata: Box<[(Box<str>, Box<str>)]>,
    pub midi_state: Option<Box<MidiDeviceState>>,
    pub(in crate::execution) events: Events,
}

impl Player {
    pub(super) fn new(
        clip: MediaClip,
        source: Option<ObjectId>,
        metadata: Box<[(Box<str>, Box<str>)]>,
    ) -> Self {
        let midi_state = clip
            .is_midi_device()
            .then(|| Box::new(MidiDeviceState::default()));
        Self {
            phase: Phase::Unrealized,
            source,
            clip: Some(clip),
            position: 0,
            anchor: 0,
            loops: 1,
            remaining: 1,
            volume: 100,
            muted: false,
            rate_milli: DEFAULT_RATE_MILLI,
            tempo_milli: DEFAULT_TEMPO_MILLI,
            pitch_milli: 0,
            stop_time: None,
            metadata,
            midi_state,
            events: Events::default(),
        }
    }

    pub fn is_midi_device(&self) -> bool {
        self.clip.as_ref().is_some_and(MediaClip::is_midi_device)
    }

    pub fn effective_speed_milli(&self) -> u32 {
        let base = u128::from(self.rate_milli.clamp(MIN_RATE_MILLI, MAX_RATE_MILLI) as u32);
        let scaled = if self.clip.as_ref().is_some_and(MediaClip::supports_tempo) {
            base * u128::from(self.tempo_milli.clamp(MIN_TEMPO_MILLI, MAX_TEMPO_MILLI) as u32)
                / u128::from(DEFAULT_TEMPO_MILLI as u32)
        } else {
            base
        };
        scaled.clamp(1, u128::from(u32::MAX)) as u32
    }

    pub fn duration(&self) -> u64 {
        self.clip.as_ref().map_or(0, MediaClip::duration)
    }

    fn available_time(&self, duration: u64) -> Option<u128> {
        (self.remaining != -1).then(|| {
            u128::from(duration - self.position)
                + self.remaining.saturating_sub(1) as u128 * u128::from(duration)
        })
    }

    fn scale_media_to_virtual(&self, media_nanos: u128) -> u128 {
        let speed = u128::from(self.effective_speed_milli());
        if speed == u128::from(DEFAULT_RATE_MILLI as u32) {
            media_nanos
        } else {
            (media_nanos * u128::from(DEFAULT_RATE_MILLI as u32)).div_ceil(speed)
        }
    }

    fn scale_virtual_to_media(&self, virtual_nanos: u64) -> u128 {
        let speed = u128::from(self.effective_speed_milli());
        if speed == u128::from(DEFAULT_RATE_MILLI as u32) {
            u128::from(virtual_nanos)
        } else {
            u128::from(virtual_nanos) * speed / u128::from(DEFAULT_RATE_MILLI as u32)
        }
    }

    fn active_stop_target(&self) -> Option<u64> {
        let target = self.stop_time?;
        if self.is_midi_device() || target <= self.duration() {
            Some(target)
        } else {
            None
        }
    }

    pub fn deadline(&self) -> Option<u64> {
        if self.phase != Phase::Started {
            return None;
        }
        if self.is_midi_device() {
            let target = self.stop_time?;
            let left_virtual = u128::from(target.saturating_sub(self.position));
            let deadline = u128::from(self.anchor) + left_virtual;
            return (deadline <= u128::from(MAX_VIRTUAL_NANOS)).then_some(deadline as u64);
        }
        let duration = self.duration();
        let stop_left_media = self
            .active_stop_target()
            .map(|target| u128::from(target.saturating_sub(self.position)));
        let normal_left_media = if self.events.listeners.is_empty() {
            self.available_time(duration)
        } else {
            Some(u128::from(duration.saturating_sub(self.position)))
        };
        let left_media = match (normal_left_media, stop_left_media) {
            (Some(a), Some(b)) => a.min(b),
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => return None,
        };
        let left_virtual = self.scale_media_to_virtual(left_media);
        let deadline = u128::from(self.anchor) + left_virtual;
        (deadline <= u128::from(MAX_VIRTUAL_NANOS)).then_some(deadline as u64)
    }

    fn project_with_stop(&self, now: u64) -> (u64, i32, bool, bool) {
        if self.phase != Phase::Started {
            return (self.position, self.remaining, false, false);
        }
        if self.is_midi_device() {
            let elapsed = now.saturating_sub(self.anchor);
            if let Some(target) = self.stop_time {
                if self.position >= target {
                    return (self.position, -1, false, true);
                }
                if u128::from(self.position) + u128::from(elapsed) >= u128::from(target) {
                    return (target, -1, false, true);
                }
            }
            return (self.position.saturating_add(elapsed), -1, true, false);
        }
        let duration = self.duration();
        let elapsed_media = self.scale_virtual_to_media(now.saturating_sub(self.anchor));
        if let Some(target) = self.active_stop_target() {
            if self.position >= target {
                return (self.position, self.remaining, false, true);
            }
            let needed = u128::from(target - self.position);
            if elapsed_media >= needed {
                return (target, self.remaining, false, true);
            }
        }
        let within = elapsed_media + u128::from(self.position);
        if duration == 0
            || self
                .available_time(duration)
                .is_some_and(|limit| elapsed_media >= limit)
        {
            return (duration, self.loops, false, false);
        }
        let complete = within / u128::from(duration);
        let position = (within % u128::from(duration)) as u64;
        let remaining = if self.remaining == -1 {
            -1
        } else {
            self.remaining - complete as i32
        };
        (position, remaining, true, false)
    }

    /// Current offset and outstanding passes at an explicit session-clock instant.
    pub fn project(&self, now: u64) -> (u64, i32, bool) {
        let (position, remaining, playing, _) = self.project_with_stop(now);
        (position, remaining, playing)
    }

    pub fn sync(&mut self, now: u64) {
        if self.phase == Phase::Started {
            let (position, remaining, playing, hit_stop_time) = self.project_with_stop(now);
            self.position = position;
            self.remaining = remaining;
            self.anchor = if playing { now } else { 0 };
            if hit_stop_time {
                self.stop_time = None;
            }
            if !playing {
                self.phase = Phase::Prefetched;
                self.reset_midi_playback();
            }
        }
    }

    pub(super) fn sync_due(&mut self, now: u64) -> Result<(), ExecutionError> {
        if self.phase != Phase::Started {
            return Ok(());
        }
        let (position, _, _, hit_stop_time) = self.project_with_stop(now);
        if hit_stop_time {
            if !self.events.listeners.is_empty() {
                self.events.reserve(1)?;
                self.events.emit(Kind::StoppedAtTime, position);
            }
            self.sync(now);
            return Ok(());
        }
        if self.is_midi_device() {
            self.sync(now);
            return Ok(());
        }
        if !self.events.listeners.is_empty() {
            let duration = self.duration();
            if duration > 0 {
                let elapsed_media = self.scale_virtual_to_media(now.saturating_sub(self.anchor))
                    + u128::from(self.position);
                let crossed = elapsed_media / u128::from(duration);
                let ends = if self.remaining == -1 {
                    crossed
                } else {
                    crossed.min(self.remaining as u128)
                };
                if ends > 0 {
                    let ends_playback = self.remaining != -1 && ends == self.remaining as u128;
                    self.events.reserve(ends * 2 - u128::from(ends_playback))?;
                    for pass in 0..ends {
                        self.events.emit(Kind::End, duration);
                        if !ends_playback || pass + 1 < ends {
                            self.events.emit(Kind::Started, 0);
                        }
                    }
                }
            }
        }
        self.sync(now);
        Ok(())
    }

    pub fn start(&mut self, now: u64) {
        if self.phase == Phase::Started {
            return;
        }
        if !self.is_midi_device() && self.position == self.duration() {
            self.position = 0;
            self.remaining = self.loops;
        }
        self.phase = Phase::Started;
        self.anchor = now;
        self.sync(now);
    }

    pub fn stop(&mut self, now: u64) {
        self.sync(now);
        if self.phase == Phase::Started {
            self.phase = Phase::Prefetched;
            self.anchor = 0;
            self.reset_midi_playback();
        }
    }

    pub(super) fn reset_midi_playback(&mut self) {
        let standalone = self.is_midi_device();
        if let Some(midi) = &mut self.midi_state {
            midi.reset_playback(standalone);
        }
    }

    pub(super) fn close_with_event(
        &mut self,
        kind: Kind,
    ) -> Result<Option<ObjectId>, ExecutionError> {
        if kind == Kind::Error {
            self.events.emit_error()?;
        } else {
            self.events.reserve(1)?;
            self.events.emit(kind, 0);
        }
        self.events.listeners.clear();
        let source = self.source;
        *self = Self {
            events: std::mem::take(&mut self.events),
            ..closed()
        };
        Ok(source)
    }

    pub fn seek(&mut self, micros: i64) -> i64 {
        if self.is_midi_device() {
            return (self.position / 1_000) as i64;
        }
        self.position = (micros.max(0) as u64)
            .saturating_mul(1_000)
            .min(self.duration());
        (self.position / 1_000) as i64
    }
}

pub(super) fn closed() -> Player {
    Player {
        phase: Phase::Closed,
        source: None,
        clip: None,
        position: 0,
        anchor: 0,
        loops: 1,
        remaining: 1,
        volume: 100,
        muted: false,
        rate_milli: DEFAULT_RATE_MILLI,
        tempo_milli: DEFAULT_TEMPO_MILLI,
        pitch_milli: 0,
        stop_time: None,
        metadata: Box::new([]),
        midi_state: None,
        events: Events::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stopped_player_keeps_its_offset_and_remaining_passes() {
        let mut player = Player::new(
            MediaClip::Wave(PcmClip {
                rate: 1_000,
                channels: 1,
                samples: Box::new([123, 456]),
            }),
            None,
            Box::new([]),
        );
        player.loops = 2;
        player.remaining = 2;
        player.start(0);
        player.stop(3_000_000);
        assert_eq!(player.phase, Phase::Prefetched);
        assert_eq!((player.position, player.remaining), (1_000_000, 1));
        player.start(9_000_000);
        assert_eq!(player.deadline(), Some(10_000_000));
        player.sync(10_000_000);
        assert_eq!(player.phase, Phase::Prefetched);
        assert_eq!(player.position, 2_000_000);
    }

    #[test]
    fn stop_time_halts_mid_playback_scales_with_rate_and_auto_resets() {
        // 4 samples at 1_000 Hz = 4_000_000 ns (4 ms) duration.
        let mut player = Player::new(
            MediaClip::Wave(PcmClip {
                rate: 1_000,
                channels: 1,
                samples: Box::new([1, 2, 3, 4]),
            }),
            None,
            Box::new([]),
        );
        player.loops = -1;
        player.remaining = -1;
        player.rate_milli = 200_000; // 2.0x speed
        player.stop_time = Some(2_000_000); // stop at 2 ms media time
        player.events.add(ObjectId(7)).expect("add listener");

        player.start(10_000_000);
        // 2 ms media time at 2.0x speed = 1 ms virtual time.
        assert_eq!(player.deadline(), Some(11_000_000));

        player.sync_due(11_000_000).expect("sync due");
        assert_eq!(player.phase, Phase::Prefetched);
        assert_eq!(player.position, 2_000_000);
        assert_eq!(player.stop_time, None);
        assert_eq!(player.events.pending.len(), 1);
        assert_eq!(player.events.pending[0].kind, Kind::StoppedAtTime);
        assert_eq!(player.events.pending[0].position, 2_000_000);
    }

    #[test]
    fn stop_time_supports_midi_device_and_immediate_past_stop() {
        let mut player = Player::new(MediaClip::MidiDevice, None, Box::new([]));
        player.events.add(ObjectId(9)).expect("add listener");
        player.stop_time = Some(500_000);
        player.start(1_000_000);
        assert_eq!(player.deadline(), Some(1_500_000));
        player.sync_due(1_500_000).expect("sync due");
        assert_eq!(player.phase, Phase::Prefetched);
        assert_eq!(player.position, 500_000);
        assert_eq!(player.stop_time, None);
        assert_eq!(player.events.pending[0].kind, Kind::StoppedAtTime);

        // Starting with stop_time <= current position stops immediately and resets stop_time.
        player.stop_time = Some(200_000);
        player.start(2_000_000);
        assert_eq!(player.phase, Phase::Prefetched);
        assert_eq!(player.position, 500_000);
        assert_eq!(player.stop_time, None);
    }
}
