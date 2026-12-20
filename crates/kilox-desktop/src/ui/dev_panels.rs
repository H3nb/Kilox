// SPDX-License-Identifier: GPL-3.0-only
//! Integrated developer workbench panels: live filterable console log and
//! structured VM/Thread/RMS inspector.

use std::time::{Duration, Instant};

use kilox::execution::{TraceMask, DEFAULT_TRACE_CAPACITY};

use crate::diagnostics::{ConsoleChannel, TelemetrySnapshot};
use crate::session::DesktopSession;
use crate::watch::WatchManager;

use super::watch_panel::WatchAndHeapPanelState;

const TELEMETRY_REFRESH_INTERVAL: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InspectorTab {
    Telemetry,
    Threads,
    Rms,
    Watch,
    Heap,
}

pub(super) struct DevPanelsState {
    show_console_panel: bool,
    show_inspector_panel: bool,
    inspector_tab: InspectorTab,
    console_search: String,
    auto_scroll: bool,
    show_stdout: bool,
    show_stderr: bool,
    show_vm: bool,
    show_audio: bool,
    show_rms: bool,
    show_host: bool,
    watch_epoch: u64,
    cached_telemetry: Option<(Instant, TelemetrySnapshot)>,
    watch_and_heap: WatchAndHeapPanelState,
}

impl Default for DevPanelsState {
    fn default() -> Self {
        Self {
            show_console_panel: true,
            show_inspector_panel: true,
            inspector_tab: InspectorTab::Telemetry,
            console_search: String::new(),
            auto_scroll: true,
            show_stdout: true,
            show_stderr: true,
            show_vm: true,
            show_audio: true,
            show_rms: true,
            show_host: true,
            watch_epoch: 0,
            cached_telemetry: None,
            watch_and_heap: WatchAndHeapPanelState::default(),
        }
    }
}

