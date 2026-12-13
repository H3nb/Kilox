// SPDX-License-Identifier: GPL-3.0-only

use std::time::Duration;

use kilox::session::MidletState;

use crate::diagnostics::ConsoleChannel;
use crate::library::{save_slot_size, DesktopPrefs, RESOLUTION_PRESETS, SAVE_SLOT_COUNT};
use crate::replay::InputRecording;
use crate::session::{surface_frame_hash, write_png};

use super::super::library_view::show_game_profile_editor;
use super::ActivePlayer;
use super::PlayerAction;

const SPEED_PRESETS: &[(f32, &str)] = &[
    (0.25, "0.25x"),
    (0.5, "0.5x"),
    (1.0, "1x"),
    (2.0, "2x"),
    (4.0, "4x"),
    (8.0, "8x"),
];

impl ActivePlayer {
    pub(super) fn show_toolbar(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &mut DesktopPrefs,
    ) -> Option<PlayerAction> {
        let mut action = None;
        // Top playback control bar
        ui.horizontal_wrapped(|ui| {
            let play_label = if self.paused { "Resume" } else { "Pause" };
            if ui.button(play_label).clicked() {
                self.toggle_pause();
            }
            if ui
                .add_enabled(self.paused, egui::Button::new("Step +1f"))
                .on_hover_text("Advance exactly one logical frame while paused")
                .clicked()
            {
                self.step_single_frame();
            }
            if ui.button("Reload").clicked() {
                action = Some(PlayerAction::Reload);
            }
            ui.separator();

            // Speed selector
            let cur_speed = self.session.speed_multiplier();
            egui::ComboBox::from_id_salt("speed_combo")
                .width(64.0)
                .selected_text(format!("{cur_speed:.2}x"))
                .show_ui(ui, |ui| {
                    for &(mult, label) in SPEED_PRESETS {
                        if ui
                            .selectable_label((cur_speed - mult).abs() < 0.01, label)
                            .clicked()
                        {
                            self.session.set_speed_multiplier(mult);
                        }
                    }
                });

            ui.separator();

            // Quick Checkpoint (in-memory instant rewind)
            if ui
                .button("Checkpoint")
                .on_hover_text("Save instant in-memory checkpoint (F5)")
                .clicked()
            {
                match self.session.save_quick_checkpoint() {
                    Ok(bytes) => {
                        self.status_toast =
                            Some(format!("Checkpoint saved ({} KB)", bytes.div_ceil(1024)));
                    }
                    Err(err) => self.status_toast = Some(err),
                }
            }
            if ui
                .button("Rewind")
                .on_hover_text("Restore instant in-memory checkpoint (F8)")
                .clicked()
            {
                match self.session.restore_quick_checkpoint(self.audio.as_mut()) {
                    Ok(true) => {
                        self.fault_banner = None;
                        self.screen_dirty = true;
                        self.status_toast = Some("Rewound to checkpoint".to_owned());
                    }
                    Ok(false) => {
                        self.status_toast = Some("No checkpoint saved yet".to_owned());
                    }
                    Err(err) => self.status_toast = Some(err),
                }
            }
            if ui
                .selectable_label(self.show_save_slots, "Save Slots")
                .clicked()
            {
                self.show_save_slots = !self.show_save_slots;
            }

            ui.separator();
            // Deterministic TAS Input Recorder / Replay
            if let Some(rec) = &self.recorder {
                let label = format!(
                    "Stop Rec (t={}, {} ev)",
                    rec.current_tick(),
                    rec.event_count()
                );
                if ui
                    .button(
                        egui::RichText::new(label).color(egui::Color32::from_rgb(255, 110, 110)),
                    )
                    .on_hover_text("Stop recording and save deterministic .krec.json")
                    .clicked()
                {
                    self.stop_and_save_recording();
                }
            } else if ui
                .button("Rec")
                .on_hover_text("Reload from tick 0 and record deterministic inputs (.krec.json)")
                .clicked()
            {
                action = Some(PlayerAction::StartRecordingFresh);
            }
            if let Some(rep) = &self.replayer {
                let (cur, total) = rep.progress();
                if ui
                    .button(format!("Stop Replay ({cur}/{total})"))
                    .on_hover_text("Abort deterministic input replay")
                    .clicked()
                {
                    self.replayer = None;
                    self.status_toast = Some("Replay stopped".to_owned());
                }
            } else if ui
                .button("Replay")
                .on_hover_text("Load a .krec.json file and replay deterministically from tick 0")
                .clicked()
            {
                if let Some(recording) = self.pick_replay_file() {
                    action = Some(PlayerAction::StartReplay(Box::new(recording)));
                }
            }

            ui.separator();
            let mute_label = if prefs.muted { "Unmute" } else { "Mute" };
            if ui.button(mute_label).clicked() {
                action = Some(PlayerAction::ToggleMute);
            }
            if ui.button("Screenshot").clicked() {
                self.export_screenshot();
            }
            if ui
                .selectable_label(
                    prefs.nearest_filter,
                    if prefs.nearest_filter {
                        "Pixel"
                    } else {
                        "Smooth"
                    },
                )
                .on_hover_text("Toggle Nearest (crisp pixels) vs Linear filter")
                .clicked()
            {
                prefs.nearest_filter = !prefs.nearest_filter;
                prefs.save();
            }
            if ui.selectable_label(prefs.show_keypad, "Keypad").clicked() {
                prefs.show_keypad = !prefs.show_keypad;
                prefs.save();
            }
            if ui.button("Close").clicked() {
                action = Some(PlayerAction::CloseSession);
            }
        });
        action
    }

