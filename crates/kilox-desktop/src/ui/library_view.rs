// SPDX-License-Identifier: GPL-3.0-only
//! End-user game library launcher, folder scanner, recent list, SoundFont picker,
//! and per-game configuration modal.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::library::{
    inspect_jar_entry, normalize_game_key, scan_library_dirs, DesktopPrefs, GameProfileConfig,
    LibraryEntry, RESOLUTION_PRESETS,
};

const DEVICE_PROFILES: &[(&str, &str)] = &[
    ("k800i", "Sony Ericsson K800i (MIDP 2.0 / JP-7)"),
    ("generic", "Generic MIDP 2.1"),
    ("nokia-s40", "Nokia Series 40 (Nokia UI 1.1)"),
    ("nokia-touch", "Nokia Touch (Pointer + Nokia UI 1.1)"),
    ("siemens", "Siemens"),
];

pub(super) enum LibraryAction {
    Launch {
        jar_path: PathBuf,
        jad_path: Option<PathBuf>,
    },
}

pub(super) struct LibraryViewState {
    entries: Vec<LibraryEntry>,
    icons: HashMap<String, egui::TextureHandle>,
    search: String,
    editing_game: Option<(PathBuf, String, GameProfileConfig)>,
    editing_defaults: Option<GameProfileConfig>,
}

impl LibraryViewState {
    pub(super) fn new(prefs: &DesktopPrefs) -> Self {
        let entries = scan_library_dirs(&prefs.library_dirs);
        Self {
            entries,
            icons: HashMap::new(),
            search: String::new(),
            editing_game: None,
            editing_defaults: None,
        }
    }

