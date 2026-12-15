// SPDX-License-Identifier: GPL-3.0-only
use super::theme;
use crate::library::{DesktopPrefs, GameProfileConfig, RESOLUTION_PRESETS};
use std::path::PathBuf;

const DEVICE_PROFILES: &[(&str, &str)] = &[
    ("k800i", "Sony Ericsson K800i (MIDP 2.0 / JP-7)"),
    ("generic", "Generic MIDP 2.1"),
    ("nokia-s40", "Nokia Series 40 (Nokia UI 1.1)"),
    ("nokia-touch", "Nokia Touch (Pointer + Nokia UI 1.1)"),
    ("siemens", "Siemens"),
];

#[derive(Default)]
pub(super) struct Settings {
    draft: Option<GlobalDraft>,
    game: Option<(PathBuf, String, GameProfileConfig)>,
}

struct GlobalDraft {
    library_dirs: Vec<PathBuf>,
    soundfont_path: Option<PathBuf>,
    default_profile: GameProfileConfig,
}

impl Settings {
    pub fn open(&mut self, prefs: &DesktopPrefs) {
        self.draft = Some(GlobalDraft {
            library_dirs: prefs.library_dirs.clone(),
            soundfont_path: prefs.soundfont_path.clone(),
            default_profile: prefs.default_profile.clone(),
        });
    }
    pub fn configure(&mut self, path: PathBuf, name: String, profile: GameProfileConfig) {
        self.game = Some((path, name, profile));
    }

