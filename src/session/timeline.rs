// SPDX-License-Identifier: GPL-3.0-only
use std::collections::VecDeque;

use crate::execution::MAX_VIRTUAL_NANOS;
const MAX_PENDING: usize = 128;
const HEADER_BYTES: usize = 8 + 2;
const EVENT_BYTES: usize = 8 + 1 + 4;
pub(super) const MAX_WIRE_BYTES: usize = HEADER_BYTES + MAX_PENDING * EVENT_BYTES;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyInput {
    Pressed(i32),
    Released(i32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimedInput {
    pub at_nanos: u64,
    pub key: KeyInput,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimelineError {
    TimeLimit,
    InThePast,
    QueueFull,
    AllocationFailed,
    InvalidImage,
    Paused,
}

/// Explicit virtual time and pending host input for an isolated session.
///
/// The clock starts at zero and advances only on a caller-supplied delta.
/// Input at the same timestamp is delivered in enqueue order.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct SessionTimeline {
    now_nanos: u64,
    pending: VecDeque<TimedInput>,
    paused: bool,
}

impl SessionTimeline {
    pub(super) fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    pub(super) fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn now_nanos(&self) -> u64 {
        self.now_nanos
    }

    /// Advances the clock up to the signed 64-bit nanosecond horizon.
    pub fn advance(&mut self, delta_nanos: u64) -> Result<(), TimelineError> {
        if self.paused {
            return Err(TimelineError::Paused);
        }
        self.now_nanos = self
            .now_nanos
            .checked_add(delta_nanos)
            .filter(|time| *time <= MAX_VIRTUAL_NANOS)
            .ok_or(TimelineError::TimeLimit)?;
        Ok(())
    }

    /// Queues a key transition at the current time or a future timestamp.
    pub fn enqueue(&mut self, input: TimedInput) -> Result<(), TimelineError> {
        if input.at_nanos < self.now_nanos {
            return Err(TimelineError::InThePast);
        }
        if input.at_nanos > MAX_VIRTUAL_NANOS {
            return Err(TimelineError::TimeLimit);
        }
        if self.pending.len() == MAX_PENDING {
            return Err(TimelineError::QueueFull);
        }
        self.pending
            .try_reserve(1)
            .map_err(|_| TimelineError::AllocationFailed)?;
        let index = self
            .pending
            .partition_point(|next| next.at_nanos <= input.at_nanos);
        self.pending.insert(index, input);
        Ok(())
    }

    /// Observes the earliest due input without removing it.
    pub fn ready_input(&self) -> Option<TimedInput> {
        self.pending
            .front()
            .copied()
            .filter(|input| input.at_nanos <= self.now_nanos)
    }

    /// Takes the earliest due input, leaving future input queued.
    pub fn pop_ready(&mut self) -> Option<TimedInput> {
        if self.paused {
            return None;
        }
        self.ready_input()?;
        self.pending.pop_front()
    }

    pub(super) fn wire_len(&self) -> usize {
        HEADER_BYTES + self.pending.len() * EVENT_BYTES
    }

    pub(super) fn encode_into(&self, image: &mut Vec<u8>) {
        image.extend_from_slice(&self.now_nanos.to_be_bytes());
        image.extend_from_slice(&(self.pending.len() as u16).to_be_bytes());
        for input in &self.pending {
            image.extend_from_slice(&input.at_nanos.to_be_bytes());
            let (tag, code) = match input.key {
                KeyInput::Pressed(code) => (1, code),
                KeyInput::Released(code) => (2, code),
            };
            image.push(tag);
            image.extend_from_slice(&code.to_be_bytes());
        }
    }

    pub(super) fn decode(bytes: &[u8]) -> Result<(Self, &[u8]), TimelineError> {
        let (header, bytes) = bytes
            .split_first_chunk::<HEADER_BYTES>()
            .ok_or(TimelineError::InvalidImage)?;
        let (now, count) = header
            .split_first_chunk::<8>()
            .expect("fixed timeline header");
        let now_nanos = u64::from_be_bytes(*now);
        let count = usize::from(u16::from_be_bytes(
            count.try_into().expect("fixed event count"),
        ));
        if now_nanos > MAX_VIRTUAL_NANOS || count > MAX_PENDING {
            return Err(TimelineError::InvalidImage);
        }
        let (events, rest) = bytes
            .split_at_checked(count * EVENT_BYTES)
            .ok_or(TimelineError::InvalidImage)?;
        let mut pending = VecDeque::<TimedInput>::new();
        pending
            .try_reserve_exact(count)
            .map_err(|_| TimelineError::AllocationFailed)?;
        for event in events.as_chunks::<EVENT_BYTES>().0 {
            let (at, key) = event
                .split_first_chunk::<8>()
                .expect("fixed event timestamp");
            let at_nanos = u64::from_be_bytes(*at);
            if at_nanos > MAX_VIRTUAL_NANOS
                || pending.back().is_some_and(|last| last.at_nanos > at_nanos)
            {
                return Err(TimelineError::InvalidImage);
            }
            let code = i32::from_be_bytes(key[1..].try_into().expect("fixed key code"));
            let key = match key[0] {
                1 => KeyInput::Pressed(code),
                2 => KeyInput::Released(code),
                _ => return Err(TimelineError::InvalidImage),
            };
            pending.push_back(TimedInput { at_nanos, key });
        }
        Ok((
            Self {
                now_nanos,
                pending,
                paused: false,
            },
            rest,
        ))
    }
}
