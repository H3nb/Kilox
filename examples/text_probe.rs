// SPDX-License-Identifier: GPL-3.0-only
//! Native bitmap/metric QA, not a guest MIDlet or a shaping demonstration.
use j2me_vm::graphics::text::BitmapFont;
use j2me_vm::graphics::{Graphics, GraphicsState, Region};
use j2me_vm::surface::{Point, Surface};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os()
        .nth(1)
        .ok_or("expected output .png path")?;
    let mut surface = Surface::new(576, 176, 0xffff_ffff)?;
    let mut state = GraphicsState::new(&surface);
    let mut graphics = Graphics::bind(&mut surface, &mut state)?;
    let font = BitmapFont::unifont();
    let mut text = |label: &str, x, y, anchor| {
        graphics.draw_text(
            font,
            &label.encode_utf16().collect::<Vec<_>>(),
            Point { x, y },
            anchor,
        )
    };
    text("Unifont 17.0.05: explicit bitmap / no shaping", 12, 6, 0)?;
    text("TOP", 12, 32, 0)?;
    text("BASELINE", 204, 32, 0)?;
    text("BOTTOM", 396, 32, 0)?;
    graphics.state_mut().set_color(0x00d0_7080);
    graphics.draw_line(Point { x: 8, y: 66 }, Point { x: 567, y: 66 });
    graphics.state_mut().set_color(0);
    for (anchor, x, y) in [(4 | 16, 12, 52), (4 | 64, 204, 66), (4 | 32, 396, 68)] {
        graphics.draw_text(
            font,
            &"Abc 0123".encode_utf16().collect::<Vec<_>>(),
            Point { x, y },
            anchor,
        )?;
    }
    graphics.draw_text(
        font,
        &"ASCII + CJK: 中文  Hangul: 한글"
            .encode_utf16()
            .collect::<Vec<_>>(),
        Point { x: 12, y: 86 },
        0,
    )?;
    graphics.state_mut().set_color(0x00a0_b0c0);
    graphics.draw_rect(Region {
        x: 11,
        y: 117,
        width: 200,
        height: 28,
    });
    graphics.state_mut().set_color(0x0010_3080);
    graphics.state_mut().set_clip(Region {
        x: 12,
        y: 118,
        width: 199,
        height: 27,
    });
    graphics.state_mut().translate(Point { x: -8, y: 0 })?;
    graphics.draw_text(
        font,
        &"Clipped: ABC 中文 한글 / edge"
            .encode_utf16()
            .collect::<Vec<_>>(),
        Point { x: 0, y: 124 },
        0,
    )?;
    let rgb: Vec<u8> = surface
        .pixels()
        .iter()
        .flat_map(|pixel| [(pixel >> 16) as u8, (pixel >> 8) as u8, *pixel as u8])
        .collect();
    let file = std::fs::File::create(path)?;
    let mut encoder = png::Encoder::new(file, 576, 176);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&rgb)?;
    writer.finish()?;
    Ok(())
}
