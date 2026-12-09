// SPDX-License-Identifier: GPL-3.0-only
use super::command;
use super::{
    validate_layout, Graphics, GraphicsError, ImageAnchor, ImageTransform, Region, RgbLayout,
};
use crate::surface::{Point, Rect, Surface};

impl<'a> Graphics<'a> {
    pub(super) fn draw_line_wide(&mut self, from: (i64, i64), to: (i64, i64)) {
        self.draw_line_samples(from, to, (0, 0));
    }

    pub(super) fn draw_line_samples(
        &mut self,
        mut from: (i64, i64),
        mut to: (i64, i64),
        skip_ends: (i64, i64),
    ) {
        let clip = self.state.clip;
        if clip.width == 0 || clip.height == 0 || self.state.alpha() == 0 {
            return;
        }
        for point in [&mut from, &mut to] {
            point.0 += i64::from(self.state.translation.x);
            point.1 += i64::from(self.state.translation.y);
        }
        let line = RasterLine::new(from, to);
        let (major_start, major_size, minor_start, minor_size) = if line.steep {
            (clip.origin.y, clip.height, clip.origin.x, clip.width)
        } else {
            (clip.origin.x, clip.width, clip.origin.y, clip.height)
        };
        let first = (line.from.0 + skip_ends.0).max(i64::from(major_start));
        let end = (line.to.0 + 1 - skip_ends.1).min(i64::from(major_start) + i64::from(major_size));
        let minor_start = i64::from(minor_start);
        let minor_end = minor_start + i64::from(minor_size);
        let stride = self.target.dimensions().0 as usize;
        let color = self.state.color;
        let stroke = self.state.stroke_style;
        let pixels = self.target.pixels_mut_preserving_opacity();
        // Evaluate original-line samples directly, rather than restarting a
        // rasterizer at clipped endpoints. Work is bounded by the clip extent.
        for major in first..end {
            if !stroke.covers(major - line.from.0) {
                continue;
            }
            let minor = line.minor(major);
            if !(minor_start..minor_end).contains(&minor) {
                continue;
            }
            let (x, y) = if line.steep {
                (minor, major)
            } else {
                (major, minor)
            };
            let index = y as usize * stride + x as usize;
            pixels[index] = source_over(color, pixels[index]);
        }
    }

    pub fn draw_image(
        &mut self,
        image: &Surface,
        destination: Point,
        anchor: ImageAnchor,
    ) -> Result<(), GraphicsError> {
        let (width, height) = image.dimensions();
        self.draw_region(
            image,
            Region {
                x: 0,
                y: 0,
                width: width as i32,
                height: height as i32,
            },
            ImageTransform::None,
            destination,
            anchor,
        )
    }

    /// Copies original pixels within an image, including overlapping areas.
    /// The clip applies only to the destination. This operation is for mutable
    /// image targets; a guest binding must reject display targets before calling.
    pub fn copy_image_area(
        &mut self,
        region: Region,
        destination: Point,
        anchor: ImageAnchor,
    ) -> Result<(), GraphicsError> {
        let source_x = i64::from(region.x) + i64::from(self.state.translation.x);
        let source_y = i64::from(region.y) + i64::from(self.state.translation.y);
        let (target_width, target_height) = self.target.dimensions();
        if region.width < 0
            || region.height < 0
            || source_x < 0
            || source_y < 0
            || source_x + i64::from(region.width) > i64::from(target_width)
            || source_y + i64::from(region.height) > i64::from(target_height)
        {
            return Err(GraphicsError::InvalidRegion);
        }
        // MIDP copyArea specifies an exact copy assuming opaque mutable images.
        // Nokia's transparent mutable extension needs a separate alpha contract.
        for y in 0..region.height {
            let start =
                (source_y as usize + y as usize) * target_width as usize + source_x as usize;
            if self.target.pixels()[start..start + region.width as usize]
                .iter()
                .any(|pixel| pixel >> 24 != 255)
            {
                return Err(GraphicsError::UnsupportedAlphaCopy);
            }
        }
        let size = (region.width as u32, region.height as u32);
        let (anchor_x, anchor_y) = anchor.offsets(size.0, size.1);
        let origin = (
            i64::from(destination.x) + i64::from(self.state.translation.x) - anchor_x,
            i64::from(destination.y) + i64::from(self.state.translation.y) - anchor_y,
        );
        let area = intersect_bounds(origin, size, self.state.clip);
        if area.width == 0 || area.height == 0 {
            return Ok(());
        }
        let source = Rect {
            origin: Point {
                x: (source_x + i64::from(area.origin.x) - origin.0) as i32,
                y: (source_y + i64::from(area.origin.y) - origin.1) as i32,
            },
            width: area.width,
            height: area.height,
        };
        self.target.copy_within(source, area.origin);
        Ok(())
    }

