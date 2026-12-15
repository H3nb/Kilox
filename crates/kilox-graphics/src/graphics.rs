// SPDX-License-Identifier: GPL-3.0-only
//! Bounded CPU drawing primitives used by the LCDUI bindings.
//!
//! These are Rust operations, not guest `Graphics` or `Image` objects. Targets
//! have logical pixel dimensions; presentation never changes their readback.

use crate::surface::{pixel_count, Point, Rect, Surface};

mod arc;
mod blit;
mod command;
pub mod image;
pub mod nokia;
mod nokia_bytes;
mod polygon;
mod rounded_rect;
pub mod text;
mod triangle;
mod types;

pub use blit::source_over;
use blit::{intersect, intersect_bounds, RasterLine};
pub use types::{GraphicsError, ImageAnchor, ImageTransform, Region, RgbLayout, StrokeStyle};

/// Logical drawing state retained independently of a temporary target borrow.
///
/// The initial stroke is solid, color is black, origin is zero, and clip is
/// the whole target.
/// The embedding owns target identity and any eventual state encoding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphicsState {
    dimensions: (u32, u32),
    translation: Point,
    clip: Rect,
    color: u32,
    stroke_style: StrokeStyle,
}

impl GraphicsState {
    pub fn new(target: &Surface) -> Self {
        let dimensions = target.dimensions();
        Self {
            dimensions,
            translation: Point { x: 0, y: 0 },
            clip: Rect {
                origin: Point { x: 0, y: 0 },
                width: dimensions.0,
                height: dimensions.1,
            },
            color: 0xff00_0000,
            stroke_style: StrokeStyle::Solid,
        }
    }

    pub fn color(&self) -> u32 {
        self.color & 0x00ff_ffff
    }

    pub fn stroke_style(&self) -> StrokeStyle {
        self.stroke_style
    }

    pub fn set_stroke_style(&mut self, stroke_style: StrokeStyle) {
        self.stroke_style = stroke_style;
    }

    pub fn target_dimensions(&self) -> (u32, u32) {
        self.dimensions
    }

    pub fn physical_clip(&self) -> Rect {
        self.clip
    }

    /// Reconstructs drawing state only after validating its local invariants.
    /// The caller validates target identity and the selected guest profile.
    pub fn from_parts(
        dimensions: (u32, u32),
        translation: Point,
        clip: Rect,
        argb: u32,
    ) -> Result<Self, GraphicsError> {
        pixel_count(dimensions.0, dimensions.1).map_err(|_| GraphicsError::InvalidDimensions)?;
        let translation = checked_translation(
            dimensions,
            i64::from(translation.x),
            i64::from(translation.y),
        )?;
        if clip.origin.x < 0
            || clip.origin.y < 0
            || i64::from(clip.origin.x) + i64::from(clip.width) > i64::from(dimensions.0)
            || i64::from(clip.origin.y) + i64::from(clip.height) > i64::from(dimensions.1)
        {
            return Err(GraphicsError::InvalidClip);
        }
        Ok(Self {
            dimensions,
            translation,
            clip,
            color: argb,
            stroke_style: StrokeStyle::Solid,
        })
    }

    pub fn set_color(&mut self, rgb: u32) {
        self.color = rgb | 0xff00_0000;
    }

    pub fn set_rgb(&mut self, red: i32, green: i32, blue: i32) -> Result<(), GraphicsError> {
        if [red, green, blue]
            .iter()
            .any(|value| !(0..=255).contains(value))
        {
            return Err(GraphicsError::InvalidColor);
        }
        self.set_color((red as u32) << 16 | (green as u32) << 8 | blue as u32);
        Ok(())
    }

    pub fn set_gray_scale(&mut self, value: i32) -> Result<(), GraphicsError> {
        self.set_rgb(value, value, value)
    }

    /// Nokia DirectGraphics color state shared with the associated Graphics.
    /// Ordinary LCDUI color setters restore full opacity.
    pub fn set_argb_color(&mut self, argb: u32) {
        self.color = argb;
    }

    pub fn alpha(&self) -> u8 {
        (self.color >> 24) as u8
    }

