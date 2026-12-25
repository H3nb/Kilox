// SPDX-License-Identifier: MPL-2.0
//! Deterministic Libretro rumble/haptic bridge for Kilox `DeviceFeedback`.

use std::ffi::{c_int, c_uint};
use std::sync::atomic::{AtomicU16, AtomicU32, Ordering};
use std::sync::Arc;

use kilox_ffi::DeviceFeedback;

use crate::abi::Environment;
use crate::FRAME_RATE;

const GET_RUMBLE_INTERFACE: c_uint = 23;
const RUMBLE_STRONG: c_int = 0;
const RUMBLE_WEAK: c_int = 1;
const MAX_VIBRA_FRAMES: u32 = FRAME_RATE * 10;

pub(crate) type SetRumbleState = unsafe extern "C" fn(c_uint, c_int, u16) -> bool;

#[repr(C)]
pub(crate) struct RumbleInterface {
    pub(crate) set_rumble_state: Option<SetRumbleState>,
}

/// Shared atomic vibration timer updated by `DeviceFeedback` and stepped per frame.
#[derive(Default)]
struct SharedRumble {
    remaining_frames: AtomicU32,
    strength: AtomicU16,
}

impl SharedRumble {
    fn start(&self, frequency: u8, duration_ms: u64) {
        if frequency == 0 || duration_ms == 0 {
            self.stop();
            return;
        }
        let clamped_freq = u32::from(frequency.min(100));
        let strength = ((clamped_freq * u32::from(u16::MAX)) / 100) as u16;
        let frames = duration_ms
            .saturating_mul(u64::from(FRAME_RATE))
            .saturating_add(999)
            / 1_000;
        let frames = (frames.max(1)).min(u64::from(MAX_VIBRA_FRAMES)) as u32;
        self.strength.store(strength, Ordering::Relaxed);
        self.remaining_frames.store(frames, Ordering::Relaxed);
    }

    fn stop(&self) {
        self.remaining_frames.store(0, Ordering::Relaxed);
        self.strength.store(0, Ordering::Relaxed);
    }

    fn step_frame(&self) -> u16 {
        let remaining = self.remaining_frames.load(Ordering::Relaxed);
        if remaining == 0 {
            return 0;
        }
        let strength = self.strength.load(Ordering::Relaxed);
        let next = remaining - 1;
        self.remaining_frames.store(next, Ordering::Relaxed);
        if next == 0 {
            self.strength.store(0, Ordering::Relaxed);
        }
        strength
    }
}

/// `DeviceFeedback` adapter installed on `KiloxEngine`.
pub(crate) struct LibretroFeedback {
    shared: Arc<SharedRumble>,
}

impl DeviceFeedback for LibretroFeedback {
    fn start_vibra(&self, frequency: u8, duration_ms: u64) -> bool {
        self.shared.start(frequency, duration_ms);
        true
    }

    fn stop_vibra(&self) {
        self.shared.stop();
    }
}

/// Per-game rumble controller that drives Libretro's rumble callback on changes.
pub(crate) struct RumbleController {
    shared: Arc<SharedRumble>,
    last_sent: u16,
}

impl RumbleController {
    pub(crate) fn new() -> (Self, LibretroFeedback) {
        let shared = Arc::new(SharedRumble::default());
        let feedback = LibretroFeedback {
            shared: Arc::clone(&shared),
        };
        (
            Self {
                shared,
                last_sent: 0,
            },
            feedback,
        )
    }

    pub(crate) fn tick(&mut self, set_rumble: Option<SetRumbleState>, enabled: bool) {
        let desired = if enabled {
            self.shared.step_frame()
        } else {
            self.shared.stop();
            0
        };
        self.apply(set_rumble, desired);
    }

    pub(crate) fn stop(&mut self, set_rumble: Option<SetRumbleState>) {
        self.shared.stop();
        self.apply(set_rumble, 0);
    }

    #[allow(unsafe_code)]
    fn apply(&mut self, set_rumble: Option<SetRumbleState>, strength: u16) {
        if strength == self.last_sent {
            return;
        }
        if let Some(callback) = set_rumble {
            // SAFETY: Frontend supplied a live rumble callback via GET_RUMBLE_INTERFACE.
            unsafe {
                let _ = callback(0, RUMBLE_STRONG, strength);
                let _ = callback(0, RUMBLE_WEAK, strength / 2);
            }
        }
        self.last_sent = strength;
    }
}

#[allow(unsafe_code)]
pub(crate) fn query_interface(environment: Environment) -> Option<SetRumbleState> {
    let mut interface = RumbleInterface {
        set_rumble_state: None,
    };
    // SAFETY: GET_RUMBLE_INTERFACE writes a live repr(C) retro_rumble_interface.
    if unsafe { environment(GET_RUMBLE_INTERFACE, (&raw mut interface).cast()) } {
        interface.set_rumble_state
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    thread_local! {
        static CALLS: RefCell<Vec<(c_int, u16)>> = const { RefCell::new(Vec::new()) };
    }

    #[allow(unsafe_code)]
    unsafe extern "C" fn mock_rumble(_port: c_uint, effect: c_int, strength: u16) -> bool {
        CALLS.with_borrow_mut(|calls| calls.push((effect, strength)));
        true
    }

    #[test]
    fn rumble_scales_strength_counts_frames_and_stops_cleanly() {
        CALLS.with_borrow_mut(Vec::clear);
        let (mut controller, feedback) = RumbleController::new();
        assert!(feedback.start_vibra(100, 34)); // ceil(34 * 60 / 1000) = 3 frames

        // Frames 1..=3 keep full strength with only one start callback pair.
        for _ in 0..3 {
            controller.tick(Some(mock_rumble), true);
        }
        // Frame 4 turns off the motors cleanly.
        controller.tick(Some(mock_rumble), true);
        // Frame 5 is a no-op (no duplicate zero call).
        controller.tick(Some(mock_rumble), true);

        CALLS.with_borrow(|calls| {
            assert_eq!(
                calls.as_slice(),
                &[
                    (RUMBLE_STRONG, u16::MAX),
                    (RUMBLE_WEAK, u16::MAX / 2),
                    (RUMBLE_STRONG, 0),
                    (RUMBLE_WEAK, 0),
                ]
            );
        });

        // Disabled option suppresses vibration immediately.
        CALLS.with_borrow_mut(Vec::clear);
        assert!(feedback.start_vibra(80, 200));
        controller.tick(Some(mock_rumble), false);
        CALLS.with_borrow(|calls| assert!(calls.is_empty()));
    }
}
