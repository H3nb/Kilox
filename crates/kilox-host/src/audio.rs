// SPDX-License-Identifier: GPL-3.0-only
//! Host-neutral audio event contracts shared between `kilox-vm` and `kilox-audio`.

/// Single real-time MIDI channel message emitted by `MIDIControl` with a monotonic sequence ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveMidiEvent {
    pub seq: u64,
    pub channel: u8,
    pub command: u8,
    pub data1: u8,
    pub data2: u8,
}
