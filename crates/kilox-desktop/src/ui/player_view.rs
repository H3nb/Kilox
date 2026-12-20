// SPDX-License-Identifier: GPL-3.0-only
//! Interactive MIDlet Player viewport, virtual phone keypad with dynamic softkey
//! labels, save-state slots, speed control, frame-stepping, and screenshot export.

mod controls;
mod editor;
mod keypad;

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use kilox::session::{KeyInput, PointerInput};
use kilox::surface::Point;
use kilox_wgpu::PublishedScreen;

use crate::audio::DesktopAudio;
use crate::keymap::{KEY_SOFT_LEFT, KEY_SOFT_RIGHT};
use crate::library::{save_slot_paths, DesktopPrefs, GameProfileConfig};
use crate::replay::{InputRecorder, InputRecording, InputReplayer};
use crate::save::digest_hex;
use crate::session::{visible_command_labels, write_png, DesktopSession};
use crate::watch::WatchManager;

use self::keypad::draw_watch_hud;

pub(super) enum PlayerAction {
    Pause,
    Checkpoint,
    Rewind,
    Reload,
    ApplyConfig(GameProfileConfig),
    StartRecordingFresh,
    StartReplay(Box<InputRecording>),
    ToggleMute,
    CloseSession,
}

pub(super) struct ActivePlayer {
    pub jar_path: PathBuf,
    pub jad_path: Option<PathBuf>,
    pub title: String,
    pub digest_hex: String,
    pub config: GameProfileConfig,
    toolbar_config: GameProfileConfig,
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
    pub(super) screen_texture: Option<egui::TextureHandle>,
    pub(super) screen_dirty: bool,
    pub(super) last_texture_filter: bool,
    pub last_frame_steps: u64,
    pub last_frame_vm_ms: f32,
    // True when a softkey dispatched a command instead of sending a key press.
    virtual_held_keys: BTreeMap<i32, bool>,
    pub(super) pointer_down: bool,
    pub(super) last_pointer: Option<Point>,
    slot_sizes: Option<[Option<u64>; crate::library::SAVE_SLOT_COUNT as usize]>,
    notice: Option<(String, std::time::Instant)>,
    floating_pad: bool,
    pub watch_manager: WatchManager,
    editor: Option<(kilox::session::TextInput, String)>,
    pub recorder: Option<InputRecorder>,
    pub replayer: Option<InputReplayer>,
    pub(super) editing_config: Option<GameProfileConfig>,
}

impl ActivePlayer {
    /// Both continuous play and a paused single step advance the same timeline.
    pub(super) fn step_replay_frame(&mut self) -> Result<u64, kilox_ffi::FfiError> {
        if let Some(rep) = &mut self.replayer {
            rep.apply_next_tick(&mut self.session)
                .map_err(kilox_ffi::FfiError::Midlet)?;
        }
        let steps = self.session.step_replay_frame(self.fps, self.step_budget)?;
        if let Some(rec) = &mut self.recorder {
            rec.advance_tick();
        }
        if let Some(rep) = &self.replayer {
            if rep.is_finished() {
                let expected = rep.recording().expected_final_frame_hash;
                let actual = self
                    .session
                    .engine
                    .read_cpu_surface()
                    .ok()
                    .flatten()
                    .map(crate::session::surface_frame_hash);
                let msg = match (expected, actual) {
                    (Some(exp), Some(act)) if exp == act => {
                        format!("Replay finished — golden hash MATCHED (0x{act:016x})")
                    }
                    (Some(exp), Some(act)) => {
                        format!(
                            "Replay finished — hash mismatch (exp 0x{exp:016x}, got 0x{act:016x})"
                        )
                    }
                    _ => "Replay finished".to_owned(),
                };
                self.status_toast = Some(msg);
                self.replayer = None;
            }
        }
        Ok(steps)
    }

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
            epoch: session.engine.watch_epoch(),
            entries: Vec::new(),
            hud_enabled: true,
        };
        watch_manager.load_static_watches(&digest, session.runtime());
        Self {
            jar_path,
            jad_path,
            title,
            digest_hex: digest,
            toolbar_config: config.clone(),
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
            virtual_held_keys: BTreeMap::new(),
            pointer_down: false,
            last_pointer: None,
            slot_sizes: None,
            notice: None,
            floating_pad: false,
            watch_manager,
            recorder: None,
            replayer: None,
            editing_config: None,
            editor: None,
        }
    }

    pub(super) fn send_key(&mut self, event: KeyInput) {
        if let Some(rec) = &mut self.recorder {
            rec.record_host_key(self.session.runtime(), event);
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
            self.session.engine.pause();
        } else {
            self.session.engine.resume();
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
                if let Ok(Some(surface)) = self.session.engine.read_cpu_surface() {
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

    pub(super) fn after_restore(&mut self) {
        self.watch_manager.after_restore(&self.session.engine);
        self.editor = None;
        self.paused = self.session.runtime().session().is_paused();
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
        match self.session.restore_snapshot_bytes(&bytes) {
            Ok(()) => {
                self.fault_banner = None;
                self.screen_dirty = true;
                self.after_restore();
                self.status_toast = Some(format!("Loaded Slot {slot}"));
            }
            Err(err) => self.status_toast = Some(err),
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &mut DesktopPrefs,
    ) -> Option<PlayerAction> {
        let compact = ui.available_width() < 515.;
        if !compact {
            self.floating_pad = false;
        }
        let mut action = self.show_toolbar(ui, prefs, compact);
        self.show_save_slots(ui.ctx());
        self.show_status_banner(ui);
        self.text_editor(ui);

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

        let inline = prefs.show_keypad && !compact;
        ui.horizontal_top(|ui| {
            let keypad_reserve = if inline { 236.0 } else { 0.0 };
            let avail_w = (ui.available_width() - keypad_reserve - 12.0).max(160.0);
            let avail_h = (ui.available_height() - 50.0).max(60.0);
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
                    ui.allocate_ui(egui::vec2(draw_w.max(260.).min(avail_w), 30.0), |ui| {
                        ui.columns(2, |cols| {
                            if cols[0]
                                .add_sized(
                                    [cols[0].available_width(), 26.0],
                                    egui::Button::new(left_label.as_str()).truncate(),
                                )
                                .on_hover_text(left_label)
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
                                    egui::Button::new(right_label.as_str()).truncate(),
                                )
                                .on_hover_text(right_label)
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
            if inline {
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt("keypad")
                    .show(ui, |ui| self.show_virtual_keypad(ui));
            }
        });

        self.show_floating_pad(ui);
        if let Some(next) = self.show_settings_window(ui) {
            action = Some(next);
        }
        action
    }
}

#[cfg(test)]
mod tests;
