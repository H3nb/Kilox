// SPDX-License-Identifier: GPL-3.0-only
#[cfg(any(feature = "wgpu", test))]
use std::time::{Duration, Instant};
use std::{
    fs::File,
    io::Read,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use kilox::archive::{ArchiveLimits, PackageArchive};

use kilox::execution::SchedulerRunStop;
#[cfg(any(feature = "wgpu", test))]
use kilox::session::MidletRuntime;
#[cfg(any(feature = "wgpu", test))]
use kilox::{execution::MAX_RUN_STEPS, session::MidletState};
use kilox_ffi::{FfiError, KiloxEngine, RunStatus};
use serde::{Deserialize, Serialize};

use super::faults::{extract_fault_summary, lifecycle_fault, FaultSummary};
use super::STARTUP_TICKS_LIMIT;

#[cfg(test)]
pub use crate::package_open::open_runtime;
pub use crate::package_open::{open_runtime_detailed, OpenRuntimeParams};

/// Lightweight suite metadata read from `META-INF/MANIFEST.MF` (with optional JAD).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuiteMetadata {
    pub name: Option<String>,
    pub vendor: Option<String>,
    pub version: Option<String>,
    pub icon_path: Option<String>,
    #[serde(skip)]
    pub fallback_icon_path: Option<String>,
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
    if let Ok(pkg) = kilox_ffi::KiloxPackage::inspect_with_limits(jar_bytes, None, limits) {
        let suite = pkg.suite_icon();
        let first = pkg.entries().first().and_then(|e| e.icon.as_deref());
        return SuiteMetadata {
            name: pkg.name().map(str::to_owned),
            vendor: pkg.vendor().map(str::to_owned),
            version: pkg.version().map(str::to_owned),
            icon_path: suite.or(first).map(str::to_owned),
            fallback_icon_path: first
                .filter(|path| suite.is_some_and(|s| s != *path))
                .map(str::to_owned),
        };
    }
    // Keep partial metadata for malformed packages in sweep reports.
    let Ok(archive) = PackageArchive::open_with_limits(jar_bytes, limits) else {
        return SuiteMetadata::default();
    };
    metadata_from_archive(&archive)
}

pub(crate) fn metadata_from_archive(archive: &PackageArchive<'_>) -> SuiteMetadata {
    let Ok(Some(manifest)) = archive.lenient_suite_manifest_main() else {
        return SuiteMetadata::default();
    };
    let mut icon_path = manifest
        .get("MIDlet-Icon")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let mut fallback_icon_path = manifest
        .get("MIDlet-1")
        .and_then(|entry| entry.split(',').nth(1))
        .map(str::trim)
        .filter(|name| !name.is_empty() && Some(*name) != icon_path.as_deref())
        .map(str::to_owned);
    if icon_path.is_none() {
        icon_path = fallback_icon_path.take();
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
        fallback_icon_path,
    }
}

/// Desktop owns the startup deadline. SDK boot owns constructor and AMS
/// transitions. Keep the first slice at the recorded virtual epoch.
pub fn boot_midlet_detailed(
    engine: &mut KiloxEngine,
    budget: usize,
    clock_ms: i64,
) -> Result<(), FaultSummary> {
    engine.seed_workbench_clock(clock_ms);
    engine.set_boot_budget(budget);
    for tick in 0..STARTUP_TICKS_LIMIT {
        engine
            .boot(if tick == 0 { 0 } else { 16_666_667 })
            .map_err(|err| {
                let runtime = engine.inspection();
                let phase = if runtime.state().is_none() {
                    "MIDlet constructor failed"
                } else {
                    "MIDlet startApp() failed"
                };
                extract_fault_summary(phase, &err, runtime)
            })?;
        let runtime = engine.inspection();
        if runtime.state().is_some() {
            return lifecycle_fault(runtime).map_or(Ok(()), Err);
        }
    }
    Err(FaultSummary {
        message:
            "MIDlet constructor did not finish within startup budget (try increasing --budget)"
                .to_owned(),
        exception_class: Some("ConstructorBudgetExceeded".to_owned()),
        exception_message: None,
        top_frame: None,
        stack_trace: Vec::new(),
    })
}

