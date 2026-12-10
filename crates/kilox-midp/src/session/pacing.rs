// SPDX-License-Identifier: GPL-3.0-only
use super::TimelineError;
use crate::execution::MAX_RUN_STEPS;

#[allow(unused_imports)]
use crate::profile::extensions::*;
const NORMAL_PERCENT: u16 = 100;
const MAX_PERCENT: u16 = 1_600;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SpeedError {
    OutOfRange,
}

#[derive(Clone, Copy)]
pub(super) struct Pacing {
    percent: u16,
    nanos_fraction: u8,
    steps_fraction: u8,
}

impl Default for Pacing {
    fn default() -> Self {
        Self {
            percent: NORMAL_PERCENT,
            nanos_fraction: 0,
            steps_fraction: 0,
        }
    }
}

impl Pacing {
    pub(super) fn percent(&self) -> u16 {
        self.percent
    }

    pub(super) fn fractions(&self) -> (u8, u8) {
        (self.nanos_fraction, self.steps_fraction)
    }

    pub(super) fn set_fractions(&mut self, nanos_fraction: u8, steps_fraction: u8) -> bool {
        if u16::from(nanos_fraction) >= NORMAL_PERCENT
            || u16::from(steps_fraction) >= NORMAL_PERCENT
        {
            return false;
        }
        self.nanos_fraction = nanos_fraction;
        self.steps_fraction = steps_fraction;
        true
    }

    pub(super) fn set_percent(&mut self, percent: u16) -> Result<(), SpeedError> {
        if !(1..=MAX_PERCENT).contains(&percent) {
            return Err(SpeedError::OutOfRange);
        }
        self.percent = percent;
        Ok(())
    }

    pub(super) fn scale(
        &mut self,
        elapsed_nanos: u64,
        budget: usize,
    ) -> Result<(u64, usize), TimelineError> {
        let percent = u128::from(self.percent);
        let denominator = u128::from(NORMAL_PERCENT);
        let nanos = u128::from(elapsed_nanos) * percent + u128::from(self.nanos_fraction);
        let steps = budget as u128 * percent + u128::from(self.steps_fraction);
        let delta = u64::try_from(nanos / denominator).map_err(|_| TimelineError::TimeLimit)?;
        let budget = (steps / denominator).min(MAX_RUN_STEPS as u128) as usize;
        self.nanos_fraction = (nanos % denominator) as u8;
        self.steps_fraction = (steps % denominator) as u8;
        Ok((delta, budget))
    }
}
