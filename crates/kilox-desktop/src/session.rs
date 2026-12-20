// SPDX-License-Identifier: GPL-3.0-only
//! Reusable desktop MIDlet session controller: loading, booting, virtual-clock
//! speed scaling, atomic snapshots, quick checkpoints, frame export, and fault
//! formatting shared by CLI, parallel sweep, and GUI frontends.

use std::fs::{self, File};
use std::io::BufWriter;
use std::path::Path;
#[cfg(any(feature = "wgpu", test))]
use std::time::{Duration, Instant};

use kilox::execution::SchedulerRunStop;
#[cfg(feature = "gui")]
use kilox::execution::TraceMask;
#[cfg(feature = "gui")]
use kilox::session::MidletState;
use kilox::session::{KeyInput, MidletRuntime, PointerInput, TimelineError};
use kilox::surface::Surface;
use kilox_ffi::{FfiError, KiloxEngine, PointerAction};

use crate::diagnostics::{capture_telemetry, ConsoleChannel, DiagnosticsHub, TelemetrySnapshot};
mod boot;
mod faults;

#[cfg(any(feature = "wgpu", test))]
pub use boot::drive_runtime_frame_budgeted;
#[cfg(feature = "gui")]
pub(crate) use boot::metadata_from_archive;
#[cfg(test)]
pub use boot::open_runtime;
#[allow(unused_imports)]
pub use boot::{
    boot_midlet_detailed, extract_suite_metadata, host_clock_ms, open_runtime_detailed,
    read_jar_bounded, scale_nanos, visible_command_labels, OpenRuntimeParams, SuiteMetadata,
};
#[cfg(any(feature = "wgpu", test))]
pub use faults::format_runtime_error;
pub(crate) use faults::lifecycle_fault;
pub use faults::FaultSummary;

const STARTUP_TICKS_LIMIT: u32 = 2_000;
#[cfg_attr(not(feature = "gui"), allow(dead_code))]
pub const MIN_SPEED_MULTIPLIER: f32 = 0.25;
#[cfg_attr(not(feature = "gui"), allow(dead_code))]
pub const MAX_SPEED_MULTIPLIER: f32 = 8.0;

/// High-level desktop session owning a live `KiloxEngine`, `DiagnosticsHub`,
/// virtual-clock speed control, and atomic snapshot/checkpoint management.
pub struct DesktopSession {
    pub(crate) engine: KiloxEngine,
    diagnostics: DiagnosticsHub,
    speed_multiplier: f32,
    #[cfg(feature = "gui")]
    quick_checkpoint: Option<Vec<u8>>,
    mirror_trace_to_console: bool,
}

#[cfg_attr(not(feature = "gui"), allow(dead_code))]
impl DesktopSession {
    pub fn from_runtime(runtime: MidletRuntime, echo_console: bool) -> Self {
        let mut diagnostics = DiagnosticsHub::default();
        diagnostics.set_echo_to_terminal(echo_console);
        Self {
            engine: KiloxEngine::from_workbench_runtime(runtime, false),
            diagnostics,
            speed_multiplier: 1.0,
            #[cfg(feature = "gui")]
            quick_checkpoint: None,
            mirror_trace_to_console: true,
        }
    }

    pub fn runtime(&self) -> &MidletRuntime {
        self.engine.inspection()
    }

    pub fn diagnostics(&self) -> &DiagnosticsHub {
        &self.diagnostics
    }

    pub fn diagnostics_mut(&mut self) -> &mut DiagnosticsHub {
        &mut self.diagnostics
    }

    pub fn set_trace_console_mirror(&mut self, enabled: bool) {
        self.mirror_trace_to_console = enabled;
    }

    #[cfg(feature = "gui")]
    pub fn set_trace_mask(&mut self, mask: TraceMask, capacity: usize) {
        self.engine.set_trace_mask(mask, capacity);
    }

    #[cfg(feature = "gui")]
    pub fn trace_mask(&self) -> TraceMask {
        self.runtime().trace_mask()
    }

