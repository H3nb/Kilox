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
    choice::ChoiceGroupKind, font::FontSpec, lcdui::LcduiFault, ui::UiState, ExecutionError,
};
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
const TITLE_VERTICAL_PADDING: u32 = 4;
const SIDE_PADDING_LIMIT: u32 = 4;
pub(super) const LINE_GAP: u32 = 2;
const CHOICE_IMAGE_EDGE: u32 = 16;
const CHOICE_WRAP_LINES: usize = 4;
const ELLIPSIS: [u16; 3] = [b'.' as u16, b'.' as u16, b'.' as u16];

/// Height left for Form items after the optional fixed title row.
pub(super) fn content_height(screen: &Surface, title: Option<&[u16]>) -> u32 {
    let height = screen.dimensions().1;
    let reserved = title.map_or(0, |_| title_row_height(BitmapFont::unifont()));
    height.saturating_sub(reserved)
}

pub(super) fn canvas_command_row_height() -> u32 {
    title_row_height(BitmapFont::unifont())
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
    let font = BitmapFont::unifont();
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
pub(super) struct ItemRow<'a> {
    pub label: Option<&'a [u16]>,
    pub text: Option<&'a [u16]>,
    pub read_only: bool,
    pub choice: Option<ChoiceRow<'a>>,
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
    let font = BitmapFont::unifont();
    let screen_width = screen.dimensions().0;
    let width = screen_width.saturating_sub(side_padding(screen_width).saturating_mul(2));
    let first_line = content_lines(items.take(row), width, font).count() as u32;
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

struct ContentLine<'a> {
    text: &'a [u16],
    color: u32,
    marker: &'static [u16],
    marker_width: u32,
    image: Option<&'a Surface>,
    image_width: u32,
    ellipsis: usize,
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
    let font = BitmapFont::unifont();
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
        content_lines(items.clone(), text_width, font)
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

    for (row, line) in content_lines(items, text_width, font)
        .skip(scroll)
        .take(visible_lines)
        .enumerate()
    {
        let origin = Point {
            x: horizontal_padding as i32,
            y: (content_top + row as u32 * line_step) as i32,
        };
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
    Ok(scroll as u32)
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
) -> impl Iterator<Item = ContentLine<'a>> {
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
        label.chain(value)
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
        let font = BitmapFont::unifont();
        assert_eq!(font.char_width(b'i' as u16), 8);
        let text = [b'i' as u16; 8];
        let items = std::iter::once(ItemRow {
            label: None,
            text: Some(&text),
            read_only: false,
            choice: None,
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
            [..width as usize * (title_row_height(BitmapFont::unifont()) - 1) as usize];
        assert!(title_pixels.iter().any(|pixel| *pixel != WHITE));
    }
}
