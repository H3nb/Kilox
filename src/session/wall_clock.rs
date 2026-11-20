// SPDX-License-Identifier: GPL-3.0-only

use std::time::{SystemTime, UNIX_EPOCH};

use super::TimelineError;

const NANOS_PER_MILLI: u64 = 1_000_000;
pub(super) const WIRE_BYTES: usize = 12;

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

    pub(super) fn sample() -> Result<Self, TimelineError> {
        let since_epoch = SystemTime::now().duration_since(UNIX_EPOCH);
        let nanos = match since_epoch {
            Ok(duration) => duration.as_nanos() as i128,
            Err(error) => -(error.duration().as_nanos() as i128),
        };
        let millis = i64::try_from(nanos.div_euclid(i128::from(NANOS_PER_MILLI)))
            .map_err(|_| TimelineError::TimeLimit)?;
        Ok(Self {
            millis,
            nanos: nanos.rem_euclid(i128::from(NANOS_PER_MILLI)) as u32,
        })
    }

    pub(super) fn millis(self) -> i64 {
        self.millis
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

    pub(super) fn encode_into(self, bytes: &mut Vec<u8>) {
        bytes.extend_from_slice(&self.millis.to_be_bytes());
        bytes.extend_from_slice(&self.nanos.to_be_bytes());
    }

    pub(super) fn decode(bytes: &[u8]) -> Option<(Self, &[u8])> {
        let (millis, rest) = bytes.split_first_chunk::<8>()?;
        let (nanos, rest) = rest.split_first_chunk::<4>()?;
        let nanos = u32::from_be_bytes(*nanos);
        (u64::from(nanos) < NANOS_PER_MILLI).then_some((
            Self {
                millis: i64::from_be_bytes(*millis),
                nanos,
            },
            rest,
        ))
    }
}
