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
    count_non_black_pixels, extract_suite_metadata, open_runtime_detailed, read_jar_bounded,
    surface_frame_hash, visible_command_labels, write_png, DesktopSession, OpenRuntimeParams,
};

use super::macro_script::InputMacro;
use super::report::{SweepDiff, SweepEntry, SweepReport, SweepRunMetadata, SweepStatus};

pub const DEFAULT_SWEEP_TICKS: u32 = 120;
pub const DEFAULT_SWEEP_TIMEOUT_MS: u64 = 15_000;
const TAIL_LINES: usize = 8;

/// Configuration for a parallel headless batch sweep.
#[derive(Debug, Clone)]
pub struct SweepConfig {
    pub target: PathBuf,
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
    let report = run_sweep(config, |entry, done, total| {
        if let Ok(_guard) = print_lock.lock() {
            let extra = match entry.status {
                SweepStatus::Rendered => format!(
                    "{}/{} px, {} changes",
                    entry.non_black_pixels, entry.total_pixels, entry.frame_changes
                ),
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
                "[{done:>4}/{total}] {:<8} {:>5}ms  {}  ({extra})",
                entry.status.label(),
                entry.elapsed_ms,
                entry.relative_path
            );
        }
    })?;

    print!("{}", report.format_summary());

    if let Some(base) = &baseline {
        let diff =
            SweepDiff::compare_with_visual_dir(base, &report, config.diff_images_dir.as_deref());
        print!("{}", diff.format_summary());
    }

    if let Some(report_path) = &config.report_path {
        report.write_json(report_path)?;
        println!("Saved sweep report to {}", report_path.display());
    }

    Ok(())
}

fn run_one_isolated(item: &DiscoveredJar, config: &SweepConfig) -> SweepEntry {
    let started = Instant::now();
    let outcome = catch_unwind(AssertUnwindSafe(|| run_one_jar(item, config, started)));
    match outcome {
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
                relative_path: item.relative_path.clone(),
                midlet_name: None,
                midlet_vendor: None,
                status: SweepStatus::Panicked,
                ticks_completed: 0,
                elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                non_black_pixels: 0,
                total_pixels: (config.width as usize) * (config.height as usize),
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
    }
}