    pub fn poll_diagnostics(&mut self) {
        self.diagnostics
            .poll_runtime(&mut self.engine, self.mirror_trace_to_console);
    }

    pub fn flush_diagnostics(&mut self) {
        self.diagnostics
            .poll_runtime(&mut self.engine, self.mirror_trace_to_console);
        let now_ms = self.engine.inspection().session().timeline().now_nanos() / 1_000_000;
        self.diagnostics.flush_partial_lines(now_ms);
    }

    pub fn speed_multiplier(&self) -> f32 {
        self.speed_multiplier
    }

    pub fn set_speed_multiplier(&mut self, speed: f32) {
        if speed.is_finite() {
            self.speed_multiplier = speed.clamp(MIN_SPEED_MULTIPLIER, MAX_SPEED_MULTIPLIER);
        }
    }

    /// Boots the underlying runtime and records initial guest console output.
    #[cfg(test)]
    pub fn boot(&mut self, step_budget: usize) -> Result<(), String> {
        self.boot_detailed(step_budget, host_clock_ms())
            .map_err(|fault| fault.message)
    }

    /// Boots the underlying runtime, returning a structured fault summary on failure.
    pub fn boot_detailed(&mut self, step_budget: usize, clock_ms: i64) -> Result<(), FaultSummary> {
        let result = boot_midlet_detailed(&mut self.engine, step_budget, clock_ms);
        self.diagnostics
            .poll_runtime(&mut self.engine, self.mirror_trace_to_console);
        if let Err(fault) = &result {
            let now_ms = self.engine.inspection().session().timeline().now_nanos() / 1_000_000;
            self.diagnostics
                .push(now_ms, ConsoleChannel::Vm, fault.message.clone());
        }
        result
    }

    /// Scales `elapsed_nanos` by `speed_multiplier` and drives one virtual slice.
    pub fn drive_scaled(
        &mut self,
        elapsed_nanos: u64,
        step_budget: usize,
    ) -> Result<SchedulerRunStop, FfiError> {
        let scaled = scale_nanos(elapsed_nanos, self.speed_multiplier);
        let res = boot::advance(&mut self.engine, scaled, step_budget);
        self.diagnostics
            .poll_runtime(&mut self.engine, self.mirror_trace_to_console);
        res
    }

    /// Preserve normal guest scheduling, including the first post-boot cleanup slice.
    pub fn drive_detailed(
        &mut self,
        nanos: u64,
        budget: usize,
        tick: u32,
    ) -> Result<SchedulerRunStop, FaultSummary> {
        let stop = self.drive_scaled(nanos, budget).map_err(|err| {
            faults::extract_fault_summary(
                &format!("runtime fault at tick {tick}"),
                &err,
                self.engine.inspection(),
            )
        })?;
        faults::lifecycle_fault(self.runtime()).map_or(Ok(stop), Err)
    }

    /// Recording and playback share the smoke runner's single fixed slice.
    #[cfg(feature = "gui")]
    pub fn step_replay_frame(&mut self, fps: u32, budget: usize) -> Result<u64, FfiError> {
        let before = self
            .engine
            .inspection()
            .session()
            .scheduler()
            .executed_steps();
        boot::advance(
            &mut self.engine,
            1_000_000_000 / u64::from(fps.max(1)),
            budget,
        )?;
        self.poll_diagnostics();
        Ok(self
            .runtime()
            .session()
            .scheduler()
            .executed_steps()
            .saturating_sub(before))
    }

    /// Drives as many `step_budget` slices as fit inside `work_budget` (or until
    /// the guest goes quiescent), waking short mid-frame timers and advancing the
    /// virtual clock once per frame rather than splitting into micro-ticks.
    ///
    /// Returns the total number of VM instructions executed during this frame.
    #[cfg(any(feature = "wgpu", test))]
    pub fn drive_frame_budgeted(
        &mut self,
        step_budget: usize,
        last_tick: &mut Instant,
        work_budget: Duration,
    ) -> Result<u64, FfiError> {
        let steps_before = self
            .engine
            .inspection()
            .session()
            .scheduler()
            .executed_steps();
        let speed = self.speed_multiplier;
        let result = drive_runtime_frame_budgeted(
            &mut self.engine,
            step_budget,
            last_tick,
            work_budget,
            speed,
        );
        self.diagnostics
            .poll_runtime(&mut self.engine, self.mirror_trace_to_console);
        result?;
        let steps_after = self
            .engine
            .inspection()
            .session()
            .scheduler()
            .executed_steps();
        Ok(steps_after.saturating_sub(steps_before))
    }

