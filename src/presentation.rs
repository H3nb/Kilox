// SPDX-License-Identifier: GPL-3.0-only
//! Reconstructable host presentation; no guest clock or drawing state.

use crate::surface::{pixel_count, Point, Surface, SurfaceError};

/// Separates logical coordinates, an already rasterized render target, and output.
///
/// The renderer supplies a frame at `render` dimensions. Changing these values
/// does not rerasterize a logical LCDUI surface at a higher resolution. The CPU
/// graphics backend currently renders at logical resolution only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Presentation {
    logical: (u32, u32),
    render: (u32, u32),
    output: (u32, u32),
}

impl Presentation {
    /// Each extent must fit the existing surface pixel budget. The entire output
    /// is the viewport; aspect ratio and letterboxing are host choices outside it.
    pub fn new(
        logical: (u32, u32),
        render: (u32, u32),
        output: (u32, u32),
    ) -> Result<Self, SurfaceError> {
        for (width, height) in [logical, render, output] {
            pixel_count(width, height)?;
        }
        Ok(Self {
            logical,
            render,
            output,
        })
    }

    /// A deterministic nearest-neighbor presentation of the supplied render
    /// raster. Exact ARGB words are preserved; the input raster is never changed.
    pub fn present(&self, frame: &Surface) -> Result<Surface, SurfaceError> {
        if frame.dimensions() != self.render {
            return Err(SurfaceError::InvalidDimensions);
        }
        let mut output = Surface::new(self.output.0, self.output.1, 0)?;
        for y in 0..self.output.1 {
            let source_y = scale_coordinate(y, self.output.1, self.render.1);
            for x in 0..self.output.0 {
                let source_x = scale_coordinate(x, self.output.0, self.render.0);
                output.pixels_mut()[(y * self.output.0 + x) as usize] =
                    frame.pixels()[(source_y * self.render.0 + source_x) as usize];
            }
        }
        Ok(output)
    }

    /// Maps an output pixel to logical guest coordinates, independently of render
    /// resolution. Points outside the viewport are rejected instead of clamped.
    pub fn map_input(&self, point: Point) -> Option<Point> {
        if point.x < 0
            || point.y < 0
            || point.x as u32 >= self.output.0
            || point.y as u32 >= self.output.1
        {
            return None;
        }
        Some(Point {
            x: scale_coordinate(point.x as u32, self.output.0, self.logical.0) as i32,
            y: scale_coordinate(point.y as u32, self.output.1, self.logical.1) as i32,
        })
    }
}

fn scale_coordinate(coordinate: u32, source_extent: u32, destination_extent: u32) -> u32 {
    (u64::from(coordinate) * u64::from(destination_extent) / u64::from(source_extent)) as u32
}
