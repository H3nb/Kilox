// SPDX-License-Identifier: GPL-3.0-only
use super::command;
use super::{
    validate_layout, Graphics, GraphicsError, ImageAnchor, ImageTransform, Region, RgbLayout,
};
use crate::surface::{Point, Rect, Surface, SurfaceAlpha};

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
        let alpha_class = image.alpha_class();
        let target_opaque = self.target.is_known_opaque();
        let mut geom = BlitGeom {
            src: image.pixels(),
            src_stride: image.dimensions().0 as usize,
            dst_stride: self.target.dimensions().0 as usize,
            dst: self.target.pixels_mut_preserving_opacity(),
            dst_origin: (area.origin.x as usize, area.origin.y as usize),
            copy: (area.width as usize, area.height as usize),
            region_origin: (region.x as usize, region.y as usize),
            region_size: (region.width as usize, region.height as usize),
            tx0: (i64::from(area.origin.x) - origin.0) as usize,
            ty0: (i64::from(area.origin.y) - origin.1) as usize,
        };
        match alpha_class {
            SurfaceAlpha::Opaque => match transform {
                ImageTransform::None | ImageTransform::MirrorRot180 => {
                    blit_horizontal_copy(&mut geom, transform == ImageTransform::MirrorRot180);
                }
                _ => blit_transformed(&mut geom, transform, |dst, src| *dst = src),
            },
            SurfaceAlpha::BinaryAlpha => blit_transformed(&mut geom, transform, blend_binary_alpha),
            _ if target_opaque => {
                blit_transformed(&mut geom, transform, blend_translucent_opaque_dst)
            }
            _ => blit_transformed(&mut geom, transform, blend_translucent_general),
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
        return source_over_opaque_swar(source, destination, source_alpha);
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

/// Bit-exact nearest-integer SWAR `source_over` for opaque destinations (`dst >> 24 == 255`).
/// Processes R+B in parallel in one `u32` lane pair and G separately with `+ 128` rounding,
/// matching `source_over` and `source_over.wgsl` bit-for-bit.
#[inline(always)]
pub(super) fn source_over_opaque_swar(source: u32, destination: u32, source_alpha: u32) -> u32 {
    let inv = 255 - source_alpha;
    let rb_t =
        (source & 0x00ff_00ff) * source_alpha + (destination & 0x00ff_00ff) * inv + 0x0080_0080;
    let rb = ((rb_t + ((rb_t >> 8) & 0x00ff_00ff)) >> 8) & 0x00ff_00ff;
    let g_t = ((source >> 8) & 0xff) * source_alpha + ((destination >> 8) & 0xff) * inv + 128;
    let g = (g_t + (g_t >> 8)) & 0xff00;
    0xff00_0000 | rb | g
}

struct BlitGeom<'a> {
    src: &'a [u32],
    src_stride: usize,
    dst: &'a mut [u32],
    dst_stride: usize,
    dst_origin: (usize, usize),
    copy: (usize, usize),
    region_origin: (usize, usize),
    region_size: (usize, usize),
    tx0: usize,
    ty0: usize,
}

impl BlitGeom<'_> {
    #[inline(always)]
    fn src_y(&self, dy: usize, flip_y: bool) -> usize {
        if flip_y {
            self.region_origin.1 + self.region_size.1 - 1 - self.ty0 - dy
        } else {
            self.region_origin.1 + self.ty0 + dy
        }
    }
}

#[inline(always)]
fn blend_binary_alpha(dst: &mut u32, src: u32) {
    // Alpha is strictly 0x00 or 0xFF, so bit 31 selects src or dst branchlessly.
    let mask = ((src as i32) >> 31) as u32;
    *dst = (src & mask) | (*dst & !mask);
}

#[inline(always)]
fn blend_translucent_opaque_dst(dst: &mut u32, src: u32) {
    let a = src >> 24;
    if a == 255 {
        *dst = src;
    } else if a != 0 {
        *dst = source_over_opaque_swar(src, *dst, a);
    }
}

