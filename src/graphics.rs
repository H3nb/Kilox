// SPDX-License-Identifier: GPL-3.0-only
//! Bounded CPU drawing primitives for a future LCDUI binding.
//!
//! These are Rust operations, not guest `Graphics` or `Image` objects. Targets
//! have logical pixel dimensions; presentation never changes their readback.

use crate::surface::{Point, Rect, Surface};

/// Signed extents preserve the empty-rectangle behavior of LCDUI operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RgbLayout {
    pub offset: i32,
    pub scanlength: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphicsError {
    TargetMismatch,
    NonOpaqueTarget,
    TranslationLimit,
    InvalidRegion,
    InvalidScanlength,
    ArrayBounds,
}

impl std::fmt::Display for GraphicsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::TargetMismatch => "drawing state belongs to different target dimensions",
            Self::NonOpaqueTarget => "LCDUI drawing requires an opaque destination",
            Self::TranslationLimit => "translation exceeds the bounded drawing coordinate range",
            Self::InvalidRegion => "readback region exceeds the image",
            Self::InvalidScanlength => "readback rows must not overlap",
            Self::ArrayBounds => "RGB layout exceeds the array",
        })
    }
}

impl std::error::Error for GraphicsError {}

/// Logical drawing state retained independently of a temporary target borrow.
///
/// The initial color is black, origin is zero, and clip is the whole target.
/// The embedding owns target identity and any eventual state encoding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphicsState {
    dimensions: (u32, u32),
    translation: Point,
    clip: Rect,
    color: u32,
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
            color: 0,
        }
    }

    pub fn color(&self) -> u32 {
        self.color
    }

    pub fn set_color(&mut self, rgb: u32) {
        self.color = rgb & 0x00ff_ffff;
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
        for (origin, extent) in [(x, self.dimensions.0), (y, self.dimensions.1)] {
            if origin > i64::from(i32::MAX) || origin < i64::from(extent) - i64::from(i32::MAX) {
                return Err(GraphicsError::TranslationLimit);
            }
        }
        self.translation = Point {
            x: x as i32,
            y: y as i32,
        };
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
        if target.dimensions() != state.dimensions {
            return Err(GraphicsError::TargetMismatch);
        }
        if target.pixels().iter().any(|pixel| pixel >> 24 != 255) {
            return Err(GraphicsError::NonOpaqueTarget);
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
        self.target.fill(area, 0xff00_0000 | self.state.color);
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
        let target = self.target.pixels_mut();
        for y in 0..area.height {
            let from = i64::from(layout.offset)
                + source_x
                + (source_y + i64::from(y)) * i64::from(layout.scanlength);
            let to = (area.origin.y as usize + y as usize) * stride + area.origin.x as usize;
            for x in 0..area.width as usize {
                let source = data[from as usize + x];
                target[to + x] = if process_alpha {
                    source_over(source, target[to + x])
                } else {
                    source | 0xff00_0000
                };
            }
        }
        Ok(())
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
    let (width, height) = image.dimensions();
    if region.x < 0
        || region.y < 0
        || i64::from(region.x) + i64::from(region.width) > i64::from(width)
        || i64::from(region.y) + i64::from(region.height) > i64::from(height)
    {
        return Err(GraphicsError::InvalidRegion);
    }
    if region.width <= 0 || region.height <= 0 {
        return Ok(());
    }
    if i64::from(layout.scanlength).abs() < i64::from(region.width) {
        return Err(GraphicsError::InvalidScanlength);
    }
    validate_layout(data.len(), layout, region.width, region.height)?;
    for y in 0..region.height {
        let from = (region.y as usize + y as usize) * width as usize + region.x as usize;
        let to = (i64::from(layout.offset) + i64::from(y) * i64::from(layout.scanlength)) as usize;
        data[to..to + region.width as usize]
            .copy_from_slice(&image.pixels()[from..from + region.width as usize]);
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

fn intersect(region: Region, translation: Point, bounds: Rect) -> Rect {
    fn span(start: i32, length: i32, translation: i32, origin: i32, extent: u32) -> (i32, u32) {
        let first = i64::from(origin);
        let last = first + i64::from(extent);
        let start = i64::from(start) + i64::from(translation);
        let end = start + i64::from(length.max(0));
        let clipped_start = start.clamp(first, last);
        let clipped_end = end.clamp(first, last).max(clipped_start);
        (clipped_start as i32, (clipped_end - clipped_start) as u32)
    }
    let (x, width) = span(
        region.x,
        region.width,
        translation.x,
        bounds.origin.x,
        bounds.width,
    );
    let (y, height) = span(
        region.y,
        region.height,
        translation.y,
        bounds.origin.y,
        bounds.height,
    );
    Rect {
        origin: Point { x, y },
        width,
        height,
    }
}

fn source_over(source: u32, destination: u32) -> u32 {
    let alpha = source >> 24;
    let mut result = 0xff00_0000;
    for shift in [0, 8, 16] {
        let source_channel = (source >> shift) & 255;
        let destination_channel = (destination >> shift) & 255;
        // Deterministic nearest-integer channel rounding is project policy.
        let channel = (source_channel * alpha + destination_channel * (255 - alpha) + 127) / 255;
        result |= channel << shift;
    }
    result
}
