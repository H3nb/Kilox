// SPDX-License-Identifier: GPL-3.0-only

use kilox_host::Point;

/// Aspect-preserving viewport in physical pixels, shared by rendering and input mapping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub(super) logical: (u32, u32),
    pub(super) output: (u32, u32),
    pub(super) rect: [f32; 4],
}

impl Viewport {
    pub fn fit(logical: (u32, u32), output: (u32, u32)) -> Option<Self> {
        let (lw, lh) = logical;
        let (ow, oh) = output;
        if lw == 0 || lh == 0 || ow == 0 || oh == 0 || lw.max(lh) > i32::MAX as u32 {
            return None;
        }
        let [ow_f, oh_f] = [ow, oh].map(f64::from);
        let (width, height) = if u64::from(ow) * u64::from(lh) <= u64::from(oh) * u64::from(lw) {
            (ow_f, ow_f * f64::from(lh) / f64::from(lw))
        } else {
            (oh_f * f64::from(lw) / f64::from(lh), oh_f)
        };
        Some(Self {
            logical,
            output,
            rect: [
                ((ow_f - width) * 0.5) as f32,
                ((oh_f - height) * 0.5) as f32,
                width as f32,
                height as f32,
            ],
        })
    }

    /// Rejects points on letterbox bars and maps the painted area back to logical pixels.
    pub fn map_input(self, x: f64, y: f64) -> Option<Point> {
        let [left, top, width, height] = self.rect.map(f64::from);
        let x = (x - left) / width;
        let y = (y - top) / height;
        if !(0.0..1.0).contains(&x) || !(0.0..1.0).contains(&y) {
            return None;
        }
        Some(Point {
            x: (x * f64::from(self.logical.0)) as i32,
            y: (y * f64::from(self.logical.1)) as i32,
        })
    }
}
