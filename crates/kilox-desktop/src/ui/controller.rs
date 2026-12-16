// SPDX-License-Identifier: GPL-3.0-only

use std::path::PathBuf;
use std::time::{Duration, Instant};

use kilox::session::{KeyInput, MidletState};
use kilox_wgpu::PublishedScreen;
use winit::keyboard::KeyCode;

use crate::diagnostics::ConsoleChannel;
use crate::gpu_window::input::map_key as map_winit_key;
use crate::keymap::{key_transition, map_key, softkey_slot};
use crate::session::{format_runtime_error, MAX_SPEED_MULTIPLIER, MIN_SPEED_MULTIPLIER};

use super::app::{ActiveTab, InputMode, KiloxGuiApp};
use super::library_view::LibraryAction;
use super::player_view::PlayerAction;
use super::renderer::{GpuHostContext, GuiController};

impl GuiController for KiloxGuiApp {
    fn release_inputs(&mut self) {
        if let Some(player) = &mut self.player {
            while let Some(key) = self.held_keys.first().copied() {
                if let Some(KeyInput::Released(code)) =
                    key_transition(&mut self.held_keys, key, false)
                {
                    if !self.command_keys.remove(&code) {
                        player.send_key(KeyInput::Released(code));
                    }
                } else {
                    self.held_keys.remove(&key);
                }
            }
            player.release_virtual_inputs();
        }
        self.held_keys.clear();
        self.command_keys.clear();
    }

    fn on_gpu_ready(&mut self, gpu: GpuHostContext) {
        self.gpu = Some(gpu);
        if let Some(jar_path) = self.pending_initial_jar.take() {
            let jad_path = {
                let candidate = jar_path.with_extension("jad");
                candidate.is_file().then_some(candidate)
            };
            self.launch_midlet(jar_path, jad_path, None);
        }
    }

    fn resident_screen_source(&self) -> Option<(&PublishedScreen, bool, u32)> {
        if self.tab != ActiveTab::Player {
            return None;
        }
        self.player.as_ref().and_then(|p| {
            p.resident_screen
                .as_ref()
                .map(|screen| (screen, self.prefs.nearest_filter, p.last_viewport_height_px))
        })
    }

    fn set_resident_texture(&mut self, tex: Option<(egui::TextureId, (u32, u32))>) {
        if let Some(player) = &mut self.player {
            player.resident_texture = tex;
        }
    }

    fn title(&self) -> String {
        match &self.player {
            Some(p) if self.tab == ActiveTab::Player => {
                let paused = if p.paused { " [PAUSED]" } else { "" };
                let speed = p.session.speed_multiplier();
                let spd = if (speed - 1.0).abs() > f32::EPSILON {
                    format!(" [{speed:.2}x]")
                } else {
                    String::new()
                };
                format!("Kilox Desktop - {}{paused}{spd}", p.title)
            }
            _ => "Kilox Desktop".to_owned(),
        }
    }

