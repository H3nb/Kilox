// SPDX-License-Identifier: GPL-3.0-only
//! Fixed-point 1-texture triangle fast paths (`OpaqueTextured` and `AlphaBlendedTextured`).

use super::sample::{combine_tex_color, resolve_pixel_lod, resolve_tile_mip, sample_tile_mip};
use super::{
    apply_linear_fog_u8, blend_argb, pack_argb, test_alpha, test_depth_px, test_depth_row,
    FastAlphaTest, FastBlend, FastDepthTest, FastLinearFog, TexColorMode,
};
use crate::raster::tile::{compute_tile_lods, TileKernel};
use crate::raster::triangle::TriangleSetup;
use crate::raster::{safe_recip, RasterTarget};
use crate::texture::CachedTexture;
use kilox_host::{TextureUnitState, MAX_TEX_UNITS};

#[inline]
fn eval_vary_color(
    tri: &TriangleSetup<'_>,
    mode: TexColorMode,
    x_rel: f32,
    y_rel: f32,
) -> [f32; 4] {
    let need_rgb = mode.needs_vary_rgb();
    let need_a = mode.needs_vary_alpha();
    [
        if need_rgb {
            tri.color[0].eval(x_rel, y_rel)
        } else {
            0.0
        },
        if need_rgb {
            tri.color[1].eval(x_rel, y_rel)
        } else {
            0.0
        },
        if need_rgb {
            tri.color[2].eval(x_rel, y_rel)
        } else {
            0.0
        },
        if need_a {
            tri.color[3].eval(x_rel, y_rel)
        } else {
            0.0
        },
    ]
}

/// Fast Path 1: single non-projective PoT texture, opaque (no blend, alpha test, or fog).
pub(super) struct OpaqueTexturedKernel<'a> {
    pub unit: usize,
    pub unit_state: &'a TextureUnitState,
    pub tex: &'a CachedTexture,
    pub depth_test: FastDepthTest,
    pub depth_write: bool,
    pub color_mode: TexColorMode,
}

