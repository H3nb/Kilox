// SPDX-License-Identifier: GPL-3.0-only
//! Structured VM diagnostic trace summary for `kilox-desktop diagnose`.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use kilox::execution::{TraceCategory, TraceEvent, TraceMask};
use serde::{Deserialize, Serialize};

/// Cap serialized events in `diagnosis.json` so a tight exception loop cannot
/// produce a multi-megabyte JSON file.
const MAX_REPORTED_TRACE_EVENTS: usize = 512;

/// One structured VM trace event included in `DiagnosisReport`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TraceEventEntry {
    pub sequence: u64,
    pub category: String,
    pub method: Option<String>,
    pub pc: Option<usize>,
    pub summary: String,
}

/// Aggregated VM trace digest included in `DiagnosisReport`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TraceSummary {
    pub enabled: bool,
    pub total_events: usize,
    pub dropped_events: u64,
    pub caught_exceptions: usize,
    pub uncaught_exceptions: usize,
    pub probed_properties: Vec<String>,
    pub probed_classes: Vec<String>,
    pub events: Vec<TraceEventEntry>,
}

/// Builds a compact, deterministic [`TraceSummary`] from raw drained VM events.
pub(super) fn summarize_trace(
    mask: TraceMask,
    raw_events: &[TraceEvent],
    dropped_events: u64,
) -> TraceSummary {
    if mask.is_empty() {
        return TraceSummary::default();
    }

    let mut caught_exceptions = 0usize;
    let mut uncaught_exceptions = 0usize;
    let mut probed_properties = BTreeSet::new();
    let mut probed_classes = BTreeSet::new();

    for event in raw_events {
        match event.category {
            TraceCategory::ExceptionCaught => caught_exceptions += 1,
            TraceCategory::ExceptionUncaught => uncaught_exceptions += 1,
            TraceCategory::Property => {
                probed_properties.insert(event.summary.clone());
            }
            TraceCategory::Reflection => {
                probed_classes.insert(event.summary.clone());
            }
            _ => {}
        }
    }

    let events = raw_events
        .iter()
        .take(MAX_REPORTED_TRACE_EVENTS)
        .map(|ev| TraceEventEntry {
            sequence: ev.sequence,
            category: ev.category.label().to_owned(),
            method: ev.method.clone(),
            pc: ev.pc,
            summary: ev.summary.clone(),
        })
        .collect();

    TraceSummary {
        enabled: true,
        total_events: raw_events.len(),
        dropped_events,
        caught_exceptions,
        uncaught_exceptions,
        probed_properties: probed_properties.into_iter().collect(),
        probed_classes: probed_classes.into_iter().collect(),
        events,
    }
}

/// Appends a concise human-readable trace section to the CLI diagnosis report.
pub(super) fn append_human_trace(out: &mut String, trace: &TraceSummary) {
    if !trace.enabled {
        return;
    }
    let _ = writeln!(
        out,
        "VM Trace: {} events ({} dropped) | caught_exc={} uncaught_exc={} props={} classes={}",
        trace.total_events,
        trace.dropped_events,
        trace.caught_exceptions,
        trace.uncaught_exceptions,
        trace.probed_properties.len(),
        trace.probed_classes.len()
    );
    if !trace.probed_properties.is_empty() {
        let _ = writeln!(out, "Probed Properties:");
        for prop in trace.probed_properties.iter().take(20) {
            let _ = writeln!(out, "  - {prop}");
        }
    }
    if !trace.probed_classes.is_empty() {
        let _ = writeln!(out, "Probed Classes:");
        for cls in trace.probed_classes.iter().take(20) {
            let _ = writeln!(out, "  - {cls}");
        }
    }
    let notable: Vec<&TraceEventEntry> = trace
        .events
        .iter()
        .filter(|e| {
            matches!(
                e.category.as_str(),
                "exception-caught" | "exception-uncaught" | "media" | "rms" | "network" | "3d"
            )
        })
        .take(15)
        .collect();
    if !notable.is_empty() {
        let _ = writeln!(out, "Notable Trace Events:");
        for ev in notable {
            let loc = match (&ev.method, ev.pc) {
                (Some(m), Some(pc)) => format!(" ({m}@{pc})"),
                (Some(m), None) => format!(" ({m})"),
                _ => String::new(),
            };
            let _ = writeln!(out, "  - [{}] {}{}", ev.category, ev.summary, loc);
        }
    }
}
