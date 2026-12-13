// SPDX-License-Identifier: GPL-3.0-only
//! Watertight half-space triangle, line, and point software rasterizer.

mod fast;
mod fragment;
mod primitives;
mod tile;
mod triangle;

use crate::clip::ClipVertex;
use crate::texture::CachedTexture;
use kilox_host::{Rect, TextureUnitState, Viewport3d, MAX_TEX_UNITS};

pub(crate) use primitives::{rasterize_line, rasterize_point};
pub(crate) use triangle::rasterize_triangle;

pub(crate) type BoundTextures<'a> =
    [Option<(&'a TextureUnitState, &'a CachedTexture)>; MAX_TEX_UNITS];

#[derive(Debug, Clone, Copy)]
pub(crate) struct ScreenVertex {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub inv_w: f64,
    pub eye_depth: f32,
    pub color: [f32; 4],
    pub tex_coords: [[f32; 3]; MAX_TEX_UNITS],
}

impl ScreenVertex {
    pub fn from_clip(v: &ClipVertex, viewport: &Viewport3d, use_back_color: bool) -> Self {
        let inv_w = f64::from(v.clip[3]).recip();
        let [ndc_x, ndc_y, ndc_z] = [v.clip[0], v.clip[1], v.clip[2]]
            .map(|coordinate| (f64::from(coordinate) * inv_w) as f32);
        let x = viewport.x as f32 + (ndc_x * 0.5 + 0.5) * viewport.width as f32;
        let y = viewport.y as f32 + (0.5 - ndc_y * 0.5) * viewport.height as f32;
        let z =
            viewport.min_depth + (ndc_z * 0.5 + 0.5) * (viewport.max_depth - viewport.min_depth);
        Self {
            x,
            y,
            z,
            inv_w,
            eye_depth: v.eye_depth,
            color: if use_back_color {
                v.back_color
            } else {
                v.color
            },
            tex_coords: v.tex_coords,
        }
    }
}

pub(crate) struct RasterTarget<'a> {
    pub width: u32,
    pub height: u32,
    pub color: &'a mut [u32],
    pub depth: Option<&'a mut [u32]>,
    pub clip: Rect,
    pub force_reference: bool,
}

#[inline]
pub(crate) fn edge_function(ax: f32, ay: f32, bx: f32, by: f32, px: f32, py: f32) -> f32 {
    (bx - ax) * (py - ay) - (by - ay) * (px - ax)
}

#[inline]
pub(super) fn is_top_left(ax: f32, ay: f32, bx: f32, by: f32) -> bool {
    (by < ay) || (by == ay && bx > ax)
}

/// Linear screen-space attribute plane `value(x_rel, y_rel) = origin + dx * x_rel + dy * y_rel`.
#[derive(Clone, Copy, Default)]
pub(super) struct Plane {
    pub origin: f32,
    pub dx: f32,
    pub dy: f32,
}

impl Plane {
    #[inline]
    pub fn eval(self, x_rel: f32, y_rel: f32) -> f32 {
        self.origin + self.dx * x_rel + self.dy * y_rel
    }

    #[inline]
    pub fn is_finite(self) -> bool {
        self.origin.is_finite() && self.dx.is_finite() && self.dy.is_finite()
    }
}

/// Canonicalized directed triangle edge for watertight top-left half-space testing.
///
/// Anchoring every edge at `min(a, b)` guarantees that shared opposite edges `(a -> b)`
/// and `(b -> a)` produce bit-for-bit negated values at every pixel and tile corner.
#[derive(Clone, Copy)]
pub(super) struct Edge {
    origin_x: f32,
    origin_y: f32,
    pub dx: f32,
    pub dy: f32,
    negate: bool,
    pub top_left: bool,
    min_dx: f32,
    min_dy: f32,
    max_dx: f32,
    max_dy: f32,
}

impl Edge {
    #[inline]
    pub fn new(ax: f32, ay: f32, bx: f32, by: f32) -> Self {
        let dx = ay - by;
        let dy = bx - ax;
        let (origin_x, origin_y, negate) = if (ax, ay) <= (bx, by) {
            (ax, ay, false)
        } else {
            (bx, by, true)
        };
        Self {
            origin_x,
            origin_y,
            dx,
            dy,
            negate,
            top_left: is_top_left(ax, ay, bx, by),
            min_dx: if dx < 0.0 { 3.0 * dx } else { 0.0 },
            min_dy: if dy < 0.0 { 3.0 * dy } else { 0.0 },
            max_dx: if dx > 0.0 { 3.0 * dx } else { 0.0 },
            max_dy: if dy > 0.0 { 3.0 * dy } else { 0.0 },
        }
    }

