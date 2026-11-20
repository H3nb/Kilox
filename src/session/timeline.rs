// SPDX-License-Identifier: GPL-3.0-only
use std::collections::VecDeque;

use crate::execution::MAX_VIRTUAL_NANOS;
use crate::surface::Point;
const MAX_PENDING: usize = 128;
const HEADER_BYTES: usize = 8 + 2;
const KEY_BYTES: usize = 8 + 1 + 4;
const POINTER_BYTES: usize = KEY_BYTES + 4;
pub(super) const MAX_WIRE_BYTES: usize = HEADER_BYTES + MAX_PENDING * POINTER_BYTES;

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

/// A host pointer transition in logical Canvas coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerInput {
    Pressed(Point),
    Dragged(Point),
    Released(Point),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InputEvent {
    Key(KeyInput),
    Pointer(PointerInput),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct QueuedInput {
    at_nanos: u64,
    event: InputEvent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimelineError {
    TimeLimit,
    InThePast,
    QueueFull,
    AllocationFailed,
    InvalidImage,
    Paused,
    PointerUnavailable,
}

/// Explicit virtual time and pending host input for an isolated session.
///
/// The clock starts at zero and advances only on a caller-supplied delta.
/// Input at the same timestamp is delivered in enqueue order.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct SessionTimeline {
    now_nanos: u64,
    pending: VecDeque<QueuedInput>,
}

impl SessionTimeline {
    pub fn now_nanos(&self) -> u64 {
        self.now_nanos
    }

    /// Advances the clock up to the signed 64-bit nanosecond horizon.
    pub fn advance(&mut self, delta_nanos: u64) -> Result<(), TimelineError> {
        self.now_nanos = self
            .now_nanos
            .checked_add(delta_nanos)
            .filter(|time| *time <= MAX_VIRTUAL_NANOS)
            .ok_or(TimelineError::TimeLimit)?;
        Ok(())
    }

    /// Queues a key transition at the current time or a future timestamp.
    pub fn enqueue(&mut self, input: TimedInput) -> Result<(), TimelineError> {
        self.enqueue_event(input.at_nanos, InputEvent::Key(input.key))
    }

    pub(super) fn enqueue_pointer(
        &mut self,
        at_nanos: u64,
        pointer: PointerInput,
    ) -> Result<(), TimelineError> {
        self.enqueue_event(at_nanos, InputEvent::Pointer(pointer))
    }

    fn enqueue_event(&mut self, at_nanos: u64, event: InputEvent) -> Result<(), TimelineError> {
        let input = QueuedInput { at_nanos, event };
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

    /// Observes the head of the queue when it is a due key.
    pub fn ready_input(&self) -> Option<TimedInput> {
        let QueuedInput {
            at_nanos,
            event: InputEvent::Key(key),
        } = self.ready()?
        else {
            return None;
        };
        Some(TimedInput { at_nanos, key })
    }

    /// Takes the earliest due input, leaving future input queued.
    pub fn pop_ready(&mut self) -> Option<TimedInput> {
        let key = self.ready_input()?;
        self.pending.pop_front();
        Some(key)
    }

    fn ready(&self) -> Option<QueuedInput> {
        self.pending
            .front()
            .copied()
            .filter(|input| input.at_nanos <= self.now_nanos)
    }

    pub(super) fn ready_event(&self) -> Option<InputEvent> {
        self.ready().map(|input| input.event)
    }

    pub(super) fn consume_event(&mut self) {
        if self.ready().is_some() {
            self.pending.pop_front();
        }
    }

    pub(super) fn has_pointer(&self) -> bool {
        self.pending
            .iter()
            .any(|input| matches!(input.event, InputEvent::Pointer(_)))
    }

    pub(super) fn wire_len(&self) -> usize {
        HEADER_BYTES
            + self
                .pending
                .iter()
                .map(|input| match input.event {
                    InputEvent::Key(_) => KEY_BYTES,
                    InputEvent::Pointer(_) => POINTER_BYTES,
                })
                .sum::<usize>()
    }

    pub(super) fn encode_into(&self, image: &mut Vec<u8>) {
        image.extend_from_slice(&self.now_nanos.to_be_bytes());
        image.extend_from_slice(&(self.pending.len() as u16).to_be_bytes());
        for input in &self.pending {
            image.extend_from_slice(&input.at_nanos.to_be_bytes());
            let (tag, first, second) = match input.event {
                InputEvent::Key(KeyInput::Pressed(code)) => (1, code, None),
                InputEvent::Key(KeyInput::Released(code)) => (2, code, None),
                InputEvent::Pointer(PointerInput::Pressed(point)) => (3, point.x, Some(point.y)),
                InputEvent::Pointer(PointerInput::Dragged(point)) => (4, point.x, Some(point.y)),
                InputEvent::Pointer(PointerInput::Released(point)) => (5, point.x, Some(point.y)),
            };
            image.push(tag);
            image.extend_from_slice(&first.to_be_bytes());
            if let Some(second) = second {
                image.extend_from_slice(&second.to_be_bytes());
            }
        }
    }

    pub(super) fn decode(
        bytes: &[u8],
        pointer_version: bool,
    ) -> Result<(Self, &[u8]), TimelineError> {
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
        let mut rest = bytes;
        let mut pending = VecDeque::<QueuedInput>::new();
        pending
            .try_reserve_exact(count)
            .map_err(|_| TimelineError::AllocationFailed)?;
        for _ in 0..count {
            let (event, remaining) = rest
                .split_first_chunk::<KEY_BYTES>()
                .ok_or(TimelineError::InvalidImage)?;
            rest = remaining;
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
            let event = match key[0] {
                1 => InputEvent::Key(KeyInput::Pressed(code)),
                2 => InputEvent::Key(KeyInput::Released(code)),
                tag @ 3..=5 if pointer_version => {
                    let (y, remaining) = rest
                        .split_first_chunk::<4>()
                        .ok_or(TimelineError::InvalidImage)?;
                    rest = remaining;
                    let point = Point {
                        x: code,
                        y: i32::from_be_bytes(*y),
                    };
                    InputEvent::Pointer(match tag {
                        3 => PointerInput::Pressed(point),
                        4 => PointerInput::Dragged(point),
                        _ => PointerInput::Released(point),
                    })
                }
                _ => return Err(TimelineError::InvalidImage),
            };
            pending.push_back(QueuedInput { at_nanos, event });
        }
        Ok((Self { now_nanos, pending }, rest))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointer_records_require_the_pointer_version_and_both_coordinates() {
        let mut timeline = SessionTimeline::default();
        timeline
            .enqueue_pointer(12, PointerInput::Dragged(Point { x: -3, y: 4 }))
            .unwrap();
        let mut bytes = Vec::new();
        timeline.encode_into(&mut bytes);
        assert_eq!(bytes.len(), timeline.wire_len());
        assert_eq!(
            SessionTimeline::decode(&bytes, true),
            Ok((timeline, &[][..]))
        );
        assert_eq!(
            SessionTimeline::decode(&bytes, false),
            Err(TimelineError::InvalidImage)
        );
        assert_eq!(
            SessionTimeline::decode(&bytes[..bytes.len() - 1], true),
            Err(TimelineError::InvalidImage)
        );
    }
}
