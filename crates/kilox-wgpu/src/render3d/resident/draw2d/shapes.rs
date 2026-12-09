// SPDX-License-Identifier: GPL-3.0-only
use kilox_host::{draw2d::Region, Point, Shape2d};

use super::super::super::geometry::Area;
use super::Prepared;

#[derive(Clone, Copy)]
pub(in crate::render3d::resident) struct Bounds {
    left: i64,
    top: i64,
    right: i64,
    bottom: i64,
}

impl Bounds {
    pub(in crate::render3d::resident) fn from_size(
        (left, top): (i64, i64),
        width: i64,
        height: i64,
    ) -> Self {
        Self {
            left,
            top,
            right: left + width,
            bottom: top + height,
        }
    }

    fn enclosing(vertices: &[(i64, i64)]) -> Self {
        let mut left = i64::MAX;
        let mut top = i64::MAX;
        let mut right = i64::MIN;
        let mut bottom = i64::MIN;
        for &(x, y) in vertices {
            left = left.min(x);
            top = top.min(y);
            right = right.max(x);
            bottom = bottom.max(y);
        }
        Self {
            left,
            top,
            right: right + 1,
            bottom: bottom + 1,
        }
    }

    pub(in crate::render3d::resident) fn clip(self, clip: Area) -> Option<Area> {
        let x = self.left.max(i64::from(clip.x));
        let y = self.top.max(i64::from(clip.y));
        let right = self.right.min(i64::from(clip.x) + i64::from(clip.width));
        let bottom = self.bottom.min(i64::from(clip.y) + i64::from(clip.height));
        (x < right && y < bottom).then(|| Area {
            x: x as u32,
            y: y as u32,
            width: (right - x) as u32,
            height: (bottom - y) as u32,
        })
    }

    fn words(self) -> [f32; 4] {
        [
            self.left as f32,
            self.top as f32,
            (self.right - self.left) as f32,
            (self.bottom - self.top) as f32,
        ]
    }

    fn precise(self) -> bool {
        // Keep subpixels exactly representable even when the guest translates
        // very large coordinates. The integer CPU rasterizer handles far geometry.
        [self.left, self.top, self.right, self.bottom]
            .into_iter()
            .all(|v| v.abs() <= 8192)
    }
}

pub(super) fn box_bounds(region: Region, translation: Point, inclusive: bool) -> Bounds {
    let extra = i64::from(inclusive);
    Bounds::from_size(
        (
            i64::from(region.x) + i64::from(translation.x),
            i64::from(region.y) + i64::from(translation.y),
        ),
        i64::from(region.width) + extra,
        i64::from(region.height) + extra,
    )
}

