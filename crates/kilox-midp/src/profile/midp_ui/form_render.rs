// SPDX-License-Identifier: MPL-2.0
//! Host raster layout for a small, static MIDP Form slice.
//!
//! The content model follows the public MIDP 2.0 [`Form`](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Form.html)
//! and [`StringItem`](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/StringItem.html)
//! APIs. Visible-text truncation uses an ellipsis as a project-selected visual
//! marker for accepted MIDP 2.1 JSR 118 MR2 change 6
//! (<https://jcp.org/aboutJava/communityprocess/maintenance/jsr118/JSR_118_MR2_Changelog.pdf>).
//! Row spacing, title height, line wrapping and scrolling remain host layout
//! policy; this is not a complete LCDUI layout engine.

use super::{choice::ChoiceGroupKind, font::FontSpec, form_items::CustomItemSlot, ui::UiState};
use crate::graphics::text::BitmapFont;
use crate::graphics::{GraphicsState, Region};
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::NativeFault;
use crate::profile::{ExecutionError, ObjectId};
use crate::surface::{Point, Rect, Surface};
use kilox_host::{Renderer3d, Shape2d};

pub(crate) mod gauge;
pub(crate) mod layout;
pub(crate) mod target;

use gauge::draw_gauge;
pub(super) use layout::{best_image_size, side_padding, visible_line_count, WrappedLines};
use layout::{content_lines, draw_title, measure_units, title_parts, title_row_height};
pub(super) use target::ScreenTarget;

const WHITE: u32 = 0xffff_ffff;
const TITLE_COLOR: u32 = 0xff18_3550;
const LABEL_COLOR: u32 = 0xff24_3f58;
const TEXT_COLOR: u32 = 0xff00_0000;
const READ_ONLY_COLOR: u32 = 0xff60_6060;
const TITLE_RULE_COLOR: u32 = 0xffa0_a0a0;
const GAUGE_BORDER_INTERACTIVE: u32 = 0xff24_3f58;
const GAUGE_BORDER_STATIC: u32 = 0xff80_8080;
const GAUGE_FILL_INTERACTIVE: u32 = 0xff00_54a6;
const GAUGE_FILL_STATIC: u32 = 0xff3a_7ca5;
const TITLE_VERTICAL_PADDING: u32 = 4;
const SIDE_PADDING_LIMIT: u32 = 4;
pub(super) const LINE_GAP: u32 = 2;
const CHOICE_IMAGE_EDGE: u32 = 16;
const CHOICE_WRAP_LINES: usize = 4;
const ELLIPSIS: [u16; 3] = [b'.' as u16, b'.' as u16, b'.' as u16];

/// Height left for Form items after the optional fixed title row.
pub(super) fn content_height(screen: &Surface, title: Option<&[u16]>) -> u32 {
    let height = screen.dimensions().1;
    let reserved = title.map_or(0, |_| title_row_height(BitmapFont::system()));
    height.saturating_sub(reserved)
}

pub(super) fn canvas_command_row_height() -> u32 {
    title_row_height(BitmapFont::system())
}

pub(super) fn paint_canvas_command_row(
    ui: &mut UiState,
    mut renderer: Option<&mut (dyn Renderer3d + Send + 'static)>,
    top: u32,
    label: &[u16],
) -> Result<(), ExecutionError> {
    let (width, height) = ui.screen.dimensions();
    let row = Rect {
        origin: Point {
            x: 0,
            y: top as i32,
        },
        width,
        height: height - top,
    };
    let mut state = GraphicsState::from_parts((width, height), row.origin, row, WHITE)
        .map_err(|_| ExecutionError::InvalidHeapState)?;
    let host_error = |error| match error {
        NativeFault::Host(error) => error,
        _ => ExecutionError::InvalidHeapState,
    };
    let font = BitmapFont::system();
    let parts = title_parts(label, width, row.height, side_padding(width), font)?;
    ui.draw_screen_shape(
        renderer.as_deref_mut(),
        &mut state,
        Shape2d::FillRect(Region {
            x: 0,
            y: 0,
            width: width as i32,
            height: row.height as i32,
        }),
        None,
    )
    .map_err(host_error)?;
    state.set_color(TITLE_COLOR);
    let spec = FontSpec::default().screen_font(font);
    for (units, point) in parts {
        if !units.is_empty() {
            ui.draw_screen_text(
                renderer.as_deref_mut(),
                &mut state,
                (font, spec),
                units,
                point,
                0,
            )
            .map_err(host_error)?;
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub(super) enum WidgetRow<'a> {
    Gauge {
        value: i32,
        max_value: i32,
        interactive: bool,
    },
    Image(&'a Surface),
    Spacer(u32),
    Custom {
        id: ObjectId,
        width: u32,
        height: u32,
    },
}

#[derive(Clone, Copy)]
pub(super) struct ItemRow<'a> {
    pub label: Option<&'a [u16]>,
    pub text: Option<&'a [u16]>,
    pub read_only: bool,
    pub choice: Option<ChoiceRow<'a>>,
    pub widget: Option<WidgetRow<'a>>,
}

#[derive(Clone, Copy)]
pub(super) struct ChoiceRow<'a> {
    pub kind: ChoiceGroupKind,
    pub selected: bool,
    pub image: Option<&'a Surface>,
    pub wrap: bool,
    pub focused: bool,
}

pub(super) fn reveal_row<'a>(
    screen: &Surface,
    title: Option<&[u16]>,
    items: impl Iterator<Item = ItemRow<'a>>,
    row: usize,
    scroll: u32,
) -> u32 {
    let font = BitmapFont::system();
    let screen_width = screen.dimensions().0;
    let width = screen_width.saturating_sub(side_padding(screen_width).saturating_mul(2));
    let first_line =
        content_lines(items.take(row), width, font, font.height() + LINE_GAP).count() as u32;
    let visible = visible_line_count(
        content_height(screen, title),
        font.height(),
        font.height() + LINE_GAP,
    ) as u32;
    scroll.clamp(
        first_line.saturating_sub(visible.saturating_sub(1)),
        first_line,
    )
}

#[derive(Clone, Copy)]
enum WidgetLine<'a> {
    Gauge {
        value: i32,
        max_value: i32,
        interactive: bool,
    },
    Image(&'a Surface, u32),
    Spacer,
    CustomStart {
        id: ObjectId,
        width: u32,
        height: u32,
    },
    CustomCont,
}

struct ContentLine<'a> {
    text: &'a [u16],
    color: u32,
    marker: &'static [u16],
    marker_width: u32,
    image: Option<&'a Surface>,
    image_width: u32,
    ellipsis: usize,
    widget: Option<WidgetLine<'a>>,
}

