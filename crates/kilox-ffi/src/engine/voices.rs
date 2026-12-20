// SPDX-License-Identifier: MPL-2.0
//! Voice inputs borrow guest memory for one synchronization only. Store
//! ordinary batches on the stack without retaining those borrows on the engine.
const CAPACITY: usize = 8;

#[derive(Default)]
pub(super) enum VoiceBatch<T> {
    #[default]
    Empty,
    Local {
        data: [T; CAPACITY],
        len: usize,
    },
    Spill(Vec<T>),
}

impl<T: Copy> VoiceBatch<T> {
    pub(super) fn push(&mut self, value: T) {
        match self {
            Self::Empty => {
                *self = Self::Local {
                    data: [value; CAPACITY],
                    len: 1,
                }
            }
            Self::Local { data, len } if *len < CAPACITY => {
                data[*len] = value;
                *len += 1;
            }
            Self::Local { data, .. } => {
                let mut v = Vec::with_capacity(CAPACITY * 2);
                v.extend_from_slice(data);
                v.push(value);
                *self = Self::Spill(v);
            }
            Self::Spill(v) => v.push(value),
        }
    }
}

impl<T: Copy> FromIterator<T> for VoiceBatch<T> {
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
        let mut batch = Self::Empty;
        for voice in iter {
            batch.push(voice);
        }
        batch
    }
}

impl<T> std::ops::Deref for VoiceBatch<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        match self {
            Self::Empty => &[],
            Self::Local { data, len } => &data[..*len],
            Self::Spill(v) => v,
        }
    }
}

#[test]
fn batching_keeps_order_across_the_stack_limit() {
    for n in [0, 1, CAPACITY, CAPACITY + 1, 3 * CAPACITY] {
        let voices: VoiceBatch<_> = (0..n).collect();
        assert_eq!(
            voices.iter().copied().collect::<Vec<_>>(),
            (0..n).collect::<Vec<_>>()
        );
        assert_eq!(matches!(voices, VoiceBatch::Spill(_)), n > CAPACITY);
    }
}
