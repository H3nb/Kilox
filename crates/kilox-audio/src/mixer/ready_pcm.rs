// SPDX-License-Identifier: GPL-3.0-only
//! Wait-free bounded SPSC handoff from host-side compressed decoding to device rendering.

use std::sync::{
    atomic::{AtomicU32, AtomicUsize, Ordering},
    Arc,
};

const NO_PENDING_CLEAR: usize = usize::MAX;

struct RingInner {
    /// Interleaved stereo slots (`[left, right]` as `f32::to_bits()`) of length `(capacity + 1) * 2`.
    slots: Box<[AtomicU32]>,
    capacity: usize,
    ring_len: usize,
    /// Consumer-owned read cursor in `0..ring_len`. Never written by the producer.
    head: AtomicUsize,
    /// Producer-owned write cursor in `0..ring_len`. Never written by the consumer.
    tail: AtomicUsize,
    /// Pending discard boundary (`0..ring_len`) published by producer `clear()`, or `NO_PENDING_CLEAR`.
    clear_to: AtomicUsize,
}

#[inline]
fn ring_distance(from: usize, to: usize, ring_len: usize) -> usize {
    if to >= from {
        to - from
    } else {
        ring_len - from + to
    }
}

#[derive(Clone)]
pub(super) struct ReadyPcm {
    inner: Arc<RingInner>,
}

impl ReadyPcm {
    pub(super) fn new(limit: usize) -> Self {
        let capacity = limit.max(1);
        let ring_len = capacity + 1;
        let slots: Vec<AtomicU32> = (0..ring_len * 2).map(|_| AtomicU32::new(0)).collect();
        Self {
            inner: Arc::new(RingInner {
                slots: slots.into_boxed_slice(),
                capacity,
                ring_len,
                head: AtomicUsize::new(0),
                tail: AtomicUsize::new(0),
                clear_to: AtomicUsize::new(NO_PENDING_CLEAR),
            }),
        }
    }

    /// Requests the consumer to discard all frames queued up to the producer's current `tail`.
    /// Producer-only; never writes `head`.
    pub(super) fn clear(&self) {
        let tail = self.inner.tail.load(Ordering::Relaxed);
        self.inner.clear_to.store(tail, Ordering::Release);
    }

    /// Producer-only refill. Computes free capacity without locking, runs `produce` into caller
    /// scratch buffers, and publishes produced frames with `Release` ordering on `tail`.
    pub(super) fn refill(
        &self,
        left: &mut [f32],
        right: &mut [f32],
        produce: impl FnOnce(&mut [f32], &mut [f32]) -> usize,
    ) {
        let head = self.inner.head.load(Ordering::Acquire);
        let tail = self.inner.tail.load(Ordering::Relaxed);
        let occupied = ring_distance(head, tail, self.inner.ring_len);
        let free = (self.inner.capacity - occupied)
            .min(left.len())
            .min(right.len());
        if free == 0 {
            return;
        }
        let left = &mut left[..free];
        let right = &mut right[..free];
        left.fill(0.0);
        right.fill(0.0);
        let count = produce(left, right).min(free);
        if count == 0 {
            return;
        }
        let ring_len = self.inner.ring_len;
        let mut idx = tail;
        for (&l, &r) in left[..count].iter().zip(&right[..count]) {
            let base = idx * 2;
            self.inner.slots[base].store(l.to_bits(), Ordering::Relaxed);
            self.inner.slots[base + 1].store(r.to_bits(), Ordering::Relaxed);
            idx += 1;
            if idx == ring_len {
                idx = 0;
            }
        }
        self.inner.tail.store(idx, Ordering::Release);
    }