    pub(super) fn rescan(&mut self, prefs: &DesktopPrefs) {
        self.entries = scan_library_dirs(&prefs.library_dirs);
        self.icons.clear();
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &mut DesktopPrefs,
    ) -> Option<LibraryAction> {
        let mut action = None;

        // Top toolbar
        ui.horizontal_wrapped(|ui| {
            if ui.button("Open JAR...").clicked() {
                if let Some(jar_path) = rfd::FileDialog::new()
                    .add_filter("Java ME MIDlet", &["jar"])
                    .pick_file()
                {
                    let jad_path = {
                        let candidate = jar_path.with_extension("jad");
                        candidate.is_file().then_some(candidate)
                    };
                    action = Some(LibraryAction::Launch { jar_path, jad_path });
                }
            }
            if ui.button("+ Add Folder...").clicked() {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    if prefs.add_library_dir(dir) {
                        self.rescan(prefs);
                    }
                }
            }
            if ui.button("Rescan").clicked() {
                self.rescan(prefs);
            }
            ui.separator();
            ui.label("Search:");
            ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text("Filter by title or vendor...")
                    .desired_width(210.0),
            );
            if !self.search.is_empty() && ui.button("x").clicked() {
                self.search.clear();
            }
            ui.separator();
            let sf_label = prefs
                .soundfont_path
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| format!("SF2: {}", n.to_string_lossy()))
                .unwrap_or_else(|| "Select SoundFont (.sf2)...".to_owned());
            if ui.button(sf_label).clicked() {
                if let Some(sf) = rfd::FileDialog::new()
                    .add_filter("SoundFont", &["sf2", "SF2"])
                    .pick_file()
                {
                    prefs.soundfont_path = Some(sf);
                    prefs.save();
                }
            }
            if prefs.soundfont_path.is_some() && ui.small_button("Clear SF2").clicked() {
                prefs.soundfont_path = None;
                prefs.save();
            }
            ui.separator();
            let def = &prefs.default_profile;
            let render_badge = if def.use_gpu_3d {
                format!(
                    "Default: GPU {}x ({}x{})",
                    def.scale_3d,
                    def.width * def.scale_3d,
                    def.height * def.scale_3d
                )
            } else {
                format!("Default: CPU ({}x{})", def.width, def.height)
            };
            if ui.button(render_badge).clicked() {
                self.editing_defaults = Some(prefs.default_profile.clone());
            }
        });

        // Watched library folder chips
        if !prefs.library_dirs.is_empty() {
            ui.add_space(4.0);
            let mut remove_dir: Option<PathBuf> = None;
            ui.horizontal_wrapped(|ui| {
                ui.weak("Folders:");
                for dir in &prefs.library_dirs {
                    let label = dir.to_string_lossy();
                    egui::Frame::group(ui.style())
                        .inner_margin(egui::Margin::symmetric(6, 2))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.small(label.as_ref());
                                if ui.small_button("x").clicked() {
                                    remove_dir = Some(dir.clone());
                                }
                            });
                        });
                }
            });
            if let Some(dir) = remove_dir {
                prefs.remove_library_dir(&dir);
                self.rescan(prefs);
            }
        }

        ui.separator();

        // Recent games strip
        if !prefs.recent_jars.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.strong("Recent:");
                for jar in prefs.recent_jars.iter().take(6) {
                    let name = jar
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "MIDlet".to_owned());
                    if ui
                        .button(name)
                        .on_hover_text(jar.display().to_string())
                        .clicked()
                    {
                        let jad = {
                            let c = jar.with_extension("jad");
                            c.is_file().then_some(c)
                        };
                        action = Some(LibraryAction::Launch {
                            jar_path: jar.clone(),
                            jad_path: jad,
                        });
                    }
                }
            });
            ui.add_space(6.0);
        }

        // Main library grid
        if self.entries.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(40.0);
                    ui.heading("Welcome to Kilox Desktop");
                    ui.add_space(8.0);
                    ui.label("Drop any .jar MIDlet into this window, click 'Open JAR...', or add a ROM folder.");
                    ui.add_space(4.0);
                    ui.weak("Tip: Switch to the 'Batch Sweep' tab to test dozens of JARs in parallel.");
                });
            });
        } else {
            let needle = self.search.trim().to_ascii_lowercase();
            let filtered_indices: Vec<usize> = self
                .entries
                .iter()
                .enumerate()
                .filter(|(_, entry)| {
                    needle.is_empty()
                        || entry.title.to_ascii_lowercase().contains(&needle)
                        || entry.vendor.to_ascii_lowercase().contains(&needle)
                        || entry
                            .jar_path
                            .to_string_lossy()
                            .to_ascii_lowercase()
                            .contains(&needle)
                })
                .map(|(idx, _)| idx)
                .collect();

            ui.small(format!(
                "Showing {} of {} MIDlets",
                filtered_indices.len(),
                self.entries.len()
            ));
            ui.add_space(4.0);

            egui::ScrollArea::vertical().show(ui, |ui| {
                let avail_w = ui.available_width().max(260.0);
                let card_w = 248.0_f32;
                let cols = ((avail_w / (card_w + 10.0)).floor() as usize).max(1);

                egui::Grid::new("library_grid")
                    .spacing([10.0, 10.0])
                    .show(ui, |ui| {
                        for (pos, &idx) in filtered_indices.iter().enumerate() {
                            let entry = &self.entries[idx];
                            let key = normalize_game_key(&entry.jar_path);
                            if !self.icons.contains_key(&key) {
                                if let Some(icon) = &entry.icon {
                                    let img = egui::ColorImage::from_rgba_unmultiplied(
                                        [icon.width as usize, icon.height as usize],
                                        &icon.rgba,
                                    );
                                    let tex = ui.ctx().load_texture(
                                        format!("icon:{key}"),
                                        img,
                                        egui::TextureOptions::NEAREST,
                                    );
                                    self.icons.insert(key.clone(), tex);
                                }
                            }
                            let icon_tex = self.icons.get(&key);
                            let game_cfg = prefs.game_config_for(&entry.jar_path);

                            egui::Frame::group(ui.style())
                                .fill(egui::Color32::from_rgb(27, 30, 38))
                                .corner_radius(egui::CornerRadius::same(8))
                                .inner_margin(egui::Margin::same(10))
                                .show(ui, |ui| {
                                    ui.set_width(card_w - 20.0);
                                    ui.horizontal(|ui| {
                                        if let Some(tex) = icon_tex {
                                            ui.image((tex.id(), egui::vec2(40.0, 40.0)));
                                        } else {
                                            let (rect, _) = ui.allocate_exact_size(
                                                egui::vec2(40.0, 40.0),
                                                egui::Sense::hover(),
                                            );
                                            ui.painter().rect_filled(
                                                rect,
                                                6.0,
                                                egui::Color32::from_rgb(44, 56, 78),
                                            );
                                            let initial = entry
                                                .title
                                                .chars()
                                                .next()
                                                .unwrap_or('J')
                                                .to_ascii_uppercase();
                                            ui.painter().text(
                                                rect.center(),
                                                egui::Align2::CENTER_CENTER,
                                                initial.to_string(),
                                                egui::FontId::proportional(20.0),
                                                egui::Color32::from_rgb(200, 220, 255),
                                            );
                                        }
                                        ui.vertical(|ui| {
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(&entry.title).strong(),
                                                )
                                                .truncate(),
                                            );
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(&entry.vendor)
                                                        .small()
                                                        .weak(),
                                                )
                                                .truncate(),
                                            );
                                            let size_kb = entry.file_size_bytes.div_ceil(1024);
                                            let ver = if entry.version.is_empty() {
                                                format!(
                                                    "{}x{} | {} | {size_kb} KB",
                                                    game_cfg.width,
                                                    game_cfg.height,
                                                    game_cfg.device
                                                )
                                            } else {
                                                format!(
                                                    "v{} | {}x{} | {size_kb} KB",
                                                    entry.version, game_cfg.width, game_cfg.height
                                                )
                                            };
                                            ui.small(ver);
                                        });
                                    });
                                    ui.add_space(6.0);
                                    ui.horizontal(|ui| {
                                        if ui.button("Play").clicked() {
                                            action = Some(LibraryAction::Launch {
                                                jar_path: entry.jar_path.clone(),
                                                jad_path: entry.jad_path.clone(),
                                            });
                                        }
                                        if ui.button("Configure").clicked() {
                                            self.editing_game = Some((
                                                entry.jar_path.clone(),
                                                entry.title.clone(),
                                                game_cfg,
                                            ));
                                        }
                                    });
                                });

                            if (pos + 1) % cols == 0 {
                                ui.end_row();
                            }
                        }
                    });
            });
        }

        // Per-game configuration modal window
        let mut save_cfg: Option<(PathBuf, GameProfileConfig)> = None;
        let mut close_modal = false;
        if let Some((jar_path, title, cfg)) = &mut self.editing_game {
            egui::Window::new(format!("Configure: {title}"))
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    show_game_profile_editor(ui, cfg);
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("Save").clicked() {
                            save_cfg = Some((jar_path.clone(), cfg.clone()));
                            close_modal = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close_modal = true;
                        }
                    });
                });
        }
        if let Some((jar, cfg)) = save_cfg {
            prefs.set_game_config(&jar, cfg);
        }
        if close_modal {
            self.editing_game = None;
        }

        // Global default render & resolution modal
        let mut save_defaults: Option<GameProfileConfig> = None;
        let mut close_defaults = false;
        if let Some(cfg) = &mut self.editing_defaults {
            egui::Window::new("Default Render & Display Settings")
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    show_game_profile_editor(ui, cfg);
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("Save Defaults").clicked() {
                            save_defaults = Some(cfg.clone());
                            close_defaults = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close_defaults = true;
                        }
                    });
                });
        }
        if let Some(cfg) = save_defaults {
            prefs.default_profile = cfg;
            prefs.save();
        }
        if close_defaults {
            self.editing_defaults = None;
        }

        action
    }

    pub(super) fn ensure_entry_loaded(&mut self, jar_path: &Path) {
        let key = normalize_game_key(jar_path);
        if self
            .entries
            .iter()
            .any(|e| normalize_game_key(&e.jar_path) == key)
        {
            return;
        }
        if let Some(entry) = inspect_jar_entry(jar_path, None) {
            self.entries.push(entry);
        }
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
        egui::ComboBox::from_id_salt("res_preset")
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
    });
    ui.horizontal(|ui| {
        ui.label("Custom W x H:");
        ui.add(egui::DragValue::new(&mut cfg.width).range(64..=1024));
        ui.label("x");
        ui.add(egui::DragValue::new(&mut cfg.height).range(64..=1024));
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("Render resolution:");
        if cfg.use_gpu_3d {
            for scale in [1u32, 2, 3, 4, 6, 8, 12, 16] {
                let label = format!("{scale}x ({}x{})", cfg.width * scale, cfg.height * scale);
                ui.selectable_value(&mut cfg.scale_3d, scale, label);
            }
        } else {
            ui.weak(format!(
                "1x ({}x{}) — switch to GPU mode for 2x–16x HD rendering",
                cfg.width, cfg.height
            ));
        }
    });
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
                .range(1_000..=65_536),
        );
    });
    ui.checkbox(
        &mut cfg.no_save,
        "Disable disk RMS persistence (in-memory only)",
    );
}
