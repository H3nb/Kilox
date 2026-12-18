// SPDX-License-Identifier: GPL-3.0-only

use super::super::theme;
use std::time::{Duration, Instant};

use kilox::session::MidletState;

use crate::diagnostics::ConsoleChannel;
use crate::library::{save_slot_size, DesktopPrefs, SAVE_SLOT_COUNT};
use crate::replay::InputRecording;
use crate::session::{surface_frame_hash, write_png};

use super::super::settings::{resolution_picker, scale_picker, show_game_profile_editor};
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
        compact: bool,
    ) -> Option<PlayerAction> {
        let mut action = None;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(5., 5.);
            ui.spacing_mut().button_padding = egui::vec2(7., 4.);
            ui.spacing_mut().interact_size.y = 26.;
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(theme::primary(if self.paused { "Resume" } else { "Pause" }))
                    .on_hover_text("Pause or resume (P)")
                    .clicked()
                {
                    action = Some(PlayerAction::Pause);
                }
                if ui
                    .add_enabled(self.paused, egui::Button::new("Step"))
                    .on_hover_text("Advance one frame while paused")
                    .clicked()
                {
                    self.step_single_frame();
                }
                if ui
                    .button("Reload")
                    .on_hover_text("Restart the game")
                    .clicked()
                {
                    action = Some(PlayerAction::Reload);
                }
                let speed = self.session.speed_multiplier();
                egui::ComboBox::from_id_salt("speed_combo")
                    .width(62.)
                    .selected_text(format!("{speed}x"))
                    .show_ui(ui, |ui| {
                        for &(mult, label) in SPEED_PRESETS {
                            if ui
                                .selectable_label((speed - mult).abs() < f32::EPSILON, label)
                                .clicked()
                            {
                                self.session.set_speed_multiplier(mult);
                            }
                        }
                    });
                if ui
                    .button(if prefs.muted { "Unmute" } else { "Mute" })
                    .clicked()
                {
                    action = Some(PlayerAction::ToggleMute);
                }
                let keypad = if compact {
                    self.floating_pad
                } else {
                    prefs.show_keypad
                };
                if ui.selectable_label(keypad, "Keypad").clicked() {
                    if compact {
                        self.floating_pad = !keypad;
                    } else {
                        prefs.show_keypad = !keypad;
                        prefs.save();
                    }
                    self.release_virtual_inputs();
                }
                ui.separator();
                if ui
                    .button("Checkpoint")
                    .on_hover_text("Save in memory (F5)")
                    .clicked()
                {
                    action = Some(PlayerAction::Checkpoint);
                }
                if ui
                    .button("Rewind")
                    .on_hover_text("Restore checkpoint (F8)")
                    .clicked()
                {
                    action = Some(PlayerAction::Rewind);
                }
                if ui
                    .button("Save slots")
                    .on_hover_text("Save to disk or load a slot")
                    .clicked()
                {
                    self.slot_sizes = Some(std::array::from_fn(|idx| {
                        save_slot_size(&self.digest_hex, idx as u8 + 1)
                    }));
                }
                ui.separator();
                action = self.recording_controls(ui).or(action.take());
                if ui
                    .button("Screenshot")
                    .on_hover_text("Save screenshot as PNG")
                    .clicked()
                {
                    self.export_screenshot();
                }
                if ui.button("Close").on_hover_text("Close session").clicked() {
                    action = Some(PlayerAction::CloseSession);
                }
            });
            ui.horizontal_wrapped(|ui| {
                action = self.profile_controls(ui, prefs).or(action.take());
            });
        });
        action
    }

    fn profile_controls(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &mut DesktopPrefs,
    ) -> Option<PlayerAction> {
        if ui.button("Game settings").clicked() {
            self.editing_config = Some(self.toolbar_config.clone());
        }
        resolution_picker(ui, &mut self.toolbar_config);
        ui.separator();
        ui.selectable_value(&mut self.toolbar_config.use_gpu_3d, false, "CPU");
        ui.selectable_value(&mut self.toolbar_config.use_gpu_3d, true, "GPU");
        ui.label("3D scale");
        ui.add_enabled_ui(self.toolbar_config.use_gpu_3d, |ui| {
            scale_picker(ui, &mut self.toolbar_config);
        });
        ui.separator();
        if ui
            .checkbox(&mut prefs.nearest_filter, "Sharp pixels")
            .changed()
        {
            prefs.save();
        }
        if self.toolbar_config != self.config {
            if ui
                .add(theme::primary("Apply & Reload"))
                .on_hover_text("Save the profile and restart the game")
                .clicked()
            {
                return Some(PlayerAction::ApplyConfig(self.toolbar_config.clone()));
            }
            if ui.button("Cancel").clicked() {
                self.toolbar_config.clone_from(&self.config);
            }
        }
        None
    }

    fn recording_controls(&mut self, ui: &mut egui::Ui) -> Option<PlayerAction> {
        if let Some(rec) = &self.recorder {
            if ui
                .button(egui::RichText::new("Stop recording").color(egui::Color32::LIGHT_RED))
                .on_hover_text(format!(
                    "Tick {} · {} events",
                    rec.current_tick(),
                    rec.event_count()
                ))
                .clicked()
            {
                self.stop_and_save_recording();
            }
        } else if let Some(rep) = &self.replayer {
            let (n, total) = rep.progress();
            if ui
                .button("Stop replay")
                .on_hover_text(format!("{n} / {total} ticks"))
                .clicked()
            {
                self.replayer = None;
                self.status_toast = Some("Replay stopped".into());
            }
        } else {
            if ui
                .button("Record")
                .on_hover_text("Restart and record from the beginning")
                .clicked()
            {
                return Some(PlayerAction::StartRecordingFresh);
            }
            if ui
                .button("Replay")
                .on_hover_text("Restart with a recording from file")
                .clicked()
            {
                return self
                    .pick_replay_file()
                    .map(|rec| PlayerAction::StartReplay(Box::new(rec)));
            }
        }
        None
    }

    pub(super) fn show_save_slots(&mut self, ctx: &egui::Context) {
        let Some(mut sizes) = self.slot_sizes else {
            return;
        };
        let dialog = egui::Modal::new("disk_slots".into()).show(ctx, |ui| {
            ui.heading("Disk save slots");
            for slot in 1..=SAVE_SLOT_COUNT {
                let size = &mut sizes[slot as usize - 1];
                ui.horizontal(|ui| {
                    ui.label(format!("Slot {slot}"));
                    let info = size
                        .map(|b| format!("{} KB", b.div_ceil(1024)))
                        .unwrap_or_else(|| "Empty".into());
                    ui.add_sized([105., 30.], egui::Label::new(info));
                    if ui.button("Save").clicked() {
                        self.save_slot(slot);
                        *size = save_slot_size(&self.digest_hex, slot);
                    }
                    if ui
                        .add_enabled(size.is_some(), egui::Button::new("Load"))
                        .clicked()
                    {
                        self.load_slot(slot);
                        ui.close();
                    }
                });
            }
            if ui.button("Done").clicked() {
                ui.close();
            }
        });
        self.slot_sizes = (!dialog.should_close()).then_some(sizes);
    }

    pub(super) fn show_status_banner(&mut self, ui: &mut egui::Ui) {
        let now = Instant::now();
        if self.notice.as_ref().is_some_and(|(_, until)| *until <= now) {
            self.notice = None;
        }
        if self.notice.is_none() && self.status_toast.is_none() && self.fault_banner.is_none() {
            self.status_toast = self
                .resident_screen
                .as_ref()
                .and_then(|screen| screen.take_offscreen_warning());
        }
        if let Some(message) = self.status_toast.take() {
            self.notice = Some((message, now + Duration::from_secs(5)));
        }
        if let Some((_, until)) = &self.notice {
            ui.ctx().request_repaint_after(*until - now);
        }
        let (text, color) = if let Some(fault) = &self.fault_banner {
            (fault, egui::Color32::LIGHT_RED)
        } else if let Some((message, _)) = &self.notice {
            (message, theme::ACCENT)
        } else {
            (&self.title, theme::MUTED)
        };
        ui.add(egui::Label::new(egui::RichText::new(text).color(color)).truncate())
            .on_hover_text(text);
    }

    pub(super) fn show_settings_window(&mut self, ui: &mut egui::Ui) -> Option<PlayerAction> {
        let cfg = self.editing_config.as_mut()?;
        let mut action = None;
        let dialog = egui::Modal::new("running_profile".into()).show(ui.ctx(), |ui| {
            ui.set_width(460.);
            ui.heading("Game settings");
            ui.add(egui::Label::new(&self.title).truncate());
            ui.small(format!("Current renderer · {}", self.render_backend_label));
            show_game_profile_editor(ui, cfg);
            ui.separator();
            ui.label("Applying this profile restarts the game.");
            ui.horizontal(|ui| {
                if ui.add(theme::primary("Apply & Reload")).clicked() {
                    action = Some(PlayerAction::ApplyConfig(cfg.clone()));
                    ui.close();
                }
                if ui.button("Cancel").clicked() {
                    ui.close();
                }
            });
        });
        if dialog.should_close() {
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
