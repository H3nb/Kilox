// SPDX-License-Identifier: GPL-3.0-only
use crate::graphics::{Graphics, Region};
use crate::surface::Point;

use super::{
    GAUGE_BORDER_INTERACTIVE, GAUGE_BORDER_STATIC, GAUGE_FILL_INTERACTIVE, GAUGE_FILL_STATIC,
};
#[allow(unused_imports)]
use crate::profile::extensions::*;

pub(super) fn draw_gauge(
    graphics: &mut Graphics<'_>,
    origin: Point,
    width: u32,
    row_height: u32,
    value: i32,
    max_value: i32,
    interactive: bool,
) {
    if width < 4 || row_height < 4 {
        return;
    }
    let bar_h = row_height.saturating_sub(2).max(4);
    let top_y = origin.y + ((row_height.saturating_sub(bar_h)) / 2) as i32;
    let border_color = if interactive {
        GAUGE_BORDER_INTERACTIVE
    } else {
        GAUGE_BORDER_STATIC
    };
    let fill_color = if interactive {
        GAUGE_FILL_INTERACTIVE
    } else {
        GAUGE_FILL_STATIC
    };
    graphics.state_mut().set_color(border_color);
    graphics.draw_rect(Region {
        x: origin.x,
        y: top_y,
        width: (width - 1) as i32,
        height: (bar_h - 1) as i32,
    });
    let inner_w = width.saturating_sub(4);
    let inner_h = bar_h.saturating_sub(4).max(1);
    let inner_x = origin.x + 2;
    let inner_y = top_y + 2;
    if inner_w == 0 {
        return;
    }
    graphics.state_mut().set_color(fill_color);
    if max_value > 0 {
        let clamped = value.clamp(0, max_value) as u64;
        let fill_w = ((u64::from(inner_w) * clamped) / (max_value as u64)) as u32;
        if fill_w > 0 {
            graphics.fill_rect(Region {
                x: inner_x,
                y: inner_y,
                width: fill_w as i32,
                height: inner_h as i32,
            });
        }
    } else if value == 2 || value == 3 {
        // Indefinite CONTINUOUS_RUNNING (2) or INCREMENTAL_UPDATING (3)
        let block_w = (inner_w / 3).max(2).min(inner_w);
        let offset = (inner_w.saturating_sub(block_w)) / 2;
        graphics.fill_rect(Region {
            x: inner_x + offset as i32,
            y: inner_y,
            width: block_w as i32,
            height: inner_h as i32,
        });
    }
}
