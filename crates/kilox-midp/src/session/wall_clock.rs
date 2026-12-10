// SPDX-License-Identifier: GPL-3.0-only

use super::TimelineError;
#[allow(unused_imports)]
use crate::profile::extensions::*;

const NANOS_PER_MILLI: u64 = 1_000_000;
#[derive(Clone, Copy)]
pub(super) struct WallClock {
    millis: i64,
    nanos: u32,
}

impl WallClock {
    pub(super) fn at(unix_millis: i64) -> Self {
        Self {
            millis: unix_millis,
            nanos: 0,
        }
    }

    pub(super) fn millis(self) -> i64 {
        self.millis
    }

    pub(super) fn parts(self) -> (i64, u32) {
        (self.millis, self.nanos)
    }

    pub(super) fn from_parts(millis: i64, nanos: u32) -> Option<Self> {
        (u64::from(nanos) < NANOS_PER_MILLI).then_some(Self { millis, nanos })
    }

    pub(super) fn advanced(self, elapsed_nanos: u64) -> Result<Self, TimelineError> {
        let remainder = u64::from(self.nanos) + elapsed_nanos % NANOS_PER_MILLI;
        let added_millis = elapsed_nanos / NANOS_PER_MILLI + remainder / NANOS_PER_MILLI;
        Ok(Self {
            millis: self
                .millis
                .checked_add(added_millis as i64)
                .ok_or(TimelineError::TimeLimit)?,
            nanos: (remainder % NANOS_PER_MILLI) as u32,
        })
    }
}