    /// Consumer-only wait-free mix into `left`/`right`. Never blocks or drops frames on contention.
    pub(super) fn mix(&self, left: &mut [f32], right: &mut [f32]) {
        let ring_len = self.inner.ring_len;
        let mut head = self.inner.head.load(Ordering::Relaxed);
        // Load `tail` (Acquire) BEFORE consuming `clear_to` (AcqRel) so any `clear()` sequenced
        // before the observed `tail` is guaranteed to be seen and consumed here (never left stale).
        let tail = self.inner.tail.load(Ordering::Acquire);
        let clear_target = self.inner.clear_to.swap(NO_PENDING_CLEAR, Ordering::AcqRel);
        if clear_target != NO_PENDING_CLEAR {
            let avail = ring_distance(head, tail, ring_len);
            let skip = ring_distance(head, clear_target, ring_len);
            head = clear_target;
            self.inner.head.store(head, Ordering::Release);
            if skip >= avail {
                return;
            }
        }
        let avail = ring_distance(head, tail, ring_len);
        let count = left.len().min(right.len()).min(avail);
        if count == 0 {
            return;
        }
        let mut idx = head;
        for (l_slot, r_slot) in left[..count].iter_mut().zip(&mut right[..count]) {
            let base = idx * 2;
            let src_l = f32::from_bits(self.inner.slots[base].load(Ordering::Relaxed));
            let src_r = f32::from_bits(self.inner.slots[base + 1].load(Ordering::Relaxed));
            *l_slot += src_l;
            *r_slot += src_r;
            idx += 1;
            if idx == ring_len {
                idx = 0;
            }
        }
        self.inner.head.store(idx, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fifo_wrap_around_full_empty_and_zero_contention_refill() {
        let ring = ReadyPcm::new(3);
        let (mut left, mut right) = ([0.0; 3], [0.0; 3]);
        ring.refill(&mut left, &mut right, |l, r| {
            assert_eq!(l.len(), 3);
            l.copy_from_slice(&[1.0, 2.0, 3.0]);
            r.copy_from_slice(&[4.0, 5.0, 6.0]);
            3
        });
        // Full ring: refill is a no-op.
        let mut called = false;
        ring.refill(&mut left, &mut right, |_, _| {
            called = true;
            0
        });
        assert!(!called);

        // Consume 1 frame, then refill 1 frame while consumer pulls concurrently during produce().
        let (mut out_l, mut out_r) = ([0.0; 3], [0.0; 3]);
        ring.mix(&mut out_l[..1], &mut out_r[..1]);
        assert_eq!((out_l[0], out_r[0]), (1.0, 4.0));

        ring.refill(&mut left, &mut right, |l, r| {
            assert_eq!(l.len(), 1);
            // Consumer reads queued frames [2,3] with zero lock contention during producer work.
            ring.mix(&mut out_l[1..], &mut out_r[1..]);
            assert_eq!((out_l, out_r), ([1.0, 2.0, 3.0], [4.0, 5.0, 6.0]));
            l[0] = 7.0;
            r[0] = 8.0;
            1
        });

        // Wrap-around delivery of [7.0, 8.0] and empty check.
        out_l.fill(0.0);
        out_r.fill(0.0);
        ring.mix(&mut out_l, &mut out_r);
        assert_eq!((out_l, out_r), ([7.0, 0.0, 0.0], [8.0, 0.0, 0.0]));
    }

    #[test]
    fn clear_discards_stale_frames_and_preserves_subsequent_refill() {
        let ring = ReadyPcm::new(4);
        let (mut left, mut right) = ([0.0; 4], [0.0; 4]);
        ring.refill(&mut left, &mut right, |l, r| {
            l[..2].copy_from_slice(&[10.0, 20.0]);
            r[..2].copy_from_slice(&[30.0, 40.0]);
            2
        });
        ring.clear();
        // Refill fresh frames before consumer runs mix(): only fresh frames should be mixed.
        ring.refill(&mut left, &mut right, |l, r| {
            assert_eq!(l.len(), 2);
            l[..2].copy_from_slice(&[1.5, 2.5]);
            r[..2].copy_from_slice(&[3.5, 4.5]);
            2
        });
        let (mut out_l, mut out_r) = ([0.0; 4], [0.0; 4]);
        ring.mix(&mut out_l, &mut out_r);
        assert_eq!((out_l, out_r), ([1.5, 2.5, 0.0, 0.0], [3.5, 4.5, 0.0, 0.0]));

        // Clear with no subsequent refill yields silence and frees full capacity.
        ring.refill(&mut left, &mut right, |l, r| {
            l[..3].copy_from_slice(&[9.0, 9.0, 9.0]);
            r[..3].copy_from_slice(&[9.0, 9.0, 9.0]);
            3
        });
        ring.clear();
        out_l.fill(0.0);
        out_r.fill(0.0);
        ring.mix(&mut out_l, &mut out_r);
        assert_eq!((out_l, out_r), ([0.0; 4], [0.0; 4]));
        ring.refill(&mut left, &mut right, |l, _| {
            assert_eq!(l.len(), 4);
            0
        });
    }

    #[test]
    fn concurrent_spsc_preserves_exact_fifo_order_across_wrap_around() {
        const TOTAL_FRAMES: usize = 8_192;
        let producer_ring = ReadyPcm::new(37);
        let consumer_ring = producer_ring.clone();

        let producer = std::thread::spawn(move || {
            let mut next = 0usize;
            let (mut l_buf, mut r_buf) = ([0.0; 37], [0.0; 37]);
            while next < TOTAL_FRAMES {
                producer_ring.refill(&mut l_buf, &mut r_buf, |l, r| {
                    let count = l.len().min(TOTAL_FRAMES - next);
                    for i in 0..count {
                        let v = (next + i + 1) as f32;
                        l[i] = v;
                        r[i] = -v;
                    }
                    next += count;
                    count
                });
                if next < TOTAL_FRAMES {
                    std::thread::yield_now();
                }
            }
        });

        let mut received = 0usize;
        let (mut l_out, mut r_out) = ([0.0; 19], [0.0; 19]);
        while received < TOTAL_FRAMES {
            l_out.fill(0.0);
            r_out.fill(0.0);
            let want = l_out.len().min(TOTAL_FRAMES - received);
            consumer_ring.mix(&mut l_out[..want], &mut r_out[..want]);
            let mut got = 0usize;
            for i in 0..want {
                if l_out[i] == 0.0 && r_out[i] == 0.0 {
                    break;
                }
                let expected = (received + i + 1) as f32;
                assert_eq!(
                    l_out[i],
                    expected,
                    "left mismatch at frame {}",
                    received + i
                );
                assert_eq!(
                    r_out[i],
                    -expected,
                    "right mismatch at frame {}",
                    received + i
                );
                got += 1;
            }
            received += got;
            if got == 0 {
                std::thread::yield_now();
            }
        }
        producer.join().unwrap();
    }
}