    pub fn translation(&self) -> Point {
        self.translation
    }

    /// Changes the origin without moving the physical clip. Extreme cumulative
    /// translations that cannot represent every target coordinate as i32 are
    /// refused atomically. This bound is project policy, not a Java exception.
    pub fn translate(&mut self, delta: Point) -> Result<(), GraphicsError> {
        let x = i64::from(self.translation.x) + i64::from(delta.x);
        let y = i64::from(self.translation.y) + i64::from(delta.y);
        self.translation = checked_translation(self.dimensions, x, y)?;
        Ok(())
    }

    pub fn clip(&self) -> Region {
        Region {
            x: self.clip.origin.x - self.translation.x,
            y: self.clip.origin.y - self.translation.y,
            width: self.clip.width as i32,
            height: self.clip.height as i32,
        }
    }

    pub fn set_clip(&mut self, region: Region) {
        let bounds = Rect {
            origin: Point { x: 0, y: 0 },
            width: self.dimensions.0,
            height: self.dimensions.1,
        };
        self.clip = intersect(region, self.translation, bounds);
    }

    pub fn clip_rect(&mut self, region: Region) {
        self.clip = intersect(region, self.translation, self.clip);
    }
}

/// An exclusive, synchronous drawing borrow. Rebinding preserves drawing state.
///
/// All writes complete before returning; there are no commands pending in a host
/// renderer. `bind` checks the opaque-target invariant before any mutation.
pub struct Graphics<'a> {
    target: &'a mut Surface,
    state: &'a mut GraphicsState,
}

impl<'a> Graphics<'a> {
    pub fn bind(
        target: &'a mut Surface,
        state: &'a mut GraphicsState,
    ) -> Result<Self, GraphicsError> {
        let graphics = Self::bind_image(target, state)?;
        graphics.require_opaque()
    }

    /// A Canvas viewport starts at the screen origin and may reserve bottom rows.
    pub fn bind_screen(
        target: &'a mut Surface,
        state: &'a mut GraphicsState,
    ) -> Result<Self, GraphicsError> {
        Self::bind_screen_layer(target, state)?.require_opaque()
    }

    /// Rasterizes one screen operation on a transparent straight-ARGB layer.
    pub fn bind_screen_layer(
        target: &'a mut Surface,
        state: &'a mut GraphicsState,
    ) -> Result<Self, GraphicsError> {
        let (width, height) = target.dimensions();
        if state.dimensions.0 != width || state.dimensions.1 > height {
            return Err(GraphicsError::TargetMismatch);
        }
        Ok(Self { target, state })
    }

    fn require_opaque(self) -> Result<Self, GraphicsError> {
        if !self.target.is_known_opaque() {
            if self.target.pixels().iter().any(|pixel| pixel >> 24 != 255) {
                return Err(GraphicsError::NonOpaqueTarget);
            }
            self.target.set_known_opaque(true);
        }
        Ok(self)
    }

    fn bind_image(
        target: &'a mut Surface,
        state: &'a mut GraphicsState,
    ) -> Result<Self, GraphicsError> {
        if target.dimensions() != state.dimensions {
            return Err(GraphicsError::TargetMismatch);
        }
        Ok(Self { target, state })
    }

    pub fn state(&self) -> &GraphicsState {
        self.state
    }

    pub fn state_mut(&mut self) -> &mut GraphicsState {
        self.state
    }

    pub fn fill_rect(&mut self, region: Region) {
        let area = intersect(region, self.state.translation, self.state.clip);
        let color = self.state.color;
        if self.state.alpha() == 255 {
            self.target.fill(area, color);
        } else if self.state.alpha() != 0 {
            let stride = self.target.dimensions().0 as usize;
            let pixels = self.target.pixels_mut_preserving_opacity();
            for y in 0..area.height {
                let start = (area.origin.y as usize + y as usize) * stride + area.origin.x as usize;
                for pixel in &mut pixels[start..start + area.width as usize] {
                    *pixel = source_over(color, *pixel);
                }
            }
        }
    }

