// SPDX-License-Identifier: GPL-3.0-only
//! MIDP 2.0 Alert state, timeout and raster behavior.
//!
//! The guest contract follows the public MIDP 2.0 [`Alert`](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Alert.html)
//! API. A mutable image is retained by identity and its display snapshot is
//! captured when construction or `setImage` occurs. Alert layout and the
//! default timeout are deterministic host policy; the API leaves these choices
//! implementation dependent.

use super::{
    form,
    form_binding::Call,
    form_render::{self, WrappedLines, LINE_GAP},
    gc, *,
};
use crate::graphics::text::BitmapFont;
use crate::graphics::{Graphics, GraphicsState, ImageAnchor};
use crate::surface::{Point, Surface};

pub(super) const DEFAULT_TIMEOUT: i32 = 2_000;
pub(super) const FOREVER: i32 = -2;

const IMAGE_TEXT_GAP_SLOTS: usize = 1;
const TEXT_COLOR: u32 = 0xff00_0000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AlertState {
    pub fields: Vec<Value>,
    pub title: Option<ObjectId>,
    pub text: Option<ObjectId>,
    pub image: Option<ObjectId>,
    pub image_snapshot: Option<ObjectId>,
    pub alert_type: Option<ObjectId>,
    pub timeout: i32,
    pub scroll: u32,
    pub dirty: bool,
    /// Application commands only. MIDP's implicit DISMISS_COMMAND is not stored.
    pub commands: Vec<ObjectId>,
    /// `None` represents the Alert default listener.
    pub listener: Option<ObjectId>,
}

impl Default for AlertState {
    fn default() -> Self {
        Self {
            fields: Vec::new(),
            title: None,
            text: None,
            image: None,
            image_snapshot: None,
            alert_type: None,
            timeout: DEFAULT_TIMEOUT,
            scroll: 0,
            dirty: true,
            commands: Vec::new(),
            listener: None,
        }
    }
}

pub(super) fn get(objects: &[ObjectRecord], id: ObjectId) -> Option<&AlertState> {
    match &heap_object(objects, id)?.body {
        ObjectBody::Alert(state) => Some(state),
        _ => None,
    }
}

pub(super) fn get_mut(objects: &mut [ObjectRecord], id: ObjectId) -> Option<&mut AlertState> {
    match &mut heap_object_mut(objects, id)?.body {
        ObjectBody::Alert(state) => Some(state),
        _ => None,
    }
}

fn image(objects: &[ObjectRecord], id: ObjectId) -> Option<&RasterImage> {
    match heap_object(objects, id)? {
        ObjectRecord {
            body: ObjectBody::Image(image),
            construction_complete: true,
            class: ClassId::Image,
            ..
        } => Some(image),
        _ => None,
    }
}

fn image_field(objects: &[ObjectRecord], id: Option<ObjectId>) -> Option<&RasterImage> {
    image(objects, id?)
}

fn live_class(
    objects: &[ObjectRecord],
    environment: &ClassEnvironment,
    id: ObjectId,
    expected: ClassId,
) -> bool {
    heap_object(objects, id).is_some_and(|object| {
        object.construction_complete && environment.is_assignable(object.class, expected)
    })
}

fn text_line_count(text: Option<&[u16]>, width: u32, font: BitmapFont) -> usize {
    text.filter(|units| !units.is_empty())
        .map_or(0, |units| WrappedLines::new(units, width, font).count())
}

#[derive(Debug, Clone, Copy)]
struct Layout {
    viewport_height: u32,
    content_top: u32,
    line_step: u32,
    image_slots: usize,
    text_start_slot: usize,
    visible_slots: usize,
    total_slots: usize,
    max_scroll: u32,
}

