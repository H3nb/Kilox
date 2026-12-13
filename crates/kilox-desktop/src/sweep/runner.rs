// SPDX-License-Identifier: GPL-3.0-only
//! Multi-threaded headless batch sweep runner for testing commercial MIDlets
//! and fixture suites in parallel.

use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use kilox::session::{DeviceProfile, MidletLimits, MidletState};

use crate::diagnostics::ConsoleChannel;
use crate::session::{
    extract_suite_metadata, open_runtime_detailed, read_jar_bounded, visible_command_labels,
    write_png, DesktopSession, FrameHistory, OpenRuntimeParams,
};

use super::macro_script::InputMacro;
use super::report::{
    PackageIdentity, SweepConditions, SweepDiff, SweepEntry, SweepReport, SweepRunMetadata,
    SweepStatus,
};

pub const DEFAULT_SWEEP_TICKS: u32 = 120;
pub const DEFAULT_SWEEP_TIMEOUT_MS: u64 = 15_000;
const TAIL_LINES: usize = 8;

/// Configuration for a parallel headless batch sweep.
#[derive(Debug, Clone)]
pub struct SweepConfig {
    pub target: PathBuf,
    pub clock_ms: i64,
    pub recursive: bool,
    pub filter: Option<String>,
    pub jobs: usize,
    pub ticks: u32,
    pub fps: u32,
    pub width: u32,
    pub height: u32,
    pub step_budget: usize,
    pub timeout_ms: u64,
    pub device_profile: DeviceProfile,
    pub limits: MidletLimits,
    pub input_macro_spec: Option<String>,
    pub input_macro: InputMacro,
    pub report_path: Option<PathBuf>,
    pub diff_path: Option<PathBuf>,
    pub diff_images_dir: Option<PathBuf>,
    pub thumbs_dir: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct DiscoveredJar {
    pub jar_path: PathBuf,
    pub jad_path: Option<PathBuf>,
    pub relative_path: String,
}

/// Discovers `.jar` files under `target` (single file or directory) in
/// deterministic sorted order, pairing sibling `.jad` descriptors when present.
pub fn discover_jars(
    target: &Path,
    recursive: bool,
    filter: Option<&str>,
) -> Result<Vec<DiscoveredJar>, String> {
    if !target.exists() {
        return Err(format!(
            "sweep target '{}' does not exist",
            target.display()
        ));
    }
    let filter_lower = filter.map(str::to_ascii_lowercase);
    let mut found = Vec::new();

    if target.is_file() {
        if is_jar_path(target) {
            let rel = target
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| target.to_string_lossy().into_owned());
            if matches_filter(&rel, filter_lower.as_deref()) {
                found.push(DiscoveredJar {
                    jad_path: sibling_jad(target),
                    jar_path: target.to_path_buf(),
                    relative_path: rel,
                });
            }
        }
        return Ok(found);
    }

    collect_dir(
        target,
        target,
        recursive,
        filter_lower.as_deref(),
        &mut found,
    )?;
    found.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    Ok(found)
}

fn collect_dir(
    root: &Path,
    dir: &Path,
    recursive: bool,
    filter_lower: Option<&str>,
    out: &mut Vec<DiscoveredJar>,
) -> Result<(), String> {
    let entries = fs::read_dir(dir)
        .map_err(|err| format!("failed to read directory '{}': {err}", dir.display()))?;
    for entry_res in entries {
        let entry = entry_res
            .map_err(|err| format!("failed to read entry in '{}': {err}", dir.display()))?;
        let path = entry.path();
        if path.is_dir() {
            if recursive {
                collect_dir(root, &path, recursive, filter_lower, out)?;
            }
        } else if path.is_file() && is_jar_path(&path) {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            if matches_filter(&rel, filter_lower) {
                out.push(DiscoveredJar {
                    jad_path: sibling_jad(&path),
                    jar_path: path,
                    relative_path: rel,
                });
            }
        }
    }
    Ok(())
}

fn is_jar_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("jar"))
}

fn sibling_jad(jar_path: &Path) -> Option<PathBuf> {
    let jad = jar_path.with_extension("jad");
    jad.is_file().then_some(jad)
}

fn matches_filter(rel: &str, filter_lower: Option<&str>) -> bool {
    match filter_lower {
        None => true,
        Some(needle) => rel.to_ascii_lowercase().contains(needle),
    }
}

