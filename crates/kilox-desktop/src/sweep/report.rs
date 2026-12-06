// SPDX-License-Identifier: GPL-3.0-only
//! Machine-readable sweep reports, automated failure grouping, and A/B diff
//! comparisons against baseline runs.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

pub const SWEEP_REPORT_SCHEMA_VERSION: u32 = 1;

/// High-level observable outcome for one MIDlet in a parallel sweep.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SweepStatus {
    /// Booted and painted non-black pixels without faulting.
    Rendered,
    /// Booted and ran all ticks without faulting, but screen remained blank.
    Blank,
    /// MIDlet exited cleanly via `notifyDestroyed()`.
    CleanExit,
    /// Failed to read, verify, or admit the JAR/JAD package.
    LoadError,
    /// Faulted during construction, `startApp()`, or tick execution.
    RuntimeFault,
    /// Exceeded per-JAR wall-clock safety timeout.
    Timeout,
    /// Caught an unexpected Rust panic inside the isolated worker.
    Panicked,
}

impl SweepStatus {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Rendered => "RENDERED",
            Self::Blank => "BLANK",
            Self::CleanExit => "EXITED",
            Self::LoadError => "LOAD_ERR",
            Self::RuntimeFault => "FAULT",
            Self::Timeout => "TIMEOUT",
            Self::Panicked => "PANIC",
        }
    }

    /// Higher rank means healthier outcome for regression/improvement diffing.
    pub const fn health_rank(self) -> u8 {
        match self {
            Self::Rendered => 5,
            Self::CleanExit => 4,
            Self::Blank => 3,
            Self::Timeout => 2,
            Self::RuntimeFault => 1,
            Self::LoadError => 1,
            Self::Panicked => 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SweepEntry {
    pub relative_path: String,
    pub midlet_name: Option<String>,
    pub midlet_vendor: Option<String>,
    pub status: SweepStatus,
    pub ticks_completed: u32,
    pub elapsed_ms: u64,
    pub non_black_pixels: usize,
    pub total_pixels: usize,
    pub frame_changes: u32,
    pub frame_hash: u64,
    pub visible_commands: Vec<String>,
    pub error_summary: Option<String>,
    pub exception_class: Option<String>,
    pub top_frame: Option<String>,
    pub stdout_tail: Vec<String>,
    pub stderr_tail: Vec<String>,
    pub thumbnail_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailureBucket {
    pub signature: String,
    pub count: usize,
    pub sample_jars: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SweepSummary {
    pub total: usize,
    pub rendered: usize,
    pub blank: usize,
    pub clean_exit: usize,
    pub load_error: usize,
    pub runtime_fault: usize,
    pub timeout: usize,
    pub panicked: usize,
    pub total_wall_ms: u64,
    pub jobs: usize,
    pub top_failures: Vec<FailureBucket>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SweepRunMetadata {
    pub target: String,
    pub ticks: u32,
    pub fps: u32,
    pub width: u32,
    pub height: u32,
    pub device: String,
    pub step_budget: usize,
    pub timeout_ms: u64,
    pub input_macro: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SweepReport {
    pub schema_version: u32,
    pub metadata: SweepRunMetadata,
    pub summary: SweepSummary,
    pub entries: Vec<SweepEntry>,
}

impl SweepReport {
    pub fn build(
        metadata: SweepRunMetadata,
        mut entries: Vec<SweepEntry>,
        total_wall_ms: u64,
        jobs: usize,
    ) -> Self {
        entries.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
        let summary = summarize(&entries, total_wall_ms, jobs);
        Self {
            schema_version: SWEEP_REPORT_SCHEMA_VERSION,
            metadata,
            summary,
            entries,
        }
    }

    pub fn write_json(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent).map_err(|err| {
                format!(
                    "failed to create report directory '{}': {err}",
                    parent.display()
                )
            })?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|err| format!("failed to serialize sweep report: {err}"))?;
        fs::write(path, json)
            .map_err(|err| format!("failed to write sweep report '{}': {err}", path.display()))
    }

    pub fn read_json(path: &Path) -> Result<Self, String> {
        let raw = fs::read_to_string(path)
            .map_err(|err| format!("failed to read baseline report '{}': {err}", path.display()))?;
        serde_json::from_str(&raw).map_err(|err| {
            format!(
                "failed to parse baseline report '{}': {err}",
                path.display()
            )
        })
    }

    pub fn format_summary(&self) -> String {
        let s = &self.summary;
        let pct = |n: usize| -> f64 {
            if s.total == 0 {
                0.0
            } else {
                (n as f64) * 100.0 / (s.total as f64)
            }
        };
        let mut out = String::new();
        let _ = writeln!(
            out,
            "\n=== Sweep Summary ({} JARs, {} jobs, {:.2}s wall) ===",
            s.total,
            s.jobs,
            (s.total_wall_ms as f64) / 1000.0
        );
        let _ = writeln!(
            out,
            "  Rendered:      {:>4} ({:5.1}%)",
            s.rendered,
            pct(s.rendered)
        );
        let _ = writeln!(
            out,
            "  Blank:         {:>4} ({:5.1}%)",
            s.blank,
            pct(s.blank)
        );
        let _ = writeln!(
            out,
            "  Clean Exit:    {:>4} ({:5.1}%)",
            s.clean_exit,
            pct(s.clean_exit)
        );
        let _ = writeln!(
            out,
            "  Runtime Fault: {:>4} ({:5.1}%)",
            s.runtime_fault,
            pct(s.runtime_fault)
        );
        let _ = writeln!(
            out,
            "  Load Error:    {:>4} ({:5.1}%)",
            s.load_error,
            pct(s.load_error)
        );
        let _ = writeln!(
            out,
            "  Timeout:       {:>4} ({:5.1}%)",
            s.timeout,
            pct(s.timeout)
        );
        if s.panicked > 0 {
            let _ = writeln!(
                out,
                "  Panicked:      {:>4} ({:5.1}%)",
                s.panicked,
                pct(s.panicked)
            );
        }

        if !s.top_failures.is_empty() {
            let _ = writeln!(out, "\nTop Failure Signatures:");
            for (idx, bucket) in s.top_failures.iter().take(10).enumerate() {
                let _ = writeln!(
                    out,
                    "  {:>2}. [x{:>3}] {} (e.g. {})",
                    idx + 1,
                    bucket.count,
                    bucket.signature,
                    bucket.sample_jars.join(", ")
                );
            }
        }
        out
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusChange {
    pub relative_path: String,
    pub before: SweepStatus,
    pub after: SweepStatus,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SweepDiff {
    pub improvements: Vec<StatusChange>,
    pub regressions: Vec<StatusChange>,
    pub lateral_changes: Vec<StatusChange>,
    pub added: Vec<String>,
    pub removed: Vec<String>,
}

impl SweepDiff {
    pub fn compare(baseline: &SweepReport, current: &SweepReport) -> Self {
        let base_map: BTreeMap<&str, SweepStatus> = baseline
            .entries
            .iter()
            .map(|e| (e.relative_path.as_str(), e.status))
            .collect();
        let curr_map: BTreeMap<&str, SweepStatus> = current
            .entries
            .iter()
            .map(|e| (e.relative_path.as_str(), e.status))
            .collect();

        let mut diff = Self::default();
        for (&path, &after) in &curr_map {
            match base_map.get(path) {
                None => diff.added.push(path.to_owned()),
                Some(&before) if before == after => {}
                Some(&before) => {
                    let change = StatusChange {
                        relative_path: path.to_owned(),
                        before,
                        after,
                    };
                    match after.health_rank().cmp(&before.health_rank()) {
                        std::cmp::Ordering::Greater => diff.improvements.push(change),
                        std::cmp::Ordering::Less => diff.regressions.push(change),
                        std::cmp::Ordering::Equal => diff.lateral_changes.push(change),
                    }
                }
            }
        }
        for &path in base_map.keys() {
            if !curr_map.contains_key(path) {
                diff.removed.push(path.to_owned());
            }
        }
        diff
    }

    pub fn format_summary(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "\n=== A/B Diff vs Baseline: +{} improved, -{} regressed, ~{} lateral ({} added, {} removed) ===",
            self.improvements.len(),
            self.regressions.len(),
            self.lateral_changes.len(),
            self.added.len(),
            self.removed.len()
        );
        if !self.regressions.is_empty() {
            let _ = writeln!(out, "  Regressions:");
            for change in &self.regressions {
                let _ = writeln!(
                    out,
                    "    - {}: {} -> {}",
                    change.relative_path,
                    change.before.label(),
                    change.after.label()
                );
            }
        }
        if !self.improvements.is_empty() {
            let _ = writeln!(out, "  Improvements:");
            for change in &self.improvements {
                let _ = writeln!(
                    out,
                    "    + {}: {} -> {}",
                    change.relative_path,
                    change.before.label(),
                    change.after.label()
                );
            }
        }
        out
    }
}

fn summarize(entries: &[SweepEntry], total_wall_ms: u64, jobs: usize) -> SweepSummary {
    let mut summary = SweepSummary {
        total: entries.len(),
        rendered: 0,
        blank: 0,
        clean_exit: 0,
        load_error: 0,
        runtime_fault: 0,
        timeout: 0,
        panicked: 0,
        total_wall_ms,
        jobs,
        top_failures: Vec::new(),
    };

    let mut buckets: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for entry in entries {
        match entry.status {
            SweepStatus::Rendered => summary.rendered += 1,
            SweepStatus::Blank => summary.blank += 1,
            SweepStatus::CleanExit => summary.clean_exit += 1,
            SweepStatus::LoadError => summary.load_error += 1,
            SweepStatus::RuntimeFault => summary.runtime_fault += 1,
            SweepStatus::Timeout => summary.timeout += 1,
            SweepStatus::Panicked => summary.panicked += 1,
        }

        if matches!(
            entry.status,
            SweepStatus::LoadError
                | SweepStatus::RuntimeFault
                | SweepStatus::Timeout
                | SweepStatus::Panicked
        ) {
            let sig = failure_signature(entry);
            buckets
                .entry(sig)
                .or_default()
                .push(entry.relative_path.clone());
        }
    }

    let mut top_failures: Vec<FailureBucket> = buckets
        .into_iter()
        .map(|(signature, mut jars)| {
            let count = jars.len();
            jars.truncate(3);
            FailureBucket {
                signature,
                count,
                sample_jars: jars,
            }
        })
        .collect();
    top_failures.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| a.signature.cmp(&b.signature))
    });
    summary.top_failures = top_failures;
    summary
}

fn failure_signature(entry: &SweepEntry) -> String {
    match (&entry.exception_class, &entry.top_frame) {
        (Some(exc), Some(frame)) => format!("{exc} @ {frame}"),
        (Some(exc), None) => exc.clone(),
        (None, _) => entry
            .error_summary
            .as_deref()
            .and_then(|s| s.lines().next())
            .unwrap_or(entry.status.label())
            .to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stub_entry(path: &str, status: SweepStatus, exc: Option<&str>) -> SweepEntry {
        SweepEntry {
            relative_path: path.to_owned(),
            midlet_name: None,
            midlet_vendor: None,
            status,
            ticks_completed: 60,
            elapsed_ms: 12,
            non_black_pixels: usize::from(status == SweepStatus::Rendered) * 100,
            total_pixels: 240 * 320,
            frame_changes: 1,
            frame_hash: 42,
            visible_commands: Vec::new(),
            error_summary: exc.map(str::to_owned),
            exception_class: exc.map(str::to_owned),
            top_frame: None,
            stdout_tail: Vec::new(),
            stderr_tail: Vec::new(),
            thumbnail_path: None,
        }
    }

    fn stub_meta() -> SweepRunMetadata {
        SweepRunMetadata {
            target: "roms".to_owned(),
            ticks: 60,
            fps: 60,
            width: 240,
            height: 320,
            device: "k800i".to_owned(),
            step_budget: 50_000,
            timeout_ms: 15_000,
            input_macro: None,
        }
    }

    #[test]
    fn groups_failures_by_frequency_and_diffs_regressions_vs_improvements() {
        let base = SweepReport::build(
            stub_meta(),
            vec![
                stub_entry("a.jar", SweepStatus::Rendered, None),
                stub_entry("b.jar", SweepStatus::RuntimeFault, Some("NullPointer")),
                stub_entry("c.jar", SweepStatus::RuntimeFault, Some("NullPointer")),
                stub_entry("old.jar", SweepStatus::Blank, None),
            ],
            500,
            4,
        );
        assert_eq!(base.summary.top_failures[0].signature, "NullPointer");
        assert_eq!(base.summary.top_failures[0].count, 2);

        let curr = SweepReport::build(
            stub_meta(),
            vec![
                stub_entry("a.jar", SweepStatus::Blank, None),
                stub_entry("b.jar", SweepStatus::Rendered, None),
                stub_entry("c.jar", SweepStatus::RuntimeFault, Some("NullPointer")),
                stub_entry("new.jar", SweepStatus::Rendered, None),
            ],
            450,
            4,
        );

        let diff = SweepDiff::compare(&base, &curr);
        assert_eq!(diff.regressions.len(), 1);
        assert_eq!(diff.regressions[0].relative_path, "a.jar");
        assert_eq!(diff.improvements.len(), 1);
        assert_eq!(diff.improvements[0].relative_path, "b.jar");
        assert_eq!(diff.added, vec!["new.jar"]);
        assert_eq!(diff.removed, vec!["old.jar"]);
    }
}
