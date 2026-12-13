// SPDX-License-Identifier: GPL-3.0-only
//! Fixed-point untextured flat/Gouraud triangle fast path (`UntexturedGouraud`).

use super::{
    apply_linear_fog_u8, blend_argb, f32_to_u8, pack_argb, test_depth_px, test_depth_row,
    FastBlend, FastDepthTest, FastLinearFog,
};
use crate::raster::tile::TileKernel;
use crate::raster::triangle::TriangleSetup;
use crate::raster::{safe_recip, RasterTarget};
use kilox_host::MAX_TEX_UNITS;

const FP16_COLOR_SCALE: f32 = 255.0 * 65_536.0;

#[inline]
fn fp16_to_u8(v: i32) -> u32 {
    ((v.saturating_add(32_768)) >> 16).clamp(0, 255) as u32
}

/// Fast Path 3: untextured flat/Gouraud shading with depth test/write, optional linear fog,
/// and optional standard `SrcAlpha` blend.
pub(super) struct UntexturedGouraudKernel {
    pub depth_test: FastDepthTest,
    pub depth_write: bool,
    pub blend: FastBlend,
    pub fog: Option<FastLinearFog>,
}

impl UntexturedGouraudKernel {
    fn fill_interior_const(
        &self,
        target: &mut RasterTarget<'_>,
        tri: &TriangleSetup<'_>,
        tx: i32,
        ty: i32,
        const_rgba: [u8; 4],
    ) {
        let stride = target.width as usize;
        let x0_rel = (tx as f32 + 0.5) - tri.origin_x;
        let y0_rel = (ty as f32 + 0.5) - tri.origin_y;
        let mut row_z = tri.z.eval(x0_rel, y0_rel);
        let mut row_iw = tri.inv_w.eval(x0_rel, y0_rel);
        let mut row_eye = if self.fog.is_some() {
            tri.eye_depth.eval(x0_rel, y0_rel)
        } else {
            0.0
        };
        let c = [
            u32::from(const_rgba[0]),
            u32::from(const_rgba[1]),
            u32::from(const_rgba[2]),
            u32::from(const_rgba[3]),
        ];
        let packed = pack_argb(c[0], c[1], c[2], c[3]);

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
                let color_row = &mut target.color[row_start..row_start + 4];
                if let Some(fog) = self.fog {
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
                        let eye = (row_eye + tri.eye_depth.dx * rx as f32) * ws[rx];
                        let [r, g, b] = apply_linear_fog_u8([c[0], c[1], c[2]], eye, fog);
                        color_row[rx] = if self.blend == FastBlend::None {
                            pack_argb(r, g, b, c[3])
                        } else {
                            blend_argb([r, g, b, c[3]], color_row[rx], self.blend)
                        };
                    }
                } else if self.blend == FastBlend::None {
                    for rx in 0..4usize {
                        if pass[rx] {
                            color_row[rx] = packed;
                        }
                    }
                } else {
                    for rx in 0..4usize {
                        if pass[rx] {
                            color_row[rx] = blend_argb(c, color_row[rx], self.blend);
                        }
                    }
                }
            }
            if ry < 3 {
                row_z += tri.z.dy;
                if self.fog.is_some() {
                    row_iw += tri.inv_w.dy;
                    row_eye += tri.eye_depth.dy;
                }
            }
        }
    }

    fn fill_interior_gouraud(
        &self,
        target: &mut RasterTarget<'_>,
        tri: &TriangleSetup<'_>,
        tx: i32,
        ty: i32,
    ) {
        let stride = target.width as usize;
        let x0_rel = (tx as f32 + 0.5) - tri.origin_x;
        let y0_rel = (ty as f32 + 0.5) - tri.origin_y;
        let mut row_z = tri.z.eval(x0_rel, y0_rel);
        let mut row_iw = tri.inv_w.eval(x0_rel, y0_rel);
        let mut row_eye = if self.fog.is_some() {
            tri.eye_depth.eval(x0_rel, y0_rel)
        } else {
            0.0
        };
        let mut row_c: [f32; 4] = std::array::from_fn(|c| tri.color[c].eval(x0_rel, y0_rel));
        let c_dx = [
            tri.color[0].dx,
            tri.color[1].dx,
            tri.color[2].dx,
            tri.color[3].dx,
        ];
        let c_dx_fp = c_dx.map(|d| (d.clamp(-4.0, 4.0) * FP16_COLOR_SCALE) as i32);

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
                let color_row = &mut target.color[row_start..row_start + 4];
                if !tri.perspective_vary {
                    let mut fp = row_c.map(|v| (v.clamp(-2.0, 3.0) * FP16_COLOR_SCALE) as i32);
                    for rx in 0..4usize {
                        if pass[rx] {
                            let mut r = fp16_to_u8(fp[0]);
                            let mut g = fp16_to_u8(fp[1]);
                            let mut b = fp16_to_u8(fp[2]);
                            let a = fp16_to_u8(fp[3]);
                            if let Some(fog) = self.fog {
                                let eye = row_eye + tri.eye_depth.dx * rx as f32;
                                [r, g, b] = apply_linear_fog_u8([r, g, b], eye, fog);
                            }
                            color_row[rx] = if self.blend == FastBlend::None {
                                pack_argb(r, g, b, a)
                            } else {
                                blend_argb([r, g, b, a], color_row[rx], self.blend)
                            };
                        }
                        fp[0] = fp[0].wrapping_add(c_dx_fp[0]);
                        fp[1] = fp[1].wrapping_add(c_dx_fp[1]);
                        fp[2] = fp[2].wrapping_add(c_dx_fp[2]);
                        fp[3] = fp[3].wrapping_add(c_dx_fp[3]);
                    }
                } else {
                    let ws = [
                        safe_recip(row_iw),
                        safe_recip(row_iw + tri.inv_w.dx),
                        safe_recip(row_iw + tri.inv_w.dx * 2.0),
                        safe_recip(row_iw + tri.inv_w.dx * 3.0),
                    ];
                    for rx in 0..4usize {
                        if !pass[rx] {
                            continue;
                        }
                        let fx = rx as f32;
                        let w = ws[rx];
                        let mut r = f32_to_u8((row_c[0] + c_dx[0] * fx) * w);
                        let mut g = f32_to_u8((row_c[1] + c_dx[1] * fx) * w);
                        let mut b = f32_to_u8((row_c[2] + c_dx[2] * fx) * w);
                        let a = f32_to_u8((row_c[3] + c_dx[3] * fx) * w);
                        if let Some(fog) = self.fog {
                            let eye = (row_eye + tri.eye_depth.dx * fx) * w;
                            [r, g, b] = apply_linear_fog_u8([r, g, b], eye, fog);
                        }
                        color_row[rx] = if self.blend == FastBlend::None {
                            pack_argb(r, g, b, a)
                        } else {
                            blend_argb([r, g, b, a], color_row[rx], self.blend)
                        };
                    }
                }
            }
            if ry < 3 {
                row_z += tri.z.dy;
                row_iw += tri.inv_w.dy;
                if self.fog.is_some() {
                    row_eye += tri.eye_depth.dy;
                }
                row_c[0] += tri.color[0].dy;
                row_c[1] += tri.color[1].dy;
                row_c[2] += tri.color[2].dy;
                row_c[3] += tri.color[3].dy;
            }
        }
    }
}