    pub(super) fn show_render_bar(&mut self, ui: &mut egui::Ui) -> Option<PlayerAction> {
        let mut action = None;
        // Render mode & resolution control bar
        ui.add_space(3.0);
        ui.horizontal_wrapped(|ui| {
            ui.weak("Render:");
            if ui
                .selectable_label(!self.config.use_gpu_3d, "CPU")
                .on_hover_text("CPU / Software rasterizer (1x logical resolution)")
                .clicked()
                && self.config.use_gpu_3d
            {
                let mut next = self.config.clone();
                next.use_gpu_3d = false;
                next.scale_3d = 1;
                action = Some(PlayerAction::ApplyConfig(next));
            }
            if ui
                .selectable_label(self.config.use_gpu_3d, "GPU")
                .on_hover_text("Hardware GPU renderer (wgpu) with optional 2x–16x HD scaling")
                .clicked()
                && !self.config.use_gpu_3d
            {
                let mut next = self.config.clone();
                next.use_gpu_3d = true;
                action = Some(PlayerAction::ApplyConfig(next));
            }

            ui.separator();
            ui.weak("Scale:");
            let active_scale = if self.config.use_gpu_3d {
                self.config.scale_3d
            } else {
                1
            };
            let scale_label = format!(
                "{active_scale}x ({}x{})",
                self.config.width * active_scale,
                self.config.height * active_scale
            );
            egui::ComboBox::from_id_salt("player_scale_combo")
                .width(126.0)
                .selected_text(scale_label)
                .show_ui(ui, |ui| {
                    for scale in [1u32, 2, 3, 4, 6, 8, 12, 16] {
                        let label = format!(
                            "{scale}x ({}x{}){}",
                            self.config.width * scale,
                            self.config.height * scale,
                            if scale > 1 { " GPU HD" } else { "" }
                        );
                        if ui.selectable_label(active_scale == scale, label).clicked() {
                            let mut next = self.config.clone();
                            next.scale_3d = scale;
                            if scale > 1 {
                                next.use_gpu_3d = true;
                            }
                            action = Some(PlayerAction::ApplyConfig(next));
                        }
                    }
                });

            ui.separator();
            ui.weak("Screen:");
            egui::ComboBox::from_id_salt("player_res_combo")
                .width(88.0)
                .selected_text(format!("{}x{}", self.config.width, self.config.height))
                .show_ui(ui, |ui| {
                    for &(w, h, label) in RESOLUTION_PRESETS {
                        if ui
                            .selectable_label(
                                self.config.width == w && self.config.height == h,
                                label,
                            )
                            .clicked()
                            && (self.config.width != w || self.config.height != h)
                        {
                            let mut next = self.config.clone();
                            next.width = w;
                            next.height = h;
                            action = Some(PlayerAction::ApplyConfig(next));
                        }
                    }
                });

            if ui.button("Settings...").clicked() {
                self.editing_config = Some(self.config.clone());
            }

            ui.separator();
            let phys_dims = self
                .resident_texture
                .map(|(_, dims)| dims)
                .unwrap_or((self.config.width, self.config.height));
            ui.weak(format!(
                "{} | {}x{}",
                self.render_backend_label, phys_dims.0, phys_dims.1
            ));
        });
        action
    }

