// SPDX-License-Identifier: GPL-3.0-only
//! Single-command AI & developer triage tool (`kilox-desktop diagnose <jar>`).
//!
//! Produces a structured JSON triage bundle containing clean-room static API
//! detection, boot/tick progression, multi-tick PNG contact sheets, full fault
//! stack traces, and automatic hang/deadlock/busy-loop classification.

mod contact_sheet;
mod trace_summary;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use kilox::archive::{ArchiveLimits, PackageArchive};
use kilox::classfile::{parse_class, Constant};
use kilox::execution::{SchedulerRunStop, SchedulerThreadState, TraceEvent, TraceMask};
use kilox::session::{DeviceProfile, MidletHeapLimits, MidletLimits, MidletState};
use kilox::surface::Surface;
use serde::{Deserialize, Serialize};

use crate::config::{
    parse_device_profile, parse_heap_profile, parse_mib, parse_positive_usize, parse_range_u32,
    parse_range_usize, DEFAULT_FPS, DEFAULT_HEIGHT, DEFAULT_STEP_BUDGET, DEFAULT_WIDTH,
};
use crate::diagnostics::{capture_telemetry, ConsoleChannel, TelemetrySnapshot};
use crate::replay::{InputRecording, InputReplayer};
use crate::session::{
    count_non_black_pixels, extract_fault_summary, open_runtime_detailed, read_jar_bounded,
    surface_frame_hash, visible_command_labels, write_png, DesktopSession, FaultSummary,
    OpenRuntimeParams,
};
use crate::sweep::macro_script::InputMacro;

use self::contact_sheet::write_contact_sheet;
pub use self::trace_summary::TraceSummary;
use self::trace_summary::{append_human_trace, summarize_trace};

const DIAGNOSE_TRACE_CAPACITY: usize = 4_096;

const DEFAULT_DIAGNOSE_TICKS: u32 = 180;
const DEFAULT_DIAGNOSE_TIMEOUT_MS: u64 = 20_000;
const TAIL_LINES: usize = 64;

const API_NAMESPACE_PREFIXES: &[(&str, &str)] = &[
    ("javax/microedition/m3g/", "jsr184_m3g"),
    ("javax/microedition/khronos/opengles/", "jsr239_gles"),
    ("javax/microedition/khronos/egl/", "jsr239_egl"),
    ("com/mascotcapsule/micro3d/", "mascot_capsule_v3"),
    ("com/nokia/mid/ui/", "nokia_ui"),
    ("com/nokia/mid/sound/", "nokia_sound"),
    ("com/siemens/mp/", "siemens_mp"),
    ("com/sonyericsson/", "sony_ericsson"),
    ("com/motorola/", "motorola"),
    ("javax/microedition/media/", "jsr135_mmapi"),
    ("javax/microedition/lcdui/game/", "midp2_game_api"),
    ("javax/microedition/rms/", "midp_rms"),
    ("javax/microedition/io/HttpConnection", "midp_http"),
    ("javax/microedition/io/file/", "jsr75_file_connection"),
    ("javax/microedition/pim/", "jsr75_pim"),
    ("javax/bluetooth/", "jsr82_bluetooth"),
    ("javax/wireless/messaging/", "jsr120_wma"),
    ("javax/microedition/location/", "jsr179_location"),
    ("java/nio/", "java_nio"),
];

