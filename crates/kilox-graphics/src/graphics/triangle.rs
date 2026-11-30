// SPDX-License-Identifier: GPL-3.0-only
use super::{source_over, Graphics, RasterLine};
use crate::surface::Point;

impl Graphics<'_> {
    /// Fills with the current color, including the samples of all three edges.
    /// Boundary sampling and degenerate triangles follow the local line policy.
    pub fn fill_triangle(&mut self, a: Point, b: Point, c: Point) {
        self.raster_triangle([a, b, c], self.state.color, true);
    }

    pub(super) fn raster_triangle(&mut self, vertices: [Point; 3], color: u32, filled: bool) {
        let clip = self.state.clip;
        if clip.width == 0 || clip.height == 0 || color >> 24 == 0 {
            return;
        }
        let vertices = vertices.map(|p| {
            (
                i64::from(p.x) + i64::from(self.state.translation.x),
                i64::from(p.y) + i64::from(self.state.translation.y),
            )
        });
        let [a, b, c] = vertices;
        let edges = [
            RasterLine::new(a, b),
            RasterLine::new(b, c),
            RasterLine::new(c, a),
        ];
        let area = cross(a, b, c);
        let left = a.0.min(b.0).min(c.0).max(i64::from(clip.origin.x));
        let top = a.1.min(b.1).min(c.1).max(i64::from(clip.origin.y));
        let right =
            (a.0.max(b.0).max(c.0) + 1).min(i64::from(clip.origin.x) + i64::from(clip.width));
        let bottom =
            (a.1.max(b.1).max(c.1) + 1).min(i64::from(clip.origin.y) + i64::from(clip.height));
        let stride = self.target.dimensions().0 as usize;
        let pixels = self.target.pixels_mut_preserving_opacity();
        // Evaluate only the clipped vertex bounds. Include the original line
        // samples as well as the geometric interior, compositing their union once.
        for y in top..bottom {
            for x in left..right {
                let p = (x, y);
                let inside = filled
                    && area != 0
                    && [(a, b), (b, c), (c, a)].into_iter().all(|(from, to)| {
                        let side = cross(from, to, p);
                        if area > 0 {
                            side >= 0
                        } else {
                            side <= 0
                        }
                    });
                if inside || edges.iter().any(|edge| edge.contains(p)) {
                    let index = y as usize * stride + x as usize;
                    pixels[index] = source_over(color, pixels[index]);
                }
            }
        }
    }
}

fn cross(a: (i64, i64), b: (i64, i64), p: (i64, i64)) -> i128 {
    i128::from(b.0 - a.0) * i128::from(p.1 - a.1) - i128::from(b.1 - a.1) * i128::from(p.0 - a.0)
}
