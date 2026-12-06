// SPDX-License-Identifier: GPL-3.0-only
//! Host raster layout for a small, static MIDP Form slice.
//!
//! The content model follows the public MIDP 2.0 [`Form`](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Form.html)
//! and [`StringItem`](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/StringItem.html)
//! APIs. Visible-text truncation uses an ellipsis as a project-selected visual
//! marker for accepted MIDP 2.1 JSR 118 MR2 change 6
//! (<https://jcp.org/aboutJava/communityprocess/maintenance/jsr118/JSR_118_MR2_Changelog.pdf>).
//! Row spacing, title height, line wrapping and scrolling remain host layout
//! policy; this is not a complete LCDUI layout engine.

use super::{
    choice::ChoiceGroupKind, font::FontSpec, form_items::CustomItemSlot, lcdui::LcduiFault,
    ui::UiState,
};
use crate::execution::{ExecutionError, ObjectId};
use crate::graphics::text::{BitmapFont, TextError};
use crate::graphics::{Graphics, GraphicsState, ImageAnchor, ImageTransform, Region};
use crate::surface::{Point, Rect, Surface};
use kilox_host::{Renderer3d, Shape2d};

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
        LcduiFault::Host(error) => error,
        LcduiFault::Guest(_) => ExecutionError::InvalidHeapState,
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
    screen: &mut Surface,
    title: Option<&'a [u16]>,
    items: impl Iterator<Item = ItemRow<'a>> + Clone,
    requested_scroll: u32,
) -> Result<u32, ExecutionError> {
    let (scroll, _) = render_with_slots(screen, title, items, requested_scroll)?;
    Ok(scroll)
}

