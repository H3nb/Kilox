// SPDX-License-Identifier: GPL-3.0-only
//! Host-neutral audio event contracts shared between `kilox-vm` and `kilox-audio`.

/// Maximum number of undelivered channel messages per MIDI player.
pub const MAX_LIVE_MIDI_BACKLOG: usize = 4096;

/// Single real-time MIDI channel message or stream reset with a monotonic sequence ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveMidiEvent {
    pub seq: u64,
    pub channel: u8,
    pub command: u8,
    pub data1: u8,
    pub data2: u8,
}

impl LiveMidiEvent {
    /// Internal playback boundary carried alongside channel messages in a voice snapshot.
    /// A reset cancels outstanding messages and sounding notes from before its sequence ID.
    pub const fn stream_reset(seq: u64) -> Self {
        Self {
            seq,
            channel: 0,
            command: 0,
            data1: 0,
            data2: 0,
        }
    }

    pub const fn is_stream_reset(self) -> bool {
        self.command == 0
    }
}