#[inline(always)]
fn blend_translucent_general(dst: &mut u32, src: u32) {
    let a = src >> 24;
    if a == 255 {
        *dst = src;
    } else if a != 0 {
        *dst = source_over(src, *dst);
    }
}

fn blit_transformed<F: Fn(&mut u32, u32)>(
    g: &mut BlitGeom<'_>,
    transform: ImageTransform,
    blend: F,
) {
    match transform {
        ImageTransform::None | ImageTransform::MirrorRot180 => {
            blit_horizontal_fwd(g, transform == ImageTransform::MirrorRot180, blend);
        }
        ImageTransform::Mirror | ImageTransform::Rot180 => {
            blit_horizontal_rev(g, transform == ImageTransform::Rot180, blend);
        }
        _ => blit_vertical_strided(g, transform, blend),
    }
}

fn blit_horizontal_copy(g: &mut BlitGeom<'_>, flip_y: bool) {
    let src_x0 = g.region_origin.0 + g.tx0;
    for dy in 0..g.copy.1 {
        let from = g.src_y(dy, flip_y) * g.src_stride + src_x0;
        let to = (g.dst_origin.1 + dy) * g.dst_stride + g.dst_origin.0;
        g.dst[to..to + g.copy.0].copy_from_slice(&g.src[from..from + g.copy.0]);
    }
}

fn blit_horizontal_fwd<F: Fn(&mut u32, u32)>(g: &mut BlitGeom<'_>, flip_y: bool, blend: F) {
    let src_x0 = g.region_origin.0 + g.tx0;
    for dy in 0..g.copy.1 {
        let from = g.src_y(dy, flip_y) * g.src_stride + src_x0;
        let to = (g.dst_origin.1 + dy) * g.dst_stride + g.dst_origin.0;
        for (dst, &src) in g.dst[to..to + g.copy.0]
            .iter_mut()
            .zip(&g.src[from..from + g.copy.0])
        {
            blend(dst, src);
        }
    }
}

fn blit_horizontal_rev<F: Fn(&mut u32, u32)>(g: &mut BlitGeom<'_>, flip_y: bool, blend: F) {
    let src_x_right = g.region_origin.0 + g.region_size.0 - 1 - g.tx0;
    let src_x_left = src_x_right + 1 - g.copy.0;
    for dy in 0..g.copy.1 {
        let row_start = g.src_y(dy, flip_y) * g.src_stride;
        let to = (g.dst_origin.1 + dy) * g.dst_stride + g.dst_origin.0;
        for (dst, &src) in g.dst[to..to + g.copy.0].iter_mut().zip(
            g.src[row_start + src_x_left..=row_start + src_x_right]
                .iter()
                .rev(),
        ) {
            blend(dst, src);
        }
    }
}

fn blit_vertical_strided<F: Fn(&mut u32, u32)>(
    g: &mut BlitGeom<'_>,
    transform: ImageTransform,
    blend: F,
) {
    let flip_col = matches!(
        transform,
        ImageTransform::Rot270 | ImageTransform::MirrorRot90
    );
    let step_down = matches!(
        transform,
        ImageTransform::Rot270 | ImageTransform::MirrorRot270
    );
    let src_row_start = if step_down {
        g.region_origin.1 + g.tx0
    } else {
        g.region_origin.1 + g.region_size.1 - 1 - g.tx0
    };
    let src_step = if step_down {
        g.src_stride
    } else {
        g.src_stride.wrapping_neg()
    };
    for dy in 0..g.copy.1 {
        let src_col = if flip_col {
            g.region_origin.0 + g.region_size.0 - 1 - g.ty0 - dy
        } else {
            g.region_origin.0 + g.ty0 + dy
        };
        let mut src_idx = src_row_start * g.src_stride + src_col;
        let to = (g.dst_origin.1 + dy) * g.dst_stride + g.dst_origin.0;
        for dst in &mut g.dst[to..to + g.copy.0] {
            let src = g.src[src_idx];
            src_idx = src_idx.wrapping_add(src_step);
            blend(dst, src);
        }
    }
}
