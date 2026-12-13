// SPDX-License-Identifier: GPL-3.0-only
use kilox::surface::Surface;

/// Guest-visible RGB only. Boot is tick zero, and supplies the initial hash.
#[derive(Default)]
pub struct FrameHistory {
    pub first_non_black_tick: Option<u32>,
    pub changes: u32,
    pub non_black: usize,
    pub hash: u64,
    sampled: bool,
}

impl FrameHistory {
    pub fn observe(&mut self, tick: u32, surface: &Surface) {
        let (hash, non_black) = measure(surface);
        if self.sampled && hash != self.hash {
            self.changes = self.changes.saturating_add(1);
        }
        if non_black > 0 {
            self.first_non_black_tick.get_or_insert(tick);
        }
        self.sampled = true;
        self.non_black = non_black;
        self.hash = hash;
    }
}

pub fn surface_frame_hash(surface: &Surface) -> u64 {
    measure(surface).0
}

fn measure(surface: &Surface) -> (u64, usize) {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut non_black = 0;
    for &argb in surface.pixels() {
        let rgb = argb & 0x00ff_ffff;
        non_black += usize::from(rgb != 0);
        hash ^= u64::from(rgb);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    (hash, non_black)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweep_tracks_a_static_menu_and_a_later_black_frame_separately() {
        let mut frames = FrameHistory::default();
        let black = Surface::new(2, 2, 0xff00_0000).unwrap();
        let menu = Surface::new(2, 2, 0xffff_0000).unwrap();
        frames.observe(0, &menu);
        frames.observe(1, &menu);
        assert_eq!(frames.first_non_black_tick, Some(0));
        assert_eq!((frames.changes, frames.non_black), (0, 4));
        frames.observe(2, &black);
        assert_eq!(frames.first_non_black_tick, Some(0));
        assert_eq!((frames.changes, frames.non_black), (1, 0));
        assert_eq!(frames.hash, surface_frame_hash(&black));
        let mut delayed = FrameHistory::default();
        delayed.observe(0, &black);
        delayed.observe(1, &menu);
        delayed.observe(2, &black);
        assert_eq!(delayed.first_non_black_tick, Some(1));
        assert_eq!(delayed.changes, 2);
    }
}
