// SPDX-License-Identifier: GPL-3.0-only
//! Borrowed, synchronous 2D commands for a resident logical screen.

use crate::{Point, Rect, Surface};

#[cfg(test)]
mod tests;

/// Signed extents preserve LCDUI's empty and degenerate primitive behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Shape2d {
    FillRect(Region),
    DrawRect(Region),
    DrawLine {
        from: Point,
        to: Point,
    },
    FillRoundRect {
        region: Region,
        arc_width: i32,
        arc_height: i32,
    },
    DrawRoundRect {
        region: Region,
        arc_width: i32,
        arc_height: i32,
    },
    FillArc {
        region: Region,
        start_angle: i32,
        arc_angle: i32,
    },
    DrawArc {
        region: Region,
        start_angle: i32,
        arc_angle: i32,
    },
    FillTriangle([Point; 3]),
    DrawTriangle([Point; 3]),
}

/// Reflection is horizontal in source space, before clockwise rotation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ImageTransform2d {
    Identity,
    Rotate90,
    Rotate180,
    Rotate270,
    Mirror,
    MirrorRotate90,
    MirrorRotate180,
    MirrorRotate270,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FontFace2d {
    System,
    Monospace,
    Proportional,
}

/// Logical font selection and metrics resolved by the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FontSpec {
    pub face: FontFace2d,
    pub height: u8,
    pub baseline: u8,
    pub bold: bool,
    pub italic: bool,
    pub underlined: bool,
}

/// All clips are in logical screen coordinates. Color is straight ARGB with
/// source-over compositing. Sources are valid only during submission, so a
/// backend must consume or upload them before returning.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub enum DrawCommand2d<'a> {
    Shape {
        shape: Shape2d,
        /// Add to shape coordinates with wide arithmetic before clipping.
        translation: Point,
        clip: Rect,
        color: u32,
        stroke_dotted: bool,
    },
    BlitSurface {
        image: &'a Surface,
        source: Rect,
        transform: ImageTransform2d,
        /// Top-left of the transformed region before destination clipping.
        top_left: Point,
        clip: Rect,
        /// Optional `(owner_id, revision)` identity for static GPU sprite caching.
        cache_key: Option<(u64, u64)>,
    },
    DrawText {
        units: &'a [u16],
        font: FontSpec,
        /// Fully translated position after resolving the logical text anchor.
        top_left: Point,
        clip: Rect,
        color: u32,
    },
    Polygon {
        vertices: &'a [Point],
        filled: bool,
        /// Add to vertex coordinates with wide arithmetic before clipping.
        translation: Point,
        clip: Rect,
        color: u32,
    },
}
