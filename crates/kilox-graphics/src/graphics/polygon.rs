// SPDX-License-Identifier: GPL-3.0-only
use super::{source_over, Graphics, RasterLine};
use crate::surface::{Point, SurfaceError};

impl Graphics<'_> {
    /// Draws the closed outline in a single pass using explicit ARGB without
    /// double-blending shared vertices or overlapping segments.
    pub fn draw_nokia_polygon(
        &mut self,
        vertices: &[Point],
        argb: u32,
    ) -> Result<(), SurfaceError> {
        if vertices.is_empty() {
            return Ok(());
        }
        self.raster_nokia_polygon(vertices, argb, false)
    }

    /// Fills the closed path by the Nokia even-odd rule using explicit ARGB.
    pub fn fill_nokia_polygon(
        &mut self,
        vertices: &[Point],
        argb: u32,
    ) -> Result<(), SurfaceError> {
        if vertices.len() < 3 {
            return Ok(());
        }
        self.raster_nokia_polygon(vertices, argb, true)
    }

    fn raster_nokia_polygon(
        &mut self,
        vertices: &[Point],
        argb: u32,
        filled: bool,
    ) -> Result<(), SurfaceError> {
        let clip = self.state.clip;
        if clip.width == 0 || clip.height == 0 || argb >> 24 == 0 {
            return Ok(());
        }

        let top = i64::from(clip.origin.y);
        let bottom = top + i64::from(clip.height);
        let dx = i64::from(self.state.translation.x);
        let dy = i64::from(self.state.translation.y);
        let mut edges = Vec::new();
        edges
            .try_reserve_exact(vertices.len())
            .map_err(|_| SurfaceError::AllocationFailed)?;
        for (&a, &b) in vertices.iter().zip(vertices.iter().cycle().skip(1)) {
            let (a, b) = if a.y <= b.y { (a, b) } else { (b, a) };
            let y0 = i64::from(a.y) + dy;
            let y1 = i64::from(b.y) + dy;
            if y0 < bottom && y1 >= top {
                let from = (i64::from(a.x) + dx, y0);
                let to = (i64::from(b.x) + dx, y1);
                edges.push((from, to, RasterLine::new(from, to)));
            }
        }
        let (Some(first_y), Some(last_y)) = (
            edges.iter().map(|(from, _, _)| from.1).min(),
            edges.iter().map(|(_, to, _)| to.1).max(),
        ) else {
            return Ok(());
        };
        let mut crossings = Vec::new();
        if filled {
            crossings
                .try_reserve_exact(edges.len())
                .map_err(|_| SurfaceError::AllocationFailed)?;
        }
        let mut spans = Vec::new();
        let span_capacity = if filled {
            edges.len() + edges.len() / 2
        } else {
            edges.len()
        };
        spans
            .try_reserve_exact(span_capacity)
            .map_err(|_| SurfaceError::AllocationFailed)?;
        let left = i64::from(clip.origin.x);
        let right = left + i64::from(clip.width);
        let stride = self.target.dimensions().0 as usize;
        let pixels = self.target.pixels_mut_preserving_opacity();
        for y in first_y.max(top)..(last_y + 1).min(bottom) {
            spans.clear();
            if filled {
                crossings.clear();
            }
            for &((x0, y0), (x1, y1), ref line) in &edges {
                if let Some((start, end)) = line.horizontal_span(y) {
                    spans.push((start.max(left), end.min(right)));
                }
                // Half-open edges count a shared vertex only once when crossing it.
                if filled && (y0..y1).contains(&y) {
                    let numerator = i128::from(x1 - x0) * i128::from(y - y0);
                    crossings
                        .push((x0 + ceil_div(numerator, i128::from(y1 - y0))).clamp(left, right));
                }
            }
            if filled {
                crossings.sort_unstable();
                let (pairs, _) = crossings.as_chunks::<2>();
                spans.extend(pairs.iter().map(|&[start, end]| (start, end)));
            }
            spans.sort_unstable();
            let row = y as usize * stride;
            let mut drawn_until = left;
            for (start, end) in spans.iter().copied() {
                let start = start.max(drawn_until);
                if start >= end {
                    continue;
                }
                drawn_until = end;
                let span = &mut pixels[row + start as usize..row + end as usize];
                if argb >> 24 == 255 {
                    span.fill(argb);
                } else {
                    for pixel in span {
                        *pixel = source_over(argb, *pixel);
                    }
                }
            }
        }
        Ok(())
    }
}

impl RasterLine {
    /// The half-open span of line samples on row y. For shallow lines, invert
    /// the same nearest-integer rounding used by RasterLine::minor.
    fn horizontal_span(&self, y: i64) -> Option<(i64, i64)> {
        if self.steep {
            return (self.from.0..=self.to.0).contains(&y).then(|| {
                let x = self.minor(y);
                (x, x + 1)
            });
        }
        let (x0, y0) = self.from;
        let (x1, y1) = self.to;
        if !(y0.min(y1)..=y0.max(y1)).contains(&y) {
            return None;
        }
        if y0 == y1 {
            return Some((x0, x1 + 1));
        }
        let length = i128::from(x1 - x0);
        let rise = i128::from(y1.abs_diff(y0));
        let lower = i128::from(y.abs_diff(y0)) * length - length / 2;
        let start = x0 + ceil_div(lower, rise).max(0);
        let end = x0 + ceil_div(lower + length, rise).min(x1 - x0 + 1);
        Some((start, end))
    }
}

fn ceil_div(numerator: i128, denominator: i128) -> i64 {
    (-(-numerator).div_euclid(denominator)) as i64
}