    /// Draws a validated source region, applying reflection before rotation and
    /// anchoring the transformed bounds. Clipping never changes source mapping.
    /// Rust borrows exclude source/target aliasing; a guest binding must also
    /// reject equal logical image identities before acquiring these borrows.
    pub fn draw_region(
        &mut self,
        image: &Surface,
        region: Region,
        transform: ImageTransform,
        destination: Point,
        anchor: ImageAnchor,
    ) -> Result<(), GraphicsError> {
        let command::RegionPlacement {
            origin,
            size: (width, height),
        } = command::region_placement(
            image,
            region,
            transform,
            destination,
            anchor,
            self.state.translation,
        )?;
        if width == 0 || height == 0 {
            return Ok(());
        }
        let area = intersect_bounds(origin, (width, height), self.state.clip);
        if area.width == 0 || area.height == 0 {
            return Ok(());
        }
        let source_stride = image.dimensions().0 as usize;
        let source_pixels = image.pixels();
        let target_stride = self.target.dimensions().0 as usize;
        let target = self.target.pixels_mut_preserving_opacity();
        let copy_w = area.width as usize;
        match transform {
            ImageTransform::None => {
                let src_x0 = region.x as usize + (i64::from(area.origin.x) - origin.0) as usize;
                let src_y0 = region.y as usize + (i64::from(area.origin.y) - origin.1) as usize;
                for y in 0..area.height as usize {
                    let from = (src_y0 + y) * source_stride + src_x0;
                    let to = (area.origin.y as usize + y) * target_stride + area.origin.x as usize;
                    let src_row = &source_pixels[from..from + copy_w];
                    let dst_row = &mut target[to..to + copy_w];
                    for (dst, &src) in dst_row.iter_mut().zip(src_row.iter()) {
                        let a = src >> 24;
                        if a == 255 {
                            *dst = src;
                        } else if a != 0 {
                            *dst = source_over(src, *dst);
                        }
                    }
                }
            }
            ImageTransform::Mirror => {
                let transformed_x0 = (i64::from(area.origin.x) - origin.0) as usize;
                let src_x_right = region.x as usize + region.width as usize - 1 - transformed_x0;
                let src_y0 = region.y as usize + (i64::from(area.origin.y) - origin.1) as usize;
                for y in 0..area.height as usize {
                    let row_start = (src_y0 + y) * source_stride;
                    let to = (area.origin.y as usize + y) * target_stride + area.origin.x as usize;
                    let src_slice = &source_pixels
                        [row_start + src_x_right + 1 - copy_w..=row_start + src_x_right];
                    let dst_row = &mut target[to..to + copy_w];
                    for (dst, &src) in dst_row.iter_mut().zip(src_slice.iter().rev()) {
                        let a = src >> 24;
                        if a == 255 {
                            *dst = src;
                        } else if a != 0 {
                            *dst = source_over(src, *dst);
                        }
                    }
                }
            }
            _ => {
                for y in 0..area.height {
                    let transformed_y = (i64::from(area.origin.y) + i64::from(y) - origin.1) as u32;
                    let to = (area.origin.y as usize + y as usize) * target_stride
                        + area.origin.x as usize;
                    for x in 0..area.width {
                        let transformed_x =
                            (i64::from(area.origin.x) + i64::from(x) - origin.0) as u32;
                        let (source_x, source_y) = transform.source_pixel(
                            transformed_x,
                            transformed_y,
                            region.width as u32,
                            region.height as u32,
                        );
                        let from = (region.y as usize + source_y as usize) * source_stride
                            + region.x as usize
                            + source_x as usize;
                        target[to + x as usize] =
                            source_over(source_pixels[from], target[to + x as usize]);
                    }
                }
            }
        }
        Ok(())
    }