fn layout(objects: &[ObjectRecord], alert: &AlertState, screen: &Surface) -> Layout {
    let font = BitmapFont::unifont();
    let (screen_width, screen_height) = screen.dimensions();
    let title = form::string(objects, alert.title);
    let viewport_height = form_render::content_height(screen, title);
    let content_top = screen_height.saturating_sub(viewport_height);
    let padding = form_render::side_padding(screen_width);
    let text_width = screen_width.saturating_sub(padding.saturating_mul(2));
    let line_step = font.height().saturating_add(LINE_GAP).max(1);
    let image_height = image_field(objects, alert.image_snapshot.or(alert.image))
        .map_or(0, |image| image.surface().dimensions().1);
    let image_slots = (image_height as usize).div_ceil(line_step as usize);
    let text_lines = text_line_count(form::string(objects, alert.text), text_width, font);
    let text_start_slot = image_slots.saturating_add(if image_slots != 0 && text_lines != 0 {
        IMAGE_TEXT_GAP_SLOTS
    } else {
        0
    });
    let total_slots = text_start_slot.saturating_add(text_lines);
    let visible_slots =
        form_render::visible_line_count(viewport_height, font.height(), line_step) as usize;
    let max_scroll = total_slots
        .saturating_sub(visible_slots)
        .min(u32::MAX as usize) as u32;
    Layout {
        viewport_height,
        content_top,
        line_step,
        image_slots,
        text_start_slot,
        visible_slots,
        total_slots,
        max_scroll,
    }
}

pub(super) fn effective_timeout(objects: &[ObjectRecord], id: ObjectId, screen: &Surface) -> i32 {
    let Some(alert) = get(objects, id) else {
        return DEFAULT_TIMEOUT;
    };
    if alert.timeout == FOREVER || alert.commands.len() > 1 {
        return FOREVER;
    }
    let layout = layout(objects, alert, screen);
    if layout.total_slots > layout.visible_slots {
        FOREVER
    } else {
        alert.timeout
    }
}

fn nullable_object(value: Value) -> Option<ObjectId> {
    match value {
        Value::Null => None,
        Value::Object(id) => Some(id),
        _ => unreachable!("verified Alert reference parameter"),
    }
}

fn string_argument(objects: &[ObjectRecord], value: Value) -> Result<Option<ObjectId>, LcduiFault> {
    let id = nullable_object(value);
    if id.is_some_and(|id| {
        !heap_object(objects, id).is_some_and(|object| {
            object.class == ClassId::String
                && object.construction_complete
                && matches!(object.body, ObjectBody::String { .. })
        })
    }) {
        return Err(ExecutionError::UnsupportedClassOperation.into());
    }
    Ok(id)
}

fn image_argument(
    objects: &[ObjectRecord],
    environment: &ClassEnvironment,
    value: Value,
) -> Result<Option<ObjectId>, LcduiFault> {
    let id = nullable_object(value);
    if id.is_some_and(|id| {
        !live_class(objects, environment, id, ClassId::Image) || image(objects, id).is_none()
    }) {
        return Err(ExecutionError::UnsupportedClassOperation.into());
    }
    Ok(id)
}

fn type_argument(
    objects: &[ObjectRecord],
    environment: &ClassEnvironment,
    value: Value,
) -> Result<Option<ObjectId>, LcduiFault> {
    let id = nullable_object(value);
    if id.is_some_and(|id| !live_class(objects, environment, id, ClassId::AlertType)) {
        return Err(ExecutionError::UnsupportedClassOperation.into());
    }
    Ok(id)
}