pub(super) fn advance(
    engine: &mut KiloxEngine,
    elapsed: u64,
    budget: usize,
) -> Result<SchedulerRunStop, FfiError> {
    engine.set_frame_budget(budget);
    if engine.is_booting() {
        engine.set_boot_budget(budget);
    }
    Ok(match engine.advance(elapsed)?.execution {
        RunStatus::Complete => SchedulerRunStop::Complete,
        RunStatus::BudgetExhausted => SchedulerRunStop::BudgetExhausted,
        RunStatus::Quiescent => SchedulerRunStop::Quiescent,
        RunStatus::Paused => SchedulerRunStop::Paused,
        _ => return Err(FfiError::Midlet(kilox::session::MidletError::InvalidState)),
    })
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

#[cfg(any(feature = "wgpu", test))]
fn next_timer_host_delay(runtime: &MidletRuntime, speed_multiplier: f32) -> Option<Duration> {
    let session = runtime.session();
    let deadline = session.scheduler().next_timer_deadline()?;
    let virtual_delay_ns = deadline.saturating_sub(session.timeline().now_nanos());
    if virtual_delay_ns == 0 {
        return None;
    }
    let host_delay = Duration::from_nanos(
        ((virtual_delay_ns as f64) / f64::from(speed_multiplier.max(0.01))).min(u64::MAX as f64)
            as u64,
    );
    (!host_delay.is_zero()).then_some(host_delay)
}

/// Shared multi-slice frame driver for desktop windows and the `egui` GUI so busy
/// MIDlets get full CPU budget per frame without starving timers or wall clocks.
#[cfg(any(feature = "wgpu", test))]
pub fn drive_runtime_frame_budgeted(
    engine: &mut KiloxEngine,
    step_budget: usize,
    last_tick: &mut Instant,
    work_budget: Duration,
    speed_multiplier: f32,
) -> Result<(), FfiError> {
    let slice_budget = step_budget.min(MAX_RUN_STEPS);
    let mut now = Instant::now();
    let mut work_until = now + work_budget;
    let paint_grace = (work_budget / 3).min(Duration::from_millis(4));
    let mut paint_grace_used = false;
    loop {
        let elapsed = now
            .saturating_duration_since(*last_tick)
            .min(Duration::from_millis(50));
        *last_tick = now;
        let raw_nanos = u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX);
        let scaled = scale_nanos(raw_nanos, speed_multiplier);
        let stop = advance(engine, scaled, slice_budget)?;
        let runtime = engine.inspection();
        now = Instant::now();
        if runtime.state() == Some(MidletState::Destroyed) {
            return Ok(());
        }
        if paint_grace_used && !runtime.is_painting() {
            return Ok(());
        }
        if now >= work_until {
            if !paint_grace_used && !paint_grace.is_zero() && runtime.is_painting() {
                paint_grace_used = true;
                work_until = now + paint_grace;
            } else {
                return Ok(());
            }
        }
        match stop {
            SchedulerRunStop::BudgetExhausted => {
                if runtime.last_run_spin_yielded() {
                    // On Windows, `sleep(1ms)` typically overshoots to ~15.6 ms and causes
                    // 60 Hz event loops to miss VSync. At normal speed (<= 1x), return
                    // immediately so the host finishes presenting and waits for VSync cleanly.
                    if speed_multiplier <= 1.0 + f32::EPSILON {
                        return Ok(());
                    }
                    let remaining = work_until.saturating_duration_since(now);
                    let mut wait = Duration::from_millis(1).min(remaining);
                    if let Some(host_delay) = next_timer_host_delay(runtime, speed_multiplier) {
                        let until_timer = (*last_tick + host_delay).saturating_duration_since(now);
                        wait = wait.min(until_timer);
                    }
                    if !wait.is_zero() {
                        std::thread::sleep(wait);
                        now = Instant::now();
                        if now >= work_until {
                            return Ok(());
                        }
                    }
                }
            }
            SchedulerRunStop::Quiescent | SchedulerRunStop::Complete => {
                let Some(host_delay) = next_timer_host_delay(runtime, speed_multiplier) else {
                    return Ok(());
                };
                if host_delay >= work_until.saturating_duration_since(*last_tick) {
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
            }
            _ => return Ok(()),
        }
    }
}

pub fn visible_command_labels(engine: &KiloxEngine) -> Vec<String> {
    engine
        .visible_command_labels()
        .map(String::from_utf16_lossy)
        .collect()
}

pub fn host_clock_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|duration| i64::try_from(duration.as_millis()).ok())
        .unwrap_or_default()
}
