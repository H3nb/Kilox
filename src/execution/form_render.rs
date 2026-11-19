// SPDX-License-Identifier: GPL-3.0-only
//! Host raster layout for a small, static MIDP Form slice.
//!
//! The content model follows the public MIDP 2.0 [`Form`](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Form.html)
//! and [`StringItem`](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/StringItem.html)
//! APIs. Visible-text truncation uses an ellipsis as a project-selected visual
//! marker for accepted MIDP 2.1 JSR 118 MR2 change 6
//! (https://jcp.org/aboutJava/communityprocess/maintenance/jsr118/JSR_118_MR2_Changelog.pdf).
//! Row spacing, title height, line wrapping and scrolling remain host layout
//! policy; this is not a complete LCDUI layout engine.

use super::ExecutionError;
use crate::graphics::text::{BitmapFont, TextError};
use crate::graphics::{Graphics, GraphicsState};
use crate::surface::{Point, Rect, Surface};

const WHITE: u32 = 0xffff_ffff;
const TITLE_COLOR: u32 = 0xff18_3550;
const LABEL_COLOR: u32 = 0xff24_3f_58;
const TEXT_COLOR: u32 = 0xff00_0000;
const TITLE_RULE_COLOR: u32 = 0xffa0_a0_a0;
const TITLE_VERTICAL_PADDING: u32 = 4;
const SIDE_PADDING_LIMIT: u32 = 4;
const LINE_GAP: u32 = 2;
const ELLIPSIS: [u16; 3] = [b'.' as u16, b'.' as u16, b'.' as u16];

/// Height left for Form items after the optional fixed title row.
pub(super) fn content_height(screen: &Surface, title: Option<&[u16]>) -> u32 {
    let height = screen.dimensions().1;
    let reserved = title.map_or(0, |_| title_row_height(BitmapFont::unifont()));
    height.saturating_sub(reserved)
}

/// Renders labels and text as vertically stacked, width-wrapped rows.
///
/// `requested_scroll` and the returned offset count visual content lines. The
/// title is fixed above the content viewport and does not participate in scroll.
pub(super) fn render<'a>(
    screen: &mut Surface,
    title: Option<&'a [u16]>,
    items: impl Iterator<Item = (Option<&'a [u16]>, Option<&'a [u16]>)> + Clone,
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

    let total_lines = count_content_lines(items.clone(), text_width, font);
    let visible_lines = visible_line_count(content_height, font.height(), line_step);
    let max_scroll = total_lines
        .saturating_sub(visible_lines)
        .min(u64::from(u32::MAX));
    let actual_scroll = u64::from(requested_scroll).min(max_scroll);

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

    let mut absolute_line = 0u64;
    let mut rendered_line = 0u64;
    for (label, text) in items {
        if let Some(label) = label {
            render_wrapped_text(
                &mut graphics,
                label,
                RowKind::Label,
                text_width,
                horizontal_padding,
                content_top,
                line_step,
                actual_scroll,
                visible_lines,
                font,
                &mut absolute_line,
                &mut rendered_line,
            )?;
        }
        if rendered_line >= visible_lines {
            break;
        }
        if let Some(text) = text {
            render_wrapped_text(
                &mut graphics,
                text,
                RowKind::Text,
                text_width,
                horizontal_padding,
                content_top,
                line_step,
                actual_scroll,
                visible_lines,
                font,
                &mut absolute_line,
                &mut rendered_line,
            )?;
        }
        if rendered_line >= visible_lines {
            break;
        }
    }

    Ok(actual_scroll as u32)
}

fn title_row_height(font: BitmapFont) -> u32 {
    font.height()
        .saturating_add(TITLE_VERTICAL_PADDING.saturating_mul(2))
}

fn side_padding(width: u32) -> u32 {
    (width / 4).min(SIDE_PADDING_LIMIT)
}

fn visible_line_count(viewport_height: u32, line_height: u32, line_step: u32) -> u64 {
    if viewport_height == 0 {
        return 0;
    }
    if viewport_height <= line_height {
        return 1;
    }
    1 + u64::from((viewport_height - line_height) / line_step)
}

fn count_content_lines<'a>(
    items: impl Iterator<Item = (Option<&'a [u16]>, Option<&'a [u16]>)>,
    width: u32,
    font: BitmapFont,
) -> u64 {
    let mut count = 0u64;
    for (label, text) in items {
        if let Some(label) = label {
            count = count.saturating_add(count_wrapped_lines(label, width, font));
        }
        if let Some(text) = text {
            count = count.saturating_add(count_wrapped_lines(text, width, font));
        }
    }
    count
}

fn count_wrapped_lines(text: &[u16], width: u32, font: BitmapFont) -> u64 {
    let mut lines = WrappedLines::new(text, width, font);
    let mut count = 0u64;
    while lines.next().is_some() {
        count = count.saturating_add(1);
    }
    count
}

#[derive(Clone, Copy)]
enum RowKind {
    Label,
    Text,
}

