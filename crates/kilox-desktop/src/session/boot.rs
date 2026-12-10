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
use kilox::execution::midp::*;
use kilox::execution::SchedulerRunStop;
#[cfg(any(feature = "wgpu", test))]
use kilox::session::MidletError;
use kilox::session::{MidletRuntime, MidletState, PointerInput, TimelineError};
use serde::{Deserialize, Serialize};

use super::faults::{extract_fault_summary, FaultSummary};
use super::STARTUP_TICKS_LIMIT;

pub use crate::package_open::{open_runtime, open_runtime_detailed, OpenRuntimeParams};

/// Lightweight suite metadata read from `META-INF/MANIFEST.MF` (with optional JAD).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuiteMetadata {
    pub name: Option<String>,
    pub vendor: Option<String>,
    pub version: Option<String>,
    pub icon_path: Option<String>,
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
    loop {
        let elapsed = now
            .saturating_duration_since(*last_tick)
            .min(Duration::from_millis(50));
        *last_tick = now;
        let raw_nanos = u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX);
        let scaled = scale_nanos(raw_nanos, speed_multiplier);
        let stop = if scaled > 0 {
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