impl DevPanelsState {
    pub(super) fn reset_for_new_session(&mut self) {
        self.cached_telemetry = None;
        self.watch_and_heap.reset_for_new_session();
    }
    pub(super) fn show_docks(
        &mut self,
        ui: &mut egui::Ui,
        player: &mut super::player_view::ActivePlayer,
        host_fps: f32,
    ) {
        if self.watch_epoch != player.session.engine.watch_epoch() {
            self.reset_for_new_session();
            self.watch_epoch = player.session.engine.watch_epoch();
        }
        let compact = ui.available_width() < 900.;
        if compact && self.show_inspector_panel {
            self.show_console_panel = false;
        }
        egui::Panel::bottom("developer_tools").show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .toggle_value(&mut self.show_console_panel, "Console")
                    .clicked()
                    && compact
                    && self.show_console_panel
                {
                    self.show_inspector_panel = false;
                }
                if ui
                    .toggle_value(&mut self.show_inspector_panel, "Inspector")
                    .clicked()
                    && compact
                    && self.show_inspector_panel
                {
                    self.show_console_panel = false;
                }
                ui.colored_label(
                    super::theme::MUTED,
                    format!(
                        "{:.0} host FPS   ·   {:.1} ms VM",
                        host_fps, player.last_frame_vm_ms
                    ),
                );
            });
        });
        if self.show_console_panel {
            egui::Panel::bottom("dev_console_panel")
                .resizable(true)
                .default_size(190.0)
                .min_size(110.0)
                .max_size((ui.available_height() - 235.).max(110.))
                .show(ui, |ui| {
                    self.show_console(ui, &mut player.session);
                });
        }
        if self.show_inspector_panel {
            let panel = if compact {
                egui::Panel::bottom("compact_inspector")
                    .default_size(155.)
                    .min_size(110.)
                    .max_size((ui.available_height() - 235.).max(110.))
            } else {
                egui::Panel::right("dev_inspector_panel")
                    .default_size(340.)
                    .min_size(250.)
                    .max_size(ui.available_width() - 555.)
            };
            panel.resizable(true).show(ui, |ui| {
                self.show_inspector(
                    ui,
                    &mut player.session,
                    &mut player.watch_manager,
                    &player.digest_hex,
                    host_fps,
                    player.last_frame_steps,
                    player.last_frame_vm_ms,
                    player.paused,
                );
            });
        }
    }

    fn show_console(&mut self, ui: &mut egui::Ui, session: &mut DesktopSession) {
        let mut trace_mask = session.trace_mask();
        let mut trace_exc = trace_mask.contains(TraceMask::EXCEPTIONS);
        let mut trace_probes = trace_mask.contains(TraceMask::PROBES);
        let mut trace_api = trace_mask.contains(TraceMask::API);
        let mut trace_changed = false;

        ui.horizontal_wrapped(|ui| {
            ui.strong("Console");
            ui.separator();
            ui.toggle_value(&mut self.show_stdout, "OUT");
            ui.toggle_value(&mut self.show_stderr, "ERR");
            ui.toggle_value(&mut self.show_vm, "VM");
            ui.toggle_value(&mut self.show_audio, "AUD");
            ui.toggle_value(&mut self.show_rms, "RMS");
            ui.toggle_value(&mut self.show_host, "HOST");
            ui.separator();
            ui.weak("Trace:");
            if ui
                .toggle_value(&mut trace_exc, "Exc")
                .on_hover_text("Trace caught & uncaught VM exceptions")
                .changed()
            {
                trace_changed = true;
            }
            if ui
                .toggle_value(&mut trace_probes, "Probes")
                .on_hover_text("Trace System.getProperty, MIDlet.getAppProperty, and Class.forName")
                .changed()
            {
                trace_changed = true;
            }
            if ui
                .toggle_value(&mut trace_api, "API")
                .on_hover_text("Trace Display.setCurrent, MMAPI, RMS, Connector, and 3D warnings")
                .changed()
            {
                trace_changed = true;
            }
            ui.separator();
            ui.add(
                egui::TextEdit::singleline(&mut self.console_search)
                    .hint_text("Filter log...")
                    .desired_width(150.0),
            );
            ui.checkbox(&mut self.auto_scroll, "Auto-scroll");
            if ui.small_button("Copy").clicked() {
                let mut text = String::new();
                for entry in session.diagnostics().entries() {
                    if self.matches_entry(entry.channel, &entry.message) {
                        text.push_str(&format!(
                            "[{:>7} ms][{}] {}\n",
                            entry.timestamp_ms, entry.channel, entry.message
                        ));
                    }
                }
                ui.ctx().copy_text(text);
            }
            if ui.small_button("Clear").clicked() {
                session.diagnostics_mut().clear();
            }
            ui.weak(format!("{} lines", session.diagnostics().entries().len()));
        });
        if trace_changed {
            trace_mask = TraceMask::EMPTY;
            if trace_exc {
                trace_mask = trace_mask.union(TraceMask::EXCEPTIONS);
            }
            if trace_probes {
                trace_mask = trace_mask.union(TraceMask::PROBES);
            }
            if trace_api {
                trace_mask = trace_mask.union(TraceMask::API);
            }
            session.set_trace_mask(trace_mask, DEFAULT_TRACE_CAPACITY);
        }
        ui.separator();

        egui::ScrollArea::vertical()
            .id_salt("dev_console_scroll")
            .stick_to_bottom(self.auto_scroll)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for entry in session.diagnostics().entries() {
                    if !self.matches_entry(entry.channel, &entry.message) {
                        continue;
                    }
                    let color = channel_color(entry.channel);
                    ui.horizontal(|ui| {
                        ui.monospace(
                            egui::RichText::new(format!("[{:>6}ms]", entry.timestamp_ms)).weak(),
                        );
                        ui.monospace(
                            egui::RichText::new(format!("[{:>4}]", entry.channel.tag()))
                                .color(color)
                                .strong(),
                        );
                        ui.monospace(egui::RichText::new(&entry.message).color(color));
                    });
                }
            });
    }

    #[allow(clippy::too_many_arguments)]
    fn show_inspector(
        &mut self,
        ui: &mut egui::Ui,
        session: &mut DesktopSession,
        watches: &mut WatchManager,
        digest_hex: &str,
        host_fps: f32,
        last_frame_steps: u64,
        last_frame_vm_ms: f32,
        paused: bool,
    ) {
        let now = Instant::now();
        let needs_refresh = paused
            || self.cached_telemetry.as_ref().is_none_or(|(at, _)| {
                now.saturating_duration_since(*at) >= TELEMETRY_REFRESH_INTERVAL
            });
        if needs_refresh {
            self.cached_telemetry = Some((now, session.telemetry()));
        }
        let Some((_, telemetry)) = &self.cached_telemetry else {
            return;
        };
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.inspector_tab, InspectorTab::Telemetry, "Stats");
            ui.selectable_value(
                &mut self.inspector_tab,
                InspectorTab::Threads,
                format!("Threads ({})", telemetry.threads.len()),
            );
            ui.selectable_value(
                &mut self.inspector_tab,
                InspectorTab::Rms,
                format!("RMS ({})", telemetry.rms_stores.len()),
            );
            ui.selectable_value(
                &mut self.inspector_tab,
                InspectorTab::Watch,
                format!("Watch ({})", watches.entries.len()),
            );
            ui.selectable_value(&mut self.inspector_tab, InspectorTab::Heap, "Heap");
        });
        ui.separator();

        egui::ScrollArea::vertical()
            .id_salt("dev_inspector_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| match self.inspector_tab {
                InspectorTab::Telemetry => {
                    show_telemetry_tab(ui, telemetry, host_fps, last_frame_steps, last_frame_vm_ms)
                }
                InspectorTab::Threads => show_threads_tab(ui, telemetry),
                InspectorTab::Rms => show_rms_tab(ui, telemetry),
                InspectorTab::Watch => {
                    if let Some(oid) = self.watch_and_heap.show_watch_tab(
                        ui,
                        &mut session.engine,
                        watches,
                        digest_hex,
                    ) {
                        self.watch_and_heap.focus_object(oid);
                        self.inspector_tab = InspectorTab::Heap;
                    }
                }
                InspectorTab::Heap => {
                    self.watch_and_heap
                        .show_heap_tab(ui, session.runtime(), watches);
                }
            });
    }

    fn matches_entry(&self, channel: ConsoleChannel, message: &str) -> bool {
        let enabled = match channel {
            ConsoleChannel::Stdout => self.show_stdout,
            ConsoleChannel::Stderr => self.show_stderr,
            ConsoleChannel::Vm => self.show_vm,
            ConsoleChannel::Audio => self.show_audio,
            ConsoleChannel::Rms => self.show_rms,
            ConsoleChannel::Host => self.show_host,
        };
        if !enabled {
            return false;
        }
        let needle = self.console_search.trim();
        needle.is_empty()
            || message
                .to_ascii_lowercase()
                .contains(&needle.to_ascii_lowercase())
    }
}

