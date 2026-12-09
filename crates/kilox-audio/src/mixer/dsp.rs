// SPDX-License-Identifier: GPL-3.0-only

use std::sync::{Mutex, MutexGuard};

const SOFT_CLIP_KNEE: f32 = 0.85;
const GAIN_RAMP_SECONDS: f32 = 0.004; // 4 ms smooth volume ramp

#[inline]
pub(crate) fn speed_ratio(speed_milli: u32) -> f64 {
    if speed_milli == 0 || speed_milli == 100_000 {
        1.0
    } else {
        (f64::from(speed_milli) / 100_000.0).clamp(0.25, 4.0)
    }
}

#[inline]
pub(crate) fn pitch_ratio(pitch_milli: i32) -> f64 {
    if pitch_milli == 0 {
        1.0
    } else {
        2.0_f64.powf(f64::from(pitch_milli.clamp(-12_000, 12_000)) / 12_000.0)
    }
}

#[inline]
pub(crate) fn speed_pitch_ratio(speed_milli: u32, pitch_milli: i32) -> f64 {
    speed_ratio(speed_milli) * pitch_ratio(pitch_milli)
}

/// 4-tap Catmull-Rom cubic Hermite interpolation (`y1` at `t=0`, `y2` at `t=1`).
#[inline]
pub(crate) fn cubic_hermite(y0: f32, y1: f32, y2: f32, y3: f32, t: f32) -> f32 {
    let a0 = -0.5 * y0 + 1.5 * y1 - 1.5 * y2 + 0.5 * y3;
    let a1 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
    let a2 = -0.5 * y0 + 0.5 * y2;
    ((a0 * t + a1) * t + a2) * t + y1
}

/// Smooth per-sample linear gain slewing to prevent clicks and zipper noise on volume changes.
#[derive(Clone, Copy)]
pub(crate) struct GainRamp {
    current: f32,
    target: f32,
}

impl GainRamp {
    pub(crate) fn new(initial: f32) -> Self {
        let clamped = initial.clamp(0.0, 1.0);
        Self {
            current: clamped,
            target: clamped,
        }
    }

    pub(crate) fn set_target(&mut self, next: f32) {
        self.target = next.clamp(0.0, 1.0);
    }

    #[inline]
    pub(crate) fn step_for_rate(output_rate_hz: u32) -> f32 {
        1.0 / (output_rate_hz as f32 * GAIN_RAMP_SECONDS).max(1.0)
    }

    #[inline]
    pub(crate) fn next(&mut self, max_step: f32) -> f32 {
        let diff = self.target - self.current;
        if diff.abs() <= max_step {
            self.current = self.target;
        } else {
            self.current += max_step.copysign(diff);
        }
        self.current
    }

    #[inline]
    pub(crate) fn is_silent(&self) -> bool {
        self.current <= 0.0 && self.target <= 0.0
    }
}

/// Gentle 1-pole low-pass filter smoothing upsampled low-rate PCM (<= 11.025 kHz, e.g. AMR-NB).
#[derive(Clone, Copy)]
pub(super) struct LowPass1Pole {
    alpha: f32,
    z_l: f32,
    z_r: f32,
    initialized: bool,
}

impl LowPass1Pole {
    pub(super) fn for_rates(source_rate_hz: u32, output_rate_hz: u32) -> Option<Self> {
        if source_rate_hz > 11_025 || output_rate_hz < source_rate_hz.saturating_mul(2) {
            return None;
        }
        let cutoff = (0.45 * source_rate_hz as f32).min(0.45 * output_rate_hz as f32);
        let rc = 1.0 / (std::f32::consts::TAU * cutoff.max(100.0));
        let dt = 1.0 / output_rate_hz as f32;
        let alpha = (dt / (rc + dt)).clamp(0.05, 1.0);
        Some(Self {
            alpha,
            z_l: 0.0,
            z_r: 0.0,
            initialized: false,
        })
    }

    #[inline]
    pub(super) fn filter(&mut self, l: f32, r: f32) -> (f32, f32) {
        if !self.initialized {
            self.z_l = l;
            self.z_r = r;
            self.initialized = true;
            return (l, r);
        }
        self.z_l += self.alpha * (l - self.z_l);
        self.z_r += self.alpha * (r - self.z_r);
        (self.z_l, self.z_r)
    }
}

pub(super) fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[inline]
pub(crate) fn soft_clip(sample: f32) -> f32 {
    if !sample.is_finite() {
        return 0.0;
    }
    let abs = sample.abs();
    if abs <= SOFT_CLIP_KNEE {
        sample
    } else {
        let headroom = 1.0 - SOFT_CLIP_KNEE;
        let shaped = SOFT_CLIP_KNEE + headroom * ((abs - SOFT_CLIP_KNEE) / headroom).tanh();
        shaped.copysign(sample)
    }
}

pub(super) fn to_i16(sample: f32) -> i16 {
    (sample * 32767.0) as i16
}

pub(super) fn mono_i16(left: f32, right: f32) -> i16 {
    ((i32::from(to_i16(left)) + i32::from(to_i16(right))) / 2) as i16
}
