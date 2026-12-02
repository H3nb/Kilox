// SPDX-License-Identifier: GPL-3.0-only
//! Homogeneous clip-space Sutherland-Hodgman frustum clipping for triangles and lines.

use kilox_host::MAX_TEX_UNITS;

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
    pub tex_coords: [[f32; 3]; MAX_TEX_UNITS],
}

#[derive(Clone, Copy)]
enum ClipPlane {
    Left,
    Right,
    Bottom,
    Top,
    Near,
    Far,
}

const ALL_PLANES: [ClipPlane; 6] = [
    ClipPlane::Near,
    ClipPlane::Far,
    ClipPlane::Left,
    ClipPlane::Right,
    ClipPlane::Bottom,
    ClipPlane::Top,
];

#[inline]
fn plane_distance(v: &ClipVertex, plane: ClipPlane) -> f64 {
    let [x, y, z, w] = v.clip.map(f64::from);
    match plane {
        ClipPlane::Left => w + x,
        ClipPlane::Right => w - x,
        ClipPlane::Bottom => w + y,
        ClipPlane::Top => w - y,
        ClipPlane::Near => w + z,
        ClipPlane::Far => w - z,
    }
}

// Use the inside endpoint first so a shared edge gets the same clip point
// in either winding. Widen the dot products before adding/subtracting.
fn intersection(
    inside: ClipVertex,
    outside: ClipVertex,
    di: f64,
    do_: f64,
    perspective: bool,
) -> ClipVertex {
    let extent = di - do_;
    let in_weight = -do_ / extent;
    let out_weight = di / extent;
    let clip = std::array::from_fn(|i| {
        (f64::from(inside.clip[i]) * in_weight + f64::from(outside.clip[i]) * out_weight) as f32
    });
    // Extrapolate in screen space for affine varyings; clip position itself
    // stays homogeneous. A vertex at W=0 has no screen-space coordinate.
    let wi = f64::from(inside.clip[3]) * in_weight;
    let wo = f64::from(outside.clip[3]) * out_weight;
    let (a_weight, b_weight) = if perspective || wi + wo == 0.0 {
        (in_weight, out_weight)
    } else {
        (wi / (wi + wo), wo / (wi + wo))
    };
    let blend = |a, b| (f64::from(a) * a_weight + f64::from(b) * b_weight) as f32;
    ClipVertex {
        clip,
        eye_depth: blend(inside.eye_depth, outside.eye_depth),
        color: std::array::from_fn(|i| blend(inside.color[i], outside.color[i])),
        back_color: std::array::from_fn(|i| blend(inside.back_color[i], outside.back_color[i])),
        tex_coords: std::array::from_fn(|u| {
            std::array::from_fn(|i| blend(inside.tex_coords[u][i], outside.tex_coords[u][i]))
        }),
    }
}

/// Returns `true` if a single clip-space point lies completely inside the OpenGL frustum.
pub(crate) fn point_in_frustum(v: &ClipVertex) -> bool {
    let [x, y, z, w] = v.clip;
    w.is_finite() && w > 0.0 && x >= -w && x <= w && y >= -w && y <= w && z >= -w && z <= w
}

/// Fixed-capacity polygon buffer returned by `clip_triangle` (a triangle clipped
/// against six half-spaces produces at most nine vertices).
pub(crate) struct ClippedPolygon {
    vertices: [ClipVertex; 12],
    len: usize,
}

impl ClippedPolygon {
    pub fn as_slice(&self) -> &[ClipVertex] {
        &self.vertices[..self.len]
    }
}

/// Clips a triangle against the six homogeneous frustum planes.
pub(crate) fn clip_triangle(
    v0: ClipVertex,
    v1: ClipVertex,
    v2: ClipVertex,
    perspective: bool,
) -> ClippedPolygon {
    // Fast path: all vertices strictly inside frustum.
    if point_in_frustum(&v0) && point_in_frustum(&v1) && point_in_frustum(&v2) {
        let mut vertices = [v0; 12];
        vertices[0] = v0;
        vertices[1] = v1;
        vertices[2] = v2;
        return ClippedPolygon { vertices, len: 3 };
    }

    if [v0, v1, v2]
        .iter()
        .any(|v| !v.clip.iter().all(|x| x.is_finite()))
    {
        return ClippedPolygon {
            vertices: [v0; 12],
            len: 0,
        };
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
            if next_len > next.len() - 2 {
                // Rounding can disturb convexity at a plane intersection.
                return ClippedPolygon {
                    vertices: cur,
                    len: 0,
                };
            }
            let curr_dist = plane_distance(&curr, plane);
            if prev_dist < 0.0 && curr_dist > 0.0 {
                next[next_len] = intersection(curr, prev, curr_dist, prev_dist, perspective);
                next_len += 1;
            } else if prev_dist > 0.0 && curr_dist < 0.0 {
                next[next_len] = intersection(prev, curr, prev_dist, curr_dist, perspective);
                next_len += 1;
            }
            if curr_dist >= 0.0 {
                next[next_len] = curr;
                next_len += 1;
            }
            prev = curr;
            prev_dist = curr_dist;
        }
        cur[..next_len].copy_from_slice(&next[..next_len]);
        cur_len = next_len;
    }

    // The homogeneous origin has no screen-space position. It cannot add
    // any projected area to a polygon.
    let mut len = 0;
    for i in 0..cur_len {
        if cur[i].clip[3] > 0.0 {
            cur[len] = cur[i];
            len += 1;
        }
    }
    ClippedPolygon { vertices: cur, len }
}

/// Clips a line segment against all homogeneous frustum planes.
pub(crate) fn clip_line(
    mut a: ClipVertex,
    mut b: ClipVertex,
    perspective: bool,
) -> Option<[ClipVertex; 2]> {
    if [a, b].iter().any(|v| !v.clip.iter().all(|x| x.is_finite())) {
        return None;
    }
    for plane in ALL_PLANES {
        let da = plane_distance(&a, plane);
        let db = plane_distance(&b, plane);
        if da < 0.0 && db < 0.0 {
            return None;
        }
        if da < 0.0 {
            a = if db == 0.0 {
                b
            } else {
                intersection(b, a, db, da, perspective)
            };
        } else if db < 0.0 {
            b = if da == 0.0 {
                a
            } else {
                intersection(a, b, da, db, perspective)
            };
        }
    }
    (a.clip[3] > 0.0 && b.clip[3] > 0.0).then_some([a, b])
}