fn run_one_jar(item: &DiscoveredJar, config: &SweepConfig, started: Instant) -> SweepEntry {
    let total_pixels = (config.width as usize) * (config.height as usize);
    let timeout = Duration::from_millis(config.timeout_ms);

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
        Ok((rt, _)) => rt,
        Err(detail) => {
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

    let mut session = DesktopSession::from_runtime(runtime, false);
    if let Err(fault) = session.boot_detailed(config.step_budget, crate::session::host_clock_ms()) {
        session.flush_diagnostics();
        return make_error_entry(
            item,
            meta.name,
            meta.vendor,
            SweepStatus::RuntimeFault,
            0,
            started,
            total_pixels,
            fault.message,
            fault.exception_class,
            fault.top_frame,
            session
                .diagnostics()
                .tail_channel(ConsoleChannel::Stdout, TAIL_LINES),
            session
                .diagnostics()
                .tail_channel(ConsoleChannel::Stderr, TAIL_LINES),
        );
    }

    let frame_nanos = 1_000_000_000u64 / u64::from(config.fps.max(1));
    let mut ticks_completed = 0u32;
    let mut last_hash: Option<u64> = session
        .runtime()
        .session()
        .presented_surface()
        .map(surface_frame_hash);
    let mut frame_changes = 0u32;
    let mut timed_out = false;
    let mut exited_cleanly = false;

    for tick in 0..config.ticks {
        let result = if started.elapsed() >= timeout {
            let Some(fault) = crate::session::lifecycle_fault(session.runtime()) else {
                timed_out = true;
                break;
            };
            Err(fault)
        } else {
            config.input_macro.apply_tick(tick, &mut session);
            session.drive_detailed(frame_nanos, config.step_budget, tick)
        };
        if let Err(fault) = result {
            session.flush_diagnostics();
            return make_error_entry(
                item,
                meta.name,
                meta.vendor,
                SweepStatus::RuntimeFault,
                ticks_completed,
                started,
                total_pixels,
                fault.message,
                fault.exception_class,
                fault.top_frame,
                session
                    .diagnostics()
                    .tail_channel(ConsoleChannel::Stdout, TAIL_LINES),
                session
                    .diagnostics()
                    .tail_channel(ConsoleChannel::Stderr, TAIL_LINES),
            );
        }
        ticks_completed = tick + 1;
        if let Some(surface) = session.runtime().session().presented_surface() {
            let hash = surface_frame_hash(surface);
            if last_hash != Some(hash) {
                frame_changes = frame_changes.saturating_add(1);
                last_hash = Some(hash);
            }
        }
        if session.runtime().state() == Some(MidletState::Destroyed) {
            exited_cleanly = true;
            break;
        }
    }

    session.flush_diagnostics();

    let (non_black_pixels, frame_hash, thumbnail_path) =
        if let Some(surface) = session.runtime().session().presented_surface() {
            let non_black = count_non_black_pixels(surface);
            let hash = surface_frame_hash(surface);
            let thumb = save_thumbnail_if_configured(config, item, surface);
            (non_black, hash, thumb)
        } else {
            (0, 0, None)
        };

    let status = if timed_out {
        SweepStatus::Timeout
    } else if exited_cleanly {
        SweepStatus::CleanExit
    } else if non_black_pixels > 0 {
        SweepStatus::Rendered
    } else {
        SweepStatus::Blank
    };

    SweepEntry {
        relative_path: item.relative_path.clone(),
        midlet_name: meta.name,
        midlet_vendor: meta.vendor,
        status,
        ticks_completed,
        elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        non_black_pixels,
        total_pixels,
        frame_changes,
        frame_hash,
        visible_commands: visible_command_labels(session.runtime()),
        error_summary: timed_out.then(|| format!("exceeded {} ms timeout", config.timeout_ms)),
        exception_class: timed_out.then(|| "Timeout".to_owned()),
        top_frame: None,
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
        relative_path: item.relative_path.clone(),
        midlet_name,
        midlet_vendor,
        status,
        ticks_completed,
        elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        non_black_pixels: 0,
        total_pixels,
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
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    fn workspace_fixtures_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("tests")
            .join("fixtures")
    }

    #[test]
    fn parallel_sweep_classifies_rendered_and_corrupt_jars_and_writes_report_and_thumbs() {
        let base_dir =
            std::env::temp_dir().join(format!("kilox-desktop-sweep-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base_dir);
        let roms_dir = base_dir.join("roms");
        let thumbs_dir = base_dir.join("thumbs");
        let report_path = base_dir.join("report.json");
        fs::create_dir_all(&roms_dir).expect("create roms dir");

        let fixtures = workspace_fixtures_dir();
        fs::copy(
            fixtures.join("android-embedding.jar"),
            roms_dir.join("01-rendered.jar"),
        )
        .expect("copy rendered fixture");
        fs::copy(
            fixtures.join("device-lights-45_3.jar"),
            roms_dir.join("02-blank.jar"),
        )
        .expect("copy blank fixture");
        fs::write(roms_dir.join("03-corrupt.jar"), b"not-a-valid-zip").expect("write corrupt jar");

        let config = SweepConfig {
            target: roms_dir.clone(),
            recursive: false,
            filter: None,
            jobs: 2,
            ticks: 10,
            fps: 60,
            width: 240,
            height: 320,
            step_budget: 50_000,
            timeout_ms: 10_000,
            device_profile: DeviceProfile::SonyEricssonK800i,
            limits: MidletLimits::frontend_defaults(),
            input_macro_spec: Some("2:fire".to_owned()),
            input_macro: InputMacro::parse("2:fire").expect("valid macro"),
            report_path: Some(report_path.clone()),
            diff_path: None,
            diff_images_dir: None,
            thumbs_dir: Some(thumbs_dir.clone()),
        };

        let progress_hits = AtomicUsize::new(0);
        let report = run_sweep(&config, |_entry, _done, _total| {
            progress_hits.fetch_add(1, Ordering::Relaxed);
        })
        .expect("sweep should succeed");

        assert_eq!(progress_hits.load(Ordering::Relaxed), 3);
        assert_eq!(report.summary.total, 3);
        assert_eq!(report.entries.len(), 3);
        assert_eq!(report.entries[0].relative_path, "01-rendered.jar");
        assert_eq!(report.entries[0].status, SweepStatus::Rendered);
        assert!(report.entries[0].non_black_pixels > 0);
        let thumb_path = report.entries[0]
            .thumbnail_path
            .as_ref()
            .expect("rendered jar should have PNG thumbnail");
        assert!(Path::new(thumb_path).is_file());

        assert_eq!(report.entries[1].relative_path, "02-blank.jar");
        assert_eq!(report.entries[1].status, SweepStatus::Blank);

        assert_eq!(report.entries[2].relative_path, "03-corrupt.jar");
        assert_eq!(report.entries[2].status, SweepStatus::LoadError);
        assert_eq!(report.summary.rendered, 1);
        assert_eq!(report.summary.blank, 1);
        assert_eq!(report.summary.load_error, 1);

        report
            .write_json(&report_path)
            .expect("report json should write");
        let reloaded = SweepReport::read_json(&report_path).expect("report json should reload");
        assert_eq!(reloaded, report);

        let _ = fs::remove_dir_all(&base_dir);
    }
}
