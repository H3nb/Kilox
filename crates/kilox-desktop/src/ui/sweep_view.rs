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
        while let Ok(msg) = rx.try_recv() {
            match msg {
                SweepMessage::Progress { entry, done, total } => {
                    self.done_count = done;
                    self.total_count = total;
                    self.live_entries.push(entry);
                }
                SweepMessage::Finished(result) => {
                    finished = true;
                    match result {
                        Ok(report) => {
                            self.live_entries = report.entries.clone();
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
                }
            }
        }
        if finished {
            self.running = false;
            self.rx = None;
        }
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui) -> Option<DebugLaunchRequest> {
        let mut launch_debug = None;

        // Configuration bar
        egui::Frame::group(ui.style())
            .fill(egui::Color32::from_rgb(24, 27, 34))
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
                    ui.label("Filter:");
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
                            for id in ["k800i", "generic", "nokia-s40", "nokia-touch", "siemens"] {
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

                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            !self.running && !self.target_dir.trim().is_empty(),
                            egui::Button::new("Run Parallel Sweep"),
                        )
                        .clicked()
                    {
                        self.start_sweep();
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
                    .animate(true),
            );
        }

        // Summary counters + status filter pills
        let rendered = count_status(&self.live_entries, SweepStatus::Rendered);
        let blank = count_status(&self.live_entries, SweepStatus::Blank);
        let fault = count_status(&self.live_entries, SweepStatus::RuntimeFault);
        let load_err = count_status(&self.live_entries, SweepStatus::LoadError);
        let timeout = count_status(&self.live_entries, SweepStatus::Timeout);
        let exited = count_status(&self.live_entries, SweepStatus::CleanExit);

        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(
                &mut self.status_filter,
                None,
                format!("All ({})", self.live_entries.len()),
            );
            ui.selectable_value(
                &mut self.status_filter,
                Some(SweepStatus::Rendered),
                format!("Rendered ({rendered})"),
            );
            ui.selectable_value(
                &mut self.status_filter,
                Some(SweepStatus::Blank),
                format!("Blank ({blank})"),
            );
            ui.selectable_value(
                &mut self.status_filter,
                Some(SweepStatus::RuntimeFault),
                format!("Fault ({fault})"),
            );
            ui.selectable_value(
                &mut self.status_filter,
                Some(SweepStatus::LoadError),
                format!("LoadErr ({load_err})"),
            );
            ui.selectable_value(
                &mut self.status_filter,
                Some(SweepStatus::Timeout),
                format!("Timeout ({timeout})"),
            );
            ui.selectable_value(
                &mut self.status_filter,
                Some(SweepStatus::CleanExit),
                format!("Exited ({exited})"),
            );
            ui.separator();
            ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text("Search results...")
                    .desired_width(160.0),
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

        // Scrollable results table
        let needle = self.search.trim().to_ascii_lowercase();
        let target_root = PathBuf::from(self.target_dir.trim());
        egui::ScrollArea::vertical()
            .id_salt("sweep_results_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for entry in &self.live_entries {
                    if let Some(filter_status) = self.status_filter {
                        if entry.status != filter_status {
                            continue;
                        }
                    }
                    if !needle.is_empty()
                        && !entry.relative_path.to_ascii_lowercase().contains(&needle)
                        && !entry
                            .error_summary
                            .as_deref()
                            .unwrap_or("")
                            .to_ascii_lowercase()
                            .contains(&needle)
                    {
                        continue;
                    }

                    egui::Frame::group(ui.style())
                        .fill(egui::Color32::from_rgb(24, 27, 34))
                        .inner_margin(egui::Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.colored_label(
                                    status_color(entry.status),
                                    egui::RichText::new(format!("{:<8}", entry.status.label()))
                                        .monospace()
                                        .strong(),
                                );
                                ui.strong(&entry.relative_path);
                                if let Some(name) = &entry.midlet_name {
                                    ui.weak(format!("({name})"));
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.small_button("Debug").clicked() {
                                            let jar_path = if target_root.is_file() {
                                                target_root.clone()
                                            } else {
                                                target_root.join(&entry.relative_path)
                                            };
                                            launch_debug = Some(DebugLaunchRequest {
                                                jar_path,
                                                device: self.device.clone(),
                                                width: self.width,
                                                height: self.height,
                                            });
                                        }
                                        ui.weak(format!(
                                            "{}ms | {} ticks | {}/{} px",
                                            entry.elapsed_ms,
                                            entry.ticks_completed,
                                            entry.non_black_pixels,
                                            entry.total_pixels
                                        ));
                                    },
                                );
                            });
                            if let Some(err) = &entry.error_summary {
                                let first_line = err.lines().next().unwrap_or(err);
                                ui.monospace(
                                    egui::RichText::new(first_line)
                                        .small()
                                        .color(egui::Color32::from_rgb(255, 165, 165)),
                                );
                            }
                        });
                }
            });

        launch_debug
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

        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.running = true;
        self.done_count = 0;
        self.total_count = 0;
        self.live_entries.clear();
        self.report = None;
        self.diff = None;
        self.last_error = None;
        self.toast = None;

        thread::spawn(move || {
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
    }
}

fn count_status(entries: &[SweepEntry], status: SweepStatus) -> usize {
    entries.iter().filter(|e| e.status == status).count()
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
