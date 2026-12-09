// SPDX-License-Identifier: GPL-3.0-only
//! Reusable desktop MIDlet session controller: loading, booting, virtual-clock
//! speed scaling, atomic snapshots, quick checkpoints, frame export, and fault
//! formatting shared by CLI, parallel sweep, and GUI frontends.

use std::fs::{self, File};
use std::io::{BufWriter, Read};
use std::path::Path;
#[cfg(any(feature = "wgpu", test))]
use std::time::{Duration, Instant};
use std::time::{SystemTime, UNIX_EPOCH};

use kilox::archive::{ArchiveLimits, PackageArchive};
use kilox::execution::SchedulerRunStop;
#[cfg(feature = "gui")]
use kilox::execution::TraceMask;
use kilox::session::{
    DeviceProfile, KeyInput, MidletError, MidletLimits, MidletRuntime, MidletState, PointerInput,
    TimedInput, TimelineError,
};
use kilox::surface::Surface;
use serde::{Deserialize, Serialize};

#[cfg(feature = "gui")]
use crate::audio::DesktopAudio;
use crate::diagnostics::{capture_telemetry, ConsoleChannel, DiagnosticsHub, TelemetrySnapshot};

const STARTUP_TICKS_LIMIT: u32 = 2_000;
#[cfg_attr(not(feature = "gui"), allow(dead_code))]
pub const MIN_SPEED_MULTIPLIER: f32 = 0.25;
#[cfg_attr(not(feature = "gui"), allow(dead_code))]
pub const MAX_SPEED_MULTIPLIER: f32 = 8.0;

/// Lightweight suite metadata read from `META-INF/MANIFEST.MF` (with optional JAD).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuiteMetadata {
    pub name: Option<String>,
    pub vendor: Option<String>,
    pub version: Option<String>,
    pub icon_path: Option<String>,
}

/// Structured summary of an uncaught guest fault or VM execution error.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FaultSummary {
    pub message: String,
    pub exception_class: Option<String>,
    pub exception_message: Option<String>,
    pub top_frame: Option<String>,
    pub stack_trace: Vec<String>,
}

/// Structured load/preparation error pairing a concise grouping signature with
/// the full human-readable diagnostic message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadErrorDetail {
    pub signature: String,
    pub message: String,
}

/// Reads bounded JAR bytes from disk against the configured archive limit.
pub fn read_jar_bounded(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    let mut jar_bytes = Vec::new();
    File::open(path)
        .and_then(|file| {
            file.take((limit as u64).saturating_add(1))
                .read_to_end(&mut jar_bytes)
        })
        .map_err(|err| format!("failed to read JAR '{}': {err}", path.display()))?;
    if jar_bytes.len() > limit {
        return Err(format!(
            "JAR '{}' exceeds the configured --jar-mib limit",
            path.display()
        ));
    }
    Ok(jar_bytes)
}

/// Extracts `MIDlet-Name`, `MIDlet-Vendor`, `MIDlet-Version`, and `MIDlet-Icon`
/// from a JAR archive using Kilox's lenient suite manifest parser.
pub fn extract_suite_metadata(jar_bytes: &[u8], limits: ArchiveLimits) -> SuiteMetadata {
    let Ok(archive) = PackageArchive::open_with_limits(jar_bytes, limits) else {
        return SuiteMetadata::default();
    };
    let Ok(Some(manifest)) = archive.lenient_suite_manifest_main() else {
        return SuiteMetadata::default();
    };
    let mut icon_path = manifest
        .get("MIDlet-Icon")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    if icon_path.is_none() {
        if let Some(midlet1) = manifest.get("MIDlet-1") {
            let mut parts = midlet1.split(',');
            let _name = parts.next();
            if let Some(icon) = parts.next().map(str::trim).filter(|s| !s.is_empty()) {
                icon_path = Some(icon.to_owned());
            }
        }
    }
    SuiteMetadata {
        name: manifest
            .get("MIDlet-Name")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        vendor: manifest
            .get("MIDlet-Vendor")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        version: manifest
            .get("MIDlet-Version")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        icon_path,
    }
}