fn show_telemetry_tab(
    ui: &mut egui::Ui,
    t: &TelemetrySnapshot,
    host_fps: f32,
    last_frame_steps: u64,
    last_frame_vm_ms: f32,
) {
    egui::Grid::new("telemetry_grid")
        .num_columns(2)
        .spacing([12.0, 4.0])
        .striped(true)
        .show(ui, |ui| {
            kv_row(ui, "Host FPS", format!("{host_fps:.1}"));
            kv_row(
                ui,
                "VM Throughput",
                format!("{last_frame_steps} steps/f ({last_frame_vm_ms:.1} ms)"),
            );
            kv_row(ui, "Virtual Time", format!("{} ms", t.virtual_time_ms));
            kv_row(ui, "MIDlet State", t.state.clone());
            kv_row(
                ui,
                "Displayable",
                t.display_class
                    .clone()
                    .unwrap_or_else(|| "<none>".to_owned()),
            );
            kv_row(ui, "Painting", t.is_painting.to_string());
            if let Some(owner) = t.display_monitor_owner {
                kv_row(ui, "Display Lock", format!("Thread #{owner}"));
            }
            kv_row(ui, "Heap Objects", t.object_count.to_string());
            kv_row(ui, "Executed Steps", t.executed_steps.to_string());
            kv_row(
                ui,
                "GC Collections",
                format!(
                    "{} (reclaimed {})",
                    t.gc_collections, t.gc_reclaimed_objects
                ),
            );
            kv_row(ui, "Total Threads", t.thread_count.to_string());
            kv_row(
                ui,
                "Commands",
                if t.visible_commands.is_empty() {
                    "<none>".to_owned()
                } else {
                    t.visible_commands.join(" / ")
                },
            );
        });
}

fn show_threads_tab(ui: &mut egui::Ui, t: &TelemetrySnapshot) {
    if t.threads.is_empty() {
        ui.weak("No active guest threads.");
        return;
    }
    for thread in &t.threads {
        let header = format!(
            "Thread #{} {}{}",
            thread.id,
            thread.state,
            if thread.is_selected { " [ACTIVE]" } else { "" }
        );
        egui::CollapsingHeader::new(header)
            .default_open(thread.is_selected || thread.uncaught_exception.is_some())
            .show(ui, |ui| {
                if let Some(exc) = &thread.uncaught_exception {
                    ui.colored_label(
                        egui::Color32::from_rgb(255, 130, 130),
                        format!("Uncaught: {exc}"),
                    );
                }
                if thread.stack_frames.is_empty() {
                    ui.weak("  <no frames>");
                } else {
                    for frame in &thread.stack_frames {
                        ui.monospace(egui::RichText::new(frame).small());
                    }
                }
            });
    }
}

fn show_rms_tab(ui: &mut egui::Ui, t: &TelemetrySnapshot) {
    ui.horizontal(|ui| {
        ui.label(format!("Available quota: {} bytes", t.rms_available_bytes));
    });
    ui.add_space(4.0);
    if t.rms_stores.is_empty() {
        ui.weak("No RecordStores created by this MIDlet yet.");
        return;
    }
    for store in &t.rms_stores {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.strong(&store.name);
            ui.small(format!(
                "{} records | {} bytes | v{}",
                store.record_count, store.size_bytes, store.version
            ));
        });
    }
}

fn kv_row(ui: &mut egui::Ui, label: &str, value: String) {
    ui.weak(label);
    ui.monospace(value);
    ui.end_row();
}

fn channel_color(channel: ConsoleChannel) -> egui::Color32 {
    match channel {
        ConsoleChannel::Stdout => egui::Color32::from_rgb(215, 225, 235),
        ConsoleChannel::Stderr => egui::Color32::from_rgb(255, 130, 130),
        ConsoleChannel::Vm => egui::Color32::from_rgb(255, 210, 120),
        ConsoleChannel::Audio => egui::Color32::from_rgb(160, 215, 255),
        ConsoleChannel::Rms => egui::Color32::from_rgb(160, 240, 180),
        ConsoleChannel::Host => egui::Color32::from_rgb(185, 175, 255),
    }
}