impl IntMachine {
    pub(super) fn call_alert(
        &mut self,
        call: Call,
        receiver: ObjectId,
        args: &[Value],
        services: Option<&dyn SessionServiceHandler>,
    ) -> Result<Option<Value>, LcduiFault> {
        match call {
            Call::AlertInit | Call::AlertInitContents => {
                let title = string_argument(&self.objects, args[1])?;
                let (text, source, alert_type) = if call == Call::AlertInitContents {
                    (
                        string_argument(&self.objects, args[2])?,
                        image_argument(&self.objects, &self.program.class_environment, args[3])?,
                        type_argument(&self.objects, &self.program.class_environment, args[4])?,
                    )
                } else {
                    (None, None, None)
                };
                let image_snapshot = self.snapshot_image_for_display(source)?;
                let alert =
                    get_mut(&mut self.objects, receiver).expect("live Alert constructor receiver");
                alert.title = title;
                alert.text = text;
                alert.image = source;
                alert.image_snapshot = image_snapshot;
                alert.alert_type = alert_type;
                alert.timeout = DEFAULT_TIMEOUT;
                alert.scroll = 0;
                alert.dirty = true;
                Ok(None)
            }
            Call::AlertGetDefaultTimeout => Ok(Some(Value::Int(DEFAULT_TIMEOUT))),
            Call::AlertGetTimeout => {
                let timeout = self.ui.as_ref().map_or_else(
                    || get(&self.objects, receiver).expect("live Alert").timeout,
                    |ui| effective_timeout(&self.objects, receiver, &ui.screen),
                );
                Ok(Some(Value::Int(timeout)))
            }
            Call::AlertSetTimeout => {
                let timeout = form::int(args[1]);
                if timeout != FOREVER && timeout <= 0 {
                    return Err(LcduiFault::Guest(ClassId::IllegalArgumentException));
                }
                let alert = get_mut(&mut self.objects, receiver).expect("live Alert");
                alert.timeout = timeout;
                alert.dirty = true;
                Ok(None)
            }
            Call::AlertGetString => Ok(Some(
                get(&self.objects, receiver)
                    .expect("live Alert")
                    .text
                    .map_or(Value::Null, Value::Object),
            )),
            Call::AlertSetString => {
                let text = string_argument(&self.objects, args[1])?;
                let alert = get_mut(&mut self.objects, receiver).expect("live Alert");
                alert.text = text;
                alert.scroll = 0;
                alert.dirty = true;
                Ok(None)
            }
            Call::AlertGetImage => Ok(Some(
                get(&self.objects, receiver)
                    .expect("live Alert")
                    .image
                    .map_or(Value::Null, Value::Object),
            )),
            Call::AlertSetImage => {
                let source =
                    image_argument(&self.objects, &self.program.class_environment, args[1])?;
                let snapshot = self.snapshot_image_for_display(source)?;
                let alert = get_mut(&mut self.objects, receiver).expect("live Alert");
                alert.image = source;
                alert.image_snapshot = snapshot;
                alert.scroll = 0;
                alert.dirty = true;
                Ok(None)
            }
            Call::AlertGetType => Ok(Some(
                get(&self.objects, receiver)
                    .expect("live Alert")
                    .alert_type
                    .map_or(Value::Null, Value::Object),
            )),
            Call::AlertSetType => {
                let alert_type =
                    type_argument(&self.objects, &self.program.class_environment, args[1])?;
                let alert = get_mut(&mut self.objects, receiver).expect("live Alert");
                alert.alert_type = alert_type;
                alert.dirty = true;
                Ok(None)
            }
            Call::AlertTypePlaySound => {
                let display = nullable_object(args[1])
                    .ok_or(LcduiFault::Guest(ClassId::NullPointerException))?;
                if !live_class(
                    &self.objects,
                    &self.program.class_environment,
                    display,
                    ClassId::Display,
                ) {
                    return Err(ExecutionError::UnsupportedClassOperation.into());
                }
                if media::uses(&self.program) {
                    if let Some(now) = services.map(SessionServiceHandler::now_nanos) {
                        // Distinct short alert tones keyed by AlertType platform ObjectId (2..=6).
                        let (note, duration_ms) = match receiver.0 {
                            2 => (84, 220), // ALARM
                            3 => (76, 120), // CONFIRMATION
                            4 => (52, 240), // ERROR
                            5 => (72, 110), // INFO
                            6 => (64, 180), // WARNING
                            _ => (72, 120),
                        };
                        let _ = self.play_tone(note, duration_ms, 65, now);
                    }
                }
                Ok(Some(Value::Int(1)))
            }
            _ => unreachable!("non-Alert form binding"),
        }
    }
}

pub(super) fn allocation_need(
    call: Call,
    frame: &IntFrame,
    objects: &[ObjectRecord],
) -> gc::AllocationNeed {
    let value = match call {
        Call::AlertInitContents => frame
            .stack
            .len()
            .checked_sub(2)
            .and_then(|index| frame.stack.get(index)),
        Call::AlertSetImage => frame.stack.last(),
        Call::AlertTypePlaySound => return gc::AllocationNeed::Audio(16_000 * 2 * 250 / 1_000),
        _ => return gc::AllocationNeed::Object,
    };
    let Some(Value::Object(id)) = value else {
        return gc::AllocationNeed::Object;
    };
    let Some(image) = image(objects, *id).filter(|image| image.is_mutable()) else {
        return gc::AllocationNeed::Object;
    };
    gc::AllocationNeed::ImageBatch {
        objects: 1,
        bytes: image.surface().pixels().len().saturating_mul(4),
    }
}