    /// Advances exactly one logical frame (`1s / fps`) while looping through
    /// `BudgetExhausted` slices (up to `work_budget`) so heavy MIDlets actually
    /// complete a full frame when single-stepping in the debugger.
    #[cfg(feature = "gui")]
    pub fn step_single_frame_budgeted(
        &mut self,
        fps: u32,
        step_budget: usize,
        work_budget: Duration,
    ) -> Result<u64, FfiError> {
        let steps_before = self
            .engine
            .inspection()
            .session()
            .scheduler()
            .executed_steps();
        let frame_nanos = 1_000_000_000u64 / u64::from(fps.max(1));
        let scaled = scale_nanos(frame_nanos, self.speed_multiplier);
        let work_until = Instant::now() + work_budget;

        let mut stop = boot::advance(&mut self.engine, scaled, step_budget)?;
        while stop == SchedulerRunStop::BudgetExhausted
            && Instant::now() < work_until
            && self.engine.inspection().state() != Some(MidletState::Destroyed)
        {
            stop = boot::advance(&mut self.engine, 0, step_budget)?;
        }
        self.diagnostics
            .poll_runtime(&mut self.engine, self.mirror_trace_to_console);
        let steps_after = self
            .engine
            .inspection()
            .session()
            .scheduler()
            .executed_steps();
        Ok(steps_after.saturating_sub(steps_before))
    }

    /// Captures an atomic binary snapshot of the entire runtime.
    pub fn save_snapshot_bytes(&mut self) -> Result<Vec<u8>, String> {
        self.runtime().completed_boot_phase().map_err(|err| {
            format!("cannot save during startup or lifecycle transition: {err:?}")
        })?;
        let bytes = self
            .engine
            .save_state()
            .map_err(|err| format!("failed to save state snapshot: {err:?}"))?;
        let now_ms = self.engine.inspection().session().timeline().now_nanos() / 1_000_000;
        self.diagnostics.push(
            now_ms,
            ConsoleChannel::Host,
            format!("Saved snapshot ({} bytes)", bytes.len()),
        );
        Ok(bytes)
    }

