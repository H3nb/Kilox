// SPDX-License-Identifier: GPL-3.0-only
use super::super::choice::ChoiceGroupKind;
use super::target::ScreenTarget;
use crate::graphics::text::BitmapFont;
#[cfg(test)]
use crate::graphics::text::TextError;
use crate::graphics::GraphicsState;
use crate::profile::ExecutionError;
use crate::surface::Point;

use super::{
    ChoiceRow, ContentLine, ItemRow, WidgetLine, WidgetRow, CHOICE_IMAGE_EDGE, CHOICE_WRAP_LINES,
    ELLIPSIS, LABEL_COLOR, READ_ONLY_COLOR, SIDE_PADDING_LIMIT, TEXT_COLOR, TITLE_COLOR,
    TITLE_VERTICAL_PADDING,
};
#[allow(unused_imports)]
use crate::profile::extensions::*;

pub(super) fn title_row_height(font: BitmapFont) -> u32 {
    font.height()
        .saturating_add(TITLE_VERTICAL_PADDING.saturating_mul(2))
}

pub(crate) fn side_padding(width: u32) -> u32 {
    (width / 4).min(SIDE_PADDING_LIMIT)
}

/// Logical preferred image `(width, height)` for `Display.getBestImageWidth/Height`.
///
/// `LIST_ELEMENT` (1) and `CHOICE_GROUP_ELEMENT` (2) match `CHOICE_IMAGE_EDGE` used
/// when rasterizing choice rows; `ALERT` (3) uses the Alert content width and half
/// the Alert content viewport height so alert text still fits below the image.
pub(crate) fn best_image_size(
    screen: &crate::surface::Surface,
    image_type: i32,
) -> Option<(i32, i32)> {
    let (screen_width, screen_height) = screen.dimensions();
    let text_width = screen_width.saturating_sub(side_padding(screen_width).saturating_mul(2));
    let viewport_height = screen_height.saturating_sub(title_row_height(BitmapFont::system()));
    let (width, height) = match image_type {
        1 | 2 => (
            CHOICE_IMAGE_EDGE.min(text_width),
            CHOICE_IMAGE_EDGE.min(viewport_height),
        ),
        3 => (text_width, viewport_height / 2),
        _ => return None,
    };
    Some((
        i32::try_from(width).unwrap_or(i32::MAX),
        i32::try_from(height).unwrap_or(i32::MAX),
    ))
}

pub(crate) fn visible_line_count(viewport_height: u32, line_height: u32, line_step: u32) -> u64 {
    if viewport_height == 0 {
        return 0;
    }
    if viewport_height <= line_height {
        return 1;
    }
    1 + u64::from((viewport_height - line_height) / line_step)
}

pub(super) fn content_lines<'a>(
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

pub(super) fn widget_lines<'a>(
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

pub(super) fn text_lines<'a>(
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

pub(super) fn choice_marker(row: ChoiceRow<'_>) -> &'static [u16] {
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

pub(super) fn draw_title(
    target: &mut ScreenTarget<'_>,
    state: &mut GraphicsState,
    title: &[u16],
    screen_width: u32,
    row_height: u32,
    horizontal_padding: u32,
    font: BitmapFont,
) -> Result<(), ExecutionError> {
    state.set_color(TITLE_COLOR);
    for (units, point) in title_parts(title, screen_width, row_height, horizontal_padding, font)? {
        if !units.is_empty() {
            target.draw_text(state, font, units, point)?;
        }
    }
    Ok(())
}

pub(super) fn title_parts(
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

pub(super) fn title_layout(
    title: &[u16],
    available_width: u32,
    font: BitmapFont,
) -> (usize, usize) {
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

pub(super) fn measure_units(units: &[u16], font: BitmapFont) -> u32 {
    units.iter().fold(0u32, |width, unit| {
        width.saturating_add(font.char_width(*unit))
    })
}

#[cfg(test)]
pub(crate) fn map_text_error(error: TextError) -> ExecutionError {
    match error {
        TextError::TextLimitExceeded => ExecutionError::StringLimitExceeded,
        TextError::InvalidAnchor | TextError::InvalidRange => ExecutionError::InvalidHeapState,
    }
}

pub(super) fn is_line_break(unit: u16) -> bool {
    matches!(unit, 0x000a | 0x000d)
}

pub(crate) struct WrappedLines<'a> {
    text: &'a [u16],
    width: u32,
    font: BitmapFont,
    next: Option<usize>,
}

impl<'a> WrappedLines<'a> {
    pub(crate) fn new(text: &'a [u16], width: u32, font: BitmapFont) -> Self {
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