/// Renders a Form and records the visible screen-space slots of any `CustomItem` rows.
pub(super) fn render_with_slots<'a>(
    screen: &mut Surface,
    title: Option<&'a [u16]>,
    items: impl Iterator<Item = ItemRow<'a>> + Clone,
    requested_scroll: u32,
) -> Result<(u32, Vec<CustomItemSlot>), ExecutionError> {
    let font = BitmapFont::system();
    let (screen_width, screen_height) = screen.dimensions();
    let reserved_title = title.map_or(0, |_| title_row_height(font));
    let content_height = content_height(screen, title);
    let content_top = screen_height.saturating_sub(content_height);
    let horizontal_padding = side_padding(screen_width);
    let text_width = screen_width.saturating_sub(horizontal_padding.saturating_mul(2));
    let line_step = font.height().saturating_add(LINE_GAP).max(1);

    screen.pixels_mut().fill(WHITE);
    if title.is_some() && screen_height != 0 {
        let rule_y = reserved_title.min(screen_height).saturating_sub(1);
        screen.fill(
            Rect {
                origin: Point {
                    x: 0,
                    y: i32::try_from(rule_y).map_err(|_| ExecutionError::InvalidHeapState)?,
                },
                width: screen_width,
                height: 1,
            },
            TITLE_RULE_COLOR,
        );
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

    let mut state = GraphicsState::new(screen);
    let mut graphics =
        Graphics::bind(screen, &mut state).map_err(|_| ExecutionError::InvalidHeapState)?;
    if let Some(title) = title {
        draw_title(
            &mut graphics,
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
                    &mut graphics,
                    origin,
                    text_width,
                    font.height(),
                    value,
                    max_value,
                    interactive,
                ),
                WidgetLine::Image(surface, reserved_h) => {
                    let (w, h) = surface.dimensions();
                    let draw_w = w.min(text_width);
                    let draw_h = h
                        .min(reserved_h)
                        .min(screen_height.saturating_sub(origin.y as u32));
                    if draw_w > 0 && draw_h > 0 {
                        let _ = graphics.draw_region(
                            surface,
                            Region {
                                x: 0,
                                y: 0,
                                width: draw_w as i32,
                                height: draw_h as i32,
                            },
                            ImageTransform::None,
                            origin,
                            ImageAnchor::TOP_LEFT,
                        );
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
        graphics.state_mut().set_color(line.color);
        if !line.marker.is_empty() {
            graphics
                .draw_text(font, line.marker, origin, 0)
                .map_err(map_text_error)?;
        }
        if let Some(image) = line.image.filter(|_| line.image_width > 0) {
            let (width, height) = image.dimensions();
            graphics
                .draw_region(
                    image,
                    Region {
                        x: 0,
                        y: 0,
                        width: width.min(CHOICE_IMAGE_EDGE).min(line.image_width) as i32,
                        height: height.min(CHOICE_IMAGE_EDGE) as i32,
                    },
                    ImageTransform::None,
                    Point {
                        x: origin.x + line.marker_width as i32,
                        y: origin.y,
                    },
                    ImageAnchor::TOP_LEFT,
                )
                .map_err(|_| ExecutionError::InvalidHeapState)?;
        }
        let text_origin = Point {
            x: origin.x + (line.marker_width + line.image_width) as i32,
            y: origin.y,
        };
        graphics
            .draw_text(font, line.text, text_origin, 0)
            .map_err(map_text_error)?;
        if line.ellipsis != 0 {
            graphics
                .draw_text(
                    font,
                    &ELLIPSIS[..line.ellipsis],
                    Point {
                        x: text_origin.x + measure_units(line.text, font) as i32,
                        y: origin.y,
                    },
                    0,
                )
                .map_err(map_text_error)?;
        }
    }
    Ok((scroll as u32, custom_slots))
}

fn draw_gauge(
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

fn title_row_height(font: BitmapFont) -> u32 {
    font.height()
        .saturating_add(TITLE_VERTICAL_PADDING.saturating_mul(2))
}

pub(super) fn side_padding(width: u32) -> u32 {
    (width / 4).min(SIDE_PADDING_LIMIT)
}

pub(super) fn visible_line_count(viewport_height: u32, line_height: u32, line_step: u32) -> u64 {
    if viewport_height == 0 {
        return 0;
    }
    if viewport_height <= line_height {
        return 1;
    }
    1 + u64::from((viewport_height - line_height) / line_step)
}

fn content_lines<'a>(
    items: impl Iterator<Item = ItemRow<'a>>,
    width: u32,
    font: BitmapFont,
    line_step: u32,
) -> impl Iterator<Item = ContentLine<'a>> {
    let step = line_step.max(1);
    items.flat_map(move |item| {
        let label = item
            .label
            .into_iter()
            .flat_map(move |units| text_lines(units, LABEL_COLOR, width, font, None));
        let value = item.text.into_iter().flat_map(move |units| {
            let color = if item.choice.is_some_and(|choice| choice.focused) {
                0xff0054a6
            } else if item.read_only {
                READ_ONLY_COLOR
            } else {
                TEXT_COLOR
            };
            text_lines(units, color, width, font, item.choice)
        });
        let widget = widget_lines(item.widget, step);
        label.chain(value).chain(widget)
    })
}

fn widget_lines<'a>(
    widget: Option<WidgetRow<'a>>,
    line_step: u32,
) -> impl Iterator<Item = ContentLine<'a>> {
    let (count, first, rest) = match widget {
        None => (0usize, None, None),
        Some(WidgetRow::Gauge {
            value,
            max_value,
            interactive,
        }) => (
            1,
            Some(WidgetLine::Gauge {
                value,
                max_value,
                interactive,
            }),
            None,
        ),
        Some(WidgetRow::Image(surface)) => {
            let h = surface.dimensions().1;
            let rows = h.div_ceil(line_step).max(1) as usize;
            (
                rows,
                Some(WidgetLine::Image(
                    surface,
                    (rows as u32).saturating_mul(line_step),
                )),
                Some(WidgetLine::Spacer),
            )
        }
        Some(WidgetRow::Spacer(h)) => {
            let rows = h.div_ceil(line_step) as usize;
            (rows, Some(WidgetLine::Spacer), Some(WidgetLine::Spacer))
        }
        Some(WidgetRow::Custom { id, width, height }) => {
            let rows = height.max(1).div_ceil(line_step).max(1) as usize;
            (
                rows,
                Some(WidgetLine::CustomStart { id, width, height }),
                Some(WidgetLine::CustomCont),
            )
        }
    };
    (0..count).map(move |idx| ContentLine {
        text: &[],
        color: TEXT_COLOR,
        marker: &[],
        marker_width: 0,
        image: None,
        image_width: 0,
        ellipsis: 0,
        widget: if idx == 0 { first } else { rest },
    })
}

