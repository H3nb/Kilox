// SPDX-License-Identifier: GPL-3.0-only
//! Single-command AI & developer triage tool (`kilox-desktop diagnose <jar>`).
//!
//! Produces a structured JSON triage bundle containing clean-room static API
//! detection, boot/tick progression, multi-tick PNG contact sheets, full fault
//! stack traces, and automatic hang/deadlock/busy-loop classification.

mod analysis;
mod cli;
mod contact_sheet;
mod perf_summary;
mod runner;
mod trace_summary;

pub use analysis::DiagnosisReport;
pub use cli::{diagnose_usage, parse_diagnose_config, DiagnoseConfig};
pub use runner::{run_diagnose, run_diagnose_cli};
pub use trace_summary::TraceSummary;

#[cfg(test)]
mod tests;
