// SPDX-License-Identifier: GPL-3.0-only
//! Interactive MIDlet Player viewport, virtual phone keypad with dynamic softkey
//! labels, save-state slots, speed control, frame-stepping, and screenshot export.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use kilox::session::{KeyInput, MidletState, PointerInput};
use kilox::surface::Point;
use kilox_wgpu::PublishedScreen;

use crate::audio::DesktopAudio;
use crate::diagnostics::ConsoleChannel;
use crate::keymap::{
    KEY_DOWN, KEY_FIRE, KEY_GAME_C, KEY_GAME_D, KEY_LEFT, KEY_RIGHT, KEY_SOFT_LEFT, KEY_SOFT_RIGHT,
    KEY_UP,
};
use crate::library::{
    save_slot_paths, save_slot_size, DesktopPrefs, GameProfileConfig, RESOLUTION_PRESETS,
    SAVE_SLOT_COUNT,
};
use crate::replay::{InputRecorder, InputRecording, InputReplayer};
use crate::save::digest_hex;
use crate::session::{surface_frame_hash, visible_command_labels, write_png, DesktopSession};
use crate::watch::WatchManager;

use super::library_view::show_game_profile_editor;

const SPEED_PRESETS: &[(f32, &str)] = &[
    (0.25, "0.25x"),
    (0.5, "0.5x"),
    (1.0, "1x"),
    (2.0, "2x"),
    (4.0, "4x"),
    (8.0, "8x"),
];

pub(super) enum PlayerAction {
    Reload,
    ApplyConfig(GameProfileConfig),
    StartRecordingFresh,
    StartReplay(InputRecording),
    ToggleMute,
    CloseSession,
}

pub(super) struct ActivePlayer {
    pub jar_path: PathBuf,
    pub jad_path: Option<PathBuf>,
    pub title: String,
    pub digest_hex: String,
    pub config: GameProfileConfig,
    pub render_backend_label: String,
    pub fps: u32,
    pub step_budget: usize,
    pub session: DesktopSession,
    pub audio: Option<DesktopAudio>,
    pub paused: bool,
    pub fault_banner: Option<String>,
    pub status_toast: Option<String>,
    pub resident_screen: Option<PublishedScreen>,
    pub resident_texture: Option<(egui::TextureId, (u32, u32))>,
    pub last_viewport_height_px: u32,
    screen_texture: Option<egui::TextureHandle>,
    screen_dirty: bool,
    last_texture_filter: bool,
    pub last_frame_steps: u64,
    pub last_frame_vm_ms: f32,
    virtual_held_keys: BTreeSet<i32>,
    pointer_down: bool,
    last_pointer: Option<Point>,
    pub show_save_slots: bool,
    pub watch_manager: WatchManager,
    pub recorder: Option<InputRecorder>,
    pub replayer: Option<InputReplayer>,
    editing_config: Option<GameProfileConfig>,
}