/// Parameters required to instantiate a `MidletRuntime` from raw package bytes.
pub struct OpenRuntimeParams<'a> {
    pub jar_bytes: &'a [u8],
    pub jad_bytes: Option<&'a [u8]>,
    pub jar_display_name: &'a str,
    pub midlet_number: u16,
    pub main_class: Option<&'a str>,
    pub width: u32,
    pub height: u32,
    pub limits: MidletLimits,
    pub device_profile: DeviceProfile,
}

/// Opens and configures a `MidletRuntime` without booting guest bytecode yet.
pub fn open_runtime(params: &OpenRuntimeParams<'_>) -> Result<MidletRuntime, String> {
    open_runtime_detailed(params).map_err(|detail| detail.message)
}

/// Opens and configures a `MidletRuntime`, returning both a granular failure
/// signature (for sweep bucketing & AI triage) and the full error message.
pub fn open_runtime_detailed(
    params: &OpenRuntimeParams<'_>,
) -> Result<MidletRuntime, LoadErrorDetail> {
    let logical_surface =
        Surface::new(params.width, params.height, 0xff00_0000).map_err(|err| LoadErrorDetail {
            signature: "InvalidDimensions".to_owned(),
            message: format!("invalid logical screen dimensions: {err}"),
        })?;

    let result = match params.main_class {
        Some(class_name) => MidletRuntime::new_with_limits(
            params.jar_bytes,
            class_name.as_bytes(),
            logical_surface,
            params.limits,
        ),
        None => MidletRuntime::new_from_package_with_limits(
            params.jar_bytes,
            params.jad_bytes,
            params.midlet_number,
            logical_surface,
            params.limits,
        ),
    };

    let mut runtime = result.map_err(|err| {
        let prepare_detail = matches!(
            err,
            MidletError::Session(
                kilox::session::SessionError::Program(_)
                    | kilox::session::SessionError::Scheduler(_)
            )
        )
        .then(kilox::execution::last_prepare_error_detail)
        .flatten();
        let signature = classify_load_error(&err, prepare_detail.as_deref());
        let message = format_load_error(
            &err,
            prepare_detail.as_deref(),
            params.jar_bytes,
            params.jar_display_name,
            params.main_class.is_some(),
            params.limits.archive,
        );
        LoadErrorDetail { signature, message }
    })?;
    runtime.set_device_profile(params.device_profile);
    runtime.set_aac_playback_supported(true);
    Ok(runtime)
}

/// Classifies a package/preparation `MidletError` into a compact, actionable
/// grouping signature (preserving exact missing class/method/opcode details).
pub fn classify_load_error(err: &MidletError, prepare_detail: Option<&str>) -> String {
    if let Some(detail) = prepare_detail.map(str::trim).filter(|s| !s.is_empty()) {
        let first_line = detail.lines().next().unwrap_or(detail);
        let short = truncate_chars(first_line, 140);
        return format!("Prepare: {short}");
    }
    truncate_chars(&format!("{err:?}"), 140)
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_owned()
    } else {
        let mut out: String = s.chars().take(max_chars).collect();
        out.push_str("...");
        out
    }
}

/// Seeds the guest wall clock from host Unix time and executes the MIDlet
/// constructor plus initial `startApp()` slice, returning a structured fault
/// summary on failure.
pub fn boot_midlet_detailed(
    runtime: &mut MidletRuntime,
    budget: usize,
) -> Result<(), FaultSummary> {
    seed_wall_clock(runtime);

    // 1. Run constructor until MIDlet reaches initial Paused state.
    for _ in 0..STARTUP_TICKS_LIMIT {
        if runtime.state().is_some() {
            break;
        }
        let stop = match runtime.run(budget) {
            Ok(stop) => stop,
            Err(err) => {
                return Err(extract_fault_summary(
                    "MIDlet constructor failed",
                    &err,
                    runtime,
                ));
            }
        };
        if stop == SchedulerRunStop::Quiescent && runtime.state().is_none() {
            if let Err(err) = runtime.drive(16_666_667, budget) {
                return Err(extract_fault_summary(
                    "MIDlet constructor failed",
                    &err,
                    runtime,
                ));
            }
        }
    }

    match runtime.state() {
        Some(MidletState::Paused) => {
            runtime.request_start().map_err(|err| FaultSummary {
                message: format!("failed to request startApp(): {err:?}"),
                exception_class: Some(format!("RequestStart({err:?})")),
                exception_message: None,
                top_frame: None,
                stack_trace: Vec::new(),
            })?;
        }
        Some(MidletState::Active) => {}
        Some(MidletState::Destroyed) => {
            return Err(FaultSummary {
                message: "MIDlet destroyed itself during construction".to_owned(),
                exception_class: Some("DestroyedInConstructor".to_owned()),
                exception_message: None,
                top_frame: None,
                stack_trace: Vec::new(),
            });
        }
        Some(_) => {}
        None => {
            return Err(FaultSummary {
                message: "MIDlet constructor did not finish within startup budget (try increasing --budget)".to_owned(),
                exception_class: Some("ConstructorBudgetExceeded".to_owned()),
                exception_message: None,
                top_frame: None,
                stack_trace: Vec::new(),
            });
        }
    }

    // 2. Drive one initial tick so startApp() can paint its first frame.
    if let Err(err) = runtime.run(budget) {
        return Err(extract_fault_summary(
            "MIDlet startApp() failed",
            &err,
            runtime,
        ));
    }
    Ok(())
}

