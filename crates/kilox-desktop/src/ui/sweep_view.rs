// SPDX-License-Identifier: GPL-3.0-only
//! Visual parallel batch sweep dashboard: run commercial/test JAR folders
//! across worker threads, watch live progress, inspect grouped failure
//! signatures, compare against baseline JSON reports, and 1-click debug any JAR.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread;

use kilox::session::MidletLimits;

use crate::config::{
    parse_device_profile, DEFAULT_FPS, DEFAULT_HEIGHT, DEFAULT_STEP_BUDGET, DEFAULT_WIDTH,
};
use crate::sweep::macro_script::InputMacro;
use crate::sweep::report::{SweepDiff, SweepEntry, SweepReport, SweepStatus};
use crate::sweep::{run_sweep, SweepConfig, DEFAULT_SWEEP_TICKS, DEFAULT_SWEEP_TIMEOUT_MS};

pub(super) struct DebugLaunchRequest {
    pub jar_path: PathBuf,
    pub device: String,
    pub width: u32,
    pub height: u32,
}

enum SweepMessage {
    Progress {
        entry: SweepEntry,
        done: usize,
        total: usize,
    },
    Finished(Result<SweepReport, String>),
}

pub(super) struct SweepViewState {
    target_dir: String,
    recursive: bool,
    filter: String,
    jobs: usize,
    ticks: u32,
    width: u32,
    height: u32,
    device: String,
    input_macro: String,
    timeout_ms: u64,
    status_filter: Option<SweepStatus>,
    search: String,
    running: bool,
    done_count: usize,
    total_count: usize,
    rx: Option<Receiver<SweepMessage>>,
    live_entries: Vec<SweepEntry>,
    counts: std::collections::BTreeMap<SweepStatus, usize>,
    filtered: Vec<usize>,
    last_filter: (Option<SweepStatus>, String),
    indexed: usize,
    launch_profile: Option<(PathBuf, String, u32, u32)>,
    report: Option<SweepReport>,
    baseline: Option<(String, SweepReport)>,
    diff: Option<SweepDiff>,
    last_error: Option<String>,
    toast: Option<String>,
}

impl Default for SweepViewState {
    fn default() -> Self {
        let default_jobs = thread::available_parallelism()
            .map(usize::from)
            .unwrap_or(4)
            .clamp(1, 32);
        Self {
            target_dir: String::new(),
            recursive: true,
            filter: String::new(),
            jobs: default_jobs,
            ticks: DEFAULT_SWEEP_TICKS,
            width: DEFAULT_WIDTH,
            height: DEFAULT_HEIGHT,
            device: "k800i".to_owned(),
            input_macro: String::new(),
            timeout_ms: DEFAULT_SWEEP_TIMEOUT_MS,
            status_filter: None,
            search: String::new(),
            running: false,
            done_count: 0,
            total_count: 0,
            rx: None,
            live_entries: Vec::new(),
            counts: Default::default(),
            filtered: Vec::new(),
            last_filter: Default::default(),
            indexed: 0,
            launch_profile: None,
            report: None,
            baseline: None,
            diff: None,
            last_error: None,
            toast: None,
        }
    }
}

impl SweepViewState {
    pub(super) fn is_running(&self) -> bool {
        self.running
    }

