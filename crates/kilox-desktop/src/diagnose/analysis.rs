// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use kilox::archive::{ArchiveLimits, PackageArchive};
use kilox::classfile::{parse_class, Constant};
use kilox::execution::SchedulerThreadState;
use kilox::surface::Surface;
use serde::{Deserialize, Serialize};

use crate::diagnostics::TelemetrySnapshot;
use crate::session::{write_png, FaultSummary};

use super::cli::DiagnoseConfig;
use super::contact_sheet::write_contact_sheet;
use super::perf_summary::{append_human_performance, PerformanceSummary};
use super::trace_summary::{append_human_trace, TraceSummary};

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
    #[serde(default)]
    pub performance: PerformanceSummary,
    pub artifacts: TriageArtifacts,
}

pub(super) fn audit_package(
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

pub(super) fn sample_active_frame(runtime: &kilox::session::MidletRuntime) -> Option<String> {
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

pub(super) fn top_hotspots(
    counts: &BTreeMap<String, u32>,
    total_samples: u32,
) -> Vec<HotspotSample> {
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
pub(super) fn classify_stall(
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

    if non_black_pixels > 0 || frame_changes > 0 {
        if frame_changes > 0 {
            return StallDiagnosis {
                kind: StallKind::ActiveRendering,
                explanation: format!(
                    "Observed {frame_changes} frame changes. The final frame has {non_black_pixels} non-black pixels."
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

pub(super) fn write_artifacts_if_requested(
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

pub(super) fn fault_signature(fault: &FaultSummary) -> String {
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

pub(super) fn format_human_report(r: &DiagnosisReport) -> String {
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
    append_human_performance(&mut out, &r.performance);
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
