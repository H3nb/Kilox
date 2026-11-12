// SPDX-License-Identifier: GPL-3.0-only
//! Seeded integral backend for CLDC 1.1 java.util.Random.
//!
//! The primary Random API mandates the 48-bit seed transformation, recurrence
//! and signed nextLong composition for portable sequences. This independently
//! authored backend implements those calculations for the default generator;
//! it does not bind guest methods, subclasses, time, locks or snapshots.

const MULTIPLIER: u64 = 0x5deece66d;
const MASK: u64 = (1 << 48) - 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JavaRandom {
    state: u64,
}

impl JavaRandom {
    pub fn new(seed: i64) -> Self {
        Self {
            state: (seed as u64 ^ MULTIPLIER) & MASK,
        }
    }

    pub fn set_seed(&mut self, seed: i64) {
        *self = Self::new(seed);
    }

    pub fn next_int(&mut self) -> i32 {
        self.next_32()
    }

    pub fn next_long(&mut self) -> i64 {
        let high = i64::from(self.next_32());
        let low = i64::from(self.next_32());
        // Java sign-extends the low int before addition; concatenating unsigned
        // halves would produce a different sequence when the low int is negative.
        (high << 32).wrapping_add(low)
    }

    /// Raw recurrence state, not the user seed supplied to new/set_seed.
    pub fn state_bits(&self) -> u64 {
        self.state
    }

    /// Validates a raw state without applying the user-seed transformation again.
    /// This is a state boundary helper, not a guest method or a snapshot codec.
    pub fn from_state_bits(bits: u64) -> Option<Self> {
        (bits <= MASK).then_some(Self { state: bits })
    }

    fn next_32(&mut self) -> i32 {
        self.state = self.state.wrapping_mul(MULTIPLIER).wrapping_add(11) & MASK;
        (self.state >> 16) as i32
    }
}
