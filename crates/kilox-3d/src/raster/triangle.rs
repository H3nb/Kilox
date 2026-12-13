// SPDX-License-Identifier: GPL-3.0-only
//! Watertight half-space triangle software rasterizer with precomputed `f32` planes.

use super::fast::rasterize_fast;
use super::fragment::commit_fragment;
use super::tile::{rasterize_tiled_with, GenericKernel, TileKernel};
use super::{
    perspective_lod, project_uv, safe_recip, BoundTextures, Edge, Plane, RasterTarget,
    ScreenVertex, TextureLod,
};
use crate::math::clamp01;
use crate::texture::apply_tex_env;
use kilox_host::{PipelineState3d, MAX_TEX_UNITS};

/// Smallest resolvable polygon-offset unit (tuned to 16-bit J2ME depth precision).
const DEPTH_OFFSET_UNIT: f32 = 1.0 / 65_535.0;

/// Clipped bounding-box area threshold below which scanline early-break beats 4x4 tiling.
pub(super) const SMALL_BBOX_AREA_THRESHOLD: i64 = 64;

pub(super) enum TexLodMode {
    Fixed(f32),
    PerTile { extent: [f32; 2] },
    Projective(TextureLod),
}

pub(super) struct TexUnitPlanes {
    pub projective: bool,
    pub s: Plane,
    pub t: Plane,
    pub q: Plane,
    pub lod_mode: TexLodMode,
}

pub(super) struct TriangleSetup<'a> {
    pub state: &'a PipelineState3d,
    pub bound_textures: &'a BoundTextures<'a>,
    pub edges: [Edge; 3],
    pub origin_x: f32,
    pub origin_y: f32,
    pub min_x: i32,
    pub min_y: i32,
    pub max_x: i32,
    pub max_y: i32,
    pub z: Plane,
    pub inv_w: Plane,
    pub perspective_vary: bool,
    pub color: [Plane; 4],
    /// Pre-quantized RGBA8 color when all 3 vertices carry identical `[0, 1]` color.
    pub const_color: Option<[u8; 4]>,
    pub eye_depth: Plane,
    pub tex: [TexUnitPlanes; MAX_TEX_UNITS],
    pub active_tex_mask: u8,
}

struct PlaneBasis {
    b0: f64,
    b1: f64,
    b2: f64,
    db1_dx: f64,
    db2_dx: f64,
    db1_dy: f64,
    db2_dy: f64,
}

impl PlaneBasis {
    #[inline]
    fn new(
        v0: &ScreenVertex,
        v1: &ScreenVertex,
        v2: &ScreenVertex,
        ox: f32,
        oy: f32,
    ) -> Option<Self> {
        let (x0, y0) = (f64::from(v0.x), f64::from(v0.y));
        let (x1, y1) = (f64::from(v1.x), f64::from(v1.y));
        let (x2, y2) = (f64::from(v2.x), f64::from(v2.y));
        let area = (x1 - x0) * (y2 - y0) - (y1 - y0) * (x2 - x0);
        if area <= 1e-8 || !area.is_finite() {
            return None;
        }
        let inv_area = 1.0 / area;
        let (ox, oy) = (f64::from(ox), f64::from(oy));
        let b1 = ((x0 - x2) * (oy - y2) - (y0 - y2) * (ox - x2)) * inv_area;
        let b2 = ((x1 - x0) * (oy - y0) - (y1 - y0) * (ox - x0)) * inv_area;
        Some(Self {
            b0: 1.0 - b1 - b2,
            b1,
            b2,
            db1_dx: (y2 - y0) * inv_area,
            db2_dx: (y0 - y1) * inv_area,
            db1_dy: (x0 - x2) * inv_area,
            db2_dy: (x1 - x0) * inv_area,
        })
    }

    #[inline]
    fn plane(&self, v0: f64, v1: f64, v2: f64) -> Plane {
        let (d1, d2) = (v1 - v0, v2 - v0);
        Plane {
            origin: (self.b0 * v0 + self.b1 * v1 + self.b2 * v2) as f32,
            dx: (self.db1_dx * d1 + self.db2_dx * d2) as f32,
            dy: (self.db1_dy * d1 + self.db2_dy * d2) as f32,
        }
    }
}

