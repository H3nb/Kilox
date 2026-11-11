// SPDX-License-Identifier: GPL-3.0-only
//! Original Nokia UI CPU backend probe; no guest classes or vendor assets.
use std::io::Write;

use j2me_vm::graphics::image::RasterImage;
use j2me_vm::graphics::nokia::{IntPixelFormat, Manipulation};
use j2me_vm::graphics::{Graphics, GraphicsState, ImageAnchor, Region, RgbLayout};
use j2me_vm::presentation::Presentation;
use j2me_vm::surface::{Point, Surface};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os()
        .nth(1)
        .ok_or("expected output .ppm path")?;
    let mut logical = Surface::new(96, 64, 0xff16_2030)?;
    let mut state = GraphicsState::new(&logical);
    let mut graphics = Graphics::bind(&mut logical, &mut state)?;
    for column in 0..8 {
        graphics
            .state_mut()
            .set_argb_color(((32 + column as u32 * 28) << 24) | 0x00ff_8040);
        graphics.fill_rect(Region {
            x: column * 12,
            y: 0,
            width: 12,
            height: 20,
        });
    }
    let mut overlay = RasterImage::new_nokia_argb(16, 12, 0)?;
    let mut overlay_state = GraphicsState::new(overlay.surface());
    let mut overlay_graphics = overlay.bind_graphics(&mut overlay_state)?;
    overlay_graphics.state_mut().set_argb_color(0x80ff_00ff);
    overlay_graphics.fill_rect(Region {
        x: 0,
        y: 0,
        width: 10,
        height: 12,
    });
    overlay_graphics.state_mut().set_argb_color(0x8000_ffff);
    overlay_graphics.fill_rect(Region {
        x: 6,
        y: 0,
        width: 10,
        height: 12,
    });
    let overlay = overlay.immutable_copy()?;
    graphics.draw_image(
        overlay.surface(),
        Point { x: 80, y: 4 },
        ImageAnchor::TOP_LEFT,
    )?;
    graphics.state_mut().set_rgb(240, 240, 240)?;
    assert_eq!(graphics.state().alpha(), 255);
    graphics.fill_rect(Region {
        x: 0,
        y: 24,
        width: 96,
        height: 1,
    });
    let palette = [
        0xffff_6060,
        0xffff_d060,
        0xff60_ff60,
        0xff60_ffff,
        0xff60_60ff,
        0xffff_60ff,
    ];
    let image: Vec<u32> = (0..54)
        .map(|i| palette[(i / 9 / 3) * 3 + (i % 9 / 3)])
        .collect();
    for (index, (rotation, flip)) in [0, 90, 180, 270]
        .into_iter()
        .flat_map(|rotation| {
            [0, 0x2000, 0x4000, 0x6000]
                .into_iter()
                .map(move |flip| (rotation, flip))
        })
        .enumerate()
    {
        graphics.draw_nokia_pixels(
            &image,
            RgbLayout {
                offset: 0,
                scanlength: 9,
            },
            Region {
                x: (index % 8 * 12) as i32,
                y: (32 + index / 8 * 16) as i32,
                width: 9,
                height: 6,
            },
            Manipulation::try_from(rotation | flip)?,
            IntPixelFormat::Argb8888,
            true,
        )?;
    }
    let mut readback = [0; 96 * 64];
    graphics.read_nokia_pixels(
        &mut readback,
        RgbLayout {
            offset: 0,
            scanlength: 96,
        },
        Region {
            x: 0,
            y: 0,
            width: 96,
            height: 64,
        },
        IntPixelFormat::Rgb888,
    )?;
    assert!(readback
        .iter()
        .zip(logical.pixels())
        .all(|(read, pixel)| *read == pixel & 0x00ff_ffff));
    let output = Presentation::new((96, 64), (96, 64), (384, 256))?.present(&logical)?;
    let mut file = std::io::BufWriter::new(std::fs::File::create(path)?);
    write!(file, "P6\n384 256\n255\n")?;
    for pixel in output.pixels() {
        file.write_all(&[(pixel >> 16) as u8, (pixel >> 8) as u8, *pixel as u8])?;
    }
    file.flush()?;
    println!("Nokia CPU backend: shared ARGB state, 16 manipulations and logical readback checked; 96x64 render to 384x256 output");
    Ok(())
}