fn text_lines<'a>(
    units: &'a [u16],
    color: u32,
    width: u32,
    font: BitmapFont,
    choice: Option<ChoiceRow<'a>>,
) -> impl Iterator<Item = ContentLine<'a>> {
    let marker = choice.map_or(&[][..], choice_marker);
    let marker_width = measure_units(marker, font);
    let image = choice.and_then(|choice| choice.image);
    let image_width = image.map_or(0, |image| {
        (image.dimensions().0.min(CHOICE_IMAGE_EDGE) + 2).min(width.saturating_sub(marker_width))
    });
    let available = width.saturating_sub(marker_width + image_width);
    let lines = choice.map_or(
        usize::MAX,
        |choice| {
            if choice.wrap {
                CHOICE_WRAP_LINES
            } else {
                1
            }
        },
    );

    WrappedLines::new(units, available, font)
        .take(lines)
        .enumerate()
        .map(move |(row, range)| {
            let text = &units[range.clone()];
            let (prefix, ellipsis) = if row + 1 == lines && range.end < units.len() {
                title_layout(&units[range.start..], available, font)
            } else {
                (text.len(), 0)
            };
            ContentLine {
                text: &units[range.start..range.start + prefix],
                color,
                marker: if row == 0 { marker } else { &[] },
                marker_width,
                image: if row == 0 { image } else { None },
                image_width,
                ellipsis,
                widget: None,
            }
        })
}

fn choice_marker(row: ChoiceRow<'_>) -> &'static [u16] {
    match (row.kind, row.selected) {
        (ChoiceGroupKind::Exclusive, true) => &[b'(' as u16, b'*' as u16, b')' as u16, b' ' as u16],
        (ChoiceGroupKind::Exclusive, false) => {
            &[b'(' as u16, b' ' as u16, b')' as u16, b' ' as u16]
        }
        (ChoiceGroupKind::Multiple, true) => &[b'[' as u16, b'x' as u16, b']' as u16, b' ' as u16],
        (ChoiceGroupKind::Multiple, false) => &[b'[' as u16, b' ' as u16, b']' as u16, b' ' as u16],
        (ChoiceGroupKind::Popup, _) => &[b'v' as u16, b' ' as u16],
    }
}

fn draw_title(
    graphics: &mut Graphics<'_>,
    title: &[u16],
    screen_width: u32,
    row_height: u32,
    horizontal_padding: u32,
    font: BitmapFont,
) -> Result<(), ExecutionError> {
    graphics.state_mut().set_color(TITLE_COLOR);
    for (units, point) in title_parts(title, screen_width, row_height, horizontal_padding, font)? {
        if !units.is_empty() {
            graphics
                .draw_text(font, units, point, 0)
                .map_err(map_text_error)?;
        }
    }
    Ok(())
}

fn title_parts(
    title: &[u16],
    screen_width: u32,
    row_height: u32,
    horizontal_padding: u32,
    font: BitmapFont,
) -> Result<[(&[u16], Point); 2], ExecutionError> {
    let available_width = screen_width.saturating_sub(horizontal_padding.saturating_mul(2));
    let (prefix_len, ellipsis_len) = title_layout(title, available_width, font);
    let y = row_height.saturating_sub(font.height()) / 2;
    let point = Point {
        x: i32::try_from(horizontal_padding).map_err(|_| ExecutionError::InvalidHeapState)?,
        y: i32::try_from(y).map_err(|_| ExecutionError::InvalidHeapState)?,
    };

    let prefix = &title[..prefix_len];
    let marker_x = horizontal_padding.saturating_add(if ellipsis_len == 0 {
        0
    } else {
        measure_units(prefix, font)
    });
    let marker = Point {
        x: i32::try_from(marker_x).map_err(|_| ExecutionError::InvalidHeapState)?,
        y: point.y,
    };
    Ok([(prefix, point), (&ELLIPSIS[..ellipsis_len], marker)])
}

fn title_layout(title: &[u16], available_width: u32, font: BitmapFont) -> (usize, usize) {
    let mut first_line_end = title.len();
    let mut has_hidden_line = false;
    for (index, unit) in title.iter().copied().enumerate() {
        if is_line_break(unit) {
            first_line_end = index;
            let mut next = index + 1;
            if unit == b'\r' as u16 && title.get(next) == Some(&(b'\n' as u16)) {
                next += 1;
            }
            has_hidden_line = next < title.len();
            break;
        }
    }

    let mut used_width = 0u32;
    let mut width_overflow = false;
    for (index, unit) in title[..first_line_end].iter().copied().enumerate() {
        let next_width = used_width.saturating_add(font.char_width(unit));
        if next_width > available_width {
            first_line_end = index;
            width_overflow = true;
            break;
        }
        used_width = next_width;
    }

    if !has_hidden_line && !width_overflow {
        return (first_line_end, 0);
    }
    if available_width == 0 {
        return (0, 0);
    }

    let dot_width = font.char_width(ELLIPSIS[0]).max(1);
    let ellipsis_len = (available_width / dot_width).clamp(1, ELLIPSIS.len() as u32) as usize;
    let marker_width = dot_width.saturating_mul(ellipsis_len as u32);
    let prefix_limit = available_width.saturating_sub(marker_width);
    let mut prefix_len = 0usize;
    let mut prefix_width = 0u32;
    for unit in title[..first_line_end].iter().copied() {
        let next_width = prefix_width.saturating_add(font.char_width(unit));
        if next_width > prefix_limit {
            break;
        }
        prefix_width = next_width;
        prefix_len += 1;
    }
    (prefix_len, ellipsis_len)
}

fn measure_units(units: &[u16], font: BitmapFont) -> u32 {
    units.iter().fold(0u32, |width, unit| {
        width.saturating_add(font.char_width(*unit))
    })
}

pub(super) fn map_text_error(error: TextError) -> ExecutionError {
    match error {
        TextError::TextLimitExceeded => ExecutionError::StringLimitExceeded,
        TextError::InvalidAnchor | TextError::InvalidRange => ExecutionError::InvalidHeapState,
    }
}

fn is_line_break(unit: u16) -> bool {
    matches!(unit, 0x000a | 0x000d)
}

pub(super) struct WrappedLines<'a> {
    text: &'a [u16],
    width: u32,
    font: BitmapFont,
    next: Option<usize>,
}

