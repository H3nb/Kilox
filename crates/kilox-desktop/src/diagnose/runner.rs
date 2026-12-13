// SPDX-License-Identifier: GPL-3.0-only

use kilox::execution::midp::*;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::time::{Duration, Instant};

use kilox::execution::{SchedulerRunStop, TraceEvent};
use kilox::session::MidletState;
use kilox::surface::Surface;

use crate::diagnostics::{capture_telemetry, ConsoleChannel};
use crate::replay::{InputRecording, InputReplayer};
use crate::session::{
    count_non_black_pixels, open_runtime_detailed, read_jar_bounded, surface_frame_hash,
    visible_command_labels, DesktopSession, FaultSummary, OpenRuntimeParams,
};

use super::analysis::{
    audit_package, classify_stall, fault_signature, format_human_report, sample_active_frame,
    top_hotspots, write_artifacts_if_requested, FrameCheckpoint, StallDiagnosis, StallKind,
    TriageArtifacts,
};
use super::cli::DiagnoseConfig;
use super::trace_summary::summarize_trace;
use super::{DiagnosisReport, TraceSummary};

const DIAGNOSE_TRACE_CAPACITY: usize = 4_096;
const TAIL_LINES: usize = 64;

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
    let params = OpenRuntimeParams {
        jar_bytes: &jar_bytes,
        jad_bytes: jad_bytes.as_deref(),
        jar_display_name: &jar_display,
        midlet_number: config.midlet_number,
        main_class: config.main_class.as_deref(),
        width: config.width,
        height: config.height,
        limits: config.limits,
        device_profile: config.device_profile,
    };
    let (mut runtime, jad_digest) = match open_runtime_detailed(&params) {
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

    let clock_ms = InputRecording::clock(config.replay.as_ref());
    if let Some(rec) = &config.replay {
        let initial =
            crate::replay::InitialState::new(&params, jad_digest, clock_ms, config.step_budget);
        rec.validate(
            &runtime,
            &initial,
            (config.width, config.height),
            config.fps,
            config.ticks,
            false,
        )?;
    }
    let mut replayer = config.replay.clone().map(InputReplayer::new);
    if !config.trace_mask.is_empty() {
        runtime.set_trace_mask(config.trace_mask, DIAGNOSE_TRACE_CAPACITY);
    }
    let mut session = DesktopSession::from_runtime(runtime, false);
    session.set_trace_console_mirror(false);
    let mut collected_trace: Vec<TraceEvent> = Vec::new();
    let boot_started = Instant::now();
    if let Err(fault) = session.boot_detailed(config.step_budget, clock_ms) {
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
    let failed_during_boot = session.runtime().lifecycle_exception().is_some();
    let mut runtime_fault: Option<FaultSummary> = None;
    let mut timed_out = false;
    let mut exited_cleanly = false;

    for tick in 0..config.ticks {
        if total_started.elapsed() >= timeout {
            runtime_fault = crate::session::lifecycle_fault(session.runtime());
            timed_out = runtime_fault.is_none();
            break;
        }
        config.input_macro.apply_tick(tick, &mut session);
        if let Some(rep) = &mut replayer {
            rep.apply_tick(tick, &mut session);
        }
        match session.drive_detailed(frame_nanos, config.step_budget, tick) {
            Ok(stop) => {
                if stop == SchedulerRunStop::BudgetExhausted {
                    budget_exhausted_ticks = budget_exhausted_ticks.saturating_add(1);
                    if let Some(loc) = sample_active_frame(session.runtime()) {
                        *hotspot_counts.entry(loc).or_insert(0) += 1;
                    }
                }
            }
            Err(fault) => {
                runtime_fault = Some(fault);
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
    let outcome = if failed_during_boot {
        "boot_fault"
    } else if runtime_fault.is_some() {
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
    let report = super::run_diagnose(config)?;
    if config.json_stdout {
        let json = serde_json::to_string_pretty(&report)
            .map_err(|err| format!("failed to serialize diagnosis JSON: {err}"))?;
        println!("{json}");
    } else {
        print!("{}", format_human_report(&report));
    }
    Ok(())
}

fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}