    /// Reads a complete validated source layout, then draws its clipped portion.
    /// Negative and overlapping source scanlines are supported. Bad layouts
    /// fail before mutation, even when the destination is entirely clipped.
    pub fn draw_rgb(
        &mut self,
        data: &[u32],
        layout: RgbLayout,
        region: Region,
        process_alpha: bool,
    ) -> Result<(), GraphicsError> {
        self.draw_rgb_with(data, layout, region, process_alpha, |pixel| pixel)
    }

    pub fn draw_rgb_int(
        &mut self,
        data: &[i32],
        layout: RgbLayout,
        region: Region,
        process_alpha: bool,
    ) -> Result<(), GraphicsError> {
        self.draw_rgb_with(data, layout, region, process_alpha, |pixel| pixel as u32)
    }

    fn draw_rgb_with<T: Copy>(
        &mut self,
        data: &[T],
        layout: RgbLayout,
        region: Region,
        process_alpha: bool,
        decode: impl Fn(T) -> u32,
    ) -> Result<(), GraphicsError> {
        if region.width <= 0 || region.height <= 0 {
            return Ok(());
        }
        validate_layout(data.len(), layout, region.width, region.height)?;
        let area = intersect(region, self.state.translation, self.state.clip);
        if area.width == 0 || area.height == 0 {
            return Ok(());
        }
        let source_x =
            i64::from(area.origin.x) - i64::from(region.x) - i64::from(self.state.translation.x);
        let source_y =
            i64::from(area.origin.y) - i64::from(region.y) - i64::from(self.state.translation.y);
        let stride = self.target.dimensions().0 as usize;
        let target = self.target.pixels_mut_preserving_opacity();
        let copy_w = area.width as usize;
        if process_alpha {
            for y in 0..area.height {
                let from = (i64::from(layout.offset)
                    + source_x
                    + (source_y + i64::from(y)) * i64::from(layout.scanlength))
                    as usize;
                let to = (area.origin.y as usize + y as usize) * stride + area.origin.x as usize;
                let src_row = &data[from..from + copy_w];
                let dst_row = &mut target[to..to + copy_w];
                for (dst, &raw) in dst_row.iter_mut().zip(src_row.iter()) {
                    let src = decode(raw);
                    let a = src >> 24;
                    if a == 255 {
                        *dst = src;
                    } else if a != 0 {
                        *dst = source_over(src, *dst);
                    }
                }
            }
        } else {
            for y in 0..area.height {
                let from = (i64::from(layout.offset)
                    + source_x
                    + (source_y + i64::from(y)) * i64::from(layout.scanlength))
                    as usize;
                let to = (area.origin.y as usize + y as usize) * stride + area.origin.x as usize;
                let src_row = &data[from..from + copy_w];
                let dst_row = &mut target[to..to + copy_w];
                for (dst, &raw) in dst_row.iter_mut().zip(src_row.iter()) {
                    *dst = decode(raw) | 0xff00_0000;
                }
            }
        }
        Ok(())
    }
}

pub(super) struct RasterLine {
    pub(super) from: (i64, i64),
    pub(super) to: (i64, i64),
    pub(super) steep: bool,
}

