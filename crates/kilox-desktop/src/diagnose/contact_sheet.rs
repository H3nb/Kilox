// SPDX-License-Identifier: GPL-3.0-only
//! Horizontal PNG contact-sheet renderer for multi-tick visual triage.

use std::path::Path;

use kilox::surface::Surface;

use crate::session::write_png;

const HEADER_H: u32 = 18;
const TILE_GAP: u32 = 4;
const BG_COLOR: u32 = 0xff16_1920;
const HEADER_BG: u32 = 0xff22_2733;
const LABEL_FG: u32 = 0xffe2_ecff;

/// Stitches `(tick, Surface)` frames horizontally into a single PNG image with
/// `T=<tick>` labels above each tile so developers and multimodal AI agents can
/// inspect progression from boot to gameplay in one image.
pub fn write_contact_sheet(path: &Path, frames: &[(u32, Surface)]) -> Result<(), String> {
    if frames.is_empty() {
        return Err("no frames captured for contact sheet".to_owned());
    }
    let (tile_w, tile_h) = frames[0].1.dimensions();
    let count = u32::try_from(frames.len()).map_err(|_| "too many frames".to_owned())?;
    let total_w = tile_w
        .checked_mul(count)
        .and_then(|w| w.checked_add(TILE_GAP.saturating_mul(count.saturating_sub(1))))
        .ok_or_else(|| "contact sheet width overflow".to_owned())?;
    let total_h = tile_h
        .checked_add(HEADER_H)
        .ok_or_else(|| "contact sheet height overflow".to_owned())?;

    let mut sheet = Surface::new(total_w, total_h, BG_COLOR)
        .map_err(|err| format!("invalid contact sheet dimensions {total_w}x{total_h}: {err}"))?;

    for (idx, (tick, frame)) in frames.iter().enumerate() {
        let x_off = (idx as u32) * (tile_w + TILE_GAP);
        // Header strip
        fill_rect(&mut sheet, x_off, 0, tile_w, HEADER_H, HEADER_BG);
        draw_tiny_text(&mut sheet, x_off + 4, 4, &format!("T={tick}"), LABEL_FG);

        // Blit tile pixels
        let (fw, fh) = frame.dimensions();
        let copy_w = fw.min(tile_w) as usize;
        let copy_h = fh.min(tile_h) as usize;
        let src = frame.pixels();
        let dst = sheet.pixels_mut();
        for y in 0..copy_h {
            let src_row = y * (fw as usize);
            let dst_row = ((y as u32) + HEADER_H) as usize * (total_w as usize) + (x_off as usize);
            for x in 0..copy_w {
                dst[dst_row + x] = src[src_row + x] | 0xff00_0000;
            }
        }
    }

    write_png(path, &sheet)
}

fn fill_rect(surface: &mut Surface, x: u32, y: u32, w: u32, h: u32, color: u32) {
    let (sw, sh) = surface.dimensions();
    let x_end = x.saturating_add(w).min(sw);
    let y_end = y.saturating_add(h).min(sh);
    let pixels = surface.pixels_mut();
    for py in y..y_end {
        let row = (py as usize) * (sw as usize);
        for px in x..x_end {
            pixels[row + (px as usize)] = color;
        }
    }
}

fn draw_tiny_text(surface: &mut Surface, start_x: u32, start_y: u32, text: &str, color: u32) {
    let mut cursor_x = start_x;
    for ch in text.chars() {
        let bitmap = tiny_glyph(ch);
        for (row_idx, &bits) in bitmap.iter().enumerate() {
            for col in 0..3u32 {
                if (bits & (1 << (2 - col))) != 0 {
                    fill_rect(
                        surface,
                        cursor_x + col * 2,
                        start_y + (row_idx as u32) * 2,
                        2,
                        2,
                        color,
                    );
                }
            }
        }
        cursor_x = cursor_x.saturating_add(8);
    }
}

const fn tiny_glyph(ch: char) -> [u8; 5] {
    match ch {
        '0' => [0b111, 0b101, 0b101, 0b101, 0b111],
        '1' => [0b010, 0b110, 0b010, 0b010, 0b111],
        '2' => [0b111, 0b001, 0b111, 0b100, 0b111],
        '3' => [0b111, 0b001, 0b111, 0b001, 0b111],
        '4' => [0b101, 0b101, 0b111, 0b001, 0b001],
        '5' => [0b111, 0b100, 0b111, 0b001, 0b111],
        '6' => [0b111, 0b100, 0b111, 0b101, 0b111],
        '7' => [0b111, 0b001, 0b001, 0b010, 0b010],
        '8' => [0b111, 0b101, 0b111, 0b101, 0b111],
        '9' => [0b111, 0b101, 0b111, 0b001, 0b111],
        'T' | 't' => [0b111, 0b010, 0b010, 0b010, 0b010],
        '=' => [0b000, 0b111, 0b000, 0b111, 0b000],
        _ => [0b000, 0b000, 0b000, 0b000, 0b000],
    }
}