impl<'a> WrappedLines<'a> {
    pub(super) fn new(text: &'a [u16], width: u32, font: BitmapFont) -> Self {
        Self {
            text,
            width,
            font,
            next: Some(0),
        }
    }
}

impl Iterator for WrappedLines<'_> {
    type Item = std::ops::Range<usize>;

    fn next(&mut self) -> Option<Self::Item> {
        let start = self.next.take()?;
        let mut index = start;
        let mut used_width = 0u32;
        let mut last_space = None;
        while index < self.text.len() {
            let unit = self.text[index];
            if is_line_break(unit) {
                let mut next = index + 1;
                if unit == b'\r' as u16 && self.text.get(next) == Some(&(b'\n' as u16)) {
                    next += 1;
                }
                self.next = Some(next);
                return Some(start..index);
            }

            let next_width = used_width.saturating_add(self.font.char_width(unit));
            if index > start && next_width > self.width {
                let end = last_space.unwrap_or(index);
                self.next = Some(end);
                return Some(start..end);
            }

            used_width = next_width;
            index += 1;
            if unit == b' ' as u16 {
                last_space = Some(index);
            }
        }

        Some(start..self.text.len())
    }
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

        assert_eq!(render(&mut screen, None, items.clone(), 0).unwrap(), 0);
        assert_eq!(render(&mut screen, None, items, u32::MAX).unwrap(), 1);
    }

    #[test]
    fn truncated_title_draws_a_visible_marker_on_a_white_surface() {
        let title = [b'i' as u16; 8];
        let mut screen = Surface::new(32, 40, 0).unwrap();
        render(&mut screen, Some(&title), std::iter::empty(), 0).unwrap();

        let (width, _) = screen.dimensions();
        let title_pixels = &screen.pixels()
            [..width as usize * (title_row_height(BitmapFont::system()) - 1) as usize];
        assert!(title_pixels.iter().any(|pixel| *pixel != WHITE));
    }
}