    /// One-pixel stroke with both endpoints included for a solid line.
    /// Clipping retains the original line samples and dot phase.
    pub fn draw_line(&mut self, from: Point, to: Point) {
        self.draw_line_wide(
            (i64::from(from.x), i64::from(from.y)),
            (i64::from(to.x), i64::from(to.y)),
        );
    }

    /// Outline occupying width+1 by height+1 pixels. Negative extents
    /// draw nothing; a zero extent collapses to a line or one pixel. Corners
    /// are composited once per call, including with Nokia ARGB colors.
    pub fn draw_rect(&mut self, region: Region) {
        if region.width < 0 || region.height < 0 {
            return;
        }
        let (left, top) = (i64::from(region.x), i64::from(region.y));
        let right = left + i64::from(region.width);
        let bottom = top + i64::from(region.height);
        if region.width == 0 || region.height == 0 {
            self.draw_line_wide((left, top), (right, bottom));
            return;
        }
        self.draw_line_wide((left, top), (right, top));
        self.draw_line_wide((left, bottom), (right, bottom));
        // Skip corners already drawn by the horizontal stroke.
        let skip_right = i64::from(self.state.stroke_style.covers(i64::from(region.width)));
        self.draw_line_samples((left, top), (left, bottom), (1, 1));
        self.draw_line_samples((right, top), (right, bottom), (skip_right, skip_right));
    }
}

/// Reads logical pixels without a Graphics translation, clip, or host filter.
/// Invalid regions or layouts leave the destination array unchanged.
pub fn read_rgb(
    image: &Surface,
    data: &mut [u32],
    layout: RgbLayout,
    region: Region,
) -> Result<(), GraphicsError> {
    read_rgb_with(image, data, layout, region, |destination, source| {
        destination.copy_from_slice(source)
    })
}

fn read_rgb_with<T>(
    image: &Surface,
    data: &mut [T],
    layout: RgbLayout,
    region: Region,
    write_row: impl Fn(&mut [T], &[u32]),
) -> Result<(), GraphicsError> {
    validate_region(image, region)?;
    if i64::from(layout.scanlength).abs() < i64::from(region.width) {
        return Err(GraphicsError::InvalidScanlength);
    }
    if region.width <= 0 || region.height <= 0 {
        return Ok(());
    }
    validate_layout(data.len(), layout, region.width, region.height)?;
    let width = image.dimensions().0;
    for y in 0..region.height {
        let from = (region.y as usize + y as usize) * width as usize + region.x as usize;
        let to = (i64::from(layout.offset) + i64::from(y) * i64::from(layout.scanlength)) as usize;
        write_row(
            &mut data[to..to + region.width as usize],
            &image.pixels()[from..from + region.width as usize],
        );
    }
    Ok(())
}

fn checked_translation(dimensions: (u32, u32), x: i64, y: i64) -> Result<Point, GraphicsError> {
    for (origin, extent) in [(x, dimensions.0), (y, dimensions.1)] {
        if origin > i64::from(i32::MAX) || origin < i64::from(extent) - i64::from(i32::MAX) {
            return Err(GraphicsError::TranslationLimit);
        }
    }
    Ok(Point {
        x: x as i32,
        y: y as i32,
    })
}

fn validate_region(image: &Surface, region: Region) -> Result<(), GraphicsError> {
    let (width, height) = image.dimensions();
    if region.x < 0
        || region.y < 0
        || i64::from(region.x) + i64::from(region.width) > i64::from(width)
        || i64::from(region.y) + i64::from(region.height) > i64::from(height)
    {
        return Err(GraphicsError::InvalidRegion);
    }
    Ok(())
}

fn validate_layout(
    length: usize,
    layout: RgbLayout,
    width: i32,
    height: i32,
) -> Result<(), GraphicsError> {
    let last_row = i64::from(height - 1) * i64::from(layout.scanlength);
    let first = i64::from(layout.offset) + last_row.min(0);
    let last = i64::from(layout.offset) + last_row.max(0) + i64::from(width) - 1;
    if first < 0 || last >= length as i64 {
        return Err(GraphicsError::ArrayBounds);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
