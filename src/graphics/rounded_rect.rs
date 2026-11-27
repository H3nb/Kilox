// SPDX-License-Identifier: GPL-3.0-only
use super::{intersect, source_over, Graphics, Region};

impl Graphics<'_> {
    /// Fills the rounded rectangle with pixel-center ellipse coverage.
    ///
    /// Nonpositive rectangle extents draw nothing. Arc dimensions are
    /// diameters; this backend clamps them to the rectangle. A nonpositive
    /// diameter on either axis gives square corners.
    pub fn fill_round_rect(&mut self, bounds: Region, arc_width: i32, arc_height: i32) {
        if bounds.width <= 0 || bounds.height <= 0 || self.state.alpha() == 0 {
            return;
        }

        let arc_width = arc_width.clamp(0, bounds.width);
        let arc_height = arc_height.clamp(0, bounds.height);
        if arc_width == 0 || arc_height == 0 {
            self.fill_rect(bounds);
            return;
        }

        let translation = self.state.translation;
        let area = intersect(bounds, translation, self.state.clip);
        if area.width == 0 || area.height == 0 {
            return;
        }

        let left = i64::from(bounds.x) + i64::from(translation.x);
        let top = i64::from(bounds.y) + i64::from(translation.y);
        let width = i64::from(bounds.width);
        let height = i64::from(bounds.height);
        let arc_width = i64::from(arc_width);
        let arc_height = i64::from(arc_height);
        let color = self.state.color;
        let opaque = self.state.alpha() == 255;
        let stride = self.target.dimensions().0 as usize;
        let pixels = self.target.pixels_mut();

        for row in 0..i64::from(area.height) {
            let y = i64::from(area.origin.y) + row;
            let local_y = y - top;
            let corner_y = if 2 * local_y + 1 < arc_height {
                Some(local_y)
            } else {
                let from_bottom = height - local_y - 1;
                (2 * from_bottom + 1 < arc_height).then_some(from_bottom)
            };
            let cut = corner_y.map_or(0, |corner_y| {
                row_corner_cut(arc_width, arc_height, corner_y)
            });
            let first = i64::from(area.origin.x).max(left + cut);
            let end = (i64::from(area.origin.x) + i64::from(area.width)).min(left + width - cut);
            if first >= end {
                continue;
            }

            let start = y as usize * stride + first as usize;
            let finish = y as usize * stride + end as usize;
            if opaque {
                pixels[start..finish].fill(color);
            } else {
                for pixel in &mut pixels[start..finish] {
                    *pixel = source_over(color, *pixel);
                }
            }
        }
    }
}

fn row_corner_cut(arc_width: i64, arc_height: i64, y: i64) -> i64 {
    let last_left_pixel = (arc_width - 1) / 2;
    if !inside_corner(last_left_pixel, y, arc_width, arc_height) {
        // Begin at the middle strip; for a full oval, opposing cuts can leave
        // this row empty when no pixel center falls inside the ellipse.
        return arc_width / 2;
    }

    let (mut low, mut high) = (0, last_left_pixel);
    while low < high {
        let middle = low + (high - low) / 2;
        if inside_corner(middle, y, arc_width, arc_height) {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    low
}

fn inside_corner(x: i64, y: i64, arc_width: i64, arc_height: i64) -> bool {
    let width = i128::from(arc_width);
    let height = i128::from(arc_height);
    let dx = (2 * i128::from(x) + 1 - width) * height;
    let dy = (height - 1 - 2 * i128::from(y)) * width;
    let diameter_product = width * height;
    dx * dx + dy * dy <= diameter_product * diameter_product
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surface::{Point, Surface};

    #[test]
    fn large_geometry_writes_only_pixels_inside_the_clip() {
        let mut target = Surface::new(2, 2, 0xffff_ffff).unwrap();
        let mut state = super::super::GraphicsState::new(&target);
        state
            .translate(Point {
                x: 2 - i32::MAX,
                y: 0,
            })
            .unwrap();
        let mut graphics = Graphics::bind_image(&mut target, &mut state).unwrap();
        graphics.fill_round_rect(
            Region {
                x: i32::MAX - 2,
                y: 0,
                width: i32::MAX,
                height: 2,
            },
            2,
            2,
        );
        assert_eq!(graphics.target.pixels(), &[0xff00_0000; 4]);
    }

    #[test]
    fn translucent_ellipse_pixels_are_composited_once() {
        let mut target = Surface::new(5, 5, 0xff00_0000).unwrap();
        let mut state = super::super::GraphicsState::new(&target);
        state.set_argb_color(0x8012_3456);
        let mut graphics = Graphics::bind_image(&mut target, &mut state).unwrap();
        graphics.fill_round_rect(
            Region {
                x: 0,
                y: 0,
                width: 5,
                height: 5,
            },
            5,
            5,
        );

        for y in 0..5 {
            for x in 0..5 {
                let corner = matches!((x, y), (0, 0) | (4, 0) | (0, 4) | (4, 4));
                let expected = if corner { 0xff00_0000 } else { 0xff09_1a2b };
                assert_eq!(graphics.target.pixels()[y * 5 + x], expected);
            }
        }
    }
}
