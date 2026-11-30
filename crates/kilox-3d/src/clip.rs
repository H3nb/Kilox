// SPDX-License-Identifier: GPL-3.0-only
//! Homogeneous clip-space Sutherland-Hodgman frustum clipping for triangles and lines.

use kilox_host::MAX_TEX_UNITS;

const CLIP_W_EPSILON: f32 = 1e-6;

/// Clip-space vertex carrying interpolated attributes prior to perspective division.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ClipVertex {
    pub clip: [f32; 4],
    /// Eye-space `-z` distance (positive in front of camera) for fog evaluation.
    pub eye_depth: f32,
    /// Front-facing primary RGBA color in `[0.0, 1.0]`.
    pub color: [f32; 4],
    /// Back-facing primary RGBA color (used when `two_sided_lighting` is active).
    pub back_color: [f32; 4],
    pub tex_coords: [[f32; 2]; MAX_TEX_UNITS],
}

impl ClipVertex {
    pub fn lerp(a: &Self, b: &Self, t: f32) -> Self {
        let mut tex_coords = [[0.0f32; 2]; MAX_TEX_UNITS];
        for (unit, dst) in tex_coords.iter_mut().enumerate() {
            *dst = [
                a.tex_coords[unit][0] + (b.tex_coords[unit][0] - a.tex_coords[unit][0]) * t,
                a.tex_coords[unit][1] + (b.tex_coords[unit][1] - a.tex_coords[unit][1]) * t,
            ];
        }
        Self {
            clip: [
                a.clip[0] + (b.clip[0] - a.clip[0]) * t,
                a.clip[1] + (b.clip[1] - a.clip[1]) * t,
                a.clip[2] + (b.clip[2] - a.clip[2]) * t,
                a.clip[3] + (b.clip[3] - a.clip[3]) * t,
            ],
            eye_depth: a.eye_depth + (b.eye_depth - a.eye_depth) * t,
            color: lerp4(a.color, b.color, t),
            back_color: lerp4(a.back_color, b.back_color, t),
            tex_coords,
        }
    }
}

#[inline]
fn lerp4(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

#[derive(Clone, Copy)]
enum ClipPlane {
    WPositive,
    Left,
    Right,
    Bottom,
    Top,
    Near,
    Far,
}

const ALL_PLANES: [ClipPlane; 7] = [
    ClipPlane::WPositive,
    ClipPlane::Near,
    ClipPlane::Far,
    ClipPlane::Left,
    ClipPlane::Right,
    ClipPlane::Bottom,
    ClipPlane::Top,
];

#[inline]
fn plane_distance(v: &ClipVertex, plane: ClipPlane) -> f32 {
    let [x, y, z, w] = v.clip;
    match plane {
        ClipPlane::WPositive => w - CLIP_W_EPSILON,
        ClipPlane::Left => w + x,
        ClipPlane::Right => w - x,
        ClipPlane::Bottom => w + y,
        ClipPlane::Top => w - y,
        ClipPlane::Near => w + z,
        ClipPlane::Far => w - z,
    }
}

/// Returns `true` if a single clip-space point lies completely inside the OpenGL frustum.
pub(crate) fn point_in_frustum(v: &ClipVertex) -> bool {
    let [x, y, z, w] = v.clip;
    w >= CLIP_W_EPSILON && x >= -w && x <= w && y >= -w && y <= w && z >= -w && z <= w
}

/// Fixed-capacity polygon buffer returned by `clip_triangle` (a triangle clipped
/// against 7 half-spaces produces at most 10 vertices; 12 leaves comfortable slack).
pub(crate) struct ClippedPolygon {
    vertices: [ClipVertex; 12],
    len: usize,
}

impl ClippedPolygon {
    pub fn as_slice(&self) -> &[ClipVertex] {
        &self.vertices[..self.len]
    }
}

/// Clips a triangle against all 6 homogeneous frustum planes plus `w >= eps`.
pub(crate) fn clip_triangle(v0: ClipVertex, v1: ClipVertex, v2: ClipVertex) -> ClippedPolygon {
    // Fast path: all vertices strictly inside frustum.
    if point_in_frustum(&v0) && point_in_frustum(&v1) && point_in_frustum(&v2) {
        let mut vertices = [v0; 12];
        vertices[0] = v0;
        vertices[1] = v1;
        vertices[2] = v2;
        return ClippedPolygon { vertices, len: 3 };
    }

    // Fast reject: all 3 vertices outside the same frustum plane.
    for plane in ALL_PLANES {
        if plane_distance(&v0, plane) < 0.0
            && plane_distance(&v1, plane) < 0.0
            && plane_distance(&v2, plane) < 0.0
        {
            return ClippedPolygon {
                vertices: [v0; 12],
                len: 0,
            };
        }
    }

    let mut cur = [v0; 12];
    cur[0] = v0;
    cur[1] = v1;
    cur[2] = v2;
    let mut cur_len = 3usize;
    let mut next = [v0; 12];

    for plane in ALL_PLANES {
        let mut next_len = 0usize;
        if cur_len < 3 {
            cur_len = 0;
            break;
        }
        let mut prev = cur[cur_len - 1];
        let mut prev_dist = plane_distance(&prev, plane);
        for &curr in &cur[..cur_len] {
            let curr_dist = plane_distance(&curr, plane);
            let prev_in = prev_dist >= 0.0;
            let curr_in = curr_dist >= 0.0;
            if curr_in {
                if !prev_in {
                    let denom = prev_dist - curr_dist;
                    let t = if denom.abs() > 1e-12 {
                        (prev_dist / denom).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    if next_len < next.len() {
                        next[next_len] = ClipVertex::lerp(&prev, &curr, t);
                        next_len += 1;
                    }
                }
                if next_len < next.len() {
                    next[next_len] = curr;
                    next_len += 1;
                }
            } else if prev_in {
                let denom = prev_dist - curr_dist;
                let t = if denom.abs() > 1e-12 {
                    (prev_dist / denom).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                if next_len < next.len() {
                    next[next_len] = ClipVertex::lerp(&prev, &curr, t);
                    next_len += 1;
                }
            }
            prev = curr;
            prev_dist = curr_dist;
        }
        cur[..next_len].copy_from_slice(&next[..next_len]);
        cur_len = next_len;
    }

    ClippedPolygon {
        vertices: cur,
        len: cur_len,
    }
}

/// Clips a line segment against all homogeneous frustum planes.
pub(crate) fn clip_line(mut a: ClipVertex, mut b: ClipVertex) -> Option<[ClipVertex; 2]> {
    for plane in ALL_PLANES {
        let da = plane_distance(&a, plane);
        let db = plane_distance(&b, plane);
        if da < 0.0 && db < 0.0 {
            return None;
        }
        if da < 0.0 {
            let denom = da - db;
            let t = if denom.abs() > 1e-12 {
                (da / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            a = ClipVertex::lerp(&a, &b, t);
        } else if db < 0.0 {
            let denom = da - db;
            let t = if denom.abs() > 1e-12 {
                (da / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            b = ClipVertex::lerp(&a, &b, t);
        }
    }
    Some([a, b])
}
