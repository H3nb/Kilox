// SPDX-License-Identifier: GPL-3.0-only
//! Bounded CPU drawing primitives used by the LCDUI bindings.
//!
//! These are Rust operations, not guest `Graphics` or `Image` objects. Targets
//! have logical pixel dimensions; presentation never changes their readback.

use crate::surface::{pixel_count, Point, Rect, Surface};

mod arc;
pub mod image;
pub mod nokia;
mod polygon;
mod rounded_rect;
pub mod text;
mod triangle;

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

/// MIDP 2.0 Sprite transform values, also used by Graphics.drawRegion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ImageTransform {
    None = 0,
    MirrorRot180 = 1,
    Mirror = 2,
    Rot180 = 3,
    MirrorRot270 = 4,
    Rot90 = 5,
    Rot270 = 6,
    MirrorRot90 = 7,
}

impl TryFrom<i32> for ImageTransform {
    type Error = GraphicsError;

    fn try_from(value: i32) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::None),
            1 => Ok(Self::MirrorRot180),
            2 => Ok(Self::Mirror),
            3 => Ok(Self::Rot180),
            4 => Ok(Self::MirrorRot270),
            5 => Ok(Self::Rot90),
            6 => Ok(Self::Rot270),
            7 => Ok(Self::MirrorRot90),
            _ => Err(GraphicsError::InvalidTransform),
        }
    }
}

impl ImageTransform {
    fn dimensions(self, width: u32, height: u32) -> (u32, u32) {
        match self {
            Self::None | Self::Mirror | Self::Rot180 | Self::MirrorRot180 => (width, height),
            Self::MirrorRot270 | Self::Rot90 | Self::Rot270 | Self::MirrorRot90 => (height, width),
        }
    }

    pub fn source_pixel(self, x: u32, y: u32, width: u32, height: u32) -> (u32, u32) {
        match self {
            Self::None => (x, y),
            Self::Mirror => (width - 1 - x, y),
            Self::Rot180 => (width - 1 - x, height - 1 - y),
            Self::MirrorRot180 => (x, height - 1 - y),
            Self::Rot90 => (y, height - 1 - x),
            Self::Rot270 => (width - 1 - y, x),
            Self::MirrorRot90 => (width - 1 - y, height - 1 - x),
            Self::MirrorRot270 => (y, x),
        }
    }
}

/// A validated image anchor: one horizontal and one vertical MIDP flag.
/// Zero is accepted as TOP | LEFT; BASELINE is invalid for images.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageAnchor(i32);

impl ImageAnchor {
    const HORIZONTAL: i32 = 1 | 4 | 8;
    const VERTICAL: i32 = 2 | 16 | 32;

    pub const TOP_LEFT: Self = Self(16 | 4);

    fn offsets(self, width: u32, height: u32) -> (i64, i64) {
        let x = match self.0 & Self::HORIZONTAL {
            1 => width / 2,
            8 => width,
            _ => 0,
        };
        let y = match self.0 & Self::VERTICAL {
            2 => height / 2,
            32 => height,
            _ => 0,
        };
        (i64::from(x), i64::from(y))
    }
}

impl TryFrom<i32> for ImageAnchor {
    type Error = GraphicsError;

    fn try_from(value: i32) -> Result<Self, Self::Error> {
        if value == 0 {
            return Ok(Self::TOP_LEFT);
        }
        if value & !(Self::HORIZONTAL | Self::VERTICAL) != 0
            || !matches!(value & Self::HORIZONTAL, 1 | 4 | 8)
            || !matches!(value & Self::VERTICAL, 2 | 16 | 32)
        {
            return Err(GraphicsError::InvalidAnchor);
        }
        Ok(Self(value))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphicsError {
    TargetMismatch,
    InvalidDimensions,
    InvalidClip,
    NonOpaqueTarget,
    TranslationLimit,
    InvalidRegion,
    InvalidScanlength,
    InvalidTransform,
    InvalidAnchor,
    InvalidColor,
    ImmutableImage,
    UnsupportedAlphaCopy,
    ArrayBounds,
}

impl std::fmt::Display for GraphicsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::TargetMismatch => "drawing state belongs to different target dimensions",
            Self::InvalidDimensions => {
                "drawing target dimensions exceed the pixel budget or are zero"
            }
            Self::InvalidClip => "physical clip is outside the drawing target",
            Self::NonOpaqueTarget => "LCDUI drawing requires an opaque destination",
            Self::TranslationLimit => "translation exceeds the bounded drawing coordinate range",
            Self::InvalidRegion => "source region is invalid for the image",
            Self::InvalidScanlength => "readback rows must not overlap",
            Self::InvalidTransform => "unknown image transform",
            Self::InvalidAnchor => "invalid image anchor flags",
            Self::InvalidColor => "color component is outside 0..255",
            Self::ImmutableImage => "immutable images cannot be drawing destinations",
            Self::UnsupportedAlphaCopy => "copyArea with a nonopaque source is unsupported",
            Self::ArrayBounds => "RGB layout exceeds the array",
        })
    }
}

