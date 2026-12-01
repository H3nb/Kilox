// SPDX-License-Identifier: GPL-3.0-only
//! MIDP Player clock and recoverable PCM state.

use super::{events::Events, midi::MidiClip, mp3::Mp3Clip, wave::Clip, *};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) enum MediaClip {
    Wave(Clip),
    Amr(Clip),
    ToneSequence(Clip),
    Midi(MidiClip),
    Mp3(Mp3Clip),
}

impl MediaClip {
    pub fn duration(&self) -> u64 {
        match self {
            Self::Wave(clip) | Self::Amr(clip) | Self::ToneSequence(clip) => clip.duration(),
            Self::Midi(clip) => clip.duration(),
            Self::Mp3(clip) => clip.duration(),
        }
    }

    pub fn audio_bytes(&self) -> usize {
        match self {
            Self::Wave(clip) | Self::Amr(clip) | Self::ToneSequence(clip) => clip.samples.len() * 2,
            Self::Midi(clip) => clip.bytes.len(),
            Self::Mp3(clip) => clip.bytes.len(),
        }
    }

    pub fn content_type(&self) -> &'static str {
        match self {
            Self::Wave(_) => super::WAV,
            Self::Amr(_) => super::AMR,
            Self::ToneSequence(_) => super::TONE_SEQ,
            Self::Midi(_) => super::MIDI,
            Self::Mp3(_) => super::MP3,
        }
    }

    pub fn pcm_clip(&self) -> Option<&Clip> {
        match self {
            Self::Wave(clip) | Self::Amr(clip) | Self::ToneSequence(clip) => Some(clip),
            Self::Midi(_) | Self::Mp3(_) => None,
        }
    }

    pub fn is_tone_sequence(&self) -> bool {
        matches!(self, Self::ToneSequence(_))
    }

    pub fn valid(&self) -> bool {
        match self {
            Self::Wave(clip) | Self::Amr(clip) | Self::ToneSequence(clip) => clip.valid(),
            Self::Midi(clip) => clip.valid(),
            Self::Mp3(clip) => clip.valid(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum Phase {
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
    pub(super) phase: Phase,
    pub source: Option<ObjectId>,
    pub(super) clip: Option<MediaClip>,
    pub position: u64,
    pub anchor: u64,
    pub loops: i32,
    pub remaining: i32,
    pub volume: i32,
    pub muted: bool,
    pub(super) events: Events,
}

impl Player {
    pub(super) fn new(clip: MediaClip, source: Option<ObjectId>) -> Self {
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
            events: Events::default(),
        }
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

    pub fn deadline(&self) -> Option<u64> {
        if self.phase != Phase::Started {
            return None;
        }
        let duration = self.duration();
        let left = if self.events.listeners.is_empty() {
            self.available_time(duration)?
        } else {
            u128::from(duration - self.position)
        };
        let deadline = u128::from(self.anchor) + left;
        (deadline <= u128::from(MAX_VIRTUAL_NANOS)).then_some(deadline as u64)
    }

    /// Current offset and outstanding passes at an explicit session-clock instant.
    pub fn project(&self, now: u64) -> (u64, i32, bool) {
        if self.phase != Phase::Started {
            return (self.position, self.remaining, false);
        }
        let duration = self.duration();
        let elapsed = now.saturating_sub(self.anchor);
        let within = u128::from(elapsed) + u128::from(self.position);
        if duration == 0
            || self
                .available_time(duration)
                .is_some_and(|limit| u128::from(elapsed) >= limit)
        {
            return (duration, self.loops, false);
        }
        let complete = within / u128::from(duration);
        let position = (within % u128::from(duration)) as u64;
        let remaining = if self.remaining == -1 {
            -1
        } else {
            self.remaining - complete as i32
        };
        (position, remaining, true)
    }

    pub fn sync(&mut self, now: u64) {
        if self.phase == Phase::Started {
            let (position, remaining, playing) = self.project(now);
            self.position = position;
            self.remaining = remaining;
            self.anchor = if playing { now } else { 0 };
            if !playing {
                self.phase = Phase::Prefetched;
            }
        }
    }

    pub(super) fn sync_due(&mut self, now: u64) -> Result<(), ExecutionError> {
        if !self.events.listeners.is_empty() {
            let duration = self.duration();
            let elapsed = u128::from(now - self.anchor) + u128::from(self.position);
            let crossed = elapsed / u128::from(duration);
            let ends = if self.remaining == -1 {
                crossed
            } else {
                crossed.min(self.remaining as u128)
            };
            let ends_playback = self.remaining != -1 && ends == self.remaining as u128;
            self.events.reserve(ends * 2 - u128::from(ends_playback))?;
            for pass in 0..ends {
                self.events.emit(Kind::End, duration);
                if !ends_playback || pass + 1 < ends {
                    self.events.emit(Kind::Started, 0);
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
        if self.position == self.duration() {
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
        }
    }

    pub fn seek(&mut self, micros: i64) -> i64 {
        self.position = (micros.max(0) as u64)
            .saturating_mul(1_000)
            .min(self.duration());
        (self.position / 1_000) as i64
    }

    pub fn valid(&self) -> bool {
        let mut closing = false;
        if self.events.pending.iter().any(|event| {
            if event.kind == Kind::Closed {
                closing = true;
                self.phase != Phase::Closed
            } else {
                closing || self.phase != Phase::Closed && event.position > self.duration()
            }
        }) {
            return false;
        }
        if self.phase == Phase::Closed {
            return self.source.is_none()
                && self.clip.is_none()
                && self.events.listeners.is_empty()
                && self.position == 0
                && self.anchor == 0;
        }
        let Some(clip) = self.clip.as_ref().filter(|clip| clip.valid()) else {
            return false;
        };
        let duration = clip.duration();
        (0..=100).contains(&self.volume)
            && (self.loops == -1 || self.loops > 0)
            && (if self.loops == -1 {
                self.remaining == -1
            } else {
                (1..=self.loops).contains(&self.remaining)
            })
            && self.position <= duration
            && (self.phase != Phase::Unrealized || self.position == 0)
            && (if self.phase == Phase::Started {
                duration > 0 && self.anchor <= MAX_VIRTUAL_NANOS
            } else {
                self.anchor == 0
            })
    }
}

#[cfg(feature = "legacy-checkpoint")]
pub(in crate::execution) fn encode(
    writer: &mut CheckpointWriter,
    player: &Player,
) -> Result<(), CheckpointError> {
    writer.u8(player.phase as u8 | (u8::from(player.events.has_state()) << 7))?;
    if player.events.has_state() {
        player.events.encode(writer)?;
    }
    if player.phase == Phase::Closed {
        return Ok(());
    }
    let MediaClip::Wave(clip) = player
        .clip
        .as_ref()
        .ok_or(CheckpointError::InvalidObjectGraph)?
    else {
        return Err(CheckpointError::InvalidObjectGraph);
    };
    writer.object_id(player.source.unwrap_or(ObjectId(0)))?;
    writer.u64(player.position)?;
    writer.u64(player.anchor)?;
    writer.i32(player.loops)?;
    writer.i32(player.remaining)?;
    writer.i32(player.volume)?;
    writer.u8(u8::from(player.muted))?;
    writer.u32(clip.rate as usize)?;
    writer.u16(usize::from(clip.channels))?;
    writer.u32(clip.samples.len())?;
    for &sample in &clip.samples {
        writer.push(&sample.to_be_bytes())?;
    }
    Ok(())
}

#[cfg(feature = "legacy-checkpoint")]
pub(in crate::execution) fn decode(
    reader: &mut CheckpointReader<'_>,
    budget: &mut usize,
    listeners: bool,
) -> Result<Player, CheckpointError> {
    let tag = reader.u8()?;
    let events = if tag & 0x80 != 0 {
        if !listeners {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        Events::decode(reader)?
    } else {
        Events::default()
    };
    let phase = match tag & 0x7f {
        0 => return Ok(Player { events, ..closed() }),
        1 => Phase::Unrealized,
        2 => Phase::Realized,
        3 => Phase::Prefetched,
        4 => Phase::Started,
        _ => return Err(CheckpointError::InvalidEncoding),
    };
    let source = reader.object_id()?;
    let position = reader.u64()?;
    let anchor = reader.u64()?;
    let loops = reader.i32()?;
    let remaining = reader.i32()?;
    let volume = reader.i32()?;
    let muted = match reader.u8()? {
        0 => false,
        1 => true,
        _ => return Err(CheckpointError::InvalidEncoding),
    };
    let rate = u32::try_from(reader.u32()?).map_err(|_| CheckpointError::InvalidEncoding)?;
    let channels = u16::try_from(reader.u16()?).map_err(|_| CheckpointError::InvalidEncoding)?;
    let samples = bounded_count(reader.u32()?, wave::MAX_WAVE_BYTES)?;
    *budget = budget
        .checked_add(samples * 2)
        .filter(|&bytes| bytes <= wave::MAX_PCM_BYTES)
        .ok_or(CheckpointError::InputTooLarge)?;
    let bytes = reader.take(samples * 2)?;
    let mut pcm = Vec::new();
    pcm.try_reserve_exact(samples)
        .map_err(|_| CheckpointError::AllocationFailed)?;
    pcm.extend(
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&bytes| i16::from_be_bytes(bytes)),
    );
    let player = Player {
        phase,
        source: (source.0 != 0).then_some(source),
        position,
        anchor,
        loops,
        remaining,
        volume,
        muted,
        events,
        clip: Some(MediaClip::Wave(Clip {
            rate,
            channels,
            samples: pcm.into_boxed_slice(),
        })),
    };
    if player.valid() {
        Ok(player)
    } else {
        Err(CheckpointError::InvalidObjectGraph)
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
        events: Events::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stopped_player_keeps_its_offset_and_remaining_passes() {
        let mut player = Player::new(
            MediaClip::Wave(Clip {
                rate: 1_000,
                channels: 1,
                samples: Box::new([123, 456]),
            }),
            None,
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
}