    #[inline]
    pub fn eval(self, px: f32, py: f32) -> f32 {
        if !self.negate {
            self.dy * (py - self.origin_y) + self.dx * (px - self.origin_x)
        } else {
            -((-self.dy) * (py - self.origin_y) + (-self.dx) * (px - self.origin_x))
        }
    }

    #[inline]
    pub fn is_inside(self, e: f32) -> bool {
        if self.top_left {
            e >= 0.0
        } else {
            e > 0.0
        }
    }

    #[inline]
    pub fn rejects_tile(self, e00: f32) -> bool {
        !self.is_inside((e00 + self.max_dy) + self.max_dx)
    }

    #[inline]
    pub fn accepts_tile(self, e00: f32) -> bool {
        self.is_inside((e00 + self.min_dy) + self.min_dx)
    }
}

#[inline]
pub(super) fn safe_recip(inv_w: f32) -> f32 {
    if inv_w > 0.0 && inv_w.is_finite() {
        1.0 / inv_w
    } else {
        1.0
    }
}

#[inline]
pub(super) fn perspective_lod(
    u: f32,
    v: f32,
    w: f32,
    s: Plane,
    t: Plane,
    inv_w: Plane,
    extent: [f32; 2],
) -> f32 {
    let dux = (s.dx - u * inv_w.dx) * extent[0] * w;
    let dvx = (t.dx - v * inv_w.dx) * extent[1] * w;
    let duy = (s.dy - u * inv_w.dy) * extent[0] * w;
    let dvy = (t.dy - v * inv_w.dy) * extent[1] * w;
    0.5 * (dux * dux + dvx * dvx).max(duy * duy + dvy * dvy).log2()
}

#[inline]
pub(super) fn perspective_weights<const N: usize>(
    barycentric: [f32; N],
    inv_w: [f64; N],
) -> ([f32; N], f64) {
    let weighted: [f64; N] = std::array::from_fn(|i| f64::from(barycentric[i]) * inv_w[i]);
    let sum = weighted.iter().sum::<f64>();
    let inverse = sum.recip();
    (weighted.map(|weight| (weight * inverse) as f32), sum)
}

#[inline]
pub(super) fn project_uv([s, t, q]: [f32; 3]) -> [f32; 2] {
    // The API leaves division by zero undefined. Keep a finite sampling path.
    if q != 1.0 && q.is_finite() && q != 0.0 {
        [s / q, t / q]
    } else {
        [s, t]
    }
}

pub(super) enum TextureLod {
    Fixed(f32),
    Projective {
        dx: [f64; 3],
        dy: [f64; 3],
        extent: [f64; 2],
    },
}

impl TextureLod {
    pub(super) fn new(texture: &CachedTexture, dx: [f64; 3], dy: [f64; 3], q: f64) -> Self {
        let base = &texture.levels[0];
        let lod = Self::Projective {
            dx,
            dy,
            extent: [f64::from(base.width), f64::from(base.height)],
        };
        if dx[2] == 0.0 && dy[2] == 0.0 {
            Self::Fixed(lod.at([0.0; 2], q))
        } else {
            lod
        }
    }

    #[inline]
    pub(super) fn at(&self, uv: [f32; 2], q: f64) -> f32 {
        match *self {
            Self::Fixed(lod) => lod,
            Self::Projective { dx, dy, extent } if q != 0.0 && q.is_finite() => {
                // The quotient rule gives d(S/Q) = (dS - (S/Q)*dQ)/Q.
                let magnitude = |[ds, dt, dq]: [f64; 3]| {
                    let du = (ds - f64::from(uv[0]) * dq) * extent[0] / q;
                    let dv = (dt - f64::from(uv[1]) * dq) * extent[1] / q;
                    du * du + dv * dv
                };
                (0.5 * magnitude(dx).max(magnitude(dy)).log2()) as f32
            }
            _ => 0.0,
        }
    }
}