pub(super) fn shape_command<'a>(
    clip: Area,
    shape: Shape2d,
    tr: Point,
    color: u32,
    dotted: bool,
) -> Option<Prepared<'a>> {
    if color >> 24 == 0 {
        return Some(Prepared::Empty);
    }
    let zero = [0.0; 4];
    let (bounds, mode, flags, box_params, detail) = match shape {
        Shape2d::FillRect(region) | Shape2d::DrawRect(region) => {
            let stroke = matches!(shape, Shape2d::DrawRect(_));
            let bounds = box_bounds(region, tr, stroke);
            (
                bounds,
                4 + u32::from(stroke),
                u32::from(dotted),
                bounds.words(),
                zero,
            )
        }
        Shape2d::DrawLine { from, to } => {
            let points = translated([from, to], tr);
            (
                Bounds::enclosing(&points),
                6,
                u32::from(dotted),
                line_words(points),
                zero,
            )
        }
        Shape2d::FillTriangle(points) | Shape2d::DrawTriangle(points) => {
            let [a, b, c] = translated(points, tr);
            (
                Bounds::enclosing(&[a, b, c]),
                7,
                u32::from(matches!(shape, Shape2d::FillTriangle(_))),
                line_words([a, b]),
                [c.0 as f32 + 0.5, c.1 as f32 + 0.5, 0.0, 0.0],
            )
        }
        Shape2d::FillRoundRect {
            region,
            arc_width,
            arc_height,
        }
        | Shape2d::DrawRoundRect {
            region,
            arc_width,
            arc_height,
        } => {
            let stroke = matches!(shape, Shape2d::DrawRoundRect { .. });
            let bounds = box_bounds(region, tr, stroke);
            let rx = arc_width.max(0).min(region.width.max(0));
            let ry = arc_height.max(0).min(region.height.max(0));
            if rx == 0 || ry == 0 {
                (
                    bounds,
                    4 + u32::from(stroke),
                    u32::from(dotted),
                    bounds.words(),
                    zero,
                )
            } else {
                if stroke && dotted {
                    return None;
                }
                (
                    bounds,
                    8 + u32::from(stroke),
                    0,
                    bounds.words(),
                    [rx as f32 * 0.5, ry as f32 * 0.5, 0.0, 0.0],
                )
            }
        }
        Shape2d::FillArc {
            region,
            start_angle,
            arc_angle,
        }
        | Shape2d::DrawArc {
            region,
            start_angle,
            arc_angle,
        } => {
            if arc_angle == 0 {
                return Some(Prepared::Empty);
            }
            let stroke = matches!(shape, Shape2d::DrawArc { .. });
            if stroke
                && (dotted
                    || region.width == 0
                    || region.height == 0
                    || arc_angle.unsigned_abs() < 360)
            {
                // Preserve the CPU's explicit endpoints and dotted phase for partial outlines.
                return None;
            }
            let bounds = box_bounds(region, tr, stroke);
            let (flags, rays) = sector(start_angle, arc_angle);
            (bounds, 10 + u32::from(stroke), flags, bounds.words(), rays)
        }
        _ => return None,
    };
    let Some(area) = bounds.clip(clip) else {
        return Some(Prepared::Empty);
    };
    if mode != 4 && !bounds.precise() {
        return None;
    }
    Some(Prepared::Shape {
        area,
        params: command_words(mode, flags, color, box_params, detail),
    })
}

pub(super) fn command_words(
    mode: u32,
    flags: u32,
    color: u32,
    bounds: [f32; 4],
    detail: [f32; 4],
) -> [u32; 16] {
    let mut params = [0; 16];
    params[..4].copy_from_slice(&[0, mode, color, flags]);
    params[4..8].copy_from_slice(&bounds.map(f32::to_bits));
    params[8..12].copy_from_slice(&detail.map(f32::to_bits));
    params
}

fn translated<const N: usize>(vertices: [Point; N], tr: Point) -> [(i64, i64); N] {
    vertices.map(|point| {
        (
            i64::from(point.x) + i64::from(tr.x),
            i64::from(point.y) + i64::from(tr.y),
        )
    })
}

fn line_words([a, b]: [(i64, i64); 2]) -> [f32; 4] {
    [
        a.0 as f32 + 0.5,
        a.1 as f32 + 0.5,
        b.0 as f32 + 0.5,
        b.1 as f32 + 0.5,
    ]
}

fn sector(start: i32, sweep: i32) -> (u32, [f32; 4]) {
    if sweep.unsigned_abs() >= 360 {
        return (0, [0.0; 4]);
    }
    let start = i64::from(start);
    let end = start + i64::from(sweep);
    let ray = |angle: i64| match angle.rem_euclid(360) {
        0 => [1.0, 0.0],
        90 => [0.0, 1.0],
        180 => [-1.0, 0.0],
        270 => [0.0, -1.0],
        degrees => {
            let (sin, cos) = (degrees as f64).to_radians().sin_cos();
            [cos as f32, sin as f32]
        }
    };
    let [a, b] = ray(start.min(end));
    let [c, d] = ray(start.max(end));
    (1 + u32::from(sweep.unsigned_abs() > 180), [a, b, c, d])
}