/// Executes all discovered JARs in parallel across `config.jobs` worker threads,
/// invoking `on_progress` as each MIDlet finishes.
pub fn run_sweep<F>(config: &SweepConfig, on_progress: F) -> Result<SweepReport, String>
where
    F: Fn(&SweepEntry, usize, usize) + Send + Sync,
{
    let jars = discover_jars(&config.target, config.recursive, config.filter.as_deref())?;
    if let Some(thumbs_dir) = &config.thumbs_dir {
        fs::create_dir_all(thumbs_dir).map_err(|err| {
            format!(
                "failed to create thumbnails directory '{}': {err}",
                thumbs_dir.display()
            )
        })?;
    }

    let total = jars.len();
    let jobs = config.jobs.max(1).min(total.max(1));
    let next_index = Arc::new(AtomicUsize::new(0));
    let completed = Arc::new(AtomicUsize::new(0));
    let results: Arc<Mutex<Vec<SweepEntry>>> = Arc::new(Mutex::new(Vec::with_capacity(total)));
    let started = Instant::now();

    thread::scope(|scope| {
        let on_progress_ref = &on_progress;
        for _ in 0..jobs {
            let jars_ref = &jars;
            let next_index = Arc::clone(&next_index);
            let completed = Arc::clone(&completed);
            let results = Arc::clone(&results);
            scope.spawn(move || loop {
                let idx = next_index.fetch_add(1, Ordering::Relaxed);
                if idx >= jars_ref.len() {
                    break;
                }
                let item = &jars_ref[idx];
                let entry = run_one_isolated(item, config);
                let done = completed.fetch_add(1, Ordering::Relaxed) + 1;
                on_progress_ref(&entry, done, total);
                if let Ok(mut guard) = results.lock() {
                    guard.push(entry);
                }
            });
        }
    });

    let total_wall_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let entries = results
        .lock()
        .map(|mut guard| std::mem::take(&mut *guard))
        .unwrap_or_default();

    let metadata = SweepRunMetadata {
        conditions: Some(SweepConditions::new(
            config.clock_ms,
            config.limits,
            config.input_macro.clone(),
        )),
        target: config.target.to_string_lossy().into_owned(),
        ticks: config.ticks,
        fps: config.fps,
        width: config.width,
        height: config.height,
        device: format!("{:?}", config.device_profile),
        step_budget: config.step_budget,
        timeout_ms: config.timeout_ms,
        input_macro: config.input_macro_spec.clone(),
    };

    Ok(SweepReport::build(metadata, entries, total_wall_ms, jobs))
}

/// CLI entrypoint for `kilox-desktop sweep ...`.
pub fn run_sweep_cli(config: &SweepConfig) -> Result<(), String> {
    let baseline = match &config.diff_path {
        Some(path) => Some(SweepReport::read_json(path)?),
        None => None,
    };

    let print_lock = Mutex::new(());
    let mut report = run_sweep(config, |entry, done, total| {
        if let Ok(_guard) = print_lock.lock() {
            let extra = match entry.status {
                SweepStatus::RuntimeFault => format!(
                    "{} @ {}",
                    entry
                        .error_summary
                        .as_deref()
                        .and_then(|s| s.lines().next())
                        .unwrap_or("error"),
                    entry.top_frame.as_deref().unwrap_or("?")
                ),
                SweepStatus::LoadError | SweepStatus::Panicked => entry
                    .exception_class
                    .as_deref()
                    .or_else(|| {
                        entry
                            .error_summary
                            .as_deref()
                            .and_then(|s| s.lines().next())
                    })
                    .unwrap_or("error")
                    .to_owned(),
                _ => format!("{} ticks", entry.ticks_completed),
            };
            println!(
                "[{done:>4}/{total}] {:<8} {:>5}ms  {}  ({extra}, first RGB {:?}, {} changes, {} final px)",
                entry.status.label(),
                entry.elapsed_ms,
                entry.relative_path,entry.first_non_black_tick,entry.frame_changes,entry.non_black_pixels
            );
        }
    })?;

    print!("{}", report.format_summary());

    if let Some(base) = &baseline {
        let diff =
            SweepDiff::compare_with_visual_dir(base, &report, config.diff_images_dir.as_deref());
        print!("{}", diff.format_summary());
        report.comparison = Some(diff.comparison);
    }

    if let Some(report_path) = &config.report_path {
        report.write_json(report_path)?;
        println!("Saved sweep report to {}", report_path.display());
    }

    Ok(())
}