    /// Restores an atomic binary snapshot, resetting host audio voices and stream cursors.
    #[cfg(feature = "gui")]
    pub fn restore_snapshot_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.engine
            .load_ready_state(bytes)
            .map_err(|err| format!("failed to restore state snapshot: {err:?}"))?;
        self.diagnostics
            .reset_stream_cursors(self.engine.inspection());
        if let Some(warning) = self.engine.take_restore_audio_warning() {
            let now_ms = self.runtime().session().timeline().now_nanos() / 1_000_000;
            self.diagnostics
                .push(now_ms, ConsoleChannel::Audio, warning.to_string());
        }
        let now_ms = self.engine.inspection().session().timeline().now_nanos() / 1_000_000;
        self.diagnostics.push(
            now_ms,
            ConsoleChannel::Host,
            format!("Restored snapshot ({} bytes)", bytes.len()),
        );
        Ok(())
    }

    /// Saves an in-memory quick checkpoint for instant debugging rewind.
    #[cfg(feature = "gui")]
    pub fn save_quick_checkpoint(&mut self) -> Result<usize, String> {
        let bytes = self.save_snapshot_bytes()?;
        let len = bytes.len();
        self.quick_checkpoint = Some(bytes);
        Ok(len)
    }

    /// Rewinds to the last in-memory quick checkpoint if one exists.
    #[cfg(feature = "gui")]
    pub fn restore_quick_checkpoint(&mut self) -> Result<bool, String> {
        let Some(bytes) = self.quick_checkpoint.take() else {
            return Ok(false);
        };
        let result = self.restore_snapshot_bytes(&bytes);
        self.quick_checkpoint = Some(bytes);
        result?;
        Ok(true)
    }

    /// Enqueues a single key press/release/repeat at current virtual time.
    pub fn enqueue_key(&mut self, key: KeyInput) {
        let _ = match key {
            KeyInput::Pressed(code) => self.engine.send_key(code, true),
            KeyInput::Released(code) => self.engine.send_key(code, false),
            KeyInput::Repeated(code) => self.engine.send_key_repeat(code),
            _ => return,
        };
    }

    pub fn enqueue_pointer(&mut self, event: PointerInput) {
        let (p, action) = match event {
            PointerInput::Pressed(p) => (p, PointerAction::Pressed),
            PointerInput::Released(p) => (p, PointerAction::Released),
            PointerInput::Dragged(p) => (p, PointerAction::Dragged),
            _ => return,
        };
        match self.engine.send_pointer(p.x, p.y, action) {
            Ok(())
            | Err(FfiError::Timeline(
                TimelineError::PointerUnavailable | TimelineError::QueueFull,
            )) => {}
            Err(e) => eprintln!("pointer event skipped: {e:?}"),
        }
    }

    pub fn activate_softkey(&mut self, slot: usize) -> bool {
        self.engine.activate_visible_command(slot).unwrap_or(false)
    }

    /// Captures structured VM, thread, UI, and RMS telemetry.
    pub fn telemetry(&self) -> TelemetrySnapshot {
        capture_telemetry(self.runtime())
    }
}

/// Counts pixels with any non-zero RGB channel.
pub fn count_non_black_pixels(surface: &Surface) -> usize {
    surface
        .pixels()
        .iter()
        .filter(|&&px| (px & 0x00ff_ffff) != 0)
        .count()
}

mod frames;
pub use frames::{surface_frame_hash, FrameHistory};

/// Saves a logical `Surface` as binary PPM (P6).
pub fn write_ppm(path: &Path, surface: &Surface) -> Result<(), String> {
    let (w, h) = surface.dimensions();
    let mut out = Vec::with_capacity(32 + (w as usize) * (h as usize) * 3);
    out.extend_from_slice(format!("P6\n{w} {h}\n255\n").as_bytes());
    for &argb in surface.pixels() {
        out.push(((argb >> 16) & 0xff) as u8);
        out.push(((argb >> 8) & 0xff) as u8);
        out.push((argb & 0xff) as u8);
    }
    fs::write(path, out).map_err(|err| format!("failed to write PPM '{}': {err}", path.display()))
}

/// Saves a logical `Surface` as an opaque RGB PNG image.
pub fn write_png(path: &Path, surface: &Surface) -> Result<(), String> {
    let (w, h) = surface.dimensions();
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)
            .map_err(|err| format!("failed to create directory '{}': {err}", parent.display()))?;
    }
    let file = File::create(path)
        .map_err(|err| format!("failed to create PNG '{}': {err}", path.display()))?;
    let writer = BufWriter::new(file);
    let mut encoder = png::Encoder::new(writer, w, h);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut png_writer = encoder
        .write_header()
        .map_err(|err| format!("failed to encode PNG header '{}': {err}", path.display()))?;

    let mut rgb = Vec::with_capacity((w as usize) * (h as usize) * 3);
    for &argb in surface.pixels() {
        rgb.push(((argb >> 16) & 0xff) as u8);
        rgb.push(((argb >> 8) & 0xff) as u8);
        rgb.push((argb & 0xff) as u8);
    }
    png_writer
        .write_image_data(&rgb)
        .map_err(|err| format!("failed to write PNG pixels '{}': {err}", path.display()))?;
    png_writer
        .finish()
        .map_err(|err| format!("failed to finalize PNG '{}': {err}", path.display()))
}

#[cfg(test)]
mod boot_tests;
#[cfg(test)]
mod tests;
