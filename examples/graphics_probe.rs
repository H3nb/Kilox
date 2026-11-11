// SPDX-License-Identifier: GPL-3.0-only
//! Original CPU raster probe, not a guest MIDlet or compatibility test.
use std::io::Write;

use j2me_vm::graphics::{
    read_rgb, Graphics, GraphicsState, ImageAnchor, ImageTransform, Region, RgbLayout,
};
use j2me_vm::presentation::Presentation;
use j2me_vm::surface::{Point, Surface};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os()
        .nth(1)
        .ok_or("expected output .ppm path")?;
    let mut logical = Surface::new(96, 64, 0xff16_2030)?;
    let mut state = GraphicsState::new(&logical);
    let mut graphics = Graphics::bind(&mut logical, &mut state)?;
    for index in 0..6 {
        graphics
            .state_mut()
            .set_color(0x0030_6080 + index as u32 * 0x0018_1008);
        graphics.fill_rect(Region {
            x: 8 + index * 14,
            y: 8,
            width: 10,
            height: 18 + index * 5,
        });
    }
    graphics.state_mut().translate(Point { x: 8, y: 12 })?;
    graphics.state_mut().set_clip(Region {
        x: 8,
        y: 8,
        width: 64,
        height: 32,
    });
    graphics.draw_rgb(
        &[0x90ff_d060; 48 * 24],
        RgbLayout {
            offset: 0,
            scanlength: 48,
        },
        Region {
            x: 0,
            y: 16,
            width: 48,
            height: 24,
        },
        true,
    )?;
    graphics.state_mut().set_color(0x00ff_ffff);
    graphics.fill_rect(Region {
        x: 8,
        y: 8,
        width: 64,
        height: 1,
    });
    graphics.fill_rect(Region {
        x: 8,
        y: 39,
        width: 64,
        height: 1,
    });

    graphics.state_mut().translate(Point { x: -8, y: -12 })?;
    graphics.state_mut().set_clip(Region {
        x: 0,
        y: 0,
        width: 96,
        height: 64,
    });
    graphics.state_mut().set_color(0x00dd_eeff);
    graphics.draw_rect(Region {
        x: 4,
        y: 4,
        width: 87,
        height: 47,
    });
    graphics.draw_line(Point { x: 4, y: 48 }, Point { x: 91, y: 6 });
    let image = Surface::from_pixels(
        3,
        2,
        Box::new([
            0xffff_6060,
            0xffff_d060,
            0xff60_ff60,
            0xff60_ffff,
            0xff60_60ff,
            0xffff_60ff,
        ]),
    )?;
    graphics.draw_image(&image, Point { x: 0, y: 56 }, ImageAnchor::TOP_LEFT)?;
    for value in 0..8 {
        graphics.draw_region(
            &image,
            Region {
                x: 0,
                y: 0,
                width: 3,
                height: 2,
            },
            ImageTransform::try_from(value)?,
            Point {
                x: 8 + value * 11,
                y: 56,
            },
            ImageAnchor::TOP_LEFT,
        )?;
    }

    let mut readback = [0; 96 * 64];
    read_rgb(
        &logical,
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
    )?;
    assert_eq!(readback, logical.pixels());
    let presentation = Presentation::new((96, 64), (96, 64), (384, 256))?;
    let output = presentation.present(&logical)?;
    assert_eq!(
        presentation.map_input(Point { x: 383, y: 255 }),
        Some(Point { x: 95, y: 63 })
    );
    let mut file = std::io::BufWriter::new(std::fs::File::create(path)?);
    write!(file, "P6\n384 256\n255\n")?;
    for pixel in output.pixels() {
        file.write_all(&[(pixel >> 16) as u8, (pixel >> 8) as u8, *pixel as u8])?;
    }
    file.flush()?;
    println!("CPU raster: 96x64 logical/render, 384x256 nearest output; readback and input mapping checked");
    Ok(())
}