#[cfg(feature = "legacy-checkpoint")]
pub(super) fn encode(
    writer: &mut CheckpointWriter,
    alert: &AlertState,
) -> Result<(), CheckpointError> {
    let id = |value: Option<ObjectId>| value.unwrap_or(ObjectId(0));
    writer.object_id(id(alert.title))?;
    writer.object_id(id(alert.text))?;
    writer.object_id(id(alert.image))?;
    writer.object_id(id(alert.image_snapshot))?;
    writer.object_id(id(alert.alert_type))?;
    writer.i32(alert.timeout)?;
    writer.u32(alert.scroll as usize)?;
    writer.u8(u8::from(alert.dirty))?;
    writer.u16(alert.commands.len())?;
    for command in &alert.commands {
        writer.object_id(*command)?;
    }
    writer.object_id(id(alert.listener))?;
    encode_instance_fields(writer, &alert.fields)
}

#[cfg(feature = "legacy-checkpoint")]
pub(super) fn decode(
    reader: &mut CheckpointReader<'_>,
    field_limit: usize,
    object_record_limit: usize,
) -> Result<ObjectBody, CheckpointError> {
    fn optional(id: ObjectId) -> Option<ObjectId> {
        (id.0 != 0).then_some(id)
    }
    let title = optional(reader.object_id()?);
    let text = optional(reader.object_id()?);
    let image = optional(reader.object_id()?);
    let image_snapshot = optional(reader.object_id()?);
    let alert_type = optional(reader.object_id()?);
    let timeout = reader.i32()?;
    let scroll = u32::try_from(reader.u32()?).map_err(|_| CheckpointError::InvalidEncoding)?;
    let dirty = match reader.u8()? {
        0 => false,
        1 => true,
        _ => return Err(CheckpointError::InvalidEncoding),
    };
    let count = bounded_count(reader.u16()?, object_record_limit)?;
    let mut commands = Vec::new();
    commands
        .try_reserve_exact(count)
        .map_err(|_| CheckpointError::AllocationFailed)?;
    for _ in 0..count {
        commands.push(reader.object_id()?);
    }
    let listener = optional(reader.object_id()?);
    let fields = decode_field_values(reader, field_limit)?;
    Ok(ObjectBody::Alert(AlertState {
        fields,
        title,
        text,
        image,
        image_snapshot,
        alert_type,
        timeout,
        scroll,
        dirty,
        commands,
        listener,
    }))
}

pub(super) fn valid(
    alert: &AlertState,
    objects: &[ObjectRecord],
    environment: &ClassEnvironment,
) -> bool {
    let live_string = |id: ObjectId| {
        heap_object(objects, id).is_some_and(|object| {
            object.class == ClassId::String
                && object.construction_complete
                && matches!(object.body, ObjectBody::String { .. })
        })
    };
    let live_image = |id: ObjectId| image(objects, id);
    let images_valid =
        match (alert.image, alert.image_snapshot) {
            (None, None) => true,
            (Some(source), None) => live_image(source).is_some_and(|image| !image.is_mutable()),
            (Some(source), Some(snapshot)) => live_image(source)
                .zip(live_image(snapshot))
                .is_some_and(|(source, snapshot)| {
                    source.is_mutable()
                        && !snapshot.is_mutable()
                        && source.surface().dimensions() == snapshot.surface().dimensions()
                }),
            (None, Some(_)) => false,
        };
    let text_valid = alert.text.is_none_or(live_string);
    let title_valid = alert.title.is_none_or(live_string);
    let type_valid = alert
        .alert_type
        .is_none_or(|id| live_class(objects, environment, id, ClassId::AlertType));
    let listener_valid = alert
        .listener
        .is_none_or(|id| live_class(objects, environment, id, ClassId::CommandListener));
    let commands_valid = alert.commands.len() <= objects.len()
        && alert.commands.iter().enumerate().all(|(index, id)| {
            !alert.commands[..index].contains(id)
                && live_class(objects, environment, *id, ClassId::Command)
        });
    let text_lines = text_line_count(
        alert.text.and_then(|id| form::string(objects, Some(id))),
        0,
        BitmapFont::unifont(),
    );
    let image_slots =
        image_field(objects, alert.image_snapshot.or(alert.image)).map_or(0, |image| {
            (image.surface().dimensions().1 as usize)
                .div_ceil(BitmapFont::unifont().height().saturating_add(LINE_GAP) as usize)
        });
    let max_scroll = image_slots
        .saturating_add(if image_slots != 0 && text_lines != 0 {
            IMAGE_TEXT_GAP_SLOTS
        } else {
            0
        })
        .saturating_add(text_lines)
        .min(u32::MAX as usize) as u32;
    title_valid
        && text_valid
        && images_valid
        && type_valid
        && listener_valid
        && commands_valid
        && (alert.timeout == FOREVER || alert.timeout > 0)
        && alert.scroll <= max_scroll
}

