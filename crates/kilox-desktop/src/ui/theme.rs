// SPDX-License-Identifier: GPL-3.0-only
//! Common palette and sizing for the desktop shell.
use egui::{vec2, Color32, FontId, RichText, Stroke, TextStyle, Ui};

pub(super) const BG: Color32 = Color32::from_rgb(16, 20, 29);
pub(super) const PANEL: Color32 = Color32::from_rgb(26, 32, 44);
pub(super) const LINE: Color32 = Color32::from_rgb(49, 59, 78);
pub(super) const BLUE: Color32 = Color32::from_rgb(39, 96, 205);
pub(super) const ACCENT: Color32 = Color32::from_rgb(143, 186, 255);
pub(super) const MUTED: Color32 = Color32::from_rgb(164, 178, 201);
pub(super) const TEXT: Color32 = Color32::from_rgb(233, 239, 251);

pub(super) fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = PANEL;
    v.window_stroke = Stroke::new(1., LINE);
    v.window_corner_radius = 10.into();
    v.extreme_bg_color = Color32::from_rgb(11, 15, 23);
    v.selection.bg_fill = Color32::from_rgb(37, 64, 107);
    v.selection.stroke = Stroke::new(1., ACCENT);
    v.hyperlink_color = ACCENT;
    for (widget, fill, text) in [
        (&mut v.widgets.noninteractive, PANEL, TEXT),
        (&mut v.widgets.inactive, Color32::from_rgb(37, 45, 61), TEXT),
        (
            &mut v.widgets.hovered,
            Color32::from_rgb(49, 67, 97),
            Color32::WHITE,
        ),
        (&mut v.widgets.active, BLUE, Color32::WHITE),
        (&mut v.widgets.open, Color32::from_rgb(36, 59, 98), ACCENT),
    ] {
        widget.weak_bg_fill = fill;
        widget.bg_fill = fill;
        widget.fg_stroke.color = text;
        widget.bg_stroke = Stroke::new(1., LINE);
        widget.corner_radius = 6.into();
        widget.expansion = 0.;
    }
    v.widgets.hovered.bg_stroke.color = ACCENT;
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = vec2(8., 8.);
        s.spacing.button_padding = vec2(10., 6.);
        s.spacing.interact_size.y = 30.;
        s.spacing.window_margin = 16.into();
        s.text_styles
            .insert(TextStyle::Body, FontId::proportional(14.));
        s.text_styles
            .insert(TextStyle::Button, FontId::proportional(14.));
        s.text_styles
            .insert(TextStyle::Small, FontId::proportional(12.));
        s.text_styles
            .insert(TextStyle::Heading, FontId::proportional(21.));
    });
}

pub(super) fn primary(label: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(label).color(Color32::WHITE)).fill(BLUE)
}

pub(super) fn brand(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(29., 29.), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 8., BLUE);
    let at = |x, y| rect.min + vec2(x, y);
    for (a, b) in [
        ((9., 6.), (9., 23.)),
        ((10., 16.), (21., 6.)),
        ((13., 13.), (21., 23.)),
    ] {
        p.line_segment(
            [at(a.0, a.1), at(b.0, b.1)],
            Stroke::new(3.2, Color32::WHITE),
        );
    }
    ui.label(RichText::new("Kilox").size(21.).strong());
    ui.add_space(12.);
}

pub(super) fn empty_library(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(136., 100.), egui::Sense::hover());
    let c = rect.center();
    let painter = ui.painter();
    painter.circle_filled(c, 48., Color32::from_rgb(25, 36, 57));
    let phone = egui::Rect::from_center_size(c, vec2(46., 76.));
    painter.rect_filled(phone, 9., BLUE);
    painter.rect_filled(phone.shrink2(vec2(5., 6.)).with_max_y(c.y + 5.), 4., ACCENT);
    painter.add(egui::Shape::convex_polygon(
        vec![c + vec2(-5., -23.), c + vec2(-5., -6.), c + vec2(9., -14.)],
        BLUE,
        Stroke::NONE,
    ));
    for x in [-10., 0., 10.] {
        for y in [14., 23.] {
            painter.circle_filled(c + vec2(x, y), 2.5, TEXT);
        }
    }
    ui.add_space(7.);
}