/// Renders labels and text as vertically stacked, width-wrapped rows.
///
/// `requested_scroll` and the returned offset count visual content lines. The
/// title is fixed above the content viewport and does not participate in scroll.
pub(super) fn render<'a>(
    target: &mut ScreenTarget<'_>,
    title: Option<&'a [u16]>,
    items: impl Iterator<Item = ItemRow<'a>> + Clone,
    requested_scroll: u32,
) -> Result<u32, ExecutionError> {
    let (scroll, _) = render_with_slots(target, title, items, requested_scroll)?;
    Ok(scroll)
}

/// Renders a Form and records the visible screen-space slots of any `CustomItem` rows.
pub(super) fn render_with_slots<'a>(
    target: &mut ScreenTarget<'_>,
    title: Option<&'a [u16]>,
    items: impl Iterator<Item = ItemRow<'a>> + Clone,
    requested_scroll: u32,
) -> Result<(u32, Vec<CustomItemSlot>), ExecutionError> {
    let font = BitmapFont::system();
    let (screen_width, screen_height) = target.dimensions();
    let reserved_title = title.map_or(0, |_| title_row_height(font));
    let content_height = content_height(target.surface(), title);
    let content_top = screen_height.saturating_sub(content_height);
    let horizontal_padding = side_padding(screen_width);
    let text_width = screen_width.saturating_sub(horizontal_padding.saturating_mul(2));
    let line_step = font.height().saturating_add(LINE_GAP).max(1);

    let mut state = GraphicsState::new(target.surface());
    state.set_color(WHITE);
    target.fill_rect(
        &mut state,
        Region {
            x: 0,
            y: 0,
            width: i32::try_from(screen_width).map_err(|_| ExecutionError::InvalidHeapState)?,
            height: i32::try_from(screen_height).map_err(|_| ExecutionError::InvalidHeapState)?,
        },
    )?;
    if title.is_some() && screen_height != 0 {
        let rule_y = reserved_title.min(screen_height).saturating_sub(1);
        state.set_color(TITLE_RULE_COLOR);
        target.fill_rect(
            &mut state,
            Region {
                x: 0,
                y: i32::try_from(rule_y).map_err(|_| ExecutionError::InvalidHeapState)?,
                width: i32::try_from(screen_width).map_err(|_| ExecutionError::InvalidHeapState)?,
                height: 1,
            },
        )?;
    }

    let visible_lines = visible_line_count(content_height, font.height(), line_step) as usize;
    let scroll = if requested_scroll == 0 || visible_lines == 0 {
        0
    } else {
        let requested = requested_scroll as usize;
        content_lines(items.clone(), text_width, font, line_step)
            .take(requested.saturating_add(visible_lines))
            .count()
            .saturating_sub(visible_lines)
    };

    if let Some(title) = title {
        draw_title(
            target,
            &mut state,
            title,
            screen_width,
            reserved_title,
            horizontal_padding,
            font,
        )?;
    }

    let mut custom_slots = Vec::new();
    for (row, line) in content_lines(items, text_width, font, line_step)
        .skip(scroll)
        .take(visible_lines)
        .enumerate()
    {
        let origin = Point {
            x: horizontal_padding as i32,
            y: (content_top + row as u32 * line_step) as i32,
        };
        if let Some(widget) = line.widget {
            match widget {
                WidgetLine::Gauge {
                    value,
                    max_value,
                    interactive,
                } => draw_gauge(
                    target,
                    &mut state,
                    origin,
                    text_width,
                    font.height(),
                    value,
                    max_value,
                    interactive,
                )?,
                WidgetLine::Image(surface, reserved_h) => {
                    let (w, h) = surface.dimensions();
                    let draw_w = w.min(text_width);
                    let draw_h = h
                        .min(reserved_h)
                        .min(screen_height.saturating_sub(origin.y as u32));
                    if draw_w > 0 && draw_h > 0 {
                        target.draw_region(
                            &mut state,
                            surface,
                            Region {
                                x: 0,
                                y: 0,
                                width: draw_w as i32,
                                height: draw_h as i32,
                            },
                            origin,
                        )?;
                    }
                }
                WidgetLine::Spacer | WidgetLine::CustomCont => {}
                WidgetLine::CustomStart { id, width, height } => {
                    let avail_h = screen_height.saturating_sub(origin.y as u32);
                    let slot_w = width.min(text_width);
                    let slot_h = height.min(avail_h);
                    if slot_w > 0 && slot_h > 0 {
                        custom_slots.push(CustomItemSlot {
                            id,
                            origin_x: origin.x,
                            origin_y: origin.y,
                            width: slot_w,
                            height: slot_h,
                        });
                    }
                }
            }
            continue;
        }
        state.set_color(line.color);
        if !line.marker.is_empty() {
            target.draw_text(&mut state, font, line.marker, origin)?;
        }
        if let Some(image) = line.image.filter(|_| line.image_width > 0) {
            let (width, height) = image.dimensions();
            target.draw_region(
                &mut state,
                image,
                Region {
                    x: 0,
                    y: 0,
                    width: width.min(CHOICE_IMAGE_EDGE).min(line.image_width) as i32,
                    height: height.min(CHOICE_IMAGE_EDGE) as i32,
                },
                Point {
                    x: origin.x + line.marker_width as i32,
                    y: origin.y,
                },
            )?;
        }
        let text_origin = Point {
            x: origin.x + (line.marker_width + line.image_width) as i32,
            y: origin.y,
        };
        target.draw_text(&mut state, font, line.text, text_origin)?;
        if line.ellipsis != 0 {
            target.draw_text(
                &mut state,
                font,
                &ELLIPSIS[..line.ellipsis],
                Point {
                    x: text_origin.x + measure_units(line.text, font) as i32,
                    y: origin.y,
                },
            )?;
        }
    }
    match target {
        ScreenTarget::Resident { ui, .. } => ui.raster.pending_cpu = true,
        #[cfg(test)]
        ScreenTarget::Cpu(_) => {}
    }
    Ok((scroll as u32, custom_slots))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_reservation_matches_content_height_and_clamps_tiny_surfaces() {
        let screen = Surface::new(80, 64, 0).unwrap();
        assert_eq!(content_height(&screen, None), 64);
        assert_eq!(content_height(&screen, Some(&[])), 40);

        let tiny = Surface::new(2, 8, 0).unwrap();
        assert_eq!(content_height(&tiny, Some(&[])), 0);
    }

    #[test]
    fn wrapped_content_clamps_scroll_to_last_visible_line() {
        let font = BitmapFont::system();
        assert_eq!(font.char_width(b'i' as u16), 4);
        let text = [b'i' as u16; 16];
        let items = std::iter::once(ItemRow {
            label: None,
            text: Some(&text),
            read_only: false,
            choice: None,
            widget: None,
        });
        let mut screen = Surface::new(40, 18, WHITE).unwrap();

        assert_eq!(
            render(&mut ScreenTarget::Cpu(&mut screen), None, items.clone(), 0).unwrap(),
            0
        );
        assert_eq!(
            render(&mut ScreenTarget::Cpu(&mut screen), None, items, u32::MAX).unwrap(),
            1
        );
    }

    #[test]
    fn truncated_title_draws_a_visible_marker_on_a_white_surface() {
        let title = [b'i' as u16; 8];
        let mut screen = Surface::new(32, 40, 0).unwrap();
        render(
            &mut ScreenTarget::Cpu(&mut screen),
            Some(&title),
            std::iter::empty(),
            0,
        )
        .unwrap();

        let (width, _) = screen.dimensions();
        assert!(screen.pixels().iter().all(|pixel| pixel >> 24 == 255));
        assert_eq!(screen.pixels()[0], WHITE);
        let title_pixels = &screen.pixels()
            [..width as usize * (title_row_height(BitmapFont::system()) - 1) as usize];
        assert!(title_pixels.iter().any(|pixel| *pixel != WHITE));
    }
}