impl std::error::Error for GraphicsError {}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum StrokeStyle {
    #[default]
    Solid = 0,
    Dotted = 1,
}

impl StrokeStyle {
    fn covers(self, position: i64) -> bool {
        self == Self::Solid || position % 2 == 0
    }
}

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

    fn draw_line_wide(&mut self, from: (i64, i64), to: (i64, i64)) {
        self.draw_line_samples(from, to, (0, 0));
    }

    fn draw_line_samples(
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
        if region.width < 0 || region.height < 0 {
            return Err(GraphicsError::InvalidRegion);
        }
        validate_region(image, region)?;
        if region.width == 0 || region.height == 0 {
            return Ok(());
        }
        let (width, height) = transform.dimensions(region.width as u32, region.height as u32);
        let (anchor_x, anchor_y) = anchor.offsets(width, height);
        let origin = (
            i64::from(destination.x) + i64::from(self.state.translation.x) - anchor_x,
            i64::from(destination.y) + i64::from(self.state.translation.y) - anchor_y,
        );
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

struct RasterLine {
    from: (i64, i64),
    to: (i64, i64),
    steep: bool,
}

impl RasterLine {
    fn new(mut from: (i64, i64), mut to: (i64, i64)) -> Self {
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

    fn minor(&self, major: i64) -> i64 {
        let length = (self.to.0 - self.from.0) as u128;
        let rise = self.to.1.abs_diff(self.from.1) as u128;
        let step = (major - self.from.0) as u128;
        let offset = (rise * step + length / 2).checked_div(length).unwrap_or(0);
        let sign = if self.to.1 < self.from.1 { -1 } else { 1 };
        self.from.1 + sign * offset as i64
    }

    fn contains(&self, point: (i64, i64)) -> bool {
        let (major, minor) = if self.steep {
            (point.1, point.0)
        } else {
            point
        };
        (self.from.0..=self.to.0).contains(&major) && self.minor(major) == minor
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

fn intersect(region: Region, translation: Point, bounds: Rect) -> Rect {
    intersect_bounds(
        (
            i64::from(region.x) + i64::from(translation.x),
            i64::from(region.y) + i64::from(translation.y),
        ),
        (region.width.max(0) as u32, region.height.max(0) as u32),
        bounds,
    )
}

fn intersect_bounds(origin: (i64, i64), size: (u32, u32), bounds: Rect) -> Rect {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn full_clip() -> Rect {
        Rect {
            origin: Point { x: 0, y: 0 },
            width: 3,
            height: 2,
        }
    }

    #[test]
    fn drawing_parts_reconstruct_translated_clips_and_preserve_all_argb_bits() {
        let target = Surface::new(3, 2, 0xffff_ffff).unwrap();
        let mut state = GraphicsState::new(&target);
        state.translate(Point { x: 1, y: -1 }).unwrap();
        state.set_clip(Region {
            x: 0,
            y: 0,
            width: 2,
            height: 4,
        });
        assert_eq!(state.target_dimensions(), (3, 2));
        assert_eq!(
            state.physical_clip(),
            Rect {
                origin: Point { x: 1, y: 0 },
                width: 2,
                height: 2
            }
        );
        for argb in [0, 0x8012_3456, u32::MAX] {
            state.set_argb_color(argb);
            let restored = GraphicsState::from_parts(
                state.target_dimensions(),
                state.translation(),
                state.physical_clip(),
                argb,
            )
            .unwrap();
            assert_eq!(restored, state);
            assert_eq!(restored.color(), argb & 0x00ff_ffff);
            assert_eq!(restored.alpha(), (argb >> 24) as u8);
        }
        for clip in [
            Rect {
                origin: Point { x: 3, y: 2 },
                width: 0,
                height: 0,
            },
            Rect {
                origin: Point { x: 3, y: 0 },
                width: 0,
                height: 2,
            },
        ] {
            let mut restored = GraphicsState::from_parts(
                (3, 2),
                Point {
                    x: i32::MAX,
                    y: i32::MAX,
                },
                clip,
                0,
            )
            .unwrap();
            assert_eq!(restored.physical_clip(), clip);
            restored.set_clip(restored.clip());
            assert_eq!(restored.physical_clip(), clip);
        }
    }

    #[test]
    fn restored_translation_uses_the_same_boundaries_as_translate() {
        let target = Surface::new(3, 2, 0).unwrap();
        for translation in [
            Point { x: 0, y: 0 },
            Point {
                x: i32::MAX,
                y: i32::MAX,
            },
            Point {
                x: 3 - i32::MAX,
                y: 2 - i32::MAX,
            },
        ] {
            let mut live = GraphicsState::new(&target);
            live.translate(translation).unwrap();
            let restored =
                GraphicsState::from_parts((3, 2), translation, full_clip(), 0xff00_0000).unwrap();
            assert_eq!(restored, live);
        }
        for translation in [
            Point {
                x: 2 - i32::MAX,
                y: 0,
            },
            Point {
                x: 0,
                y: 1 - i32::MAX,
            },
        ] {
            let mut live = GraphicsState::new(&target);
            assert_eq!(
                live.translate(translation),
                Err(GraphicsError::TranslationLimit)
            );
            assert_eq!(
                GraphicsState::from_parts((3, 2), translation, full_clip(), 0),
                Err(GraphicsError::TranslationLimit)
            );
        }
    }

    #[test]
    fn drawing_parts_reject_invalid_dimensions_and_noncanonical_physical_clips() {
        let translation = Point { x: 0, y: 0 };
        for dimensions in [(0, 2), (u32::MAX, u32::MAX), (1, 1_048_577)] {
            assert_eq!(
                GraphicsState::from_parts(dimensions, translation, full_clip(), 0),
                Err(GraphicsError::InvalidDimensions)
            );
        }
        for clip in [
            Rect {
                origin: Point { x: -1, y: 0 },
                width: 0,
                height: 0,
            },
            Rect {
                origin: Point { x: 0, y: -1 },
                width: 0,
                height: 0,
            },
            Rect {
                origin: Point { x: 4, y: 0 },
                width: 0,
                height: 0,
            },
            Rect {
                origin: Point { x: 3, y: 0 },
                width: 1,
                height: 0,
            },
            Rect {
                origin: Point { x: 0, y: 2 },
                width: 0,
                height: 1,
            },
            Rect {
                origin: Point {
                    x: i32::MAX,
                    y: i32::MAX,
                },
                width: u32::MAX,
                height: u32::MAX,
            },
        ] {
            assert_eq!(
                GraphicsState::from_parts((3, 2), translation, clip, 0),
                Err(GraphicsError::InvalidClip)
            );
        }
        let maximum = GraphicsState::from_parts(
            (1, 1_048_576),
            translation,
            Rect {
                origin: translation,
                width: 1,
                height: 1_048_576,
            },
            0,
        )
        .unwrap();
        assert_eq!(maximum.target_dimensions(), (1, 1_048_576));
    }

    #[test]
    fn source_over_opaque_fast_path_matches_general_formula_bit_for_bit() {
        fn general_opaque(src_ch: u32, dst_ch: u32, alpha: u32) -> u32 {
            let dst_weight = 255 * (255 - alpha);
            let alpha_num = alpha * 255 + dst_weight;
            (src_ch * alpha * 255 + dst_ch * dst_weight + alpha_num / 2) / alpha_num
        }

        // Verify across the entire 0..=65025 weighted-sum range and representative triples.
        for sum in 0..=65_025u32 {
            let t = sum + 128;
            let fast = (t + (t >> 8)) >> 8;
            let exact = (sum * 255 + 32_512) / 65_025;
            assert_eq!(fast, exact, "mismatch at weighted sum {sum}");
        }
        for alpha in [1u32, 2, 127, 128, 253, 254] {
            for src_ch in [0u32, 1, 63, 127, 128, 192, 254, 255] {
                for dst_ch in [0u32, 1, 63, 127, 128, 192, 254, 255] {
                    let src = (alpha << 24) | (src_ch << 16) | (src_ch << 8) | src_ch;
                    let dst = 0xff00_0000 | (dst_ch << 16) | (dst_ch << 8) | dst_ch;
                    let actual = source_over(src, dst);
                    let expected_ch = general_opaque(src_ch, dst_ch, alpha);
                    let expected =
                        0xff00_0000 | (expected_ch << 16) | (expected_ch << 8) | expected_ch;
                    assert_eq!(actual, expected);
                }
            }
        }
    }
}