#[derive(Debug, Clone)]
pub struct DiagnoseConfig {
    pub jar_path: PathBuf,
    pub jad_path: Option<PathBuf>,
    pub midlet_number: u16,
    pub main_class: Option<String>,
    pub ticks: u32,
    pub fps: u32,
    pub width: u32,
    pub height: u32,
    pub step_budget: usize,
    pub timeout_ms: u64,
    pub device_profile: DeviceProfile,
    pub limits: MidletLimits,
    pub input_macro: InputMacro,
    pub replay_path: Option<PathBuf>,
    pub frames_at: Vec<u32>,
    pub out_dir: Option<PathBuf>,
    pub json_stdout: bool,
    pub trace_mask: TraceMask,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageAudit {
    pub jar_path: String,
    pub jar_size_bytes: usize,
    pub jad_path: Option<String>,
    pub entry_count: usize,
    pub class_count: usize,
    pub midlet_name: Option<String>,
    pub midlet_vendor: Option<String>,
    pub midlet_version: Option<String>,
    pub profile: Option<String>,
    pub configuration: Option<String>,
    pub midlet_entries: Vec<String>,
    pub detected_apis: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameCheckpoint {
    pub tick: u32,
    pub virtual_time_ms: u64,
    pub state: String,
    pub non_black_pixels: usize,
    pub frame_hash: u64,
    pub display_class: Option<String>,
    pub visible_commands: Vec<String>,
    pub executed_steps: u64,
    pub object_count: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HotspotSample {
    pub location: String,
    pub samples: u32,
    pub percent: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StallKind {
    ActiveRendering,
    StaticRendered,
    NoDisplaySet,
    WaitingForInput,
    MonitorDeadlock,
    BusyLoopHotspot,
    QuiescentIdle,
    CleanExit,
    LoadFailed,
    Faulted,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StallDiagnosis {
    pub kind: StallKind,
    pub explanation: String,
    pub deadlock_threads: Vec<String>,
    pub hotspots: Vec<HotspotSample>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TriageArtifacts {
    pub report_json: Option<String>,
    pub contact_sheet_png: Option<String>,
    pub frame_pngs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiagnosisReport {
    pub schema_version: u32,
    pub outcome: String,
    pub failure_signature: Option<String>,
    pub package_audit: PackageAudit,
    pub fault: Option<FaultSummary>,
    pub boot_elapsed_ms: u64,
    pub total_elapsed_ms: u64,
    pub ticks_completed: u32,
    pub first_non_black_tick: Option<u32>,
    pub frame_changes: u32,
    pub final_non_black_pixels: usize,
    pub total_pixels: usize,
    pub final_frame_hash: u64,
    pub replay_hash_match: Option<bool>,
    pub checkpoints: Vec<FrameCheckpoint>,
    pub stall_diagnosis: StallDiagnosis,
    pub final_telemetry: Option<TelemetrySnapshot>,
    pub stdout_tail: Vec<String>,
    pub stderr_tail: Vec<String>,
    pub trace: TraceSummary,
    pub artifacts: TriageArtifacts,
}

pub fn diagnose_usage() -> &'static str {
    "Usage: kilox-desktop diagnose <path/to/app.jar> [options]\n\
     \n\
     Run a single-command deep triage (static API audit, fault trace, hang/deadlock\n\
     classifier, multi-tick checkpoints, and PNG contact sheet) for AI & dev debugging.\n\
     \n\
     Options:\n\
       --jad <path>           Optional JAD descriptor (auto-pairs sibling .jad if present)\n\
       --midlet <N>           1-based MIDlet-N entry (default: 1)\n\
       --class <Name>         Launch a MIDlet class directly without manifest MIDlet-N\n\
       --ticks <N>            Headless ticks to execute 1..=100000 (default: 180)\n\
       --fps <hz>             Simulated frame rate 1..=120 (default: 60)\n\
       --width <px>           Logical screen width 1..=1024 (default: 240)\n\
       --height <px>          Logical screen height 1..=1024 (default: 320)\n\
       --budget <steps>       Max VM steps per tick 100..=65536 (default: 50000)\n\
       --timeout-ms <ms>      Wall-clock timeout in ms (default: 20000)\n\
       --device <profile>     k800i | generic | nokia-s40 | nokia-touch | siemens (default: k800i)\n\
       --input <macro>        Scripted input schedule, e.g. '30:fire,60:down,90:soft1'\n\
       --replay <path>        Deterministic .krec.json input recording to replay\n\
       --frames-at <list>     Comma-separated ticks to capture (default: 1,30,60,120,180)\n\
       --out-dir <dir>        Write diagnosis.json, frame_NNNN.png, and contact_sheet.png\n\
       --json                 Print full JSON diagnosis to stdout\n\
       --trace <cats>         VM trace mask (default: all; use 'none' to disable)\n\
       --heap <profile>       legacy | expanded | large (default: large)\n\
       --jar-mib <N>          JAR input size limit in MiB (default: 64)\n\
       -h, --help             Show this help message"
}

pub fn parse_diagnose_config<I>(args: I) -> Result<Option<DiagnoseConfig>, String>
where
    I: IntoIterator<Item = String>,
{
    let mut iter = args.into_iter();
    let mut jar_path: Option<PathBuf> = None;
    let mut jad_path: Option<PathBuf> = None;
    let mut midlet_number = 1u16;
    let mut main_class: Option<String> = None;
    let mut ticks = DEFAULT_DIAGNOSE_TICKS;
    let mut ticks_explicit = false;
    let mut fps = DEFAULT_FPS;
    let mut width = DEFAULT_WIDTH;
    let mut height = DEFAULT_HEIGHT;
    let mut step_budget = DEFAULT_STEP_BUDGET;
    let mut timeout_ms = DEFAULT_DIAGNOSE_TIMEOUT_MS;
    let mut device_profile = DeviceProfile::SonyEricssonK800i;
    let defaults = MidletLimits::frontend_defaults();
    let mut heap_profile = defaults.heap.profile;
    let mut archive = defaults.archive;
    let mut input_macro = InputMacro::default();
    let mut replay_path: Option<PathBuf> = None;
    let mut frames_at: Option<Vec<u32>> = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut json_stdout = false;
    let mut trace_mask = TraceMask::ALL;

    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--jad" => jad_path = Some(PathBuf::from(next_value(&mut iter, "--jad")?)),
            "--midlet" => {
                let raw = next_value(&mut iter, "--midlet")?;
                midlet_number = raw
                    .parse::<u16>()
                    .ok()
                    .filter(|&n| n >= 1)
                    .ok_or_else(|| format!("--midlet must be >= 1 (got '{raw}')"))?;
            }
            "--class" => {
                main_class = Some(next_value(&mut iter, "--class")?.replace('.', "/"));
            }
            "--ticks" => {
                ticks = parse_range_u32(&next_value(&mut iter, &arg)?, &arg, 1, 100_000)?;
                ticks_explicit = true;
            }
            "--fps" => fps = parse_range_u32(&next_value(&mut iter, &arg)?, &arg, 1, 120)?,
            "--width" => width = parse_range_u32(&next_value(&mut iter, &arg)?, &arg, 1, 1024)?,
            "--height" => height = parse_range_u32(&next_value(&mut iter, &arg)?, &arg, 1, 1024)?,
            "--budget" => {
                step_budget = parse_range_usize(&next_value(&mut iter, &arg)?, &arg, 100, 65_536)?
            }
            "--timeout-ms" => {
                let raw = next_value(&mut iter, &arg)?;
                timeout_ms = raw
                    .parse::<u64>()
                    .ok()
                    .filter(|&ms| ms >= 50)
                    .ok_or_else(|| format!("--timeout-ms must be >= 50 (got '{raw}')"))?;
            }
            "--device" => device_profile = parse_device_profile(&next_value(&mut iter, &arg)?)?,
            "--input" => {
                let raw = next_value(&mut iter, &arg)?;
                input_macro = InputMacro::parse(&raw)?;
            }
            "--replay" => {
                replay_path = Some(PathBuf::from(next_value(&mut iter, &arg)?));
            }
            "--frames-at" => {
                let raw = next_value(&mut iter, &arg)?;
                let mut parsed = Vec::new();
                for part in raw.split(',') {
                    let trimmed = part.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    let t: u32 = trimmed
                        .parse()
                        .map_err(|_| format!("invalid tick '{trimmed}' in --frames-at"))?;
                    parsed.push(t);
                }
                parsed.sort_unstable();
                parsed.dedup();
                frames_at = Some(parsed);
            }
            "--out-dir" => out_dir = Some(PathBuf::from(next_value(&mut iter, &arg)?)),
            "--json" => json_stdout = true,
            "--trace" => trace_mask = TraceMask::parse_spec(&next_value(&mut iter, &arg)?)?,
            "--heap" => heap_profile = parse_heap_profile(&next_value(&mut iter, &arg)?)?,
            "--jar-mib" => archive.archive_bytes = parse_mib(&next_value(&mut iter, &arg)?, &arg)?,
            "--jar-entries" => {
                archive.entries = parse_positive_usize(&next_value(&mut iter, &arg)?, &arg)?
            }
            flag if flag.starts_with('-') => {
                return Err(format!(
                    "unknown diagnose option '{flag}'\n\n{}",
                    diagnose_usage()
                ));
            }
            positional => {
                if jar_path.is_some() {
                    return Err(format!("unexpected extra argument '{positional}'"));
                }
                jar_path = Some(PathBuf::from(positional));
            }
        }
    }

    let Some(jar_path) = jar_path else {
        return Err(format!("missing path to .jar file\n\n{}", diagnose_usage()));
    };

    if jad_path.is_none() {
        let candidate = jar_path.with_extension("jad");
        if candidate.is_file() {
            jad_path = Some(candidate);
        }
    }

    if !ticks_explicit {
        if let Some(path) = &replay_path {
            if let Ok(rec) = InputRecording::load(path) {
                if rec.total_ticks > 0 {
                    ticks = rec.total_ticks;
                }
            }
        }
    }

    let frames_at = frames_at.unwrap_or_else(|| {
        let mut defaults: Vec<u32> = [1, 30, 60, 120, ticks]
            .into_iter()
            .filter(|&t| t >= 1 && t <= ticks)
            .collect();
        defaults.sort_unstable();
        defaults.dedup();
        defaults
    });

    let heap = MidletHeapLimits::from(heap_profile);
    Ok(Some(DiagnoseConfig {
        jar_path,
        jad_path,
        midlet_number,
        main_class,
        ticks,
        fps,
        width,
        height,
        step_budget,
        timeout_ms,
        device_profile,
        limits: MidletLimits { archive, heap },
        input_macro,
        replay_path,
        frames_at,
        out_dir,
        json_stdout,
        trace_mask,
    }))
}

/// Runs a full headless diagnosis and returns the structured report.
pub fn run_diagnose(config: &DiagnoseConfig) -> Result<DiagnosisReport, String> {
    let total_started = Instant::now();
    let total_pixels = (config.width as usize) * (config.height as usize);
    let jar_bytes = read_jar_bounded(&config.jar_path, config.limits.archive.archive_bytes)?;
    let jad_bytes = match &config.jad_path {
        Some(path) => Some(
            fs::read(path)
                .map_err(|err| format!("failed to read JAD '{}': {err}", path.display()))?,
        ),
        None => None,
    };

    let package_audit = audit_package(
        &config.jar_path,
        config.jad_path.as_deref(),
        &jar_bytes,
        config.limits.archive,
    );

    let jar_display = config.jar_path.to_string_lossy();
    let mut runtime = match open_runtime_detailed(&OpenRuntimeParams {
        jar_bytes: &jar_bytes,
        jad_bytes: jad_bytes.as_deref(),
        jar_display_name: &jar_display,
        midlet_number: config.midlet_number,
        main_class: config.main_class.as_deref(),
        width: config.width,
        height: config.height,
        limits: config.limits,
        device_profile: config.device_profile,
    }) {
        Ok(rt) => rt,
        Err(detail) => {
            let mut report = DiagnosisReport {
                schema_version: 1,
                outcome: "load_error".to_owned(),
                failure_signature: Some(detail.signature.clone()),
                package_audit,
                fault: Some(FaultSummary {
                    message: detail.message.clone(),
                    exception_class: Some(detail.signature),
                    exception_message: None,
                    top_frame: None,
                    stack_trace: Vec::new(),
                }),
                boot_elapsed_ms: 0,
                total_elapsed_ms: elapsed_ms(total_started),
                ticks_completed: 0,
                first_non_black_tick: None,
                frame_changes: 0,
                final_non_black_pixels: 0,
                total_pixels,
                final_frame_hash: 0,
                replay_hash_match: None,
                checkpoints: Vec::new(),
                stall_diagnosis: StallDiagnosis {
                    kind: StallKind::LoadFailed,
                    explanation: detail.message,
                    deadlock_threads: Vec::new(),
                    hotspots: Vec::new(),
                },
                final_telemetry: None,
                stdout_tail: Vec::new(),
                stderr_tail: Vec::new(),
                trace: TraceSummary::default(),
                artifacts: TriageArtifacts::default(),
            };
            write_artifacts_if_requested(config, &mut report, &[])?;
            return Ok(report);
        }
    };

    if !config.trace_mask.is_empty() {
        runtime.set_trace_mask(config.trace_mask, DIAGNOSE_TRACE_CAPACITY);
    }
    let mut session = DesktopSession::from_runtime(runtime, false);
    session.set_trace_console_mirror(false);
    let mut collected_trace: Vec<TraceEvent> = Vec::new();
    let boot_started = Instant::now();
    if let Err(fault) = session.boot_detailed(config.step_budget) {
        session.flush_diagnostics();
        collected_trace.extend(session.runtime_mut().drain_trace_events());
        let trace_dropped = session.runtime().trace_dropped_count();
        let telemetry = capture_telemetry(session.runtime());
        let sig = fault_signature(&fault);
        let mut report = DiagnosisReport {
            schema_version: 1,
            outcome: "boot_fault".to_owned(),
            failure_signature: Some(sig),
            package_audit,
            fault: Some(fault),
            boot_elapsed_ms: elapsed_ms(boot_started),
            total_elapsed_ms: elapsed_ms(total_started),
            ticks_completed: 0,
            first_non_black_tick: None,
            frame_changes: 0,
            final_non_black_pixels: 0,
            total_pixels,
            final_frame_hash: 0,
            replay_hash_match: None,
            checkpoints: Vec::new(),
            stall_diagnosis: StallDiagnosis {
                kind: StallKind::Faulted,
                explanation: "MIDlet faulted during constructor or startApp()".to_owned(),
                deadlock_threads: Vec::new(),
                hotspots: Vec::new(),
            },
            final_telemetry: Some(telemetry),
            stdout_tail: session
                .diagnostics()
                .tail_channel(ConsoleChannel::Stdout, TAIL_LINES),
            stderr_tail: session
                .diagnostics()
                .tail_channel(ConsoleChannel::Stderr, TAIL_LINES),
            trace: summarize_trace(config.trace_mask, &collected_trace, trace_dropped),
            artifacts: TriageArtifacts::default(),
        };
        write_artifacts_if_requested(config, &mut report, &[])?;
        return Ok(report);
    }
    collected_trace.extend(session.runtime_mut().drain_trace_events());
    let boot_elapsed_ms = elapsed_ms(boot_started);

    let frame_nanos = 1_000_000_000u64 / u64::from(config.fps.max(1));
    let timeout = Duration::from_millis(config.timeout_ms);
    let capture_set: BTreeSet<u32> = config.frames_at.iter().copied().collect();

    let mut ticks_completed = 0u32;
    let mut first_non_black_tick: Option<u32> = None;
    let mut last_hash: Option<u64> = session
        .runtime()
        .session()
        .presented_surface()
        .map(surface_frame_hash);
    let mut frame_changes = 0u32;
    let mut checkpoints = Vec::new();
    let mut captured_frames: Vec<(u32, Surface)> = Vec::new();
    let mut hotspot_counts: BTreeMap<String, u32> = BTreeMap::new();
    let mut budget_exhausted_ticks = 0u32;
    let mut runtime_fault: Option<FaultSummary> = None;
    let mut timed_out = false;
    let mut exited_cleanly = false;

    let mut replayer = match &config.replay_path {
        Some(path) => Some(InputReplayer::new(InputRecording::load(path)?)),
        None => None,
    };

    for tick in 0..config.ticks {
        if total_started.elapsed() >= timeout {
            timed_out = true;
            break;
        }
        config.input_macro.apply_tick(tick, &mut session);
        if let Some(rep) = &mut replayer {
            rep.apply_tick(tick, &mut session);
        }
        match session.drive_scaled(frame_nanos, config.step_budget) {
            Ok(stop) => {
                if stop == SchedulerRunStop::BudgetExhausted {
                    budget_exhausted_ticks = budget_exhausted_ticks.saturating_add(1);
                    if let Some(loc) = sample_active_frame(session.runtime()) {
                        *hotspot_counts.entry(loc).or_insert(0) += 1;
                    }
                }
            }
            Err(err) => {
                runtime_fault = Some(extract_fault_summary(
                    &format!("runtime fault at tick {tick}"),
                    &err,
                    session.runtime(),
                ));
                break;
            }
        }
        ticks_completed = tick + 1;

        if let Some(surface) = session.runtime().session().presented_surface() {
            let non_black = count_non_black_pixels(surface);
            if non_black > 0 && first_non_black_tick.is_none() {
                first_non_black_tick = Some(ticks_completed);
            }
            let hash = surface_frame_hash(surface);
            if last_hash != Some(hash) {
                frame_changes = frame_changes.saturating_add(1);
                last_hash = Some(hash);
            }
            if capture_set.contains(&ticks_completed) {
                let scheduler = session.runtime().session().scheduler();
                let display_class = scheduler
                    .current_displayable()
                    .and_then(|h| scheduler.object_class_name(h))
                    .map(|b| String::from_utf8_lossy(b).into_owned());
                checkpoints.push(FrameCheckpoint {
                    tick: ticks_completed,
                    virtual_time_ms: session.runtime().session().timeline().now_nanos() / 1_000_000,
                    state: format!("{:?}", session.runtime().state()),
                    non_black_pixels: non_black,
                    frame_hash: hash,
                    display_class,
                    visible_commands: visible_command_labels(session.runtime()),
                    executed_steps: scheduler.executed_steps(),
                    object_count: scheduler.object_count(),
                });
                if config.out_dir.is_some() {
                    captured_frames.push((ticks_completed, surface.clone()));
                }
            }
        }

        if session.runtime().state() == Some(MidletState::Destroyed) {
            exited_cleanly = true;
            break;
        }
    }

    session.flush_diagnostics();
    collected_trace.extend(session.runtime_mut().drain_trace_events());
    let trace_dropped = session.runtime().trace_dropped_count();
    let final_telemetry = capture_telemetry(session.runtime());
    let (final_non_black_pixels, final_frame_hash) = session
        .runtime()
        .session()
        .presented_surface()
        .map(|s| (count_non_black_pixels(s), surface_frame_hash(s)))
        .unwrap_or((0, 0));

    let hotspots = top_hotspots(&hotspot_counts, budget_exhausted_ticks);
    let outcome = if runtime_fault.is_some() {
        "runtime_fault"
    } else if timed_out {
        "timeout"
    } else if exited_cleanly {
        "clean_exit"
    } else if final_non_black_pixels > 0 {
        "rendered"
    } else {
        "blank"
    };

    let failure_signature = runtime_fault
        .as_ref()
        .map(fault_signature)
        .or_else(|| timed_out.then(|| "Timeout".to_owned()));

    let stall_diagnosis = classify_stall(
        session.runtime(),
        &final_telemetry,
        runtime_fault.is_some(),
        exited_cleanly,
        final_non_black_pixels,
        frame_changes,
        budget_exhausted_ticks,
        ticks_completed,
        hotspots,
    );

    let replay_hash_match = replayer
        .as_ref()
        .and_then(|r| r.recording().expected_final_frame_hash)
        .map(|expected| expected == final_frame_hash);

    let mut report = DiagnosisReport {
        schema_version: 1,
        outcome: outcome.to_owned(),
        failure_signature,
        package_audit,
        fault: runtime_fault,
        boot_elapsed_ms,
        total_elapsed_ms: elapsed_ms(total_started),
        ticks_completed,
        first_non_black_tick,
        frame_changes,
        final_non_black_pixels,
        total_pixels,
        final_frame_hash,
        replay_hash_match,
        checkpoints,
        stall_diagnosis,
        final_telemetry: Some(final_telemetry),
        stdout_tail: session
            .diagnostics()
            .tail_channel(ConsoleChannel::Stdout, TAIL_LINES),
        stderr_tail: session
            .diagnostics()
            .tail_channel(ConsoleChannel::Stderr, TAIL_LINES),
        trace: summarize_trace(config.trace_mask, &collected_trace, trace_dropped),
        artifacts: TriageArtifacts::default(),
    };

    write_artifacts_if_requested(config, &mut report, &captured_frames)?;
    Ok(report)
}

/// CLI entrypoint for `kilox-desktop diagnose ...`.
pub fn run_diagnose_cli(config: &DiagnoseConfig) -> Result<(), String> {
    let report = run_diagnose(config)?;
    if config.json_stdout {
        let json = serde_json::to_string_pretty(&report)
            .map_err(|err| format!("failed to serialize diagnosis JSON: {err}"))?;
        println!("{json}");
    } else {
        print!("{}", format_human_report(&report));
    }
    Ok(())
}

fn audit_package(
    jar_path: &Path,
    jad_path: Option<&Path>,
    jar_bytes: &[u8],
    limits: ArchiveLimits,
) -> PackageAudit {
    let mut audit = PackageAudit {
        jar_path: jar_path.to_string_lossy().into_owned(),
        jar_size_bytes: jar_bytes.len(),
        jad_path: jad_path.map(|p| p.to_string_lossy().into_owned()),
        ..PackageAudit::default()
    };

    let Ok(archive) = PackageArchive::open_with_limits(jar_bytes, limits) else {
        return audit;
    };

    if let Ok(Some(manifest)) = archive.lenient_suite_manifest_main() {
        audit.midlet_name = manifest.get("MIDlet-Name").map(|s| s.trim().to_owned());
        audit.midlet_vendor = manifest.get("MIDlet-Vendor").map(|s| s.trim().to_owned());
        audit.midlet_version = manifest.get("MIDlet-Version").map(|s| s.trim().to_owned());
        audit.profile = manifest
            .get("MicroEdition-Profile")
            .map(|s| s.trim().to_owned());
        audit.configuration = manifest
            .get("MicroEdition-Configuration")
            .map(|s| s.trim().to_owned());
        for (k, v) in manifest.entries() {
            if k.starts_with("midlet-") && k["midlet-".len()..].chars().all(|c| c.is_ascii_digit())
            {
                audit.midlet_entries.push(format!("{k}: {}", v.trim()));
            }
        }
    }

    let mut apis = BTreeSet::new();
    let names: Vec<String> = archive.names().map(str::to_owned).collect();
    audit.entry_count = names.len();
    for name in &names {
        if !name.ends_with(".class") {
            continue;
        }
        audit.class_count += 1;
        let Ok(Some(bytes)) = archive.read(name) else {
            continue;
        };
        let Ok(cf) = parse_class(&bytes) else {
            continue;
        };
        for constant in &cf.constant_pool {
            if let Constant::Class { name_index } = constant {
                if let Some(raw) = cf.utf8_bytes(*name_index) {
                    if let Ok(sym) = std::str::from_utf8(raw) {
                        for &(prefix, tag) in API_NAMESPACE_PREFIXES {
                            if sym.starts_with(prefix) {
                                apis.insert(tag.to_owned());
                            }
                        }
                    }
                }
            }
        }
    }
    audit.detected_apis = apis.into_iter().collect();
    audit
}

fn sample_active_frame(runtime: &kilox::session::MidletRuntime) -> Option<String> {
    let scheduler = runtime.session().scheduler();
    let tid = scheduler.selected_thread_id()?;
    let depth = scheduler.thread_frames(tid)?.len();
    let top = depth.checked_sub(1)?;
    let owner = scheduler.thread_frame_owner_name(tid, top)?;
    let (method, desc) = scheduler.thread_frame_method_signature(tid, top)?;
    let pc = scheduler.thread_frame_pc(tid, top)?;
    Some(format!(
        "{}.{}{}@pc={pc}",
        String::from_utf8_lossy(owner),
        String::from_utf8_lossy(method),
        String::from_utf8_lossy(desc),
    ))
}

fn top_hotspots(counts: &BTreeMap<String, u32>, total_samples: u32) -> Vec<HotspotSample> {
    if total_samples == 0 {
        return Vec::new();
    }
    let mut rows: Vec<(String, u32)> = counts.iter().map(|(k, &v)| (k.clone(), v)).collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    rows.truncate(5);
    rows.into_iter()
        .map(|(location, samples)| HotspotSample {
            location,
            samples,
            percent: (samples as f32) * 100.0 / (total_samples as f32),
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn classify_stall(
    runtime: &kilox::session::MidletRuntime,
    telemetry: &TelemetrySnapshot,
    faulted: bool,
    exited_cleanly: bool,
    non_black_pixels: usize,
    frame_changes: u32,
    budget_exhausted_ticks: u32,
    ticks_completed: u32,
    hotspots: Vec<HotspotSample>,
) -> StallDiagnosis {
    if faulted {
        return StallDiagnosis {
            kind: StallKind::Faulted,
            explanation: "Execution terminated with an uncaught exception or VM fault.".to_owned(),
            deadlock_threads: Vec::new(),
            hotspots,
        };
    }
    if exited_cleanly {
        return StallDiagnosis {
            kind: StallKind::CleanExit,
            explanation: "MIDlet exited cleanly via notifyDestroyed().".to_owned(),
            deadlock_threads: Vec::new(),
            hotspots,
        };
    }

    // Detect monitor-blocked threads and potential deadlocks.
    let scheduler = runtime.session().scheduler();
    let mut blocked_threads = Vec::new();
    for tid in scheduler.thread_ids() {
        match scheduler.thread_state(tid) {
            Some(SchedulerThreadState::BlockedOnMonitor(obj_id)) => {
                blocked_threads.push(format!(
                    "thread #{tid} blocked on monitor #{}",
                    obj_id.logical_id()
                ));
            }
            Some(SchedulerThreadState::WaitingForRepaints(obj_id)) => {
                blocked_threads.push(format!(
                    "thread #{tid} waiting for serviceRepaints on #{}",
                    obj_id.logical_id()
                ));
            }
            _ => {}
        }
    }
    if blocked_threads.len() >= 2 {
        return StallDiagnosis {
            kind: StallKind::MonitorDeadlock,
            explanation: format!(
                "{} threads are blocked waiting on object monitors (likely deadlock).",
                blocked_threads.len()
            ),
            deadlock_threads: blocked_threads,
            hotspots,
        };
    }

    if non_black_pixels > 0 {
        if frame_changes > 0 {
            return StallDiagnosis {
                kind: StallKind::ActiveRendering,
                explanation: format!(
                    "Rendered {non_black_pixels} non-black pixels with {frame_changes} frame changes."
                ),
                deadlock_threads: blocked_threads,
                hotspots,
            };
        }
        return StallDiagnosis {
            kind: StallKind::StaticRendered,
            explanation: format!(
                "Rendered a static frame ({non_black_pixels} non-black pixels, 0 changes); likely awaiting user input (commands={:?}).",
                telemetry.visible_commands
            ),
            deadlock_threads: blocked_threads,
            hotspots,
        };
    }

    // Screen remained blank — explain why!
    if budget_exhausted_ticks * 2 >= ticks_completed.max(1) && !hotspots.is_empty() {
        let top = &hotspots[0];
        return StallDiagnosis {
            kind: StallKind::BusyLoopHotspot,
            explanation: format!(
                "Screen remained blank while burning step budget ({budget_exhausted_ticks}/{ticks_completed} ticks); top hotspot: {} ({:.1}%).",
                top.location, top.percent
            ),
            deadlock_threads: blocked_threads,
            hotspots,
        };
    }

    if telemetry.display_class.is_none() {
        return StallDiagnosis {
            kind: StallKind::NoDisplaySet,
            explanation:
                "Screen remained blank and Display.setCurrent() has no active Displayable."
                    .to_owned(),
            deadlock_threads: blocked_threads,
            hotspots,
        };
    }

    if !telemetry.visible_commands.is_empty() {
        return StallDiagnosis {
            kind: StallKind::WaitingForInput,
            explanation: format!(
                "Screen remained blank while quiescent with active commands {:?}; try passing --input '30:soft1' or '30:fire'.",
                telemetry.visible_commands
            ),
            deadlock_threads: blocked_threads,
            hotspots,
        };
    }

    StallDiagnosis {
        kind: StallKind::QuiescentIdle,
        explanation: format!(
            "Screen remained blank on {:?} with all threads quiescent/waiting and no pending paint.",
            telemetry.display_class
        ),
        deadlock_threads: blocked_threads,
        hotspots,
    }
}

fn write_artifacts_if_requested(
    config: &DiagnoseConfig,
    report: &mut DiagnosisReport,
    captured_frames: &[(u32, Surface)],
) -> Result<(), String> {
    let Some(out_dir) = &config.out_dir else {
        return Ok(());
    };
    fs::create_dir_all(out_dir).map_err(|err| {
        format!(
            "failed to create diagnose output dir '{}': {err}",
            out_dir.display()
        )
    })?;

    for (tick, surface) in captured_frames {
        let frame_path = out_dir.join(format!("frame_{tick:04}.png"));
        write_png(&frame_path, surface)?;
        report
            .artifacts
            .frame_pngs
            .push(frame_path.to_string_lossy().into_owned());
    }
    if !captured_frames.is_empty() {
        let sheet_path = out_dir.join("contact_sheet.png");
        write_contact_sheet(&sheet_path, captured_frames)?;
        report.artifacts.contact_sheet_png = Some(sheet_path.to_string_lossy().into_owned());
    }

    let json_path = out_dir.join("diagnosis.json");
    report.artifacts.report_json = Some(json_path.to_string_lossy().into_owned());
    let json = serde_json::to_string_pretty(report)
        .map_err(|err| format!("failed to serialize diagnosis report: {err}"))?;
    fs::write(&json_path, json)
        .map_err(|err| format!("failed to write '{}': {err}", json_path.display()))?;
    Ok(())
}

fn fault_signature(fault: &FaultSummary) -> String {
    match (&fault.exception_class, &fault.top_frame) {
        (Some(exc), Some(frame)) => format!("{exc} @ {frame}"),
        (Some(exc), None) => exc.clone(),
        (None, _) => fault
            .message
            .lines()
            .next()
            .unwrap_or("RuntimeFault")
            .to_owned(),
    }
}

fn format_human_report(r: &DiagnosisReport) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "=== Kilox Diagnosis: {} ===", r.package_audit.jar_path);
    let _ = writeln!(
        out,
        "Outcome: {} | Signature: {} | Wall: {}ms (boot {}ms)",
        r.outcome,
        r.failure_signature.as_deref().unwrap_or("none"),
        r.total_elapsed_ms,
        r.boot_elapsed_ms
    );
    let _ = writeln!(
        out,
        "Package: {} classes, {} entries | Name={:?} Vendor={:?} Profile={:?}",
        r.package_audit.class_count,
        r.package_audit.entry_count,
        r.package_audit.midlet_name,
        r.package_audit.midlet_vendor,
        r.package_audit.profile
    );
    if !r.package_audit.detected_apis.is_empty() {
        let _ = writeln!(
            out,
            "Detected APIs: {}",
            r.package_audit.detected_apis.join(", ")
        );
    }
    let _ = writeln!(
        out,
        "Rendering: ticks={} first_non_black={:?} changes={} non_black={}/{} hash=0x{:016x}{}",
        r.ticks_completed,
        r.first_non_black_tick,
        r.frame_changes,
        r.final_non_black_pixels,
        r.total_pixels,
        r.final_frame_hash,
        match r.replay_hash_match {
            Some(true) => " [REPLAY HASH MATCH]",
            Some(false) => " [REPLAY HASH MISMATCH]",
            None => "",
        }
    );
    let _ = writeln!(
        out,
        "Diagnosis ({:?}): {}",
        r.stall_diagnosis.kind, r.stall_diagnosis.explanation
    );
    if !r.stall_diagnosis.hotspots.is_empty() {
        let _ = writeln!(out, "Hotspots:");
        for h in &r.stall_diagnosis.hotspots {
            let _ = writeln!(
                out,
                "  - {:5.1}% ({}x) {}",
                h.percent, h.samples, h.location
            );
        }
    }
    append_human_trace(&mut out, &r.trace);
    if let Some(fault) = &r.fault {
        let _ = writeln!(out, "\nFault:\n{}", fault.message);
        if let Some(msg) = &fault.exception_message {
            let _ = writeln!(out, "Exception Message: {msg}");
        }
        if !fault.stack_trace.is_empty() {
            let _ = writeln!(out, "Stack Trace:");
            for frame in &fault.stack_trace {
                let _ = writeln!(out, "  at {frame}");
            }
        }
    }
    if r.artifacts.report_json.is_some() || r.artifacts.contact_sheet_png.is_some() {
        let _ = writeln!(
            out,
            "\nArtifacts: json={:?} contact_sheet={:?}",
            r.artifacts.report_json, r.artifacts.contact_sheet_png
        );
    }
    out
}

fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn next_value<I: Iterator<Item = String>>(iter: &mut I, flag: &str) -> Result<String, String> {
    iter.next()
        .ok_or_else(|| format!("missing value for {flag}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_path(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("tests")
            .join("fixtures")
            .join(name)
    }

    #[test]
    fn diagnose_emits_api_audit_checkpoints_contact_sheet_and_json() {
        let out_dir = std::env::temp_dir().join(format!(
            "kilox-desktop-diagnose-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&out_dir);

        let cfg = parse_diagnose_config([
            fixture_path("m3g-world.jar").to_string_lossy().into_owned(),
            "--ticks".to_owned(),
            "6".to_owned(),
            "--frames-at".to_owned(),
            "1,3,6".to_owned(),
            "--out-dir".to_owned(),
            out_dir.to_string_lossy().into_owned(),
        ])
        .expect("diagnose config should parse")
        .expect("diagnose config should not be help");

        let report = run_diagnose(&cfg).expect("diagnose should run");
        assert_eq!(report.outcome, "rendered");
        assert!(report
            .package_audit
            .detected_apis
            .iter()
            .any(|api| api == "jsr184_m3g"));
        assert!(report.trace.enabled);
        assert!(report
            .trace
            .events
            .iter()
            .any(|ev| ev.category == "lcdui" && ev.summary.starts_with("Display.setCurrent(")));
        assert_eq!(report.checkpoints.len(), 3);
        let sheet = report
            .artifacts
            .contact_sheet_png
            .as_ref()
            .expect("contact sheet should be written");
        assert!(Path::new(sheet).is_file());
        let json_path = report
            .artifacts
            .report_json
            .as_ref()
            .expect("diagnosis.json should be written");
        assert!(Path::new(json_path).is_file());

        let _ = fs::remove_dir_all(&out_dir);
    }

    #[test]
    fn diagnose_reports_granular_load_signature_when_manifest_is_missing() {
        let cfg = parse_diagnose_config([
            fixture_path("canvas-scene-45_3.jar")
                .to_string_lossy()
                .into_owned(),
            "--ticks".to_owned(),
            "5".to_owned(),
        ])
        .expect("config should parse")
        .expect("not help");

        let report = run_diagnose(&cfg).expect("diagnose should return load_error report");
        assert_eq!(report.outcome, "load_error");
        assert_eq!(report.stall_diagnosis.kind, StallKind::LoadFailed);
        let sig = report
            .failure_signature
            .as_deref()
            .expect("failure signature should be populated");
        assert!(
            sig.contains("MissingManifest"),
            "expected granular MissingManifest signature, got '{sig}'"
        );
    }

    #[test]
    fn diagnose_replays_krec_json_and_verifies_golden_frame_hash() {
        let base_cfg = parse_diagnose_config([
            fixture_path("m3g-world.jar").to_string_lossy().into_owned(),
            "--ticks".to_owned(),
            "6".to_owned(),
        ])
        .expect("base diagnose config")
        .expect("not help");
        let base_report = run_diagnose(&base_cfg).expect("base diagnose run");
        assert_eq!(base_report.outcome, "rendered");

        let replay_path = std::env::temp_dir().join(format!(
            "kilox-diagnose-replay-{}.krec.json",
            std::process::id()
        ));
        let recording = InputRecording {
            schema_version: crate::replay::REPLAY_SCHEMA_VERSION,
            jar_name: Some("m3g-world.jar".to_owned()),
            package_digest: None,
            width: 240,
            height: 320,
            fps: 60,
            total_ticks: 6,
            expected_final_frame_hash: Some(base_report.final_frame_hash),
            events: Vec::new(),
        };
        recording.save(&replay_path).expect("save replay");

        let replay_cfg = parse_diagnose_config([
            fixture_path("m3g-world.jar").to_string_lossy().into_owned(),
            "--replay".to_owned(),
            replay_path.to_string_lossy().into_owned(),
        ])
        .expect("replay diagnose config")
        .expect("not help");
        assert_eq!(replay_cfg.ticks, 6);

        let replay_report = run_diagnose(&replay_cfg).expect("replay diagnose run");
        let _ = fs::remove_file(&replay_path);

        assert_eq!(replay_report.ticks_completed, 6);
        assert_eq!(replay_report.final_frame_hash, base_report.final_frame_hash);
        assert_eq!(replay_report.replay_hash_match, Some(true));
    }
}
