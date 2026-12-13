// SPDX-License-Identifier: GPL-3.0-only
use super::{theme, DesktopPrefs, LibraryEntry, Settings};
use egui::{vec2, Color32, RichText, Ui};
use std::collections::HashMap;

pub(super) fn thumbnail(
    ctx: &egui::Context,
    textures: &mut HashMap<usize, egui::TextureHandle>,
    idx: usize,
    entry: &LibraryEntry,
    edge: f32,
) -> Option<egui::Image<'static>> {
    let icon = entry.icon.as_ref()?;
    let texture = textures.entry(idx).or_insert_with(|| {
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [icon.width as usize, icon.height as usize],
            &icon.rgba,
        );
        ctx.load_texture(format!("icon:{idx}"), image, egui::TextureOptions::LINEAR)
    });
    let size = vec2(icon.width as f32, icon.height as f32);
    let scale = edge / size.max_elem();
    Some(egui::Image::new((texture.id(), size * scale)))
}

pub(super) fn card(
    ui: &mut Ui,
    entry: &LibraryEntry,
    icon: Option<egui::Image<'_>>,
    width: f32,
    prefs: &DesktopPrefs,
    settings: &mut Settings,
) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 106.), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 10., theme::PANEL);
    p.rect_stroke(
        rect,
        10.,
        egui::Stroke::new(1., theme::LINE),
        egui::StrokeKind::Inside,
    );
    let tile = egui::Rect::from_min_size(rect.min + vec2(14., 25.), vec2(56., 56.));
    if let Some(icon) = icon {
        let size = icon.size().unwrap_or(tile.size());
        icon.paint_at(ui, egui::Rect::from_center_size(tile.center(), size));
    } else {
        let palette = [(43, 68, 111), (47, 82, 84), (77, 59, 104), (96, 62, 62)];
        let (r, g, b) = palette[entry
            .title
            .bytes()
            .fold(0usize, |a, b| a.wrapping_add(b as usize))
            % palette.len()];
        p.rect_filled(tile, 10., Color32::from_rgb(r, g, b));
        p.text(
            tile.center(),
            egui::Align2::CENTER_CENTER,
            entry
                .title
                .chars()
                .next()
                .unwrap_or('K')
                .to_ascii_uppercase(),
            egui::FontId::proportional(26.),
            theme::TEXT,
        );
    }
    let content = egui::Rect::from_min_max(rect.min + vec2(84., 11.), rect.max - vec2(10., 6.));
    // The card already advanced the row cursor. Child layout must not advance
    // it again to the width of the title or button row.
    let mut ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(&entry.key)
            .max_rect(content)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );

    ui.spacing_mut().item_spacing = vec2(6., 3.);
    ui.add(egui::Label::new(RichText::new(&entry.title).size(16.).strong()).truncate())
        .on_hover_text(entry.jar_path.display().to_string());
    ui.add(egui::Label::new(RichText::new(&entry.vendor).color(theme::MUTED)).truncate())
        .on_hover_text(&entry.vendor);
    ui.add_space(2.);
    ui.horizontal(|ui| {
        let play = ui
            .add(
                egui::Button::new(RichText::new("Play").color(theme::ACCENT))
                    .fill(Color32::from_rgb(35, 55, 88)),
            )
            .clicked();
        if ui
            .button("Settings")
            .on_hover_text("Game settings")
            .clicked()
        {
            settings.configure(
                entry.jar_path.clone(),
                format!(
                    "{}   ·   {}   ·   {} KB",
                    entry.title,
                    entry.version,
                    entry.file_size_bytes.div_ceil(1024)
                ),
                prefs.game_config_for(&entry.jar_path),
            );
        }
        play
    })
    .inner
}
