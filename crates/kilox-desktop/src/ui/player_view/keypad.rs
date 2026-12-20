// SPDX-License-Identifier: GPL-3.0-only

use kilox::session::{KeyInput, PointerInput};
use kilox::surface::Point;

use crate::keymap::{
    KEY_DOWN, KEY_FIRE, KEY_GAME_C, KEY_GAME_D, KEY_LEFT, KEY_RIGHT, KEY_SOFT_LEFT, KEY_SOFT_RIGHT,
    KEY_UP,
};

use super::ActivePlayer;

impl ActivePlayer {
    pub(super) fn show_floating_pad(&mut self, ui: &mut egui::Ui) {
        if self.floating_pad {
            let mut open = true;
            egui::Window::new("Keypad")
                .open(&mut open)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(390.)
                        .show(ui, |ui| self.show_virtual_keypad(ui));
                });
            if !open {
                self.floating_pad = false;
                self.release_virtual_inputs();
            }
        }
    }

    pub(in crate::ui) fn release_virtual_inputs(&mut self) {
        for (code, command) in std::mem::take(&mut self.virtual_held_keys) {
            if !command {
                self.send_key(KeyInput::Released(code));
            }
        }
        if self.pointer_down {
            if let Some(pt) = self.last_pointer.take() {
                self.send_pointer(PointerInput::Released(pt));
            }
            self.pointer_down = false;
        }
    }

    pub(super) fn handle_viewport_pointer(
        &mut self,
        response: &egui::Response,
        logical_dims: (u32, u32),
    ) {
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

    pub(super) fn show_virtual_keypad(&mut self, ui: &mut egui::Ui) {
        ui.vertical(|ui| {
            ui.set_width(216.0);
            ui.colored_label(super::super::theme::MUTED, "Phone keypad");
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
            ui.small("Move     Arrows / WASD");
            ui.small("Select    Enter / Space");
            ui.small("Softkeys    Q / E");
            ui.small("Keypad    0–9, [ and ]");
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
        if down && !self.virtual_held_keys.contains_key(&code) {
            let activated = match code {
                KEY_SOFT_LEFT => self.send_softkey(0),
                KEY_SOFT_RIGHT => self.send_softkey(1),
                _ => false,
            };
            self.virtual_held_keys.insert(code, activated);
            if !activated {
                self.send_key(KeyInput::Pressed(code));
            }
        } else if !down && self.virtual_held_keys.remove(&code) == Some(false) {
            self.send_key(KeyInput::Released(code));
        }
    }

    pub(super) fn sync_screen_texture(&mut self, ctx: &egui::Context, nearest: bool) {
        let generation = self.session.engine.frame_generation();
        if self.uploaded_generation == Some(generation)
            && self.screen_texture.is_some()
            && self.last_texture_filter == nearest
        {
            return;
        }
        let Some(surface) = self.session.engine.framebuffer_surface() else {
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
        self.uploaded_generation = Some(generation);
        self.last_texture_filter = nearest;
    }
}

pub(super) fn draw_watch_hud(ui: &egui::Ui, viewport: egui::Rect, lines: &[String]) {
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
