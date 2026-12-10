// SPDX-License-Identifier: GPL-3.0-only

#[allow(unused_imports)]
use crate::profile::extensions::*;
use std::collections::VecDeque;

use crate::profile::{ExecutionError, ObjectId};

pub(crate) mod pump;

const MAX_LISTENERS: usize = 8;
const MAX_PENDING: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Kind {
    Started,
    Stopped,
    End,
    Closed,
    Volume,
    Error,
    StoppedAtTime,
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
            Self::StoppedAtTime => b"stoppedAtTime",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Delivery {
    pub kind: Kind,
    pub position: u64,
    pub listener: ObjectId,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Events {
    pub listeners: Vec<ObjectId>,
    pub pending: VecDeque<Delivery>,
    pub active: Option<u64>,
    pub source_cleanup: Option<super::playback_failure::SourceCleanup>,
}

impl Events {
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
}