    pub(super) fn show_save_slots_strip(&mut self, ui: &mut egui::Ui) {
        // Optional save-slots strip
        if self.show_save_slots {
            ui.add_space(4.0);
            egui::Frame::group(ui.style())
                .fill(egui::Color32::from_rgb(24, 28, 36))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.strong("Save Slots:");
                        for slot in 1..=SAVE_SLOT_COUNT {
                            let info = save_slot_size(&self.digest_hex, slot)
                                .map(|b| format!("{} KB", b.div_ceil(1024)))
                                .unwrap_or_else(|| "Empty".to_owned());
                            ui.group(|ui| {
                                ui.label(format!("Slot {slot} ({info})"));
                                if ui.small_button("Save").clicked() {
                                    self.save_slot(slot);
                                }
                                if ui
                                    .add_enabled(
                                        save_slot_size(&self.digest_hex, slot).is_some(),
                                        egui::Button::new("Load").small(),
                                    )
                                    .clicked()
                                {
                                    self.load_slot(slot);
                                }
                            });
                        }
                    });
                });
        }
    }

    pub(super) fn show_status_banner(&mut self, ui: &mut egui::Ui) {
        if let Some(fault) = &self.fault_banner {
            ui.add_space(4.0);
            egui::Frame::group(ui.style())
                .fill(egui::Color32::from_rgb(72, 24, 24))
                .show(ui, |ui| {
                    ui.colored_label(egui::Color32::from_rgb(255, 190, 190), fault);
                });
        } else if let Some(toast) = &self.status_toast {
            ui.horizontal(|ui| {
                ui.colored_label(egui::Color32::from_rgb(150, 210, 255), toast);
            });
        }
    }

    pub(super) fn show_settings_window(&mut self, ui: &mut egui::Ui) -> Option<PlayerAction> {
        let mut action = None;
        let mut close_settings = false;
        if let Some(cfg) = &mut self.editing_config {
            egui::Window::new(format!("Settings: {}", self.title))
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    show_game_profile_editor(ui, cfg);
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("Apply & Reload").clicked() {
                            action = Some(PlayerAction::ApplyConfig(cfg.clone()));
                            close_settings = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close_settings = true;
                        }
                    });
                });
        }
        if close_settings {
            self.editing_config = None;
        }
        action
    }

    pub(super) fn step_single_frame(&mut self) {
        if self.session.runtime().state() == Some(MidletState::Destroyed) {
            return;
        }
        let was_paused = self.paused;
        if was_paused {
            self.session.runtime_mut().resume();
        }
        self.watch_manager
            .apply_frozen_values(self.session.runtime_mut());
        let start = std::time::Instant::now();
        let result = if self.replayer.is_some() || self.recorder.is_some() {
            self.step_replay_frame()
        } else {
            self.session.step_single_frame_budgeted(
                self.fps,
                self.step_budget,
                Duration::from_millis(25),
            )
        };
        match result {
            Ok(steps) => {
                self.last_frame_steps = steps;
                self.last_frame_vm_ms = start.elapsed().as_secs_f32() * 1000.0;
                self.screen_dirty = true;
            }
            Err(err) => {
                let msg = crate::session::format_runtime_error(
                    "MIDlet stopped with fault",
                    &err,
                    self.session.runtime(),
                );
                let now_ms = self.session.runtime().session().timeline().now_nanos() / 1_000_000;
                self.session
                    .diagnostics_mut()
                    .push(now_ms, ConsoleChannel::Vm, msg.clone());
                self.fault_banner = Some(msg);
                self.paused = true;
            }
        }
        if was_paused {
            self.session.runtime_mut().pause();
        }
    }

    fn export_screenshot(&mut self) {
        let default_name = format!("{}.png", self.title.replace(' ', "_"));
        let Some(path) = rfd::FileDialog::new()
            .set_file_name(default_name)
            .add_filter("PNG Image", &["png"])
            .save_file()
        else {
            return;
        };
        let surface = match self.session.runtime_mut().read_presented_surface() {
            Ok(Some(surface)) => surface,
            Ok(None) => {
                self.status_toast = Some("No screen frame available".to_owned());
                return;
            }
            Err(err) => {
                self.status_toast = Some(format!("Failed to read GPU frame: {err:?}"));
                return;
            }
        };
        match write_png(&path, surface) {
            Ok(()) => {
                self.status_toast = Some(format!("Screenshot saved to {}", path.display()));
            }
            Err(err) => self.status_toast = Some(err),
        }
    }

    fn stop_and_save_recording(&mut self) {
        let Some(rec) = self.recorder.take() else {
            return;
        };
        let hash = self
            .session
            .runtime_mut()
            .read_presented_surface()
            .ok()
            .flatten()
            .map(surface_frame_hash);
        let recording = rec.finish(hash);
        let default_name = format!("{}.krec.json", self.title.replace(' ', "_"));
        let Some(path) = rfd::FileDialog::new()
            .set_file_name(default_name)
            .add_filter("Kilox Replay (.krec.json)", &["json"])
            .save_file()
        else {
            self.status_toast = Some("Recording discarded".to_owned());
            return;
        };
        match recording.save(&path) {
            Ok(()) => {
                self.status_toast = Some(format!(
                    "Saved replay ({} ticks, {} ev) to {}",
                    recording.total_ticks,
                    recording.events.len(),
                    path.display()
                ));
            }
            Err(err) => self.status_toast = Some(err),
        }
    }

    fn pick_replay_file(&mut self) -> Option<InputRecording> {
        let path = rfd::FileDialog::new()
            .add_filter("Kilox Replay (.krec.json)", &["json"])
            .pick_file()?;
        match InputRecording::load(&path) {
            Ok(rec) => Some(rec),
            Err(err) => {
                self.status_toast = Some(err);
                None
            }
        }
    }
}
