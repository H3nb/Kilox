// SPDX-License-Identifier: GPL-3.0-only
//! 4x4 tile half-space triangle rasterizer with per-tile mipmap LOD evaluation.

use super::fragment::commit_fragment;
use super::triangle::{sample_unit_texture, shade_and_commit_pixel, TexLodMode, TriangleSetup};
use super::{perspective_lod, safe_recip, RasterTarget};
use kilox_host::MAX_TEX_UNITS;

/// Pluggable per-triangle tile and partial-pixel shading kernel shared across the
/// generic reference rasterizer and S3c's integer fast paths.
pub(super) trait TileKernel {
    fn fill_interior_tile(
        &self,
        target: &mut RasterTarget<'_>,
        tri: &TriangleSetup<'_>,
        tx: i32,
        ty: i32,
    );

    fn shade_pixel(
        &self,
        target: &mut RasterTarget<'_>,
        tri: &TriangleSetup<'_>,
        idx: usize,
        x_rel: f32,
        y_rel: f32,
        tile_lods: Option<&[Option<f32>; MAX_TEX_UNITS]>,
    );
}

pub(super) struct GenericKernel;

impl TileKernel for GenericKernel {
    #[inline]
    fn fill_interior_tile(
        &self,
        target: &mut RasterTarget<'_>,
        tri: &TriangleSetup<'_>,
        tx: i32,
        ty: i32,
    ) {
        fill_interior_tile(target, tri, tx, ty);
    }

    #[inline]
    fn shade_pixel(
        &self,
        target: &mut RasterTarget<'_>,
        tri: &TriangleSetup<'_>,
        idx: usize,
        x_rel: f32,
        y_rel: f32,
        tile_lods: Option<&[Option<f32>; MAX_TEX_UNITS]>,
    ) {
        shade_and_commit_pixel(target, tri, idx, x_rel, y_rel, tile_lods);
    }
}

struct TileRowState {
    z: f32,
    inv_w: f32,
    color: [f32; 4],
    eye: f32,
    s: [f32; MAX_TEX_UNITS],
    t: [f32; MAX_TEX_UNITS],
    q: [f32; MAX_TEX_UNITS],
}

impl TileRowState {
    #[inline]
    fn new(tri: &TriangleSetup<'_>, x0_rel: f32, y0_rel: f32, has_fog: bool) -> Self {
        let mut s = [0.0; MAX_TEX_UNITS];
        let mut t = [0.0; MAX_TEX_UNITS];
        let mut q = [0.0; MAX_TEX_UNITS];
        if tri.active_tex_mask != 0 {
            for unit in 0..MAX_TEX_UNITS {
                if (tri.active_tex_mask & (1 << unit)) != 0 {
                    s[unit] = tri.tex[unit].s.eval(x0_rel, y0_rel);
                    t[unit] = tri.tex[unit].t.eval(x0_rel, y0_rel);
                    if tri.tex[unit].projective {
                        q[unit] = tri.tex[unit].q.eval(x0_rel, y0_rel);
                    }
                }
            }
        }
        Self {
            z: tri.z.eval(x0_rel, y0_rel),
            inv_w: tri.inv_w.eval(x0_rel, y0_rel),
            color: std::array::from_fn(|c| tri.color[c].eval(x0_rel, y0_rel)),
            eye: if has_fog {
                tri.eye_depth.eval(x0_rel, y0_rel)
            } else {
                0.0
            },
            s,
            t,
            q,
        }
    }

    #[inline]
    fn step_y(&mut self, tri: &TriangleSetup<'_>, has_fog: bool) {
        self.z += tri.z.dy;
        self.inv_w += tri.inv_w.dy;
        self.color[0] += tri.color[0].dy;
        self.color[1] += tri.color[1].dy;
        self.color[2] += tri.color[2].dy;
        self.color[3] += tri.color[3].dy;
        if has_fog {
            self.eye += tri.eye_depth.dy;
        }
        if tri.active_tex_mask != 0 {
            for unit in 0..MAX_TEX_UNITS {
                if (tri.active_tex_mask & (1 << unit)) != 0 {
                    self.s[unit] += tri.tex[unit].s.dy;
                    self.t[unit] += tri.tex[unit].t.dy;
                    if tri.tex[unit].projective {
                        self.q[unit] += tri.tex[unit].q.dy;
                    }
                }
            }
        }
    }
}