    pub fn show(&mut self, ctx: &egui::Context, prefs: &mut DesktopPrefs) -> bool {
        if let Some((path, title, cfg)) = &mut self.game {
            let dialog = egui::Modal::new("game_profile".into()).show(ctx, |ui| {
                ui.set_width(460.);
                ui.heading("Game settings");
                ui.add(egui::Label::new(title.as_str()).truncate())
                    .on_hover_text(path.display().to_string());
                show_game_profile_editor(ui, cfg);
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Use defaults").clicked() {
                        prefs
                            .per_game
                            .remove(&crate::library::normalize_game_key(path));
                        prefs.save();
                        ui.close();
                    }
                    if ui.button("Cancel").clicked() {
                        ui.close();
                    }
                    if ui.add(theme::primary("Save profile")).clicked() {
                        prefs.set_game_config(path, cfg.clone());
                        ui.close();
                    }
                });
            });
            if dialog.should_close() {
                self.game = None;
            }
        }
        let Some(draft) = &mut self.draft else {
            return false;
        };
        let mut rescan = false;
        let dialog = egui::Modal::new("desktop_settings".into()).show(ctx, |ui| {
            ui.set_width(490.);
            ui.heading("Settings");
            egui::ScrollArea::vertical()
                .max_height((ctx.content_rect().height() - 170.).max(150.))
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                .show(ui, |ui| {
                    ui.strong("Library folders");
                    let mut remove = None;
                    for (i, dir) in draft.library_dirs.iter().enumerate() {
                        ui.horizontal(|ui| {
                            if ui.small_button("Remove").clicked() {
                                remove = Some(i);
                            }
                            let path = dir.to_string_lossy();
                            ui.add(egui::Label::new(path.as_ref()).truncate())
                                .on_hover_text(path.as_ref());
                        });
                    }
                    if let Some(i) = remove {
                        draft.library_dirs.remove(i);
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Add folder").clicked() {
                            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                if !draft.library_dirs.contains(&dir) {
                                    draft.library_dirs.push(dir);
                                }
                            }
                        }
                        if ui.button("Rescan saved folders").clicked() {
                            rescan = true;
                        }
                    });
                    ui.separator();
                    ui.strong("Audio");
                    ui.horizontal(|ui| {
                        if ui.button("Choose SoundFont").clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("SoundFont", &["sf2"])
                                .pick_file()
                            {
                                draft.soundfont_path = Some(path);
                            }
                        }
                        if draft.soundfont_path.is_some() && ui.button("Clear").clicked() {
                            draft.soundfont_path = None;
                        }
                        let sf = draft
                            .soundfont_path
                            .as_deref()
                            .and_then(|p| p.file_name())
                            .and_then(|s| s.to_str())
                            .unwrap_or("Built-in");
                        ui.add(egui::Label::new(sf).truncate()).on_hover_text(sf);
                    });
                    ui.separator();
                    ui.strong("Default game profile");
                    ui.small("Applies on next launch to games without a custom profile.");
                    show_game_profile_editor(ui, &mut draft.default_profile);
                });
            ui.separator();
            ui.horizontal(|ui| {
                if ui.add(theme::primary("Save settings")).clicked() {
                    rescan |= prefs.library_dirs != draft.library_dirs;
                    prefs.library_dirs = std::mem::take(&mut draft.library_dirs);
                    prefs.soundfont_path = draft.soundfont_path.take();
                    prefs.default_profile = draft.default_profile.clone();
                    prefs.save();
                    ui.close();
                }
                if ui.button("Cancel").clicked() {
                    ui.close();
                }
            });
        });
        if dialog.should_close() {
            self.draft = None;
        }
        rescan
    }
}
pub(super) fn show_game_profile_editor(ui: &mut egui::Ui, cfg: &mut GameProfileConfig) {
    ui.horizontal(|ui| {
        ui.label("Render mode:");
        ui.selectable_value(&mut cfg.use_gpu_3d, false, "CPU / Software");
        ui.selectable_value(&mut cfg.use_gpu_3d, true, "GPU (wgpu)");
    });
    ui.horizontal(|ui| {
        ui.label("Logical resolution:");
        resolution_picker(ui, cfg);
    });
    ui.horizontal(|ui| {
        ui.label("Custom W x H:");
        ui.add(egui::DragValue::new(&mut cfg.width).range(64..=1024));
        ui.label("x");
        ui.add(egui::DragValue::new(&mut cfg.height).range(64..=1024));
    });
    if cfg.use_gpu_3d {
        ui.horizontal(|ui| {
            ui.label("3D scale");
            scale_picker(ui, cfg);
            ui.label(format!(
                "{} x {} px",
                cfg.width.saturating_mul(cfg.scale_3d),
                cfg.height.saturating_mul(cfg.scale_3d)
            ));
        });
    }
    ui.horizontal(|ui| {
        ui.label("Device profile:");
        egui::ComboBox::from_id_salt("device_profile")
            .selected_text(&cfg.device)
            .show_ui(ui, |ui| {
                for &(id, label) in DEVICE_PROFILES {
                    if ui.selectable_label(cfg.device == id, label).clicked() {
                        cfg.device = id.to_owned();
                    }
                }
            });
    });
    ui.horizontal(|ui| {
        ui.label("Target FPS:");
        ui.add(egui::DragValue::new(&mut cfg.fps).range(15..=120));
        ui.label("Budget:");
        ui.add(
            egui::DragValue::new(&mut cfg.step_budget)
                .speed(1000)
                .range(1_000..=crate::config::MAX_STEP_BUDGET),
        );
    });
    ui.checkbox(
        &mut cfg.no_save,
        "Disable disk RMS persistence (in-memory only)",
    );
    ui.checkbox(
        &mut cfg.allow_network,
        "Allow guest network access (HTTP / HTTPS / TCP / SSL)",
    );
}

pub(super) fn resolution_picker(ui: &mut egui::Ui, cfg: &mut GameProfileConfig) {
    egui::ComboBox::from_id_salt("res_preset")
        .width(102.)
        .selected_text(format!("{}x{}", cfg.width, cfg.height))
        .show_ui(ui, |ui| {
            for &(w, h, label) in RESOLUTION_PRESETS {
                if ui
                    .selectable_label(cfg.width == w && cfg.height == h, label)
                    .clicked()
                {
                    cfg.width = w;
                    cfg.height = h;
                }
            }
        });
}

pub(super) fn scale_picker(ui: &mut egui::Ui, cfg: &mut GameProfileConfig) {
    egui::ComboBox::from_id_salt("scale")
        .width(64.)
        .selected_text(format!("{}x", cfg.scale_3d))
        .show_ui(ui, |ui| {
            for scale in [1, 2, 3, 4, 6, 8, 12, 16] {
                ui.selectable_value(&mut cfg.scale_3d, scale, format!("{scale}x"));
            }
        });
}