    pub(super) fn poll(&mut self) {
        let Some(rx) = &self.rx else {
            return;
        };
        let mut finished = false;
        for _ in 0..256 {
            let msg = match rx.try_recv() {
                Ok(msg) => msg,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.last_error = Some("Sweep interrupted".into());
                    finished = true;
                    break;
                }
            };
            match msg {
                SweepMessage::Progress { entry, done, total } => {
                    self.done_count = done;
                    self.total_count = total;
                    *self.counts.entry(entry.status).or_default() += 1;
                    self.live_entries.push(entry);
                }
                SweepMessage::Finished(result) => {
                    finished = true;
                    match result {
                        Ok(report) => {
                            self.live_entries = Vec::new();
                            self.counts.clear();
                            for entry in &report.entries {
                                *self.counts.entry(entry.status).or_default() += 1;
                            }
                            self.filtered.clear();
                            self.indexed = 0;
                            self.diff = self
                                .baseline
                                .as_ref()
                                .map(|(_, base)| SweepDiff::compare(base, &report));
                            self.report = Some(report);
                            self.last_error = None;
                        }
                        Err(err) => {
                            self.last_error = Some(err);
                        }
                    }
                    break;
                }
            }
        }
        if finished {
            self.running = false;
            self.rx = None;
        }
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui) -> Option<DebugLaunchRequest> {
        self.show_setup(ui);
        if let Some(err) = &self.last_error {
            ui.colored_label(egui::Color32::from_rgb(255, 130, 130), err);
        } else if let Some(toast) = &self.toast {
            ui.colored_label(egui::Color32::from_rgb(150, 215, 255), toast);
        }

        // Progress bar
        if self.running {
            let frac = if self.total_count == 0 {
                0.0
            } else {
                (self.done_count as f32) / (self.total_count as f32)
            };
            ui.add_space(4.0);
            ui.add(
                egui::ProgressBar::new(frac)
                    .text(format!(
                        "Running... {} / {} JARs ({} workers)",
                        self.done_count, self.total_count, self.jobs
                    ))
                    .animate(false),
            );
        }

        if self.counts.is_empty() && !self.running {
            ui.add_space(30.);
            ui.vertical_centered(|ui| {
                ui.strong(if self.report.is_some() {
                    "No matching JARs"
                } else {
                    "Test a collection"
                });
                ui.colored_label(
                    super::theme::MUTED,
                    "Select a folder or JAR to check startup, rendering and errors.",
                );
            });
            return None;
        }
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(
                &mut self.status_filter,
                None,
                format!("All ({})", self.counts.values().sum::<usize>()),
            );
            for (&status, count) in &self.counts {
                ui.selectable_value(
                    &mut self.status_filter,
                    Some(status),
                    format!("{} ({count})", status.label()),
                );
            }
            ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text("Search results")
                    .desired_width(165.),
            );
        });
        // Optional A/B Diff summary banner
        if let Some(diff) = &self.diff {
            ui.add_space(4.0);
            egui::Frame::group(ui.style())
                .fill(egui::Color32::from_rgb(24, 34, 44))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.strong("A/B Diff:");
                        ui.weak(format!(
                            "{} comparable, {} different inputs, {} unverified",
                            diff.comparison.equivalent,
                            diff.comparison.different.len(),
                            diff.comparison.insufficient.len()
                        ));
                        ui.colored_label(
                            egui::Color32::from_rgb(120, 235, 145),
                            format!("+{} improved", diff.improvements.len()),
                        );
                        ui.colored_label(
                            egui::Color32::from_rgb(255, 130, 130),
                            format!("-{} regressed", diff.regressions.len()),
                        );
                        if !diff.visual_changes.is_empty() {
                            ui.colored_label(
                                egui::Color32::from_rgb(250, 210, 110),
                                format!("{} visual changed", diff.visual_changes.len()),
                            );
                        }
                        ui.weak(format!(
                            "({} added, {} removed)",
                            diff.added.len(),
                            diff.removed.len()
                        ));
                    });
                });
        }

        // Top failure buckets
        if let Some(report) = &self.report {
            if !report.summary.top_failures.is_empty() {
                egui::CollapsingHeader::new(format!(
                    "Top Failure Signatures ({})",
                    report.summary.top_failures.len()
                ))
                .default_open(false)
                .show(ui, |ui| {
                    for bucket in report.summary.top_failures.iter().take(8) {
                        ui.horizontal_wrapped(|ui| {
                            ui.colored_label(
                                egui::Color32::from_rgb(255, 175, 120),
                                format!("[x{}]", bucket.count),
                            );
                            ui.monospace(&bucket.signature);
                            ui.weak(format!("({})", bucket.sample_jars.join(", ")));
                        });
                    }
                });
            }
        }

        ui.separator();

        self.show_results(ui)
    }

    fn show_results(&mut self, ui: &mut egui::Ui) -> Option<DebugLaunchRequest> {
        let mut launch_debug = None;
        let entries = self
            .report
            .as_ref()
            .map_or(self.live_entries.as_slice(), |r| r.entries.as_slice());
        if self.last_filter.0 != self.status_filter || self.last_filter.1 != self.search {
            self.last_filter = (self.status_filter, self.search.clone());
            self.indexed = 0;
            self.filtered.clear();
        }
        if self.indexed < entries.len() {
            let needle = self.search.trim().to_ascii_lowercase();
            for (i, e) in entries.iter().enumerate().skip(self.indexed) {
                if self.status_filter.is_none_or(|s| s == e.status)
                    && (needle.is_empty()
                        || e.relative_path.to_ascii_lowercase().contains(&needle)
                        || e.error_summary
                            .as_deref()
                            .is_some_and(|s| s.to_ascii_lowercase().contains(&needle)))
                {
                    self.filtered.push(i);
                }
            }
            self.indexed = entries.len();
        }
        let (root, device, width, height) = self.launch_profile.as_ref()?;
        egui::ScrollArea::vertical()
            .id_salt("sweep_results")
            .show_rows(ui, 54., self.filtered.len(), |ui, rows| {
                for &i in &self.filtered[rows] {
                    let entry = &entries[i];
                    ui.allocate_ui(egui::vec2(ui.available_width(), 54.), |ui| {
                        ui.horizontal(|ui| {
                            ui.colored_label(status_color(entry.status), entry.status.label());
                            if ui.small_button("Debug").clicked() {
                                let jar_path = if root.is_file() {
                                    root.clone()
                                } else {
                                    root.join(&entry.relative_path)
                                };
                                launch_debug = Some(DebugLaunchRequest {
                                    jar_path,
                                    device: device.clone(),
                                    width: *width,
                                    height: *height,
                                });
                            }
                            ui.add(egui::Label::new(&entry.relative_path).truncate())
                                .on_hover_text(&entry.relative_path);
                        });
                        let summary = entry
                            .error_summary
                            .as_deref()
                            .or(entry.midlet_name.as_deref())
                            .unwrap_or_default();
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(format!(
                                    "{} ms   ·   {} ticks   ·   {}/{} px     {}",
                                    entry.elapsed_ms,
                                    entry.ticks_completed,
                                    entry.non_black_pixels,
                                    entry.total_pixels,
                                    summary.lines().next().unwrap_or_default()
                                ))
                                .small()
                                .color(super::theme::MUTED),
                            )
                            .truncate(),
                        )
                        .on_hover_text(summary);
                    });
                }
            });
        launch_debug
    }

    fn show_setup(&mut self, ui: &mut egui::Ui) {
        ui.heading("Batch Sweep");
        egui::Frame::group(ui.style())
            .fill(super::theme::PANEL)
            .inner_margin(12.)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Target:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.target_dir)
                            .hint_text("Path to ROM folder or JAR...")
                            .desired_width(300.0),
                    );
                    if ui.button("Browse Folder...").clicked() {
                        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                            self.target_dir = dir.to_string_lossy().into_owned();
                        }
                    }
                    ui.checkbox(&mut self.recursive, "Recursive");
                });
                egui::CollapsingHeader::new("Run options").show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Filter");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.filter)
                                .hint_text("substring")
                                .desired_width(110.0),
                        );
                    });

                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Jobs:");
                        ui.add(egui::DragValue::new(&mut self.jobs).range(1..=64));
                        ui.label("Ticks:");
                        ui.add(egui::DragValue::new(&mut self.ticks).range(1..=10_000));
                        ui.label("Screen:");
                        ui.add(egui::DragValue::new(&mut self.width).range(64..=1024));
                        ui.label("x");
                        ui.add(egui::DragValue::new(&mut self.height).range(64..=1024));
                        ui.label("Device:");
                        egui::ComboBox::from_id_salt("sweep_device")
                            .width(96.0)
                            .selected_text(&self.device)
                            .show_ui(ui, |ui| {
                                for id in
                                    ["k800i", "generic", "nokia-s40", "nokia-touch", "siemens"]
                                {
                                    ui.selectable_value(&mut self.device, id.to_owned(), id);
                                }
                            });
                        ui.label("Macro:");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.input_macro)
                                .hint_text("e.g. 30:fire,60:down")
                                .desired_width(150.0),
                        );
                    });
                });
                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            !self.running && !self.target_dir.trim().is_empty(),
                            super::theme::primary("Run sweep"),
                        )
                        .clicked()
                    {
                        self.start_sweep();
                        ui.ctx().request_repaint();
                    }
                    if let Some(report) = &self.report {
                        if ui.button("Export JSON...").clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .set_file_name("sweep-report.json")
                                .add_filter("JSON Report", &["json"])
                                .save_file()
                            {
                                match report.write_json(&path) {
                                    Ok(()) => {
                                        self.toast =
                                            Some(format!("Exported report to {}", path.display()));
                                    }
                                    Err(err) => self.last_error = Some(err),
                                }
                            }
                        }
                    }
                    if ui.button("Load Baseline JSON...").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("JSON Report", &["json"])
                            .pick_file()
                        {
                            match SweepReport::read_json(&path) {
                                Ok(base) => {
                                    let name = path
                                        .file_name()
                                        .map(|s| s.to_string_lossy().into_owned())
                                        .unwrap_or_else(|| "baseline.json".to_owned());
                                    if let Some(curr) = &self.report {
                                        self.diff = Some(SweepDiff::compare(&base, curr));
                                    }
                                    self.baseline = Some((name, base));
                                    self.last_error = None;
                                }
                                Err(err) => self.last_error = Some(err),
                            }
                        }
                    }
                    if let Some((name, _)) = &self.baseline {
                        ui.weak(format!("Baseline: {name}"));
                    }
                });
            });
    }

    fn start_sweep(&mut self) {
        let input_macro = if self.input_macro.trim().is_empty() {
            InputMacro::default()
        } else {
            match InputMacro::parse(self.input_macro.trim()) {
                Ok(m) => m,
                Err(err) => {
                    self.last_error = Some(err);
                    return;
                }
            }
        };
        let device_profile = match parse_device_profile(&self.device) {
            Ok(p) => p,
            Err(err) => {
                self.last_error = Some(err);
                return;
            }
        };

        let config = SweepConfig {
            clock_ms: self
                .baseline
                .as_ref()
                .and_then(|(_, r)| r.metadata.conditions.as_ref())
                .map_or_else(crate::session::host_clock_ms, |c| c.clock_ms),
            target: PathBuf::from(self.target_dir.trim()),
            recursive: self.recursive,
            filter: (!self.filter.trim().is_empty()).then(|| self.filter.trim().to_owned()),
            jobs: self.jobs.clamp(1, 64),
            ticks: self.ticks.clamp(1, 100_000),
            fps: DEFAULT_FPS,
            width: self.width.clamp(64, 1024),
            height: self.height.clamp(64, 1024),
            step_budget: DEFAULT_STEP_BUDGET,
            timeout_ms: self.timeout_ms,
            device_profile,
            limits: MidletLimits::frontend_defaults(),
            input_macro_spec: (!self.input_macro.trim().is_empty())
                .then(|| self.input_macro.trim().to_owned()),
            input_macro,
            report_path: None,
            diff_path: None,
            diff_images_dir: None,
            thumbs_dir: None,
        };

        self.launch_profile = Some((
            config.target.clone(),
            self.device.clone(),
            config.width,
            config.height,
        ));
        self.counts.clear();
        self.filtered.clear();
        self.indexed = 0;
        self.status_filter = None;
        self.search.clear();
        let (tx, rx) = mpsc::sync_channel(512);
        self.rx = Some(rx);
        self.running = true;
        self.done_count = 0;
        self.total_count = 0;
        self.live_entries.clear();
        self.report = None;
        self.diff = None;
        self.last_error = None;
        self.toast = None;

        let worker = thread::Builder::new()
            .name("kilox-sweep".into())
            .spawn(move || {
                let tx_progress = tx.clone();
                let result = run_sweep(&config, move |entry, done, total| {
                    let _ = tx_progress.send(SweepMessage::Progress {
                        entry: entry.clone(),
                        done,
                        total,
                    });
                });
                let _ = tx.send(SweepMessage::Finished(result));
            });
        if let Err(err) = worker {
            self.last_error = Some(format!("Could not start sweep: {err}"));
            self.running = false;
            self.rx = None;
        }
    }
}