    fn tick(&mut self, now: Instant) {
        self.sweep.poll();

        let frame_elapsed = now.saturating_duration_since(self.last_frame_instant);
        self.last_frame_instant = now;
        let secs = frame_elapsed.as_secs_f32();
        if secs > 0.0005 && secs < 0.5 {
            self.fps_ema = self.fps_ema * 0.9 + (1.0 / secs) * 0.1;
        }

        let Some(player) = &mut self.player else {
            return;
        };
        if player.paused
            || player.fault_banner.is_some()
            || player.session.runtime().state() == Some(MidletState::Destroyed)
        {
            self.last_vm_tick = now;
            self.next_vm_frame = now;
            return;
        }

        // Decouple VM stepping from spurious UI-only repaints (e.g. mouse hover/resize)
        // so busy-loop games are never starved by 1ms micro-ticks.
        if now + Duration::from_millis(2) < self.next_vm_frame {
            return;
        }
        let frame_interval = Duration::from_nanos(1_000_000_000u64 / u64::from(player.fps.max(1)));
        self.next_vm_frame = now + frame_interval;
        // Reserve ~25% of the frame interval for egui tessellation & GPU submission so
        // the host smoothly hits 60 Hz while giving busy games ~12.5 ms of VM work/frame.
        let work_budget = frame_interval * 3 / 4;

        if let Some(audio) = &player.audio {
            if let Err(err) = audio.poll_delivery(player.session.runtime_mut()) {
                let now_ms = player.session.runtime().session().timeline().now_nanos() / 1_000_000;
                player
                    .session
                    .diagnostics_mut()
                    .push(now_ms, ConsoleChannel::Audio, err);
            }
        }

        // Re-apply frozen RAM Watch values right before stepping the VM frame.
        player
            .watch_manager
            .apply_frozen_values(player.session.runtime_mut());

        let vm_start = Instant::now();
        let step_result = if player.replayer.is_some() || player.recorder.is_some() {
            self.last_vm_tick = now;
            player.step_replay_frame()
        } else {
            player.session.runtime_mut().set_stop_on_clock_spin(true);
            let result = player.session.drive_frame_budgeted(
                player.step_budget,
                &mut self.last_vm_tick,
                work_budget,
            );
            player.session.runtime_mut().set_stop_on_clock_spin(false);
            result
        };
        match step_result {
            Ok(steps) => {
                player.last_frame_steps = steps;
                player.last_frame_vm_ms = vm_start.elapsed().as_secs_f32() * 1000.0;
                player.mark_screen_dirty();
            }
            Err(err) => {
                let msg = format_runtime_error(
                    "MIDlet stopped with fault",
                    &err,
                    player.session.runtime(),
                );
                let now_ms = player.session.runtime().session().timeline().now_nanos() / 1_000_000;
                player
                    .session
                    .diagnostics_mut()
                    .push(now_ms, ConsoleChannel::Vm, msg.clone());
                player.fault_banner = Some(msg);
                player.paused = true;
                return;
            }
        }

        if player.session.runtime().state() == Some(MidletState::Destroyed) {
            player.session.flush_diagnostics();
            let now_ms = player.session.runtime().session().timeline().now_nanos() / 1_000_000;
            player.session.diagnostics_mut().push(
                now_ms,
                ConsoleChannel::Vm,
                "MIDlet exited cleanly (Destroyed)",
            );
            player.status_toast = Some("MIDlet exited cleanly".to_owned());
        }

        if let Some(audio) = &mut player.audio {
            if let Err(err) = audio.sync(player.session.runtime_mut(), false) {
                let now_ms = player.session.runtime().session().timeline().now_nanos() / 1_000_000;
                player
                    .session
                    .diagnostics_mut()
                    .push(now_ms, ConsoleChannel::Audio, err);
            }
        }
    }

