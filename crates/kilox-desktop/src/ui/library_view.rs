// SPDX-License-Identifier: GPL-3.0-only
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::Duration;

use super::{settings::Settings, theme};
use crate::library::{
    inspect_jar_entry, normalize_game_key, scan_library_dirs, DesktopPrefs, LibraryEntry, Scan,
};
use egui::{vec2, Color32, Ui};
mod card;
use card::{card, thumbnail};

pub(super) enum LibraryAction {
    Launch {
        jar_path: PathBuf,
        jad_path: Option<PathBuf>,
    },
}

fn launch(path: PathBuf) -> LibraryAction {
    let jad = path.with_extension("jad");
    LibraryAction::Launch {
        jar_path: path,
        jad_path: jad.is_file().then_some(jad),
    }
}

enum ScanUpdate {
    Recent(Vec<LibraryEntry>),
    Complete(Scan),
}

#[derive(Default)]
pub(super) struct LibraryViewState {
    entries: Vec<LibraryEntry>,
    icons: HashMap<usize, egui::TextureHandle>,
    recent: Vec<Option<usize>>,
    search: String,
    matches: Vec<usize>,
    scan: Option<Receiver<ScanUpdate>>,
    pending: bool,
    direct: Vec<String>,
    warning: Option<String>,
}

impl LibraryViewState {
    pub fn new(prefs: &DesktopPrefs) -> Self {
        Self {
            pending: !prefs.library_dirs.is_empty() || !prefs.recent_jars.is_empty(),
            ..Self::default()
        }
    }

    pub fn rescan(&mut self) {
        self.pending = true;
    }