impl TileKernel for OpaqueTexturedKernel<'_> {
    fn fill_interior_tile(
        &self,
        target: &mut RasterTarget<'_>,
        tri: &TriangleSetup<'_>,
        tx: i32,
        ty: i32,
    ) {
        let stride = target.width as usize;
        let tp = &tri.tex[self.unit];
        let x0_rel = (tx as f32 + 0.5) - tri.origin_x;
        let y0_rel = (ty as f32 + 0.5) - tri.origin_y;
        let tile_lods = compute_tile_lods(tri, x0_rel + 1.5, y0_rel + 1.5);
        let tile_mip = resolve_tile_mip(
            self.tex,
            self.unit_state,
            tile_lods[self.unit].unwrap_or(0.0),
        );

        let mut row_z = tri.z.eval(x0_rel, y0_rel);
        let mut row_iw = tri.inv_w.eval(x0_rel, y0_rel);
        let mut row_s = tp.s.eval(x0_rel, y0_rel);
        let mut row_t = tp.t.eval(x0_rel, y0_rel);
        let need_rgb = self.color_mode.needs_vary_rgb();
        let need_a = self.color_mode.needs_vary_alpha();
        let mut row_c = eval_vary_color(tri, self.color_mode, x0_rel, y0_rel);
        let c_dx = [
            tri.color[0].dx,
            tri.color[1].dx,
            tri.color[2].dx,
            tri.color[3].dx,
        ];
        let (wrap_s, wrap_t) = (self.unit_state.wrap_s, self.unit_state.wrap_t);

        for ry in 0..4usize {
            let row_start = (ty as usize + ry) * stride + tx as usize;
            let zs = [
                row_z.clamp(0.0, 1.0),
                (row_z + tri.z.dx).clamp(0.0, 1.0),
                (row_z + tri.z.dx * 2.0).clamp(0.0, 1.0),
                (row_z + tri.z.dx * 3.0).clamp(0.0, 1.0),
            ];
            let pass = test_depth_row(zs, target.depth.as_deref(), row_start, self.depth_test);
            if pass[0] || pass[1] || pass[2] || pass[3] {
                if self.depth_write {
                    if let Some(ref mut depth_buf) = target.depth {
                        let d = &mut depth_buf[row_start..row_start + 4];
                        for rx in 0..4 {
                            if pass[rx] {
                                d[rx] = zs[rx].to_bits();
                            }
                        }
                    }
                }
                let ws = if tri.perspective_vary {
                    [
                        safe_recip(row_iw),
                        safe_recip(row_iw + tri.inv_w.dx),
                        safe_recip(row_iw + tri.inv_w.dx * 2.0),
                        safe_recip(row_iw + tri.inv_w.dx * 3.0),
                    ]
                } else {
                    [1.0; 4]
                };
                let color_row = &mut target.color[row_start..row_start + 4];
                for rx in 0..4usize {
                    if !pass[rx] {
                        continue;
                    }
                    let fx = rx as f32;
                    let w = ws[rx];
                    let u = (row_s + tp.s.dx * fx) * w;
                    let v = (row_t + tp.t.dx * fx) * w;
                    let texel = sample_tile_mip(tile_mip, u, v, wrap_s, wrap_t);
                    let [r, g, b, a] =
                        combine_tex_color(texel, self.color_mode, row_c, c_dx, fx, w);
                    color_row[rx] = pack_argb(r, g, b, a);
                }
            }
            if ry < 3 {
                row_z += tri.z.dy;
                row_iw += tri.inv_w.dy;
                row_s += tp.s.dy;
                row_t += tp.t.dy;
                if need_rgb {
                    row_c[0] += tri.color[0].dy;
                    row_c[1] += tri.color[1].dy;
                    row_c[2] += tri.color[2].dy;
                }
                if need_a {
                    row_c[3] += tri.color[3].dy;
                }
            }
        }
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
        let depth = tri.z.eval(x_rel, y_rel).clamp(0.0, 1.0);
        if !test_depth_px(depth, target.depth.as_deref(), idx, self.depth_test) {
            return;
        }
        if self.depth_write {
            if let Some(ref mut depth_buf) = target.depth {
                depth_buf[idx] = depth.to_bits();
            }
        }
        let w = if tri.perspective_vary {
            safe_recip(tri.inv_w.eval(x_rel, y_rel))
        } else {
            1.0
        };
        let tp = &tri.tex[self.unit];
        let u = tp.s.eval(x_rel, y_rel) * w;
        let v = tp.t.eval(x_rel, y_rel) * w;
        let lod = resolve_pixel_lod(tri, self.unit, u, v, w, tile_lods);
        let mip = resolve_tile_mip(self.tex, self.unit_state, lod);
        let texel = sample_tile_mip(mip, u, v, self.unit_state.wrap_s, self.unit_state.wrap_t);
        let row_c = eval_vary_color(tri, self.color_mode, x_rel, y_rel);
        let [r, g, b, a] = combine_tex_color(texel, self.color_mode, row_c, [0.0; 4], 0.0, w);
        target.color[idx] = pack_argb(r, g, b, a);
    }
}

/// Fast Path 2: single non-projective PoT texture with optional alpha test, blend, and linear fog.
pub(super) struct AlphaBlendedTexturedKernel<'a> {
    pub unit: usize,
    pub unit_state: &'a TextureUnitState,
    pub tex: &'a CachedTexture,
    pub depth_test: FastDepthTest,
    pub depth_write: bool,
    pub color_mode: TexColorMode,
    pub alpha_test: FastAlphaTest,
    pub blend: FastBlend,
    pub fog: Option<FastLinearFog>,
}