    fn render_ui(&mut self, ui: &mut egui::Ui) {
        self.library.poll(&self.prefs, ui.ctx());
        if self.sweep.is_running() {
            ui.ctx().request_repaint_after(Duration::from_millis(80));
        }
        self.show_shell(ui);
        // Main central workspace
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(super::theme::BG).inner_margin(18))
            .show(ui, |ui| {
                if let Some(err) = &self.launch_error {
                    let mut dismiss = false;
                    egui::Frame::group(ui.style())
                        .fill(egui::Color32::from_rgb(72, 24, 24))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.colored_label(egui::Color32::from_rgb(255, 190, 190), err);
                                if ui.small_button("Dismiss").clicked() {
                                    dismiss = true;
                                }
                            });
                        });
                    if dismiss {
                        self.launch_error = None;
                    }
                    ui.add_space(4.0);
                }

                match self.tab {
                    ActiveTab::Library => {
                        if let Some(LibraryAction::Launch { jar_path, jad_path }) =
                            self.library.show(ui, &mut self.prefs, &mut self.settings)
                        {
                            self.launch_midlet(jar_path, jad_path, None);
                            ui.ctx().request_repaint();
                        }
                    }
                    ActiveTab::Player => {
                        let mut action = None;
                        if let Some(player) = &mut self.player {
                            action = player.show(ui, &mut self.prefs);
                        } else {
                            ui.vertical_centered(|ui| {
                                ui.add_space((ui.available_height() * 0.26).max(0.));
                                super::theme::empty_library(ui);
                                ui.heading("No game running");
                                ui.colored_label(
                                    super::theme::MUTED,
                                    "Drop a JAR here or choose a game from your library.",
                                );
                                ui.add_space(8.0);
                                if ui.button("Go to Library").clicked() {
                                    self.tab = ActiveTab::Library;
                                }
                            });
                        }
                        if action.is_some() {
                            ui.ctx().request_repaint();
                        }
                        self.apply_player_action(action);
                    }
                    ActiveTab::Sweep => {
                        if let Some(req) = self.sweep.show(ui) {
                            self.prefs.dev_mode = true;
                            self.prefs.save();
                            let mut cfg = self.prefs.game_config_for(&req.jar_path);
                            cfg.device = req.device;
                            cfg.width = req.width;
                            cfg.height = req.height;
                            let jad = {
                                let c = req.jar_path.with_extension("jad");
                                c.is_file().then_some(c)
                            };
                            self.launch_midlet(req.jar_path, jad, Some(cfg));
                        }
                    }
                }
            });
        if self.settings.show(ui.ctx(), &mut self.prefs) {
            self.library.rescan();
            ui.ctx().request_repaint();
        }
    }

    fn handles_game_key(&self, code: KeyCode) -> bool {
        if code == KeyCode::F11 {
            return true;
        }
        if self.tab != ActiveTab::Player || self.player.is_none() {
            return false;
        }
        matches!(
            code,
            KeyCode::KeyP | KeyCode::F5 | KeyCode::F6 | KeyCode::F7 | KeyCode::F8
        ) || map_winit_key(code).is_some()
    }

    fn target_frame_interval(&self) -> Duration {
        let fps = self.player.as_ref().map_or(60, |p| p.fps.max(1));
        Duration::from_nanos(1_000_000_000u64 / u64::from(fps))
    }

    fn on_key_event(&mut self, code: KeyCode, pressed: bool, repeat: bool) {
        if pressed && !repeat && code == KeyCode::F11 {
            self.prefs.dev_mode = !self.prefs.dev_mode;
            self.prefs.save();
            return;
        }
        if self.tab != ActiveTab::Player {
            return;
        }
        if pressed && !repeat && code == KeyCode::KeyP {
            self.release_inputs();
        }
        let Some(player) = &mut self.player else {
            return;
        };
        if pressed && !repeat {
            match code {
                KeyCode::KeyP => {
                    player.toggle_pause();
                    let now = Instant::now();
                    self.last_vm_tick = now;
                    self.next_vm_frame = now;
                    return;
                }
                KeyCode::F5 => {
                    match player.session.save_quick_checkpoint() {
                        Ok(bytes) => {
                            player.status_toast =
                                Some(format!("Checkpoint saved ({} KB)", bytes.div_ceil(1024)));
                        }
                        Err(err) => player.status_toast = Some(err),
                    }
                    return;
                }
                KeyCode::F8 => {
                    match player
                        .session
                        .restore_quick_checkpoint(player.audio.as_mut())
                    {
                        Ok(true) => {
                            player.fault_banner = None;
                            player.mark_screen_dirty();
                            let now = Instant::now();
                            self.last_vm_tick = now;
                            self.next_vm_frame = now;
                            player.status_toast = Some("Rewound to checkpoint".to_owned());
                        }
                        Ok(false) => {
                            player.status_toast = Some("No checkpoint saved yet".to_owned());
                        }
                        Err(err) => player.status_toast = Some(err),
                    }
                    return;
                }
                KeyCode::F6 => {
                    let next = (player.session.speed_multiplier() * 0.5).max(MIN_SPEED_MULTIPLIER);
                    player.session.set_speed_multiplier(next);
                    return;
                }
                KeyCode::F7 => {
                    let next = (player.session.speed_multiplier() * 2.0).min(MAX_SPEED_MULTIPLIER);
                    player.session.set_speed_multiplier(next);
                    return;
                }
                _ => {}
            }
        }

        if player.paused || player.replayer.is_some() {
            return;
        }
        let Some(key) = map_winit_key(code) else {
            return;
        };
        if repeat {
            if let Some(midp_code) = map_key(key).filter(|c| !self.command_keys.contains(c)) {
                player.send_key(KeyInput::Repeated(midp_code));
            }
            return;
        }
        let Some(event) = key_transition(&mut self.held_keys, key, pressed) else {
            return;
        };
        match event {
            KeyInput::Pressed(midp_code)
                if softkey_slot(midp_code).is_some_and(|slot| player.send_softkey(slot)) =>
            {
                self.command_keys.insert(midp_code);
                return;
            }
            KeyInput::Released(midp_code) if self.command_keys.remove(&midp_code) => {
                return;
            }
            _ => {}
        }
        player.send_key(event);
    }

    fn on_dropped_file(&mut self, path: PathBuf) {
        self.release_inputs();
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("jar"))
        {
            let jad = {
                let c = path.with_extension("jad");
                c.is_file().then_some(c)
            };
            self.launch_midlet(path, jad, None);
        } else if path.is_dir() && self.prefs.add_library_dir(path) {
            self.library.rescan();
            self.tab = ActiveTab::Library;
        }
    }

    fn wants_continuous_repaint(&self) -> bool {
        self.player.as_ref().is_some_and(|p| {
            !p.paused
                && p.fault_banner.is_none()
                && p.session.runtime().state() != Some(MidletState::Destroyed)
        })
    }
}