/// Seeds the guest wall clock from host Unix time and executes the MIDlet
/// constructor plus initial `startApp()` slice.
pub fn boot_midlet(runtime: &mut MidletRuntime, budget: usize) -> Result<(), String> {
    boot_midlet_detailed(runtime, budget).map_err(|fault| fault.message)
}

/// High-level desktop session owning a live `MidletRuntime`, `DiagnosticsHub`,
/// virtual-clock speed control, and atomic snapshot/checkpoint management.
pub struct DesktopSession {
    runtime: MidletRuntime,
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
            runtime,
            diagnostics,
            speed_multiplier: 1.0,
            #[cfg(feature = "gui")]
            quick_checkpoint: None,
            mirror_trace_to_console: true,
        }
    }

    pub fn runtime(&self) -> &MidletRuntime {
        &self.runtime
    }

    pub fn runtime_mut(&mut self) -> &mut MidletRuntime {
        &mut self.runtime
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
        self.runtime.set_trace_mask(mask, capacity);
    }

    #[cfg(feature = "gui")]
    pub fn trace_mask(&self) -> TraceMask {
        self.runtime.trace_mask()
    }

    pub fn poll_diagnostics(&mut self) {
        self.diagnostics
            .poll_runtime(&mut self.runtime, self.mirror_trace_to_console);
    }

    pub fn flush_diagnostics(&mut self) {
        self.diagnostics
            .poll_runtime(&mut self.runtime, self.mirror_trace_to_console);
        let now_ms = self.runtime.session().timeline().now_nanos() / 1_000_000;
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
    #[cfg(any(feature = "gui", test))]
    pub fn boot(&mut self, step_budget: usize) -> Result<(), String> {
        self.boot_detailed(step_budget)
            .map_err(|fault| fault.message)
    }

    /// Boots the underlying runtime, returning a structured fault summary on failure.
    pub fn boot_detailed(&mut self, step_budget: usize) -> Result<(), FaultSummary> {
        let result = boot_midlet_detailed(&mut self.runtime, step_budget);
        self.diagnostics
            .poll_runtime(&mut self.runtime, self.mirror_trace_to_console);
        if let Err(fault) = &result {
            let now_ms = self.runtime.session().timeline().now_nanos() / 1_000_000;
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
    ) -> Result<SchedulerRunStop, MidletError> {
        let scaled = scale_nanos(elapsed_nanos, self.speed_multiplier);
        let res = self.runtime.drive(scaled, step_budget);
        self.diagnostics
            .poll_runtime(&mut self.runtime, self.mirror_trace_to_console);
        res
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
    ) -> Result<u64, MidletError> {
        let steps_before = self.runtime.session().scheduler().executed_steps();
        let speed = self.speed_multiplier;
        let result = drive_runtime_frame_budgeted(
            &mut self.runtime,
            step_budget,
            last_tick,
            work_budget,
            speed,
        );
        self.diagnostics
            .poll_runtime(&mut self.runtime, self.mirror_trace_to_console);
        result?;
        let steps_after = self.runtime.session().scheduler().executed_steps();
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
    ) -> Result<u64, MidletError> {
        let steps_before = self.runtime.session().scheduler().executed_steps();
        let frame_nanos = 1_000_000_000u64 / u64::from(fps.max(1));
        let scaled = scale_nanos(frame_nanos, self.speed_multiplier);
        let work_until = Instant::now() + work_budget;

        let mut stop = self.runtime.drive(scaled, step_budget)?;
        while stop == SchedulerRunStop::BudgetExhausted
            && Instant::now() < work_until
            && self.runtime.state() != Some(MidletState::Destroyed)
        {
            stop = self.runtime.run(step_budget)?;
        }
        self.diagnostics
            .poll_runtime(&mut self.runtime, self.mirror_trace_to_console);
        let steps_after = self.runtime.session().scheduler().executed_steps();
        Ok(steps_after.saturating_sub(steps_before))
    }

    /// Captures an atomic binary snapshot of the entire runtime.
    pub fn save_snapshot_bytes(&mut self) -> Result<Vec<u8>, String> {
        let bytes = self
            .runtime
            .save_snapshot()
            .map_err(|err| format!("failed to save state snapshot: {err:?}"))?;
        let now_ms = self.runtime.session().timeline().now_nanos() / 1_000_000;
        self.diagnostics.push(
            now_ms,
            ConsoleChannel::Host,
            format!("Saved snapshot ({} bytes)", bytes.len()),
        );
        Ok(bytes)
    }

    /// Restores an atomic binary snapshot, resetting host audio voices and stream cursors.
    #[cfg(feature = "gui")]
    pub fn restore_snapshot_bytes(
        &mut self,
        bytes: &[u8],
        audio: Option<&mut DesktopAudio>,
    ) -> Result<(), String> {
        self.runtime
            .restore_snapshot(bytes)
            .map_err(|err| format!("failed to restore state snapshot: {err:?}"))?;
        if let Some(sink) = audio {
            sink.reset_voices();
        }
        self.diagnostics.reset_stream_cursors(&self.runtime);
        let now_ms = self.runtime.session().timeline().now_nanos() / 1_000_000;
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
    pub fn restore_quick_checkpoint(
        &mut self,
        audio: Option<&mut DesktopAudio>,
    ) -> Result<bool, String> {
        let Some(bytes) = self.quick_checkpoint.clone() else {
            return Ok(false);
        };
        self.restore_snapshot_bytes(&bytes, audio)?;
        Ok(true)
    }

    /// Enqueues a single key press/release/repeat at current virtual time.
    pub fn enqueue_key(&mut self, key: KeyInput) {
        let now = self.runtime.session().timeline().now_nanos();
        let _ = self
            .runtime
            .enqueue_input(TimedInput { at_nanos: now, key });
    }

    /// Enqueues a pointer event at current virtual time.
    pub fn enqueue_pointer(&mut self, event: PointerInput) {
        enqueue_pointer(&mut self.runtime, event);
    }

    /// Activates the N-th visible MIDP command (0 = left softkey, 1 = right softkey).
    pub fn activate_softkey(&mut self, slot: usize) -> bool {
        try_activate_softkey_command(&mut self.runtime, slot)
    }

    /// Captures structured VM, thread, UI, and RMS telemetry.
    pub fn telemetry(&self) -> TelemetrySnapshot {
        capture_telemetry(&self.runtime)
    }
}

pub fn scale_nanos(elapsed_nanos: u64, speed_multiplier: f32) -> u64 {
    if (speed_multiplier - 1.0).abs() < f32::EPSILON {
        return elapsed_nanos;
    }
    let scaled = (elapsed_nanos as f64) * f64::from(speed_multiplier);
    if !scaled.is_finite() || scaled <= 0.0 {
        0
    } else if scaled >= u64::MAX as f64 {
        u64::MAX
    } else {
        scaled.round() as u64
    }
}

/// Shared multi-slice frame driver for desktop windows and the `egui` GUI so busy
/// MIDlets get full CPU budget per frame without starving timers or wall clocks.
#[cfg(any(feature = "wgpu", test))]
pub fn drive_runtime_frame_budgeted(
    runtime: &mut MidletRuntime,
    step_budget: usize,
    last_tick: &mut Instant,
    work_budget: Duration,
    speed_multiplier: f32,
) -> Result<(), MidletError> {
    let mut now = Instant::now();
    let work_until = now + work_budget;
    let mut advance_clock = true;
    loop {
        let stop = if advance_clock {
            let elapsed = now
                .saturating_duration_since(*last_tick)
                .min(Duration::from_millis(50));
            *last_tick = now;
            advance_clock = false;
            let raw_nanos = u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX);
            let scaled = scale_nanos(raw_nanos, speed_multiplier);
            runtime.drive(scaled, step_budget)?
        } else {
            runtime.run(step_budget)?
        };
        now = Instant::now();
        if now >= work_until || runtime.state() == Some(MidletState::Destroyed) {
            return Ok(());
        }
        match stop {
            SchedulerRunStop::BudgetExhausted => {}
            SchedulerRunStop::Quiescent | SchedulerRunStop::Complete => {
                let session = runtime.session();
                let Some(deadline) = session.scheduler().next_timer_deadline() else {
                    return Ok(());
                };
                let virtual_delay_ns = deadline.saturating_sub(session.timeline().now_nanos());
                if virtual_delay_ns == 0 {
                    return Ok(());
                }
                let host_delay = Duration::from_nanos(
                    ((virtual_delay_ns as f64) / f64::from(speed_multiplier.max(0.01)))
                        .min(u64::MAX as f64) as u64,
                );
                if host_delay.is_zero()
                    || host_delay >= work_until.saturating_duration_since(*last_tick)
                {
                    return Ok(());
                }
                let wait = (*last_tick + host_delay).saturating_duration_since(now);
                if !wait.is_zero() {
                    std::thread::sleep(wait);
                    now = Instant::now();
                    if now >= work_until {
                        return Ok(());
                    }
                }
                advance_clock = true;
            }
            _ => return Ok(()),
        }
    }
}

pub fn try_activate_softkey_command(runtime: &mut MidletRuntime, slot: usize) -> bool {
    let target = {
        let scheduler = runtime.session().scheduler();
        let Some(displayable) = scheduler.current_displayable() else {
            return false;
        };
        let command = scheduler.visible_commands().nth(slot).map(|cmd| cmd.handle);
        command.map(|handle| (displayable, handle))
    };
    let Some((displayable, command)) = target else {
        return false;
    };
    runtime.activate_command(displayable, command).is_ok()
}

pub fn enqueue_pointer(runtime: &mut MidletRuntime, event: PointerInput) {
    let now = runtime.session().timeline().now_nanos();
    match runtime.enqueue_pointer(now, event) {
        Ok(()) | Err(TimelineError::PointerUnavailable | TimelineError::QueueFull) => {}
        Err(err) => eprintln!("pointer event skipped: {err:?}"),
    }
}

pub fn visible_command_labels(runtime: &MidletRuntime) -> Vec<String> {
    runtime
        .session()
        .scheduler()
        .visible_commands()
        .map(|cmd| String::from_utf16_lossy(cmd.short_label))
        .collect()
}

pub fn seed_wall_clock(runtime: &mut MidletRuntime) {
    if let Ok(duration) = SystemTime::now().duration_since(UNIX_EPOCH) {
        if let Ok(millis) = i64::try_from(duration.as_millis()) {
            runtime.set_wall_clock_millis(millis);
        }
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

/// Computes a fast deterministic 64-bit FNV-1a hash of the RGB pixel contents
/// to detect frame changes across ticks.
pub fn surface_frame_hash(surface: &Surface) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &argb in surface.pixels() {
        let rgb = argb & 0x00ff_ffff;
        hash ^= u64::from(rgb);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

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

/// Extracts structured fault details (exception class, message, and full stack
/// trace) alongside the formatted error string for automated failure grouping.
pub fn extract_fault_summary(
    phase: &str,
    err: &MidletError,
    runtime: &MidletRuntime,
) -> FaultSummary {
    let message = format_runtime_error(phase, err, runtime);
    let scheduler = runtime.session().scheduler();
    let mut exception_class = None;
    let mut exception_message = None;
    let mut top_frame = None;
    let mut stack_trace = Vec::new();

    if let Some(failure) = scheduler.failure() {
        if let (Some(owner), Some((name, desc))) = (
            scheduler.method_owner_name(failure.method_id),
            scheduler.method_signature(failure.method_id),
        ) {
            top_frame = Some(format!(
                "{}.{}{}@pc={}",
                String::from_utf8_lossy(owner),
                String::from_utf8_lossy(name),
                String::from_utf8_lossy(desc),
                failure.pc
            ));
        }
        for tid in scheduler.thread_ids() {
            if let Some(ex) = scheduler.thread_uncaught_exception(tid) {
                exception_class = Some(
                    scheduler
                        .object_class_name(ex)
                        .map(|b| String::from_utf8_lossy(b).into_owned())
                        .or_else(|| scheduler.exception_class_name(ex).map(str::to_owned))
                        .unwrap_or_else(|| "<unknown>".to_owned()),
                );
                if let Some(detail) = runtime.inspect_object(ex.logical_id(), 0, 0) {
                    for field in &detail.fields {
                        if field.name == "detailMessage" || field.name == "message" {
                            if let kilox::execution::InspectedValue::ObjectRef {
                                object_id, ..
                            } = field.value
                            {
                                if let Some(str_obj) = runtime.inspect_object(object_id, 0, 0) {
                                    exception_message = str_obj.string_value;
                                }
                            }
                            break;
                        }
                    }
                }
                if let Some(trace) = scheduler.throwable_trace(ex) {
                    for frame in trace.iter().take(24) {
                        if let (Some(owner), Some((name, desc))) = (
                            scheduler.method_owner_name(frame.method_id()),
                            scheduler.method_signature(frame.method_id()),
                        ) {
                            stack_trace.push(format!(
                                "{}.{}{}@pc={}",
                                String::from_utf8_lossy(owner),
                                String::from_utf8_lossy(name),
                                String::from_utf8_lossy(desc),
                                frame.pc()
                            ));
                        }
                    }
                    if let Some(first) = stack_trace.first() {
                        top_frame = Some(first.clone());
                    }
                }
                break;
            }
        }
    }

    if exception_class.is_none() {
        if let Some(detail) = kilox::execution::last_runtime_error_detail() {
            let first = detail.lines().next().unwrap_or(&detail);
            exception_class = Some(truncate_chars(&format!("{err:?}: {first}"), 140));
        } else {
            exception_class = Some(truncate_chars(&format!("{err:?}"), 140));
        }
    }

    FaultSummary {
        message,
        exception_class,
        exception_message,
        top_frame,
        stack_trace,
    }
}

pub fn format_runtime_error(phase: &str, err: &MidletError, runtime: &MidletRuntime) -> String {
    let mut msg = format!("{phase}: {err:?}");
    if let Some(detail) = kilox::execution::last_runtime_error_detail() {
        msg.push_str(&format!("\nDetail: {detail}"));
    }
    let scheduler = runtime.session().scheduler();
    if let Some(failure) = scheduler.failure() {
        if let (Some(owner), Some((name, desc))) = (
            scheduler.method_owner_name(failure.method_id),
            scheduler.method_signature(failure.method_id),
        ) {
            msg.push_str(&format!(
                "\nMethod: {}.{}{}(pc={})",
                String::from_utf8_lossy(owner),
                String::from_utf8_lossy(name),
                String::from_utf8_lossy(desc),
                failure.pc
            ));
        }
        for tid in scheduler.thread_ids() {
            if let Some(ex) = scheduler.thread_uncaught_exception(tid) {
                let class_name = scheduler
                    .object_class_name(ex)
                    .map(|b| String::from_utf8_lossy(b).into_owned())
                    .or_else(|| scheduler.exception_class_name(ex).map(str::to_string))
                    .unwrap_or_else(|| "<unknown>".to_string());
                let top = scheduler
                    .throwable_trace(ex)
                    .and_then(|t| t.first())
                    .and_then(|f| {
                        let owner = scheduler.method_owner_name(f.method_id())?;
                        let (name, desc) = scheduler.method_signature(f.method_id())?;
                        Some(format!(
                            "{}.{}{}@pc={}",
                            String::from_utf8_lossy(owner),
                            String::from_utf8_lossy(name),
                            String::from_utf8_lossy(desc),
                            f.pc()
                        ))
                    });
                let root = scheduler.thread_root_method(tid).and_then(|mid| {
                    let owner = scheduler.method_owner_name(mid)?;
                    let (name, desc) = scheduler.method_signature(mid)?;
                    Some(format!(
                        "{}.{}{}",
                        String::from_utf8_lossy(owner),
                        String::from_utf8_lossy(name),
                        String::from_utf8_lossy(desc),
                    ))
                });
                msg.push_str(&format!(
                    "\nUncaught(thread={tid}, root={}): {class_name} at {}",
                    root.as_deref().unwrap_or("?"),
                    top.as_deref().unwrap_or("?"),
                ));
            }
        }
    }
    msg
}

fn format_load_error(
    err: &MidletError,
    prepare_detail: Option<&str>,
    jar_bytes: &[u8],
    jar_display_name: &str,
    has_explicit_class: bool,
    archive_limits: ArchiveLimits,
) -> String {
    let mut msg = format!("Could not load '{jar_display_name}': {err:?}");
    if let Some(detail) = prepare_detail {
        msg.push_str(&format!("\nDetail: {detail}"));
    }
    if !has_explicit_class && matches!(err, MidletError::Package(_)) {
        if let Ok(archive) = PackageArchive::open_with_limits(jar_bytes, archive_limits) {
            let classes: Vec<&str> = archive
                .names()
                .filter(|name| name.ends_with(".class"))
                .take(8)
                .collect();
            if !classes.is_empty() {
                msg.push_str(&format!(
                    "\nHint: if this JAR has no MIDlet-1 manifest entry, pass --class <ClassName>.\n      Classes found in archive: {}",
                    classes.join(", ")
                ));
            }
        }
    }
    msg
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture_path(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("tests")
            .join("fixtures")
            .join(name)
    }

    #[cfg(feature = "gui")]
    #[test]
    fn speed_scaling_and_quick_checkpoint_rewind_virtual_time() {
        let jar_path = fixture_path("android-embedding.jar");
        let jar_bytes = fs::read(&jar_path).expect("fixture jar should exist");
        let runtime = open_runtime(&OpenRuntimeParams {
            jar_bytes: &jar_bytes,
            jad_bytes: None,
            jar_display_name: "android-embedding.jar",
            midlet_number: 1,
            main_class: None,
            width: 240,
            height: 320,
            limits: MidletLimits::frontend_defaults(),
            device_profile: DeviceProfile::SonyEricssonK800i,
        })
        .expect("fixture runtime should open");

        let mut session = DesktopSession::from_runtime(runtime, false);
        session.boot(50_000).expect("fixture should boot");

        let t0 = session.runtime().session().timeline().now_nanos();
        session.set_speed_multiplier(2.0);
        session
            .drive_scaled(10_000_000, 50_000)
            .expect("scaled drive should succeed");
        let t1 = session.runtime().session().timeline().now_nanos();
        assert_eq!(t1 - t0, 20_000_000);

        let saved_len = session
            .save_quick_checkpoint()
            .expect("checkpoint save should succeed");
        assert!(saved_len > 32);

        session
            .drive_scaled(10_000_000, 50_000)
            .expect("post-checkpoint drive should succeed");
        assert!(session.runtime().session().timeline().now_nanos() > t1);

        let restored = session
            .restore_quick_checkpoint(None)
            .expect("checkpoint restore should succeed");
        assert!(restored);
        assert_eq!(session.runtime().session().timeline().now_nanos(), t1);

        let telemetry = session.telemetry();
        assert_eq!(telemetry.virtual_time_ms, t1 / 1_000_000);
        assert!(telemetry.object_count > 0);
        assert!(telemetry.executed_steps > 0);
    }

    #[test]
    fn write_png_emits_valid_png_signature_and_dimensions() {
        let surface = Surface::new(8, 6, 0xff11_2233).expect("valid surface");
        let out_path =
            std::env::temp_dir().join(format!("kilox-desktop-png-test-{}.png", std::process::id()));
        write_png(&out_path, &surface).expect("PNG write should succeed");
        let bytes = fs::read(&out_path).expect("PNG file should exist");
        let _ = fs::remove_file(&out_path);
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(
            u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]),
            8
        );
        assert_eq!(
            u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]),
            6
        );
    }

    #[test]
    fn budgeted_frame_driver_executes_multiple_slices_for_busy_midlet() {
        let jar_path = fixture_path("embedding-budget-48_0.jar");
        let jar_bytes = fs::read(&jar_path).expect("budget fixture should exist");
        let runtime = open_runtime(&OpenRuntimeParams {
            jar_bytes: &jar_bytes,
            jad_bytes: None,
            jar_display_name: "embedding-budget-48_0.jar",
            midlet_number: 1,
            main_class: None,
            width: 240,
            height: 320,
            limits: MidletLimits::frontend_defaults(),
            device_profile: DeviceProfile::SonyEricssonK800i,
        })
        .expect("budget runtime should open");

        let mut session = DesktopSession::from_runtime(runtime, false);
        session.boot(50_000).expect("budget fixture should boot");

        // With a tiny per-slice step budget (500 steps) and a 10 ms frame budget,
        // drive_frame_budgeted must loop past BudgetExhausted instead of stopping at 1 slice.
        let mut last_tick = Instant::now() - Duration::from_millis(16);
        let steps = session
            .drive_frame_budgeted(500, &mut last_tick, Duration::from_millis(10))
            .expect("budgeted frame drive should succeed");
        assert!(
            steps > 500,
            "expected budgeted frame driver to execute multiple slices (got {steps} steps)"
        );
    }

    #[test]
    fn open_runtime_error_reports_failing_class_filename_and_avoids_stale_detail() {
        let mut bad_class =
            include_bytes!("../../../tests/fixtures/compiled/MinimalClass.class").to_vec();
        bad_class[4..6].copy_from_slice(&8195u16.to_be_bytes());
        bad_class[6..8].copy_from_slice(&8237u16.to_be_bytes());
        let jar_bytes = stored_zip(&[("broken/Bad.class", &bad_class)]);

        let err = match open_runtime(&OpenRuntimeParams {
            jar_bytes: &jar_bytes,
            jad_bytes: None,
            jar_display_name: "broken.jar",
            midlet_number: 1,
            main_class: Some("broken/Bad"),
            width: 240,
            height: 320,
            limits: MidletLimits::frontend_defaults(),
            device_profile: DeviceProfile::Generic,
        }) {
            Ok(_) => panic!("corrupt class file must fail to load"),
            Err(err) => err,
        };
        assert!(
            err.contains("broken/Bad.class"),
            "expected failing class filename in error, got: {err}"
        );
        assert!(
            err.contains("UnsupportedVersion"),
            "expected parse error kind in error, got: {err}"
        );

        // A subsequent non-prepare load error on the same thread must not reuse stale detail.
        let invalid_zip_err = match open_runtime(&OpenRuntimeParams {
            jar_bytes: b"not-a-zip",
            jad_bytes: None,
            jar_display_name: "invalid.jar",
            midlet_number: 1,
            main_class: None,
            width: 240,
            height: 320,
            limits: MidletLimits::frontend_defaults(),
            device_profile: DeviceProfile::Generic,
        }) {
            Ok(_) => panic!("invalid zip must fail to load"),
            Err(err) => err,
        };
        assert!(
            !invalid_zip_err.contains("broken/Bad.class"),
            "stale prepare detail leaked into unrelated load error: {invalid_zip_err}"
        );
    }

    fn stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, data) in entries {
            let offset = out.len() as u32;
            let crc = kilox::snapshot::crc32_ieee(data);
            let size = data.len() as u32;
            let name_bytes = name.as_bytes();
            let name_len = name_bytes.len() as u16;

            out.extend_from_slice(b"PK\x03\x04");
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&name_len.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(data);

            central.extend_from_slice(b"PK\x01\x02");
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&crc.to_le_bytes());
            central.extend_from_slice(&size.to_le_bytes());
            central.extend_from_slice(&size.to_le_bytes());
            central.extend_from_slice(&name_len.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u32.to_le_bytes());
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name_bytes);
        }
        let central_offset = out.len() as u32;
        let central_size = central.len() as u32;
        let count = entries.len() as u16;
        out.extend_from_slice(&central);
        out.extend_from_slice(b"PK\x05\x06");
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&central_size.to_le_bytes());
        out.extend_from_slice(&central_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }
}
