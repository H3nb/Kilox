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
        self.blit_scaled(frame, output.pixels_mut(), 0xffff_ffff);
        Ok(output)
    }

    /// Nearest-neighbor presentation directly into a caller-owned `0x00RRGGBB`
    /// framebuffer (`dst.len() == output.0 * output.1`) with zero heap allocation.
    pub fn present_into_rgb(&self, frame: &Surface, dst: &mut [u32]) -> Result<(), SurfaceError> {
        if frame.dimensions() != self.render
            || dst.len() != (self.output.0 as usize).saturating_mul(self.output.1 as usize)
        {
            return Err(SurfaceError::InvalidDimensions);
        }
        self.blit_scaled(frame, dst, 0x00ff_ffff);
        Ok(())
    }

    fn blit_scaled(&self, frame: &Surface, dst: &mut [u32], mask: u32) {
        let (src_w, src_h) = (self.render.0 as usize, self.render.1 as usize);
        let (dst_w, dst_h) = (self.output.0 as usize, self.output.1 as usize);
        let src = frame.pixels();

        if dst_w == src_w && dst_h == src_h {
            if mask == 0xffff_ffff {
                dst.copy_from_slice(src);
            } else {
                for (out, &px) in dst.iter_mut().zip(src.iter()) {
                    *out = px & mask;
                }
            }
            return;
        }

        if dst_w.is_multiple_of(src_w) && dst_h.is_multiple_of(src_h) {
            let sx = dst_w / src_w;
            let sy = dst_h / src_h;
            for y in 0..src_h {
                let src_row = &src[y * src_w..(y + 1) * src_w];
                let first_dst_start = (y * sy) * dst_w;
                let first_row = &mut dst[first_dst_start..first_dst_start + dst_w];
                let mut offset = 0;
                for &px in src_row {
                    let word = px & mask;
                    first_row[offset..offset + sx].fill(word);
                    offset += sx;
                }
                for dup in 1..sy {
                    let dup_start = first_dst_start + dup * dst_w;
                    dst.copy_within(first_dst_start..first_dst_start + dst_w, dup_start);
                }
            }
            return;
        }

        let x_map: Vec<usize> = (0..self.output.0)
            .map(|x| scale_coordinate(x, self.output.0, self.render.0) as usize)
            .collect();
        for y in 0..self.output.1 {
            let source_y = scale_coordinate(y, self.output.1, self.render.1) as usize;
            let src_row = &src[source_y * src_w..(source_y + 1) * src_w];
            let dst_row = &mut dst[y as usize * dst_w..(y as usize + 1) * dst_w];
            for (out, &sx) in dst_row.iter_mut().zip(x_map.iter()) {
                *out = src_row[sx] & mask;
            }
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn present_into_rgb_matches_present_for_identity_integer_and_fractional_scales() {
        let mut src = Surface::new(4, 3, 0).unwrap();
        for (i, px) in src.pixels_mut().iter_mut().enumerate() {
            *px = 0xaa00_0000 | ((i as u32 + 1) * 0x010203);
        }
        for output in [(4, 3), (8, 6), (7, 5)] {
            let p = Presentation::new((4, 3), (4, 3), output).unwrap();
            let expected = p.present(&src).unwrap();
            let mut rgb = vec![0u32; (output.0 * output.1) as usize];
            p.present_into_rgb(&src, &mut rgb).unwrap();
            let masked: Vec<u32> = expected
                .pixels()
                .iter()
                .map(|&px| px & 0x00ff_ffff)
                .collect();
            assert_eq!(rgb, masked, "mismatch for output {output:?}");
        }
    }
}