impl RasterLine {
    pub(super) fn new(mut from: (i64, i64), mut to: (i64, i64)) -> Self {
        let steep = (to.1 - from.1).abs() > (to.0 - from.0).abs();
        if steep {
            std::mem::swap(&mut from.0, &mut from.1);
            std::mem::swap(&mut to.0, &mut to.1);
        }
        if from.0 > to.0 {
            std::mem::swap(&mut from, &mut to);
        }
        Self { from, to, steep }
    }

    pub(super) fn minor(&self, major: i64) -> i64 {
        let length = (self.to.0 - self.from.0) as u128;
        let rise = self.to.1.abs_diff(self.from.1) as u128;
        let step = (major - self.from.0) as u128;
        let offset = (rise * step + length / 2).checked_div(length).unwrap_or(0);
        let sign = if self.to.1 < self.from.1 { -1 } else { 1 };
        self.from.1 + sign * offset as i64
    }

    pub(super) fn contains(&self, point: (i64, i64)) -> bool {
        let (major, minor) = if self.steep {
            (point.1, point.0)
        } else {
            point
        };
        (self.from.0..=self.to.0).contains(&major) && self.minor(major) == minor
    }
}

pub(super) fn intersect(region: Region, translation: Point, bounds: Rect) -> Rect {
    intersect_bounds(
        (
            i64::from(region.x) + i64::from(translation.x),
            i64::from(region.y) + i64::from(translation.y),
        ),
        (region.width.max(0) as u32, region.height.max(0) as u32),
        bounds,
    )
}

pub(super) fn intersect_bounds(origin: (i64, i64), size: (u32, u32), bounds: Rect) -> Rect {
    fn span(start: i64, length: u32, origin: i32, extent: u32) -> (i32, u32) {
        let first = i64::from(origin);
        let last = first + i64::from(extent);
        let end = start + i64::from(length);
        let clipped_start = start.clamp(first, last);
        let clipped_end = end.clamp(first, last).max(clipped_start);
        (clipped_start as i32, (clipped_end - clipped_start) as u32)
    }
    let (x, width) = span(origin.0, size.0, bounds.origin.x, bounds.width);
    let (y, height) = span(origin.1, size.1, bounds.origin.y, bounds.height);
    Rect {
        origin: Point { x, y },
        width,
        height,
    }
}

/// Combines straight ARGB pixels with the LCDUI per-operation rounding rule.
pub fn source_over(source: u32, destination: u32) -> u32 {
    let source_alpha = source >> 24;
    if source_alpha == 0 {
        return destination;
    }
    if source_alpha == 255 {
        return source;
    }
    let dst_alpha = destination >> 24;
    if dst_alpha == 255 {
        // Bit-exact divisionless fast path for opaque destinations (screens & MIDP mutable images).
        let inv = 255 - source_alpha;
        let div255 = |sum: u32| {
            let t = sum + 128;
            (t + (t >> 8)) >> 8
        };
        let r = div255(((source >> 16) & 255) * source_alpha + ((destination >> 16) & 255) * inv);
        let g = div255(((source >> 8) & 255) * source_alpha + ((destination >> 8) & 255) * inv);
        let b = div255((source & 255) * source_alpha + (destination & 255) * inv);
        return 0xff00_0000 | (r << 16) | (g << 8) | b;
    }
    let destination_weight = dst_alpha * (255 - source_alpha);
    let alpha_numerator = source_alpha * 255 + destination_weight;
    let mut result = ((alpha_numerator + 127) / 255) << 24;
    for shift in [0, 8, 16] {
        let source_channel = (source >> shift) & 255;
        let destination_channel = (destination >> shift) & 255;
        // Straight ARGB channels are normalized by the unrounded alpha weight.
        // Nearest-integer channel and alpha rounding are project policy.
        let channel = (source_channel * source_alpha * 255
            + destination_channel * destination_weight
            + alpha_numerator / 2)
            / alpha_numerator;
        result |= channel << shift;
    }
    result
}