    // One worker at a time. Folder changes coalesce and supersede an in-flight scan.
    pub fn poll(&mut self, prefs: &DesktopPrefs, ctx: &egui::Context) {
        if let Some(rx) = &self.scan {
            match rx.try_recv() {
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(50));
                    return;
                }
                Ok(ScanUpdate::Recent(entries)) => {
                    if !self.pending && self.entries.is_empty() {
                        self.entries = entries;
                        self.index_recent(prefs);
                        self.refilter();
                    }
                    ctx.request_repaint_after(Duration::from_millis(50));
                    return;
                }
                Ok(ScanUpdate::Complete(mut result)) if !self.pending => {
                    for entry in self.entries.drain(..) {
                        if self.direct.contains(&entry.key)
                            && !result.entries.iter().any(|e| e.key == entry.key)
                        {
                            result.entries.push(entry);
                        }
                    }
                    self.entries = result.entries;
                    self.icons.clear();
                    self.index_recent(prefs);
                    self.refilter();
                    self.warning = (result.unavailable > 0).then(|| {
                        format!(
                            "Skipped {} unreadable files or folders. Check Settings.",
                            result.unavailable
                        )
                    });
                }
                Err(TryRecvError::Disconnected) => {
                    self.warning = Some("Scan interrupted. Click Rescan to retry.".into())
                }
                _ => {}
            }
            self.scan = None;
        }
        if std::mem::take(&mut self.pending) {
            self.warning = None;
            // Direct launches have no library folder. Rehydrate their cards on
            // startup on the same bounded worker, deduplicated with folder hits.
            let dirs = prefs.library_dirs.clone();
            let mut recent = prefs.recent_jars.clone();
            let preview = self.entries.is_empty() && !dirs.is_empty();
            let (tx, rx) = mpsc::sync_channel(1);
            match thread::Builder::new()
                .name("kilox-library".into())
                .spawn(move || {
                    recent.retain(|p| p.is_file());
                    let initial = scan_library_dirs(&recent, Scan::default());
                    if preview
                        && !initial.entries.is_empty()
                        && tx
                            .send(ScanUpdate::Recent(initial.entries.clone()))
                            .is_err()
                    {
                        return;
                    }
                    let result = if dirs.is_empty() {
                        initial
                    } else {
                        scan_library_dirs(&dirs, initial)
                    };
                    let _ = tx.send(ScanUpdate::Complete(result));
                }) {
                Ok(_) => {
                    self.scan = Some(rx);
                    ctx.request_repaint_after(Duration::from_millis(50));
                }
                Err(err) => self.warning = Some(format!("Cannot start library scan: {err}")),
            }
        }
    }

    fn refilter(&mut self) {
        let query = self.search.trim().to_ascii_lowercase();
        self.matches.clear();
        self.matches
            .extend(self.entries.iter().enumerate().filter_map(|(i, e)| {
                (query.is_empty() || e.search_text.contains(&query)).then_some(i)
            }));
    }

    fn index_recent(&mut self, prefs: &DesktopPrefs) {
        self.recent = prefs
            .recent_jars
            .iter()
            .take(6)
            .map(|path| self.entries.iter().position(|e| e.jar_path == *path))
            .collect();
    }

    pub fn ensure_entry_loaded(
        &mut self,
        path: &Path,
        prefs: &DesktopPrefs,
    ) -> Option<&crate::library::DecodedIcon> {
        let key = normalize_game_key(path);
        let idx = if let Some(idx) = self.entries.iter().position(|e| e.key == key) {
            idx
        } else {
            let entry = inspect_jar_entry(path, None, key)?;
            self.direct.push(entry.key.clone());
            self.entries.push(entry);
            self.refilter();
            self.entries.len() - 1
        };
        self.index_recent(prefs);
        self.entries[idx].icon.as_ref()
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        prefs: &mut DesktopPrefs,
        settings: &mut Settings,
    ) -> Option<LibraryAction> {
        let mut action = None;
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 395.).clamp(160., 480.);
            let field = ui.add_sized(
                [width, 34.],
                egui::TextEdit::singleline(&mut self.search)
                    .margin(egui::Margin::symmetric(10, 6))
                    .vertical_align(egui::Align::Center)
                    .hint_text("Search by title, vendor or path"),
            );
            if field.changed() {
                self.refilter();
            }
            if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                if let Some(&idx) = self.matches.first() {
                    action = Some(Self::launch_entry(&self.entries[idx]));
                }
            }
            if !self.search.is_empty() && ui.button("Clear").clicked() {
                self.search.clear();
                self.refilter();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_sized([105., 34.], theme::primary("Open JAR"))
                    .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Java ME MIDlet", &["jar"])
                        .pick_file()
                    {
                        action = Some(launch(path));
                    }
                }
                if ui
                    .add_sized([105., 34.], egui::Button::new("Add folder"))
                    .clicked()
                {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        if prefs.add_library_dir(dir) {
                            self.pending = true;
                        }
                    }
                }
                if ui
                    .add_sized([80., 34.], egui::Button::new("Rescan"))
                    .clicked()
                {
                    self.rescan();
                }
            });
        });
        if self.pending {
            ui.ctx().request_repaint();
        }
        if let Some(note) = &self.warning {
            ui.colored_label(Color32::LIGHT_RED, note);
        }
        if !prefs.recent_jars.is_empty() && self.search.is_empty() {
            ui.add_space(6.);
            ui.horizontal(|ui| {
                ui.colored_label(theme::MUTED, "Recent");
                for (pos, path) in prefs.recent_jars.iter().take(6).enumerate() {
                    if ui.available_width() < 100. {
                        break;
                    }
                    let label = path.file_stem().unwrap_or_default().to_string_lossy();
                    let width = ui.available_width().min(165.);
                    if ui
                        .allocate_ui(vec2(width, 30.), |ui| {
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                            let image = self.recent.get(pos).copied().flatten().and_then(|idx| {
                                thumbnail(ui.ctx(), &mut self.icons, idx, &self.entries[idx], 22.)
                            });
                            let button = match image {
                                Some(img) => egui::Button::image_and_text(img, label.as_ref()),
                                None => egui::Button::new(label.as_ref()),
                            };
                            ui.add(button.truncate())
                                .on_hover_text(path.display().to_string())
                                .clicked()
                        })
                        .inner
                    {
                        action = Some(launch(path.clone()));
                    }
                }
            });
        }
        ui.add_space(8.);
        if self.entries.is_empty() {
            ui.add_space((ui.available_height() * 0.30).max(0.));
            ui.vertical_centered(|ui| {
                super::theme::empty_library(ui);
                if self.scan.is_some() || self.pending {
                    ui.heading("Scanning your library…");
                    ui.colored_label(theme::MUTED, "You can open a JAR while the scan runs.");
                } else {
                    ui.heading("Your game library");
                    ui.colored_label(
                        theme::MUTED,
                        "Drop a JAR here to play, or add a folder to build your collection.",
                    );
                }
            });
            return action;
        }
        ui.horizontal(|ui| {
            ui.heading(if self.search.is_empty() {
                "All games"
            } else {
                "Search results"
            });
            ui.colored_label(
                theme::MUTED,
                format!("{} of {}", self.matches.len(), self.entries.len()),
            );
            if self.scan.is_some() {
                ui.colored_label(theme::ACCENT, "Scanning…");
            }
        });
        if self.matches.is_empty() {
            ui.label("No matches. Try another title or clear the search.");
            return action;
        }
        self.show_grid(ui, prefs, settings).or(action)
    }

    fn show_grid(
        &mut self,
        ui: &mut Ui,
        prefs: &DesktopPrefs,
        settings: &mut Settings,
    ) -> Option<LibraryAction> {
        let mut action = None;
        let width = ui.available_width() - 16.;
        let cols = ((width / 254.) as usize).max(1);
        let card_w = (width + 12.) / cols as f32 - 12.;
        ui.spacing_mut().item_spacing = vec2(12., 12.);
        egui::ScrollArea::vertical().show_rows(
            ui,
            106.,
            self.matches.len().div_ceil(cols),
            |ui, rows| {
                let visible = &self.matches[(rows.start * cols).min(self.matches.len())
                    ..(rows.end * cols).min(self.matches.len())];
                self.icons.retain(|idx, _| {
                    visible.binary_search(idx).is_ok() || self.recent.contains(&Some(*idx))
                });
                for group in visible.chunks(cols) {
                    ui.horizontal(|ui| {
                        for &idx in group {
                            let entry = &self.entries[idx];
                            let icon = thumbnail(ui.ctx(), &mut self.icons, idx, entry, 56.);
                            if card(ui, entry, icon, card_w, prefs, settings) {
                                action = Some(Self::launch_entry(&self.entries[idx]));
                            }
                        }
                    });
                }
            },
        );
        action
    }

    fn launch_entry(e: &LibraryEntry) -> LibraryAction {
        LibraryAction::Launch {
            jar_path: e.jar_path.clone(),
            jad_path: e.jad_path.clone(),
        }
    }
}

#[cfg(test)]
mod tests;