fn prepare_tex_unit(
    bound_textures: &BoundTextures<'_>,
    unit: usize,
    verts: [&ScreenVertex; 3],
    nw: [f64; 3],
    basis: &PlaneBasis,
    inv_w: Plane,
    perspective_vary: bool,
) -> TexUnitPlanes {
    let Some((unit_state, tex)) = bound_textures[unit] else {
        return TexUnitPlanes {
            projective: false,
            s: Plane::default(),
            t: Plane::default(),
            q: Plane::default(),
            lod_mode: TexLodMode::Fixed(0.0),
        };
    };
    let [v0, v1, v2] = verts;
    let projective = verts.iter().any(|v| v.tex_coords[unit][2] != 1.0);
    let plane_axis = |axis: usize| {
        basis.plane(
            f64::from(v0.tex_coords[unit][axis]) * nw[0],
            f64::from(v1.tex_coords[unit][axis]) * nw[1],
            f64::from(v2.tex_coords[unit][axis]) * nw[2],
        )
    };
    let s = plane_axis(0);
    let t = plane_axis(1);
    let q = if projective { plane_axis(2) } else { inv_w };

    let lod_mode = if tex.levels.len() == 1 && unit_state.min_filter == unit_state.mag_filter {
        TexLodMode::Fixed(0.0)
    } else if projective {
        let [a, b, c] =
            std::array::from_fn(|i| verts[i].tex_coords[unit].map(|val| f64::from(val) * nw[i]));
        let grad =
            |[k1, k2]: [f64; 2]| std::array::from_fn(|i| k1 * (b[i] - a[i]) + k2 * (c[i] - a[i]));
        TexLodMode::Projective(TextureLod::new(
            tex,
            grad([basis.db1_dx, basis.db2_dx]),
            grad([basis.db1_dy, basis.db2_dy]),
            a[2],
        ))
    } else if !perspective_vary {
        let base = &tex.levels[0];
        let (ew, eh) = (base.width as f32, base.height as f32);
        let (dux, dvx, duy, dvy) = (s.dx * ew, t.dx * eh, s.dy * ew, t.dy * eh);
        TexLodMode::Fixed(0.5 * (dux * dux + dvx * dvx).max(duy * duy + dvy * dvy).log2())
    } else {
        let base = &tex.levels[0];
        TexLodMode::PerTile {
            extent: [base.width as f32, base.height as f32],
        }
    };

    TexUnitPlanes {
        projective,
        s,
        t,
        q,
        lod_mode,
    }
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub(super) fn sample_unit_texture(
    frag: [f32; 4],
    tri: &TriangleSetup<'_>,
    unit: usize,
    sw: f32,
    tw: f32,
    qw: f32,
    w: f32,
    tile_lod: Option<f32>,
) -> [f32; 4] {
    let Some((unit_state, tex)) = tri.bound_textures[unit] else {
        return frag;
    };
    let tp = &tri.tex[unit];
    let uv = if tp.projective {
        project_uv([sw * w, tw * w, qw * w])
    } else {
        [sw * w, tw * w]
    };
    let lod = match &tp.lod_mode {
        TexLodMode::Fixed(lod) => *lod,
        TexLodMode::PerTile { extent } => tile_lod
            .unwrap_or_else(|| perspective_lod(uv[0], uv[1], w, tp.s, tp.t, tri.inv_w, *extent)),
        TexLodMode::Projective(lod) => lod.at(uv, f64::from(qw)),
    };
    let texel = tex.sample(uv[0], uv[1], unit_state, lod);
    apply_tex_env(
        frag,
        texel,
        tex.format,
        unit_state.env_mode,
        unit_state.env_color,
    )
}

#[inline]
pub(super) fn shade_and_commit_pixel(
    target: &mut RasterTarget<'_>,
    tri: &TriangleSetup<'_>,
    idx: usize,
    x_rel: f32,
    y_rel: f32,
    tile_lods: Option<&[Option<f32>; MAX_TEX_UNITS]>,
) {
    let depth = tri.z.eval(x_rel, y_rel).clamp(0.0, 1.0);
    if tri.state.depth_test {
        if let Some(ref depth_buf) = target.depth {
            if !tri
                .state
                .depth_func
                .test_f32(depth, f32::from_bits(depth_buf[idx]))
            {
                return;
            }
        }
    }

    let w = if tri.perspective_vary {
        safe_recip(tri.inv_w.eval(x_rel, y_rel))
    } else {
        1.0
    };
    let mut frag = [
        tri.color[0].eval(x_rel, y_rel) * w,
        tri.color[1].eval(x_rel, y_rel) * w,
        tri.color[2].eval(x_rel, y_rel) * w,
        tri.color[3].eval(x_rel, y_rel) * w,
    ];
    if tri.active_tex_mask != 0 {
        for unit in 0..MAX_TEX_UNITS {
            if (tri.active_tex_mask & (1 << unit)) != 0 {
                let tp = &tri.tex[unit];
                let sw = tp.s.eval(x_rel, y_rel);
                let tw = tp.t.eval(x_rel, y_rel);
                let qw = if tp.projective {
                    tp.q.eval(x_rel, y_rel)
                } else {
                    1.0
                };
                let tile_lod = tile_lods.and_then(|lods| lods[unit]);
                frag = sample_unit_texture(frag, tri, unit, sw, tw, qw, w, tile_lod);
            }
        }
    }
    let eye_depth = if tri.state.fog.is_some() {
        tri.eye_depth.eval(x_rel, y_rel) * w
    } else {
        0.0
    };
    commit_fragment(target, tri.state, idx, depth, frag, eye_depth);
}

pub(super) fn rasterize_small_scanline_with<K: TileKernel>(
    kernel: &K,
    target: &mut RasterTarget<'_>,
    tri: &TriangleSetup<'_>,
) {
    let stride = target.width as usize;
    let [e0_edge, e1_edge, e2_edge] = tri.edges;
    let start_x = tri.min_x as f32 + 0.5;
    for py in tri.min_y..tri.max_y {
        let py_f = py as f32 + 0.5;
        let y_rel = py_f - tri.origin_y;
        let row_offset = py as usize * stride;
        let mut e0 = e0_edge.eval(start_x, py_f);
        let mut e1 = e1_edge.eval(start_x, py_f);
        let mut e2 = e2_edge.eval(start_x, py_f);
        let mut entered = false;
        for px in tri.min_x..tri.max_x {
            if e0_edge.is_inside(e0) && e1_edge.is_inside(e1) && e2_edge.is_inside(e2) {
                entered = true;
                let x_rel = (px as f32 + 0.5) - tri.origin_x;
                kernel.shade_pixel(target, tri, row_offset + px as usize, x_rel, y_rel, None);
            } else if entered {
                break;
            }
            e0 += e0_edge.dx;
            e1 += e1_edge.dx;
            e2 += e2_edge.dx;
        }
    }
}

fn build_triangle_setup<'a>(
    state: &'a PipelineState3d,
    bound_textures: &'a BoundTextures<'a>,
    verts: [&ScreenVertex; 3],
    bounds: [i32; 4],
) -> Option<TriangleSetup<'a>> {
    let [v0, v1, v2] = verts;
    let [min_x, min_y, max_x, max_y] = bounds;
    let (origin_x, origin_y) = (min_x as f32 + 0.5, min_y as f32 + 0.5);
    let basis = PlaneBasis::new(v0, v1, v2, origin_x, origin_y)?;

    let perspective = state.perspective_correction;
    let raw_inv_w = verts.map(|v| if perspective { v.inv_w } else { 1.0 });
    let max_inv_w = raw_inv_w[0].max(raw_inv_w[1]).max(raw_inv_w[2]);
    if !max_inv_w.is_finite() || max_inv_w <= 0.0 {
        return None;
    }
    let nw = raw_inv_w.map(|w| w / max_inv_w);
    if nw.iter().any(|w| !w.is_finite() || *w <= 0.0) {
        return None;
    }

    let mut z = basis.plane(f64::from(v0.z), f64::from(v1.z), f64::from(v2.z));
    if state.polygon_offset_factor != 0.0 || state.polygon_offset_units != 0.0 {
        let max_slope = z.dx.abs().max(z.dy.abs());
        z.origin += state.polygon_offset_factor * max_slope
            + state.polygon_offset_units * DEPTH_OFFSET_UNIT;
    }
    let inv_w = basis.plane(nw[0], nw[1], nw[2]);
    if !z.is_finite() || !inv_w.is_finite() {
        return None;
    }
    let perspective_vary = perspective && (inv_w.dx != 0.0 || inv_w.dy != 0.0);

    let color = std::array::from_fn(|c| {
        basis.plane(
            f64::from(v0.color[c]) * nw[0],
            f64::from(v1.color[c]) * nw[1],
            f64::from(v2.color[c]) * nw[2],
        )
    });
    let const_color = (v0.color == v1.color && v1.color == v2.color).then(|| {
        [
            (clamp01(v0.color[0]) * 255.0 + 0.5) as u8,
            (clamp01(v0.color[1]) * 255.0 + 0.5) as u8,
            (clamp01(v0.color[2]) * 255.0 + 0.5) as u8,
            (clamp01(v0.color[3]) * 255.0 + 0.5) as u8,
        ]
    });
    let eye_depth = if state.fog.is_some() {
        basis.plane(
            f64::from(v0.eye_depth) * nw[0],
            f64::from(v1.eye_depth) * nw[1],
            f64::from(v2.eye_depth) * nw[2],
        )
    } else {
        Plane::default()
    };

    let mut active_tex_mask = 0u8;
    for (unit, slot) in bound_textures.iter().enumerate() {
        if slot.is_some() {
            active_tex_mask |= 1 << unit;
        }
    }
    let tex = std::array::from_fn(|unit| {
        prepare_tex_unit(
            bound_textures,
            unit,
            verts,
            nw,
            &basis,
            inv_w,
            perspective_vary,
        )
    });

    Some(TriangleSetup {
        state,
        bound_textures,
        edges: [
            Edge::new(v1.x, v1.y, v2.x, v2.y),
            Edge::new(v2.x, v2.y, v0.x, v0.y),
            Edge::new(v0.x, v0.y, v1.x, v1.y),
        ],
        origin_x,
        origin_y,
        min_x,
        min_y,
        max_x,
        max_y,
        z,
        inv_w,
        perspective_vary,
        color,
        const_color,
        eye_depth,
        tex,
        active_tex_mask,
    })
}