impl KiloxGuiApp {
    fn show_shell(&mut self, ui: &mut egui::Ui) {
        let previous = self.tab;
        egui::Panel::top("top_nav")
            .frame(
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(18, 12))
                    .fill(super::theme::PANEL),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    super::theme::brand(ui);
                    ui.selectable_value(&mut self.tab, ActiveTab::Library, "Library");
                    let label = match &self.player {
                        Some(p) if p.fault_banner.is_some() => "Player · Fault",
                        Some(p) if p.session.runtime().state() == Some(MidletState::Destroyed) => {
                            "Player · Ended"
                        }
                        Some(p) if p.paused => "Player · Paused",
                        Some(_) => "Player · Live",
                        None => "Player",
                    };
                    ui.selectable_value(&mut self.tab, ActiveTab::Player, label);
                    ui.selectable_value(
                        &mut self.tab,
                        ActiveTab::Sweep,
                        if self.sweep.is_running() {
                            "Sweep · Running"
                        } else {
                            "Batch Sweep"
                        },
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Settings").clicked() {
                            self.settings.open(&self.prefs);
                        }
                        if ui
                            .selectable_label(self.prefs.dev_mode, "Dev  F11")
                            .clicked()
                        {
                            self.prefs.dev_mode = !self.prefs.dev_mode;
                            self.prefs.save();
                        }
                    });
                });
            });
        if previous != self.tab {
            self.release_inputs();
            ui.ctx().request_repaint();
        }

        if self.prefs.dev_mode && self.tab == ActiveTab::Player {
            if let Some(player) = &mut self.player {
                self.dev_panels.show_docks(ui, player, self.fps_ema);
            }
        }
    }

    fn apply_player_action(&mut self, action: Option<PlayerAction>) {
        match action {
            Some(PlayerAction::Pause) => self.on_key_event(KeyCode::KeyP, true, false),
            Some(PlayerAction::Checkpoint) => self.on_key_event(KeyCode::F5, true, false),
            Some(PlayerAction::Rewind) => self.on_key_event(KeyCode::F8, true, false),
            Some(PlayerAction::Reload) => {
                if let Some(p) = &self.player {
                    let jar = p.jar_path.clone();
                    let jad = p.jad_path.clone();
                    self.launch_midlet(jar, jad, None);
                }
            }
            Some(PlayerAction::ApplyConfig(new_cfg)) => {
                if let Some(p) = &self.player {
                    let jar = p.jar_path.clone();
                    let jad = p.jad_path.clone();
                    self.prefs.set_game_config(&jar, new_cfg.clone());
                    self.launch_midlet(jar, jad, Some(new_cfg));
                }
            }
            Some(action @ (PlayerAction::StartRecordingFresh | PlayerAction::StartReplay(_))) => {
                if let Some(p) = &self.player {
                    let mode = if let PlayerAction::StartReplay(rec) = action {
                        InputMode::Replay(rec)
                    } else {
                        InputMode::Record
                    };
                    self.launch_with_inputs(p.jar_path.clone(), p.jad_path.clone(), None, mode);
                }
            }
            Some(PlayerAction::ToggleMute) => self.toggle_mute(),
            Some(PlayerAction::CloseSession) => {
                self.release_inputs();
                if let Some(gpu) = &self.gpu {
                    gpu.window.set_window_icon(None);
                }
                self.player = None;
                self.tab = ActiveTab::Library;
            }
            None => {}
        }
    }
}