#[inline]
pub(super) fn compute_tile_lods(
    tri: &TriangleSetup<'_>,
    cx_rel: f32,
    cy_rel: f32,
) -> [Option<f32>; MAX_TEX_UNITS] {
    let mut lods = [None; MAX_TEX_UNITS];
    if tri.active_tex_mask == 0 {
        return lods;
    }
    let inv_w_c = tri.inv_w.eval(cx_rel, cy_rel);
    let w_c = (inv_w_c > 1e-6 && inv_w_c.is_finite()).then(|| 1.0 / inv_w_c);
    for (unit, slot) in lods.iter_mut().enumerate() {
        if (tri.active_tex_mask & (1 << unit)) == 0 {
            continue;
        }
        let tp = &tri.tex[unit];
        *slot = match tp.lod_mode {
            TexLodMode::Fixed(lod) => Some(lod),
            TexLodMode::PerTile { extent } => w_c.map(|w| {
                let u = tp.s.eval(cx_rel, cy_rel) * w;
                let v = tp.t.eval(cx_rel, cy_rel) * w;
                perspective_lod(u, v, w, tp.s, tp.t, tri.inv_w, extent)
            }),
            TexLodMode::Projective(_) => None,
        };
    }
    lods
}

/// Fills a 4x4 interior tile where all 4 corners pass all 3 triangle edges and clip bounds.
///
/// Uses zero per-pixel edge tests and evaluates depths/reciprocals across contiguous
/// 4-pixel horizontal slices for auto-vectorization.
fn fill_interior_tile(target: &mut RasterTarget<'_>, tri: &TriangleSetup<'_>, tx: i32, ty: i32) {
    let stride = target.width as usize;
    let state = tri.state;
    let has_fog = state.fog.is_some();

    let x0_rel = (tx as f32 + 0.5) - tri.origin_x;
    let y0_rel = (ty as f32 + 0.5) - tri.origin_y;
    let tile_lods = compute_tile_lods(tri, x0_rel + 1.5, y0_rel + 1.5);
    let mut row = TileRowState::new(tri, x0_rel, y0_rel, has_fog);

    let z_dx = tri.z.dx;
    let iw_dx = tri.inv_w.dx;
    let c_dx = [
        tri.color[0].dx,
        tri.color[1].dx,
        tri.color[2].dx,
        tri.color[3].dx,
    ];
    let eye_dx = tri.eye_depth.dx;

    for ry in 0..4usize {
        let row_start = (ty as usize + ry) * stride + tx as usize;
        let zs = [
            row.z.clamp(0.0, 1.0),
            (row.z + z_dx).clamp(0.0, 1.0),
            (row.z + z_dx * 2.0).clamp(0.0, 1.0),
            (row.z + z_dx * 3.0).clamp(0.0, 1.0),
        ];
        let pass = if state.depth_test {
            if let Some(ref depth_buf) = target.depth {
                let d = &depth_buf[row_start..row_start + 4];
                let func = state.depth_func;
                [
                    func.test_f32(zs[0], f32::from_bits(d[0])),
                    func.test_f32(zs[1], f32::from_bits(d[1])),
                    func.test_f32(zs[2], f32::from_bits(d[2])),
                    func.test_f32(zs[3], f32::from_bits(d[3])),
                ]
            } else {
                [true; 4]
            }
        } else {
            [true; 4]
        };

        if pass[0] || pass[1] || pass[2] || pass[3] {
            let ws = if tri.perspective_vary {
                [
                    safe_recip(row.inv_w),
                    safe_recip(row.inv_w + iw_dx),
                    safe_recip(row.inv_w + iw_dx * 2.0),
                    safe_recip(row.inv_w + iw_dx * 3.0),
                ]
            } else {
                [1.0; 4]
            };

            for rx in 0..4usize {
                if !pass[rx] {
                    continue;
                }
                let fx = rx as f32;
                let w = ws[rx];
                let mut frag = [
                    (row.color[0] + c_dx[0] * fx) * w,
                    (row.color[1] + c_dx[1] * fx) * w,
                    (row.color[2] + c_dx[2] * fx) * w,
                    (row.color[3] + c_dx[3] * fx) * w,
                ];
                if tri.active_tex_mask != 0 {
                    for (unit, &tile_lod) in tile_lods.iter().enumerate() {
                        if (tri.active_tex_mask & (1 << unit)) != 0 {
                            let tp = &tri.tex[unit];
                            let sw = row.s[unit] + tp.s.dx * fx;
                            let tw = row.t[unit] + tp.t.dx * fx;
                            let qw = if tp.projective {
                                row.q[unit] + tp.q.dx * fx
                            } else {
                                1.0
                            };
                            frag = sample_unit_texture(frag, tri, unit, sw, tw, qw, w, tile_lod);
                        }
                    }
                }
                let eye_depth = if has_fog {
                    (row.eye + eye_dx * fx) * w
                } else {
                    0.0
                };
                commit_fragment(target, state, row_start + rx, zs[rx], frag, eye_depth);
            }
        }

        if ry < 3 {
            row.step_y(tri, has_fog);
        }
    }
}