#[allow(clippy::too_many_arguments)]
fn render_wrapped_text(
    graphics: &mut Graphics<'_>,
    text: &[u16],
    kind: RowKind,
    width: u32,
    horizontal_padding: u32,
    content_top: u32,
    line_step: u32,
    scroll: u64,
    visible_lines: u64,
    font: BitmapFont,
    absolute_line: &mut u64,
    rendered_line: &mut u64,
) -> Result<(), ExecutionError> {
    let mut lines = WrappedLines::new(text, width, font);
    while let Some(range) = lines.next() {
        if *absolute_line >= scroll && *rendered_line < visible_lines {
            let y = u64::from(content_top)
                .saturating_add(rendered_line.saturating_mul(u64::from(line_step)));
            let point = Point {
                x: i32::try_from(horizontal_padding)
                    .map_err(|_| ExecutionError::InvalidHeapState)?,
                y: i32::try_from(y).map_err(|_| ExecutionError::InvalidHeapState)?,
            };
            graphics.state_mut().set_color(match kind {
                RowKind::Label => LABEL_COLOR,
                RowKind::Text => TEXT_COLOR,
            });
            graphics
                .draw_text(font, &text[range], point, 0)
                .map_err(map_text_error)?;
            *rendered_line = rendered_line.saturating_add(1);
        }
        *absolute_line = absolute_line.saturating_add(1);
        if *rendered_line >= visible_lines {
            break;
        }
    }
    Ok(())
}

fn draw_title(
    graphics: &mut Graphics<'_>,
    title: &[u16],
    screen_width: u32,
    row_height: u32,
    horizontal_padding: u32,
    font: BitmapFont,
) -> Result<(), ExecutionError> {
    let available_width = screen_width.saturating_sub(horizontal_padding.saturating_mul(2));
    let (prefix_len, ellipsis_len) = title_layout(title, available_width, font);
    let y = row_height.saturating_sub(font.height()) / 2;
    let point = Point {
        x: i32::try_from(horizontal_padding).map_err(|_| ExecutionError::InvalidHeapState)?,
        y: i32::try_from(y).map_err(|_| ExecutionError::InvalidHeapState)?,
    };

    graphics.state_mut().set_color(TITLE_COLOR);
    if prefix_len != 0 {
        graphics
            .draw_text(font, &title[..prefix_len], point, 0)
            .map_err(map_text_error)?;
    }
    if ellipsis_len != 0 {
        let prefix_width = measure_units(&title[..prefix_len], font);
        let marker_x = horizontal_padding.saturating_add(prefix_width);
        graphics
            .draw_text(
                font,
                &ELLIPSIS[..ellipsis_len],
                Point {
                    x: i32::try_from(marker_x).map_err(|_| ExecutionError::InvalidHeapState)?,
                    y: point.y,
                },
                0,
            )
            .map_err(map_text_error)?;
    }
    Ok(())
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

fn map_text_error(error: TextError) -> ExecutionError {
    match error {
        TextError::TextLimitExceeded => ExecutionError::StringLimitExceeded,
        TextError::InvalidAnchor | TextError::InvalidRange => ExecutionError::InvalidHeapState,
    }
}

fn is_line_break(unit: u16) -> bool {
    matches!(unit, 0x000a | 0x000d)
}

struct WrappedLines<'a> {
    text: &'a [u16],
    width: u32,
    font: BitmapFont,
    next: usize,
    trailing_empty: bool,
    empty_input_pending: bool,
    done: bool,
}

impl<'a> WrappedLines<'a> {
    fn new(text: &'a [u16], width: u32, font: BitmapFont) -> Self {
        Self {
            text,
            width,
            font,
            next: 0,
            trailing_empty: false,
            empty_input_pending: text.is_empty(),
            done: false,
        }
    }
}

impl Iterator for WrappedLines<'_> {
    type Item = std::ops::Range<usize>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        if self.empty_input_pending {
            self.empty_input_pending = false;
            self.done = true;
            return Some(0..0);
        }
        if self.trailing_empty {
            self.trailing_empty = false;
            self.done = true;
            return Some(self.text.len()..self.text.len());
        }

        let start = self.next;
        if start >= self.text.len() {
            self.done = true;
            return None;
        }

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
                self.next = next;
                self.trailing_empty = next == self.text.len();
                return Some(start..index);
            }

            let next_width = used_width.saturating_add(self.font.char_width(unit));
            if index > start && next_width > self.width {
                if let Some((end, next)) = last_space {
                    self.next = next;
                    return Some(start..end);
                }
                self.next = index;
                return Some(start..index);
            }

            used_width = next_width;
            index += 1;
            if unit == b' ' as u16 {
                last_space = Some((index, index));
            }
        }

        self.done = true;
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
        let items = std::iter::once((None, Some(text.as_slice())));
        let mut screen = Surface::new(40, 18, WHITE).unwrap();

        assert_eq!(render(&mut screen, None, items.clone(), 0).unwrap(), 0);
        assert_eq!(render(&mut screen, None, items, u32::MAX).unwrap(), 1);
    }

    #[test]
    fn truncated_title_draws_a_visible_marker_on_a_white_surface() {
        let title = [b'i' as u16; 8];
        let mut screen = Surface::new(32, 40, 0).unwrap();
        render(
            &mut screen,
            Some(&title),
            std::iter::empty::<(Option<&[u16]>, Option<&[u16]>)>(),
            0,
        )
        .unwrap();

        let (width, _) = screen.dimensions();
        let title_pixels = &screen.pixels()
            [..width as usize * (title_row_height(BitmapFont::unifont()) - 1) as usize];
        assert!(title_pixels.iter().any(|pixel| *pixel != WHITE));
    }
}