fn status_color(status: SweepStatus) -> egui::Color32 {
    match status {
        SweepStatus::Rendered => egui::Color32::from_rgb(120, 235, 145),
        SweepStatus::CleanExit => egui::Color32::from_rgb(140, 210, 255),
        SweepStatus::Blank => egui::Color32::from_rgb(240, 220, 120),
        SweepStatus::Timeout => egui::Color32::from_rgb(255, 175, 100),
        SweepStatus::LoadError | SweepStatus::RuntimeFault | SweepStatus::Panicked => {
            egui::Color32::from_rgb(255, 120, 120)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completed_sweep_keeps_results_and_original_debug_profile() {
        let mut view = SweepViewState {
            target_dir: PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../tests/fixtures/wall-clock-midlet.jar")
                .display()
                .to_string(),
            ticks: 2,
            jobs: 1,
            ..Default::default()
        };
        view.start_sweep();
        view.width = 128;
        let limit = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while view.is_running() {
            assert!(std::time::Instant::now() < limit);
            thread::sleep(std::time::Duration::from_millis(5));
            view.poll();
        }
        assert_eq!(view.last_error, None);
        let report = view.report.as_ref().unwrap();
        assert_eq!(report.entries.len(), 1);
        assert_eq!(view.counts.get(&report.entries[0].status), Some(&1));
        assert_eq!(view.launch_profile.as_ref().unwrap().2, DEFAULT_WIDTH);
        let ctx = egui::Context::default();
        for (query, count) in [("missing path", 0), ("WALL-CLOCK", 1), ("", 1)] {
            view.search = query.into();
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                view.show(ui);
            });
            assert_eq!(view.filtered.len(), count);
        }
    }
}