impl ActivePlayer {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        jar_path: PathBuf,
        jad_path: Option<PathBuf>,
        title: String,
        config: GameProfileConfig,
        render_backend_label: String,
        session: DesktopSession,
        audio: Option<DesktopAudio>,
        resident_screen: Option<PublishedScreen>,
    ) -> Self {
        let digest = digest_hex(session.runtime().package_digest());
        let fps = config.fps.max(1);
        let step_budget = config.step_budget;
        let mut watch_manager = WatchManager {
            entries: Vec::new(),
            hud_enabled: true,
        };
        watch_manager.load_static_watches(&digest, session.runtime());
        Self {
            jar_path,
            jad_path,
            title,
            digest_hex: digest,
            config,
            render_backend_label,
            fps,
            step_budget,
            session,
            audio,
            paused: false,
            fault_banner: None,
            status_toast: None,
            resident_screen,
            resident_texture: None,
            last_viewport_height_px: 0,
            screen_texture: None,
            screen_dirty: true,
            last_texture_filter: true,
            last_frame_steps: 0,
            last_frame_vm_ms: 0.0,
            virtual_held_keys: BTreeSet::new(),
            pointer_down: false,
            last_pointer: None,
            show_save_slots: false,
            watch_manager,
            recorder: None,
            replayer: None,
            editing_config: None,
        }
    }

    pub(super) fn start_recording(&mut self) {
        let (w, h) = self
            .session
            .runtime()
            .session()
            .presented_surface()
            .map(|s| s.dimensions())
            .unwrap_or((self.config.width, self.config.height));
        let jar_name = self
            .jar_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned());
        self.replayer = None;
        self.recorder = Some(InputRecorder::new(
            jar_name,
            Some(self.digest_hex.clone()),
            w,
            h,
            self.fps,
        ));
        self.status_toast = Some("Recording inputs from tick 0...".to_owned());
    }

    pub(super) fn send_key(&mut self, event: KeyInput) {
        if let Some(rec) = &mut self.recorder {
            rec.record_key(event);
        }
        self.session.enqueue_key(event);
    }

    pub(super) fn send_softkey(&mut self, slot: usize) -> bool {
        if self.session.activate_softkey(slot) {
            if let Some(rec) = &mut self.recorder {
                rec.record_softkey(slot);
            }
            true
        } else {
            false
        }
    }

    pub(super) fn send_pointer(&mut self, event: PointerInput) {
        if let Some(rec) = &mut self.recorder {
            rec.record_pointer(event);
        }
        self.session.enqueue_pointer(event);
    }

    pub(super) fn mark_screen_dirty(&mut self) {
        self.screen_dirty = true;
    }

    pub(super) fn toggle_pause(&mut self) {
        self.paused = !self.paused;
        if self.paused {
            self.session.runtime_mut().pause();
            if let Some(audio) = &mut self.audio {
                let _ = audio.sync(self.session.runtime_mut(), true);
            }
        } else {
            self.session.runtime_mut().resume();
        }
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
        match self.session.step_single_frame_budgeted(
            self.fps,
            self.step_budget,
            Duration::from_millis(25),
        ) {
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

    pub(super) fn save_slot(&mut self, slot: u8) {
        let Some((state_path, thumb_path)) = save_slot_paths(&self.digest_hex, slot) else {
            self.status_toast = Some("Could not resolve save directory".to_owned());
            return;
        };
        if let Some(parent) = state_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        match self.session.save_snapshot_bytes() {
            Ok(bytes) => {
                if let Err(err) = fs::write(&state_path, &bytes) {
                    self.status_toast = Some(format!("Slot {slot} write error: {err}"));
                    return;
                }
                if let Ok(Some(surface)) = self.session.runtime_mut().read_presented_surface() {
                    let _ = write_png(&thumb_path, surface);
                }
                self.status_toast = Some(format!(
                    "Saved Slot {slot} ({} KB)",
                    bytes.len().div_ceil(1024)
                ));
            }
            Err(err) => self.status_toast = Some(err),
        }
    }

    pub(super) fn load_slot(&mut self, slot: u8) {
        let Some((state_path, _)) = save_slot_paths(&self.digest_hex, slot) else {
            self.status_toast = Some("Could not resolve save directory".to_owned());
            return;
        };
        let bytes = match fs::read(&state_path) {
            Ok(b) => b,
            Err(err) => {
                self.status_toast = Some(format!("Slot {slot} unavailable: {err}"));
                return;
            }
        };
        match self
            .session
            .restore_snapshot_bytes(&bytes, self.audio.as_mut())
        {
            Ok(()) => {
                self.fault_banner = None;
                self.screen_dirty = true;
                self.status_toast = Some(format!("Loaded Slot {slot}"));
            }
            Err(err) => self.status_toast = Some(err),
        }
    }

    pub(super) fn sync_screen_texture(&mut self, ctx: &egui::Context, nearest: bool) {
        if !self.screen_dirty
            && self.screen_texture.is_some()
            && self.last_texture_filter == nearest
        {
            return;
        }
        let Some(surface) = self.session.runtime().session().presented_surface() else {
            return;
        };
        let (w, h) = surface.dimensions();
        let pixels: Vec<egui::Color32> = surface
            .pixels()
            .iter()
            .map(|&argb| {
                egui::Color32::from_rgb(
                    ((argb >> 16) & 0xff) as u8,
                    ((argb >> 8) & 0xff) as u8,
                    (argb & 0xff) as u8,
                )
            })
            .collect();
        let image = egui::ColorImage::new([w as usize, h as usize], pixels);
        let opts = if nearest {
            egui::TextureOptions::NEAREST
        } else {
            egui::TextureOptions::LINEAR
        };
        match &mut self.screen_texture {
            Some(tex) => tex.set(image, opts),
            None => {
                self.screen_texture = Some(ctx.load_texture("midlet_screen", image, opts));
            }
        }
        self.screen_dirty = false;
        self.last_texture_filter = nearest;
    }

    pub(super) fn show(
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
                    action = Some(PlayerAction::StartReplay(recording));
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

        ui.separator();

        // Main center area: MIDlet viewport + optional Virtual Phone Keypad side-by-side
        if self.resident_texture.is_none() {
            self.sync_screen_texture(ui.ctx(), prefs.nearest_filter);
        }
        let logical_dims = self
            .session
            .runtime()
            .session()
            .presented_surface()
            .map(|s| s.dimensions())
            .unwrap_or((self.config.width, self.config.height));
        let commands = visible_command_labels(self.session.runtime());

        ui.horizontal_top(|ui| {
            let keypad_reserve = if prefs.show_keypad { 236.0 } else { 0.0 };
            let avail_w = (ui.available_width() - keypad_reserve - 12.0).max(160.0);
            let avail_h = (ui.available_height() - 40.0).max(160.0);
            let aspect = (logical_dims.0 as f32) / (logical_dims.1.max(1) as f32);
            let mut draw_w = avail_w;
            let mut draw_h = draw_w / aspect;
            if draw_h > avail_h {
                draw_h = avail_h;
                draw_w = draw_h * aspect;
            }

            // Screen + Dynamic Softkey bar
            ui.vertical(|ui| {
                ui.set_width(avail_w);
                ui.vertical_centered(|ui| {
                    let active_tex_id = self
                        .resident_texture
                        .map(|(id, _)| id)
                        .or_else(|| self.screen_texture.as_ref().map(egui::TextureHandle::id));
                    if let Some(tex_id) = active_tex_id {
                        let (rect, response) = ui.allocate_exact_size(
                            egui::vec2(draw_w, draw_h),
                            egui::Sense::click_and_drag(),
                        );
                        self.last_viewport_height_px = (rect.height() * ui.ctx().pixels_per_point())
                            .round()
                            .max(1.0) as u32;
                        ui.painter().rect_filled(rect, 0.0, egui::Color32::BLACK);
                        ui.painter().image(
                            tex_id,
                            rect,
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            egui::Color32::WHITE,
                        );
                        let hud_lines = self.watch_manager.hud_lines(self.session.runtime());
                        if !hud_lines.is_empty() {
                            draw_watch_hud(ui, rect, &hud_lines);
                        }
                        if response.clicked() || response.is_pointer_button_down_on() {
                            ui.ctx().memory_mut(|m| {
                                if let Some(id) = m.focused() {
                                    m.surrender_focus(id);
                                }
                            });
                        }
                        self.handle_viewport_pointer(&response, logical_dims);
                    }
                    ui.add_space(4.0);
                    // Dynamic softkey strip directly below screen
                    let left_label = commands
                        .first()
                        .map(|s| format!("L: {s}"))
                        .unwrap_or_else(|| "Left Softkey (Q)".to_owned());
                    let right_label = commands
                        .get(1)
                        .map(|s| format!("R: {s}"))
                        .unwrap_or_else(|| "Right Softkey (E)".to_owned());
                    ui.allocate_ui(egui::vec2(draw_w, 28.0), |ui| {
                        ui.columns(2, |cols| {
                            if cols[0]
                                .add_sized(
                                    [cols[0].available_width(), 26.0],
                                    egui::Button::new(left_label),
                                )
                                .clicked()
                                && self.replayer.is_none()
                                && !self.send_softkey(0)
                            {
                                self.send_key(KeyInput::Pressed(KEY_SOFT_LEFT));
                                self.send_key(KeyInput::Released(KEY_SOFT_LEFT));
                            }
                            if cols[1]
                                .add_sized(
                                    [cols[1].available_width(), 26.0],
                                    egui::Button::new(right_label),
                                )
                                .clicked()
                                && self.replayer.is_none()
                                && !self.send_softkey(1)
                            {
                                self.send_key(KeyInput::Pressed(KEY_SOFT_RIGHT));
                                self.send_key(KeyInput::Released(KEY_SOFT_RIGHT));
                            }
                        });
                    });
                });
            });

            // Optional virtual phone keypad
            if prefs.show_keypad {
                ui.separator();
                self.show_virtual_keypad(ui);
            }
        });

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

    fn handle_viewport_pointer(&mut self, response: &egui::Response, logical_dims: (u32, u32)) {
        let rect = response.rect;
        let map_pos = |pos: egui::Pos2| -> Point {
            let nx = ((pos.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 0.9999);
            let ny = ((pos.y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 0.9999);
            Point {
                x: (nx * logical_dims.0 as f32) as i32,
                y: (ny * logical_dims.1 as f32) as i32,
            }
        };

        if self.replayer.is_some() {
            return;
        }
        let is_down = response.is_pointer_button_down_on();
        let pos = response.interact_pointer_pos().map(map_pos);
        match (is_down, self.pointer_down, pos) {
            (true, false, Some(pt)) => {
                self.pointer_down = true;
                self.last_pointer = Some(pt);
                self.send_pointer(PointerInput::Pressed(pt));
            }
            (true, true, Some(pt)) if self.last_pointer != Some(pt) => {
                self.last_pointer = Some(pt);
                self.send_pointer(PointerInput::Dragged(pt));
            }
            (false, true, pt) => {
                self.pointer_down = false;
                let release_pt = pt.or(self.last_pointer);
                self.last_pointer = None;
                if let Some(p) = release_pt {
                    self.send_pointer(PointerInput::Released(p));
                }
            }
            _ => {}
        }
    }

    fn show_virtual_keypad(&mut self, ui: &mut egui::Ui) {
        ui.vertical(|ui| {
            ui.set_width(216.0);
            ui.strong("Virtual Keypad");
            ui.add_space(6.0);

            // D-pad + Fire
            let btn = egui::vec2(62.0, 34.0);
            egui::Grid::new("dpad_grid")
                .spacing([6.0, 6.0])
                .show(ui, |ui| {
                    self.keypad_button(ui, "LSK", KEY_SOFT_LEFT, btn);
                    self.keypad_button(ui, "Up", KEY_UP, btn);
                    self.keypad_button(ui, "RSK", KEY_SOFT_RIGHT, btn);
                    ui.end_row();

                    self.keypad_button(ui, "Left", KEY_LEFT, btn);
                    self.keypad_button(ui, "OK", KEY_FIRE, btn);
                    self.keypad_button(ui, "Right", KEY_RIGHT, btn);
                    ui.end_row();

                    self.keypad_button(ui, "C", KEY_GAME_C, btn);
                    self.keypad_button(ui, "Down", KEY_DOWN, btn);
                    self.keypad_button(ui, "D", KEY_GAME_D, btn);
                    ui.end_row();
                });

            ui.add_space(10.0);

            // Classic 3x4 phone numpad
            let num_rows: [[(&str, i32); 3]; 4] = [
                [
                    ("1", i32::from(b'1')),
                    ("2 abc", i32::from(b'2')),
                    ("3 def", i32::from(b'3')),
                ],
                [
                    ("4 ghi", i32::from(b'4')),
                    ("5 jkl", i32::from(b'5')),
                    ("6 mno", i32::from(b'6')),
                ],
                [
                    ("7 pqrs", i32::from(b'7')),
                    ("8 tuv", i32::from(b'8')),
                    ("9 wxyz", i32::from(b'9')),
                ],
                [
                    ("*", i32::from(b'*')),
                    ("0 +", i32::from(b'0')),
                    ("#", i32::from(b'#')),
                ],
            ];
            egui::Grid::new("numpad_grid")
                .spacing([6.0, 6.0])
                .show(ui, |ui| {
                    for row in num_rows {
                        for (label, code) in row {
                            self.keypad_button(ui, label, code, btn);
                        }
                        ui.end_row();
                    }
                });

            ui.add_space(8.0);
            ui.weak("Keys: Arrows/WASD, Enter/Space, Q/E softkeys, 0-9, [ ] for * #");
        });
    }

    fn keypad_button(&mut self, ui: &mut egui::Ui, label: &str, code: i32, size: egui::Vec2) {
        let resp = ui.add_sized(
            size,
            egui::Button::new(label).sense(egui::Sense::click_and_drag()),
        );
        if self.replayer.is_some() {
            return;
        }
        let down = resp.is_pointer_button_down_on();
        if down && self.virtual_held_keys.insert(code) {
            let activated = match code {
                KEY_SOFT_LEFT => self.send_softkey(0),
                KEY_SOFT_RIGHT => self.send_softkey(1),
                _ => false,
            };
            if !activated {
                self.send_key(KeyInput::Pressed(code));
            }
        } else if !down && self.virtual_held_keys.remove(&code) {
            self.send_key(KeyInput::Released(code));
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
            .runtime()
            .session()
            .presented_surface()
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

fn draw_watch_hud(ui: &egui::Ui, viewport: egui::Rect, lines: &[String]) {
    let painter = ui.painter().with_clip_rect(viewport);
    let font = egui::FontId::monospace(12.0);
    let line_h = 15.0_f32;
    let max_chars = lines.iter().map(String::len).max().unwrap_or(0);
    let box_w = ((max_chars as f32) * 7.4 + 14.0).min(viewport.width() - 8.0);
    let box_h = (lines.len() as f32) * line_h + 8.0;
    let hud_rect = egui::Rect::from_min_size(
        egui::pos2(viewport.left() + 6.0, viewport.top() + 6.0),
        egui::vec2(box_w.max(60.0), box_h),
    );
    painter.rect_filled(
        hud_rect,
        4.0,
        egui::Color32::from_rgba_unmultiplied(10, 14, 20, 195),
    );
    for (idx, line) in lines.iter().enumerate() {
        painter.text(
            egui::pos2(
                hud_rect.left() + 6.0,
                hud_rect.top() + 4.0 + (idx as f32) * line_h,
            ),
            egui::Align2::LEFT_TOP,
            line,
            font.clone(),
            egui::Color32::from_rgb(155, 240, 175),
        );
    }
}