fn run_one_isolated(item: &DiscoveredJar, config: &SweepConfig) -> SweepEntry {
    let started = Instant::now();
    let mut package = None;
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        run_one_jar(item, config, started, &mut package)
    }));
    let mut entry = match outcome {
        Ok(entry) => entry,
        Err(payload) => {
            let msg = if let Some(s) = payload.downcast_ref::<&str>() {
                (*s).to_owned()
            } else if let Some(s) = payload.downcast_ref::<String>() {
                s.clone()
            } else {
                "unexpected panic in sweep worker".to_owned()
            };
            SweepEntry {
                package: None,
                relative_path: item.relative_path.clone(),
                midlet_name: None,
                midlet_vendor: None,
                status: SweepStatus::Panicked,
                ticks_completed: 0,
                elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                non_black_pixels: 0,
                total_pixels: (config.width as usize) * (config.height as usize),
                first_non_black_tick: None,
                frame_changes: 0,
                frame_hash: 0,
                visible_commands: Vec::new(),
                error_summary: Some(msg),
                exception_class: Some("RustPanic".to_owned()),
                top_frame: None,
                stdout_tail: Vec::new(),
                stderr_tail: Vec::new(),
                thumbnail_path: None,
            }
        }
    };
    entry.package = package;
    entry
}

fn run_one_jar(
    item: &DiscoveredJar,
    config: &SweepConfig,
    started: Instant,
    package: &mut Option<PackageIdentity>,
) -> SweepEntry {
    let total_pixels = (config.width as usize) * (config.height as usize);

    let jar_bytes = match read_jar_bounded(&item.jar_path, config.limits.archive.archive_bytes) {
        Ok(bytes) => bytes,
        Err(err) => {
            return make_error_entry(
                item,
                None,
                None,
                SweepStatus::LoadError,
                0,
                started,
                total_pixels,
                err,
                Some("ReadError".to_owned()),
                None,
                Vec::new(),
                Vec::new(),
            );
        }
    };
    let jad_bytes = match &item.jad_path {
        Some(path) => match fs::read(path) {
            Ok(bytes) => Some(bytes),
            Err(err) => {
                return make_error_entry(
                    item,
                    None,
                    None,
                    SweepStatus::LoadError,
                    0,
                    started,
                    total_pixels,
                    format!("failed to read JAD '{}': {err}", path.display()),
                    Some("JadReadError".to_owned()),
                    None,
                    Vec::new(),
                    Vec::new(),
                );
            }
        },
        None => None,
    };

    let meta = extract_suite_metadata(&jar_bytes, config.limits.archive);

    let runtime = match open_runtime_detailed(&OpenRuntimeParams {
        jar_bytes: &jar_bytes,
        jad_bytes: jad_bytes.as_deref(),
        jar_display_name: &item.relative_path,
        midlet_number: 1,
        main_class: None,
        width: config.width,
        height: config.height,
        limits: config.limits,
        device_profile: config.device_profile,
    }) {
        Ok((rt, jad_digest)) => {
            *package = Some(PackageIdentity {
                jar_digest: crate::save::digest_hex(rt.package_digest()),
                jad_digest,
            });
            rt
        }
        Err(detail) => {
            *package = Some(PackageIdentity {
                jar_digest: crate::save::content_digest(&jar_bytes),
                jad_digest: detail.jad_digest,
            });
            return make_error_entry(
                item,
                meta.name,
                meta.vendor,
                SweepStatus::LoadError,
                0,
                started,
                total_pixels,
                detail.message,
                Some(detail.signature),
                None,
                Vec::new(),
                Vec::new(),
            );
        }
    };

    run_guest(item, config, started, meta, runtime)
}