impl TileKernel for AlphaBlendedTexturedKernel<'_> {
    fn fill_interior_tile(
        &self,
        target: &mut RasterTarget<'_>,
        tri: &TriangleSetup<'_>,
        tx: i32,
        ty: i32,
    ) {
        let stride = target.width as usize;
        let tp = &tri.tex[self.unit];
        let x0_rel = (tx as f32 + 0.5) - tri.origin_x;
        let y0_rel = (ty as f32 + 0.5) - tri.origin_y;
        let tile_lods = compute_tile_lods(tri, x0_rel + 1.5, y0_rel + 1.5);
        let tile_mip = resolve_tile_mip(
            self.tex,
            self.unit_state,
            tile_lods[self.unit].unwrap_or(0.0),
        );

        let mut row_z = tri.z.eval(x0_rel, y0_rel);
        let mut row_iw = tri.inv_w.eval(x0_rel, y0_rel);
        let mut row_s = tp.s.eval(x0_rel, y0_rel);
        let mut row_t = tp.t.eval(x0_rel, y0_rel);
        let mut row_eye = if self.fog.is_some() {
            tri.eye_depth.eval(x0_rel, y0_rel)
        } else {
            0.0
        };
        let need_rgb = self.color_mode.needs_vary_rgb();
        let need_a = self.color_mode.needs_vary_alpha();
        let mut row_c = eval_vary_color(tri, self.color_mode, x0_rel, y0_rel);
        let c_dx = [
            tri.color[0].dx,
            tri.color[1].dx,
            tri.color[2].dx,
            tri.color[3].dx,
        ];
        let (wrap_s, wrap_t) = (self.unit_state.wrap_s, self.unit_state.wrap_t);

        for ry in 0..4usize {
            let row_start = (ty as usize + ry) * stride + tx as usize;
            let zs = [
                row_z.clamp(0.0, 1.0),
                (row_z + tri.z.dx).clamp(0.0, 1.0),
                (row_z + tri.z.dx * 2.0).clamp(0.0, 1.0),
                (row_z + tri.z.dx * 3.0).clamp(0.0, 1.0),
            ];
            let pass = test_depth_row(zs, target.depth.as_deref(), row_start, self.depth_test);
            if pass[0] || pass[1] || pass[2] || pass[3] {
                let ws = if tri.perspective_vary {
                    [
                        safe_recip(row_iw),
                        safe_recip(row_iw + tri.inv_w.dx),
                        safe_recip(row_iw + tri.inv_w.dx * 2.0),
                        safe_recip(row_iw + tri.inv_w.dx * 3.0),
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
                    let u = (row_s + tp.s.dx * fx) * w;
                    let v = (row_t + tp.t.dx * fx) * w;
                    let texel = sample_tile_mip(tile_mip, u, v, wrap_s, wrap_t);
                    let [mut r, mut g, mut b, a] =
                        combine_tex_color(texel, self.color_mode, row_c, c_dx, fx, w);
                    if !test_alpha(a, self.alpha_test) {
                        continue;
                    }
                    let idx = row_start + rx;
                    if self.depth_write {
                        if let Some(ref mut depth_buf) = target.depth {
                            depth_buf[idx] = zs[rx].to_bits();
                        }
                    }
                    if let Some(fog) = self.fog {
                        let eye = (row_eye + tri.eye_depth.dx * fx) * w;
                        [r, g, b] = apply_linear_fog_u8([r, g, b], eye, fog);
                    }
                    target.color[idx] = if self.blend == FastBlend::None {
                        pack_argb(r, g, b, a)
                    } else {
                        blend_argb([r, g, b, a], target.color[idx], self.blend)
                    };
                }
            }
            if ry < 3 {
                row_z += tri.z.dy;
                row_iw += tri.inv_w.dy;
                row_s += tp.s.dy;
                row_t += tp.t.dy;
                if self.fog.is_some() {
                    row_eye += tri.eye_depth.dy;
                }
                if need_rgb {
                    row_c[0] += tri.color[0].dy;
                    row_c[1] += tri.color[1].dy;
                    row_c[2] += tri.color[2].dy;
                }
                if need_a {
                    row_c[3] += tri.color[3].dy;
                }
            }
        }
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
        let depth = tri.z.eval(x_rel, y_rel).clamp(0.0, 1.0);
        if !test_depth_px(depth, target.depth.as_deref(), idx, self.depth_test) {
            return;
        }
        let w = if tri.perspective_vary {
            safe_recip(tri.inv_w.eval(x_rel, y_rel))
        } else {
            1.0
        };
        let tp = &tri.tex[self.unit];
        let u = tp.s.eval(x_rel, y_rel) * w;
        let v = tp.t.eval(x_rel, y_rel) * w;
        let lod = resolve_pixel_lod(tri, self.unit, u, v, w, tile_lods);
        let mip = resolve_tile_mip(self.tex, self.unit_state, lod);
        let texel = sample_tile_mip(mip, u, v, self.unit_state.wrap_s, self.unit_state.wrap_t);
        let row_c = eval_vary_color(tri, self.color_mode, x_rel, y_rel);
        let [mut r, mut g, mut b, a] =
            combine_tex_color(texel, self.color_mode, row_c, [0.0; 4], 0.0, w);
        if !test_alpha(a, self.alpha_test) {
            return;
        }
        if self.depth_write {
            if let Some(ref mut depth_buf) = target.depth {
                depth_buf[idx] = depth.to_bits();
            }
        }
        if let Some(fog) = self.fog {
            let eye = tri.eye_depth.eval(x_rel, y_rel) * w;
            [r, g, b] = apply_linear_fog_u8([r, g, b], eye, fog);
        }
        target.color[idx] = if self.blend == FastBlend::None {
            pack_argb(r, g, b, a)
        } else {
            blend_argb([r, g, b, a], target.color[idx], self.blend)
        };
    }
}