pub(super) fn paint(
    objects: &mut [ObjectRecord],
    id: ObjectId,
    screen: &mut Surface,
    requested_scroll: u32,
) -> Result<(), ExecutionError> {
    let alert = get(objects, id).ok_or(ExecutionError::UnsupportedClassOperation)?;
    let title = form::string(objects, alert.title);
    let rows = std::iter::empty::<form_render::ItemRow<'_>>();
    form_render::render(screen, title, rows, 0)?;

    let alert = get(objects, id).expect("live Alert");
    let layout = layout(objects, alert, screen);
    let scroll = requested_scroll.min(layout.max_scroll);
    let scroll_pixels = scroll.saturating_mul(layout.line_step);
    let font = BitmapFont::unifont();
    let (screen_width, _) = screen.dimensions();
    let padding = form_render::side_padding(screen_width);
    let text_width = screen_width.saturating_sub(padding.saturating_mul(2));
    let image = image_field(objects, alert.image_snapshot.or(alert.image));
    let text = alert.text.and_then(|id| form::string(objects, Some(id)));
    let top = layout.content_top;

    let mut state = GraphicsState::new(screen);
    let mut graphics =
        Graphics::bind(screen, &mut state).map_err(|_| ExecutionError::InvalidHeapState)?;
    graphics.state_mut().set_clip(crate::graphics::Region {
        x: 0,
        y: i32::try_from(top).map_err(|_| ExecutionError::InvalidHeapState)?,
        width: i32::try_from(screen_width).map_err(|_| ExecutionError::InvalidHeapState)?,
        height: i32::try_from(layout.viewport_height)
            .map_err(|_| ExecutionError::InvalidHeapState)?,
    });

    if let Some(image) = image {
        let (image_width, image_height) = image.surface().dimensions();
        let band_height = (layout.image_slots as u32).saturating_mul(layout.line_step);
        let vertical_padding = band_height.saturating_sub(image_height) / 2;
        let image_y = i64::from(top) + i64::from(vertical_padding) - i64::from(scroll_pixels);
        let image_x = padding.saturating_add(text_width.saturating_sub(image_width) / 2);
        graphics
            .draw_image(
                image.surface(),
                Point {
                    x: i32::try_from(image_x).map_err(|_| ExecutionError::InvalidHeapState)?,
                    y: i32::try_from(image_y).map_err(|_| ExecutionError::InvalidHeapState)?,
                },
                ImageAnchor::TOP_LEFT,
            )
            .map_err(|_| ExecutionError::InvalidHeapState)?;
    }

    if let Some(text) = text.filter(|units| !units.is_empty()) {
        let start_slot = layout.text_start_slot;
        let skipped = (scroll as usize).saturating_sub(start_slot);
        let text_y = i64::from(top) + (start_slot as i64 * i64::from(layout.line_step))
            - i64::from(scroll_pixels)
            + (skipped as i64 * i64::from(layout.line_step));
        let mut y = text_y;
        graphics.state_mut().set_color(TEXT_COLOR);
        for range in WrappedLines::new(text, text_width, font)
            .skip(skipped)
            .take(layout.visible_slots.saturating_add(1))
        {
            graphics
                .draw_text(
                    font,
                    &text[range],
                    Point {
                        x: i32::try_from(padding).map_err(|_| ExecutionError::InvalidHeapState)?,
                        y: i32::try_from(y).map_err(|_| ExecutionError::InvalidHeapState)?,
                    },
                    0,
                )
                .map_err(form_render::map_text_error)?;
            y += i64::from(layout.line_step);
        }
    }

    let alert = get_mut(objects, id).expect("live Alert");
    alert.scroll = scroll;
    alert.dirty = false;
    Ok(())
}