fn run_guest(
    item: &DiscoveredJar,
    config: &SweepConfig,
    started: Instant,
    meta: crate::session::SuiteMetadata,
    runtime: kilox::session::MidletRuntime,
) -> SweepEntry {
    let total_pixels = (config.width as usize) * (config.height as usize);
    let timeout = Duration::from_millis(config.timeout_ms);
    let mut session = DesktopSession::from_runtime(runtime, false);
    let mut fault = session
        .boot_detailed(config.step_budget, config.clock_ms)
        .err()
        .or_else(|| crate::session::lifecycle_fault(session.runtime()));
    let mut frames = FrameHistory::default();
    if let Some(surface) = session.runtime().session().presented_surface() {
        frames.observe(0, surface);
    }
    let frame_nanos = 1_000_000_000 / u64::from(config.fps.max(1));
    let mut ticks_completed = 0;
    let mut timed_out = false;
    for tick in 0..config.ticks {
        if fault.is_some()
            || (tick > 0 && session.runtime().state() == Some(MidletState::Destroyed))
        {
            break;
        }
        if started.elapsed() >= timeout {
            timed_out = true;
            break;
        }
        config.input_macro.apply_tick(tick, &mut session);
        fault = session
            .drive_detailed(frame_nanos, config.step_budget, tick)
            .err();
        if fault.is_none() {
            ticks_completed = tick + 1;
        }
        if let Some(surface) = session.runtime().session().presented_surface() {
            frames.observe(tick + 1, surface);
        }
    }
    session.flush_diagnostics();
    let thumbnail_path = session
        .runtime()
        .session()
        .presented_surface()
        .and_then(|s| save_thumbnail_if_configured(config, item, s));
    let status = if fault.is_some() {
        SweepStatus::RuntimeFault
    } else if timed_out {
        SweepStatus::Timeout
    } else if session.runtime().state() == Some(MidletState::Destroyed) {
        SweepStatus::CleanExit
    } else if frames.first_non_black_tick.is_some() {
        SweepStatus::Rendered
    } else {
        SweepStatus::Blank
    };
    let (error_summary, exception_class, top_frame) = match fault {
        Some(f) => (Some(f.message), f.exception_class, f.top_frame),
        None if timed_out => (
            Some(format!("exceeded {} ms timeout", config.timeout_ms)),
            Some("Timeout".to_owned()),
            None,
        ),
        None => (None, None, None),
    };
    SweepEntry {
        package: None,
        relative_path: item.relative_path.clone(),
        midlet_name: meta.name,
        midlet_vendor: meta.vendor,
        status,
        ticks_completed,
        elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        non_black_pixels: frames.non_black,
        total_pixels,
        first_non_black_tick: frames.first_non_black_tick,
        frame_changes: frames.changes,
        frame_hash: frames.hash,
        visible_commands: visible_command_labels(session.runtime()),
        error_summary,
        exception_class,
        top_frame,
        stdout_tail: session
            .diagnostics()
            .tail_channel(ConsoleChannel::Stdout, TAIL_LINES),
        stderr_tail: session
            .diagnostics()
            .tail_channel(ConsoleChannel::Stderr, TAIL_LINES),
        thumbnail_path,
    }
}

fn save_thumbnail_if_configured(
    config: &SweepConfig,
    item: &DiscoveredJar,
    surface: &kilox::surface::Surface,
) -> Option<String> {
    let dir = config.thumbs_dir.as_ref()?;
    let sanitized: String = item
        .relative_path
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let path = dir.join(format!("{sanitized}.png"));
    write_png(&path, surface).ok()?;
    Some(path.to_string_lossy().into_owned())
}

#[allow(clippy::too_many_arguments)]
fn make_error_entry(
    item: &DiscoveredJar,
    midlet_name: Option<String>,
    midlet_vendor: Option<String>,
    status: SweepStatus,
    ticks_completed: u32,
    started: Instant,
    total_pixels: usize,
    error_summary: String,
    exception_class: Option<String>,
    top_frame: Option<String>,
    stdout_tail: Vec<String>,
    stderr_tail: Vec<String>,
) -> SweepEntry {
    SweepEntry {
        package: None,
        relative_path: item.relative_path.clone(),
        midlet_name,
        midlet_vendor,
        status,
        ticks_completed,
        elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        non_black_pixels: 0,
        total_pixels,
        first_non_black_tick: None,
        frame_changes: 0,
        frame_hash: 0,
        visible_commands: Vec::new(),
        error_summary: Some(error_summary),
        exception_class,
        top_frame,
        stdout_tail,
        stderr_tail,
        thumbnail_path: None,
    }
}

#[cfg(test)]
mod tests;