impl TileKernel for UntexturedGouraudKernel {
    fn fill_interior_tile(
        &self,
        target: &mut RasterTarget<'_>,
        tri: &TriangleSetup<'_>,
        tx: i32,
        ty: i32,
    ) {
        if let Some(const_rgba) = tri.const_color {
            self.fill_interior_const(target, tri, tx, ty, const_rgba);
        } else {
            self.fill_interior_gouraud(target, tri, tx, ty);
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
        _tile_lods: Option<&[Option<f32>; MAX_TEX_UNITS]>,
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
        let w = if tri.perspective_vary && (tri.const_color.is_none() || self.fog.is_some()) {
            safe_recip(tri.inv_w.eval(x_rel, y_rel))
        } else {
            1.0
        };
        let [mut r, mut g, mut b, a] = if let Some(c) = tri.const_color {
            [
                u32::from(c[0]),
                u32::from(c[1]),
                u32::from(c[2]),
                u32::from(c[3]),
            ]
        } else {
            [
                f32_to_u8(tri.color[0].eval(x_rel, y_rel) * w),
                f32_to_u8(tri.color[1].eval(x_rel, y_rel) * w),
                f32_to_u8(tri.color[2].eval(x_rel, y_rel) * w),
                f32_to_u8(tri.color[3].eval(x_rel, y_rel) * w),
            ]
        };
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
