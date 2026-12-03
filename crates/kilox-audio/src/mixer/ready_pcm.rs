// SPDX-License-Identifier: GPL-3.0-only
//! Bounded handoff from host-side compressed decoding to device rendering.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard, TryLockError},
};

#[derive(Clone)]
pub(super) struct ReadyPcm {
    frames: Arc<Mutex<VecDeque<[f32; 2]>>>,
    limit: usize,
}

impl ReadyPcm {
    pub(super) fn new(limit: usize) -> Self {
        Self {
            frames: Arc::new(Mutex::new(VecDeque::with_capacity(limit))),
            limit,
        }
    }

    fn lock(&self) -> MutexGuard<'_, VecDeque<[f32; 2]>> {
        self.frames
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    pub(super) fn clear(&self) {
        self.lock().clear();
    }

    pub(super) fn refill(
        &self,
        left: &mut [f32],
        right: &mut [f32],
        produce: impl FnOnce(&mut [f32], &mut [f32]) -> usize,
    ) {
        // There is one producer. While decoding off-lock, the consumer can
        // only make more room. The append cannot grow this ring.
        let free = self.limit - self.lock().len();
        if free == 0 {
            return;
        }
        let left = &mut left[..free];
        let right = &mut right[..free];
        left.fill(0.0);
        right.fill(0.0);
        let count = produce(left, right).min(free);
        self.lock().extend(
            left[..count]
                .iter()
                .zip(&right[..count])
                .map(|(&l, &r)| [l, r]),
        );
    }

    pub(super) fn mix(&self, left: &mut [f32], right: &mut [f32]) {
        let mut ready = match self.frames.try_lock() {
            Ok(ready) => ready,
            Err(TryLockError::Poisoned(error)) => error.into_inner(),
            Err(TryLockError::WouldBlock) => return,
        };
        let count = left.len().min(right.len()).min(ready.len());
        for ((l, r), [src_l, src_r]) in left.iter_mut().zip(right).zip(ready.drain(..count)) {
            *l += src_l;
            *r += src_r;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consumer_skips_contended_pcm_and_keeps_queued_frames_in_order() {
        let ready = ReadyPcm::new(3);
        let (mut left, mut right) = ([0.0; 3], [0.0; 3]);
        ready.refill(&mut left, &mut right, |l, r| {
            l.copy_from_slice(&[1.0, 2.0, 3.0]);
            r.copy_from_slice(&[4.0, 5.0, 6.0]);
            3
        });
        let locked = ready.lock();
        left.fill(0.0);
        right.fill(0.0);
        ready.mix(&mut left, &mut right);
        assert_eq!((left, right), ([0.0; 3], [0.0; 3]));
        drop(locked);
        ready.mix(&mut left[..1], &mut right[..1]);
        ready.refill(&mut [0.0; 3], &mut [0.0; 3], |l, r| {
            assert_eq!(l.len(), 1);
            l[0] = 7.0;
            r[0] = 8.0;
            1
        });
        assert_eq!((left[0], right[0]), (1.0, 4.0));
        ready.mix(&mut left[1..], &mut right[1..]);
        assert_eq!((left, right), ([1.0, 2.0, 3.0], [4.0, 5.0, 6.0]));
        ready.mix(&mut left[..1], &mut right[..1]);
        assert_eq!((left[0], right[0]), (8.0, 12.0));
        assert!(ready.lock().is_empty());
    }

    #[test]
    fn decoder_work_does_not_hold_the_pcm_ring_lock() {
        let ring = ReadyPcm::new(2);
        let (mut left, mut right) = ([0.0; 2], [0.0; 2]);
        ring.refill(&mut left, &mut right, |left, right| {
            left[0] = 1.0;
            right[0] = 2.0;
            1
        });
        ring.refill(&mut left, &mut right, |left, right| {
            // Simulate a device pull while the host is preparing the next block.
            let (mut l, mut r) = ([0.0], [0.0]);
            ring.mix(&mut l, &mut r);
            assert_eq!((l, r), ([1.0], [2.0]));
            left[0] = 3.0;
            right[0] = 4.0;
            1
        });
        left.fill(0.0);
        right.fill(0.0);
        ring.mix(&mut left, &mut right);
        assert_eq!((left, right), ([3.0, 0.0], [4.0, 0.0]));
    }
}