/// Fills a 4x4 tile straddling a triangle edge or clip boundary, clipped to `[x0..x1, y0..y1]`.
#[allow(clippy::too_many_arguments)]
fn fill_partial_tile<K: TileKernel>(
    kernel: &K,
    target: &mut RasterTarget<'_>,
    tri: &TriangleSetup<'_>,
    tx: i32,
    ty: i32,
    x0: i32,
    x1: i32,
    y0: i32,
    y1: i32,
    e_tile: [f32; 3],
    all_inside: bool,
) {
    let stride = target.width as usize;
    let cx_rel = 0.5 * (x0 + x1) as f32 - tri.origin_x;
    let cy_rel = 0.5 * (y0 + y1) as f32 - tri.origin_y;
    let tile_lods = compute_tile_lods(tri, cx_rel, cy_rel);

    if all_inside {
        for py in y0..y1 {
            let y_rel = (py as f32 + 0.5) - tri.origin_y;
            let row_offset = py as usize * stride;
            for px in x0..x1 {
                let x_rel = (px as f32 + 0.5) - tri.origin_x;
                kernel.shade_pixel(
                    target,
                    tri,
                    row_offset + px as usize,
                    x_rel,
                    y_rel,
                    Some(&tile_lods),
                );
            }
        }
        return;
    }

    let [edge0, edge1, edge2] = tri.edges;
    for py in y0..y1 {
        let fy = (py - ty) as f32;
        let ey0 = e_tile[0] + edge0.dy * fy;
        let ey1 = e_tile[1] + edge1.dy * fy;
        let ey2 = e_tile[2] + edge2.dy * fy;
        let y_rel = (py as f32 + 0.5) - tri.origin_y;
        let row_offset = py as usize * stride;
        let mut entered = false;
        for px in x0..x1 {
            let fx = (px - tx) as f32;
            let e0 = ey0 + edge0.dx * fx;
            let e1 = ey1 + edge1.dx * fx;
            let e2 = ey2 + edge2.dx * fx;
            if edge0.is_inside(e0) && edge1.is_inside(e1) && edge2.is_inside(e2) {
                entered = true;
                let x_rel = (px as f32 + 0.5) - tri.origin_x;
                kernel.shade_pixel(
                    target,
                    tri,
                    row_offset + px as usize,
                    x_rel,
                    y_rel,
                    Some(&tile_lods),
                );
            } else if entered {
                break;
            }
        }
    }
}

/// Rasterizes medium/large triangles (`bbox_area > 64`) using a screen-aligned 4x4 tile grid.
pub(super) fn rasterize_tiled_with<K: TileKernel>(
    kernel: &K,
    target: &mut RasterTarget<'_>,
    tri: &TriangleSetup<'_>,
) {
    let tile_min_x = tri.min_x & !3;
    let tile_min_y = tri.min_y & !3;
    let [edge0, edge1, edge2] = tri.edges;

    let mut ty = tile_min_y;
    while ty < tri.max_y {
        let full_y = ty >= tri.min_y && ty + 4 <= tri.max_y;
        let y0 = ty.max(tri.min_y);
        let y1 = (ty + 4).min(tri.max_y);
        let tile_cy = ty as f32 + 0.5;
        let mut entered_row = false;

        let mut tx = tile_min_x;
        while tx < tri.max_x {
            let tile_cx = tx as f32 + 0.5;
            let e0 = edge0.eval(tile_cx, tile_cy);
            if edge0.rejects_tile(e0) {
                if entered_row {
                    break;
                }
                tx += 4;
                continue;
            }
            let e1 = edge1.eval(tile_cx, tile_cy);
            if edge1.rejects_tile(e1) {
                if entered_row {
                    break;
                }
                tx += 4;
                continue;
            }
            let e2 = edge2.eval(tile_cx, tile_cy);
            if edge2.rejects_tile(e2) {
                if entered_row {
                    break;
                }
                tx += 4;
                continue;
            }

            entered_row = true;
            let all_inside =
                edge0.accepts_tile(e0) && edge1.accepts_tile(e1) && edge2.accepts_tile(e2);
            if all_inside && full_y && tx >= tri.min_x && tx + 4 <= tri.max_x {
                kernel.fill_interior_tile(target, tri, tx, ty);
            } else {
                let x0 = tx.max(tri.min_x);
                let x1 = (tx + 4).min(tri.max_x);
                fill_partial_tile(
                    kernel,
                    target,
                    tri,
                    tx,
                    ty,
                    x0,
                    x1,
                    y0,
                    y1,
                    [e0, e1, e2],
                    all_inside,
                );
            }
            tx += 4;
        }
        ty += 4;
    }
}
