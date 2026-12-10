// SPDX-License-Identifier: GPL-3.0-only
use std::collections::VecDeque;

use crate::execution::MAX_VIRTUAL_NANOS;
#[allow(unused_imports)]
use crate::profile::extensions::*;
pub use kilox_host::{InputEvent, KeyInput, MultiPointerInput, PointerInput, TimedInput};
const MAX_PENDING: usize = 128;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct QueuedInput {
    at_nanos: u64,
    event: InputEvent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TimelineError {
    TimeLimit,
    InThePast,
    QueueFull,
    AllocationFailed,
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

    pub(super) fn enqueue_multi_pointer(
        &mut self,
        at_nanos: u64,
        pointer: MultiPointerInput,
    ) -> Result<(), TimelineError> {
        self.enqueue_event(at_nanos, InputEvent::MultiPointer(pointer))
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

    pub(super) fn write_snapshot(
        &self,
        enc: &mut kilox_vm::snapshot::Encoder<'_>,
    ) -> Result<(), kilox_vm::snapshot::SnapshotError> {
        enc.write_u64(self.now_nanos)?;
        enc.write_usize(self.pending.len())?;
        for input in &self.pending {
            enc.write_u64(input.at_nanos)?;
            match input.event {
                InputEvent::Key(KeyInput::Pressed(code)) => {
                    enc.write_u8(0)?;
                    enc.write_i32(code)?;
                }
                InputEvent::Key(KeyInput::Released(code)) => {
                    enc.write_u8(1)?;
                    enc.write_i32(code)?;
                }
                InputEvent::Key(KeyInput::Repeated(code)) => {
                    enc.write_u8(2)?;
                    enc.write_i32(code)?;
                }
                InputEvent::Pointer(PointerInput::Pressed(point)) => {
                    enc.write_u8(3)?;
                    enc.write_point(point)?;
                }
                InputEvent::Pointer(PointerInput::Dragged(point)) => {
                    enc.write_u8(4)?;
                    enc.write_point(point)?;
                }
                InputEvent::Pointer(PointerInput::Released(point)) => {
                    enc.write_u8(5)?;
                    enc.write_point(point)?;
                }
                InputEvent::MultiPointer(MultiPointerInput {
                    pointer_id,
                    pointer: PointerInput::Pressed(point),
                }) => {
                    enc.write_u8(6)?;
                    enc.write_i32(pointer_id)?;
                    enc.write_point(point)?;
                }
                InputEvent::MultiPointer(MultiPointerInput {
                    pointer_id,
                    pointer: PointerInput::Dragged(point),
                }) => {
                    enc.write_u8(7)?;
                    enc.write_i32(pointer_id)?;
                    enc.write_point(point)?;
                }
                InputEvent::MultiPointer(MultiPointerInput {
                    pointer_id,
                    pointer: PointerInput::Released(point),
                }) => {
                    enc.write_u8(8)?;
                    enc.write_i32(pointer_id)?;
                    enc.write_point(point)?;
                }
                _ => return Err(kilox_vm::snapshot::SnapshotError::InvalidState),
            }
        }
        Ok(())
    }

    pub(super) fn read_snapshot(
        dec: &mut kilox_vm::snapshot::Decoder<'_>,
    ) -> Result<Self, kilox_vm::snapshot::SnapshotError> {
        let now_nanos = dec.read_u64()?;
        if now_nanos > MAX_VIRTUAL_NANOS {
            return Err(kilox_vm::snapshot::SnapshotError::InvalidState);
        }
        let len = dec.read_usize(MAX_PENDING)?;
        let mut pending = VecDeque::new();
        pending
            .try_reserve_exact(len)
            .map_err(|_| kilox_vm::snapshot::SnapshotError::AllocationFailed)?;
        let mut prev_at = 0u64;
        for _ in 0..len {
            let at_nanos = dec.read_u64()?;
            if at_nanos > MAX_VIRTUAL_NANOS || at_nanos < prev_at {
                return Err(kilox_vm::snapshot::SnapshotError::InvalidState);
            }
            prev_at = at_nanos;
            let event = match dec.read_u8()? {
                0 => InputEvent::Key(KeyInput::Pressed(dec.read_i32()?)),
                1 => InputEvent::Key(KeyInput::Released(dec.read_i32()?)),
                2 => InputEvent::Key(KeyInput::Repeated(dec.read_i32()?)),
                3 => InputEvent::Pointer(PointerInput::Pressed(dec.read_point()?)),
                4 => InputEvent::Pointer(PointerInput::Dragged(dec.read_point()?)),
                5 => InputEvent::Pointer(PointerInput::Released(dec.read_point()?)),
                6 => InputEvent::MultiPointer(MultiPointerInput {
                    pointer_id: dec.read_i32()?,
                    pointer: PointerInput::Pressed(dec.read_point()?),
                }),
                7 => InputEvent::MultiPointer(MultiPointerInput {
                    pointer_id: dec.read_i32()?,
                    pointer: PointerInput::Dragged(dec.read_point()?),
                }),
                8 => InputEvent::MultiPointer(MultiPointerInput {
                    pointer_id: dec.read_i32()?,
                    pointer: PointerInput::Released(dec.read_point()?),
                }),
                _ => return Err(kilox_vm::snapshot::SnapshotError::CorruptData),
            };
            pending.push_back(QueuedInput { at_nanos, event });
        }
        Ok(Self { now_nanos, pending })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surface::Point;

    #[test]
    fn queued_pointer_retains_both_coordinates_until_its_timestamp() {
        let mut timeline = SessionTimeline::default();
        let pointer = PointerInput::Dragged(Point { x: -3, y: 4 });
        timeline.enqueue_pointer(12, pointer).unwrap();
        assert_eq!(timeline.ready_event(), None);
        timeline.advance(11).unwrap();
        assert_eq!(timeline.ready_event(), None);
        timeline.advance(1).unwrap();
        assert_eq!(timeline.ready_event(), Some(InputEvent::Pointer(pointer)));
        timeline.consume_event();
        assert_eq!(timeline.ready_event(), None);
    }
}