/// Rasterizes a screen-space triangle whose vertices `(v0, v1, v2)` have strictly
/// positive `edge_function(v0, v1, v2) > 0`.
pub(crate) fn rasterize_triangle(
    target: &mut RasterTarget<'_>,
    state: &PipelineState3d,
    bound_textures: &BoundTextures<'_>,
    v0: &ScreenVertex,
    v1: &ScreenVertex,
    v2: &ScreenVertex,
    area: f32,
) {
    let verts = [v0, v1, v2];
    if area <= 1e-8
        || !area.is_finite()
        || verts
            .iter()
            .any(|v| !v.x.is_finite() || !v.y.is_finite() || !v.z.is_finite())
    {
        return;
    }

    let clip_min_x = target.clip.origin.x.max(0);
    let clip_min_y = target.clip.origin.y.max(0);
    let clip_max_x = (target.clip.origin.x as i64 + i64::from(target.clip.width))
        .min(i64::from(target.width)) as i32;
    let clip_max_y = (target.clip.origin.y as i64 + i64::from(target.clip.height))
        .min(i64::from(target.height)) as i32;

    let min_x = (v0.x.min(v1.x).min(v2.x).floor() as i32).max(clip_min_x);
    let min_y = (v0.y.min(v1.y).min(v2.y).floor() as i32).max(clip_min_y);
    let max_x = (v0.x.max(v1.x).max(v2.x).ceil() as i32).min(clip_max_x);
    let max_y = (v0.y.max(v1.y).max(v2.y).ceil() as i32).min(clip_max_y);
    if min_x >= max_x || min_y >= max_y {
        return;
    }

    let Some(setup) =
        build_triangle_setup(state, bound_textures, verts, [min_x, min_y, max_x, max_y])
    else {
        return;
    };

    let bbox_area = i64::from(max_x - min_x) * i64::from(max_y - min_y);
    if !target.force_reference && rasterize_fast(target, &setup, bbox_area) {
        return;
    }
    if bbox_area <= SMALL_BBOX_AREA_THRESHOLD {
        rasterize_small_scanline_with(&GenericKernel, target, &setup);
    } else {
        rasterize_tiled_with(&GenericKernel, target, &setup);
    }
}
