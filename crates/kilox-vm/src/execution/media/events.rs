// SPDX-License-Identifier: GPL-3.0-only

use super::*;

mod pump;

const MAX_LISTENERS: usize = 8;
const MAX_PENDING: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum Kind {
    Started,
    Stopped,
    End,
    Closed,
    Volume,
    Error,
}

impl Kind {
    pub(super) fn name(self) -> &'static [u8] {
        match self {
            Self::Started => b"started",
            Self::Stopped => b"stopped",
            Self::End => b"endOfMedia",
            Self::Closed => b"closed",
            Self::Volume => b"volumeChanged",
            Self::Error => b"error",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Delivery {
    pub kind: Kind,
    pub position: u64,
    pub listener: ObjectId,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(super) struct Events {
    pub listeners: Vec<ObjectId>,
    pub pending: VecDeque<Delivery>,
    pub active: Option<u64>,
    pub source_cleanup: Option<super::playback_failure::SourceCleanup>,
}

impl Events {
    pub fn has_state(&self) -> bool {
        !self.listeners.is_empty() || !self.pending.is_empty()
    }

    pub fn add(&mut self, listener: ObjectId) -> Result<(), ExecutionError> {
        if !self.listeners.contains(&listener) {
            if self.listeners.len() == MAX_LISTENERS {
                return Err(ExecutionError::SessionServiceRejected);
            }
            self.listeners
                .try_reserve(1)
                .map_err(|_| ExecutionError::AllocationFailed)?;
            self.listeners.push(listener);
        }
        Ok(())
    }

    pub fn reserve(&mut self, event_count: u128) -> Result<(), ExecutionError> {
        let deliveries = event_count * self.listeners.len() as u128;
        if deliveries > MAX_PENDING.saturating_sub(self.pending.len()) as u128 {
            return Err(ExecutionError::SessionServiceRejected);
        }
        self.pending
            .try_reserve(deliveries as usize)
            .map_err(|_| ExecutionError::AllocationFailed)
    }

    pub fn emit(&mut self, kind: Kind, position: u64) {
        self.pending
            .extend(self.listeners.iter().map(|&listener| Delivery {
                kind,
                position,
                listener,
            }));
    }

    pub(super) fn emit_error(&mut self) -> Result<(), ExecutionError> {
        // A terminal event follows any events already queued for these listeners.
        self.pending
            .try_reserve(self.listeners.len())
            .map_err(|_| ExecutionError::AllocationFailed)?;
        self.emit(Kind::Error, 0);
        Ok(())
    }

    #[cfg(feature = "legacy-checkpoint")]
    pub fn encode(&self, writer: &mut CheckpointWriter) -> Result<(), CheckpointError> {
        if self.pending.iter().any(|event| event.kind == Kind::Error) {
            return Err(CheckpointError::UnsupportedState);
        }
        writer.u8(self.listeners.len() as u8)?;
        for &listener in &self.listeners {
            writer.object_id(listener)?;
        }
        writer.u16(self.pending.len())?;
        for delivery in &self.pending {
            writer.u8(delivery.kind as u8)?;
            writer.u64(delivery.position)?;
            writer.object_id(delivery.listener)?;
        }
        writer.u64(self.active.unwrap_or(0))
    }

    #[cfg(feature = "legacy-checkpoint")]
    pub fn decode(reader: &mut CheckpointReader<'_>) -> Result<Self, CheckpointError> {
        let count = bounded_count(usize::from(reader.u8()?), MAX_LISTENERS)?;
        let mut listeners = Vec::new();
        listeners
            .try_reserve_exact(count)
            .map_err(|_| CheckpointError::AllocationFailed)?;
        for _ in 0..count {
            let listener = reader.object_id()?;
            if listener.0 == 0 || listeners.contains(&listener) {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            listeners.push(listener);
        }
        let count = bounded_count(reader.u16()?, MAX_PENDING)?;
        let mut pending = VecDeque::new();
        pending
            .try_reserve_exact(count)
            .map_err(|_| CheckpointError::AllocationFailed)?;
        for _ in 0..count {
            let kind = match reader.u8()? {
                0 => Kind::Started,
                1 => Kind::Stopped,
                2 => Kind::End,
                3 => Kind::Closed,
                4 => Kind::Volume,
                _ => return Err(CheckpointError::InvalidEncoding),
            };
            let position = reader.u64()?;
            let listener = reader.object_id()?;
            if listener.0 == 0
                || position > MAX_VIRTUAL_NANOS
                || matches!(kind, Kind::Closed | Kind::Volume) && position != 0
            {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            pending.push_back(Delivery {
                kind,
                position,
                listener,
            });
        }
        let active = reader.u64()?;
        if pending.is_empty() && (active != 0 || listeners.is_empty()) {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        Ok(Self {
            listeners,
            pending,
            active: (active != 0).then_some(active),
            source_cleanup: None,
        })
    }
}
