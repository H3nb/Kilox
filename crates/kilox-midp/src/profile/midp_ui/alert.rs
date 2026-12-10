// SPDX-License-Identifier: GPL-3.0-only
//! MIDP 2.0 Alert layout, timeout, raster, and thin native bridge helpers.
//!
//! Guest `Alert` and `AlertType` state live in `classlib/src/javax/microedition/lcdui/`
//! as ordinary `ObjectBody::Instance` objects. This module provides field inspection,
//! timeout calculation, screen rasterization, and native hooks for `LcduiBridge`.

use super::{
    form,
    form_render::{self, WrappedLines, LINE_GAP},
    ui::{self, displayable},
};
use crate::graphics::image::RasterImage;
use crate::graphics::text::BitmapFont;
use crate::graphics::{Graphics, GraphicsState, ImageAnchor};
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::midp_media as media;
use crate::profile::natives;
use crate::profile::vm::MidpClass;
use crate::profile::vm::{
    gc, heap_object, profile_handle, ClassEnvironment, ClassId, ExecutionError, IntFrame,
    IntMachine, IntProgram, MidpObjectArena, NativeFault, ObjectBody, ObjectId, ObjectRecord,
    SessionServiceHandler, Value, TAG_IMAGE,
};
use crate::surface::{Point, Surface};

pub(super) const ALERT_NAME: &[u8] = b"javax/microedition/lcdui/Alert";
pub(super) const DEFAULT_TIMEOUT: i32 = 2_000;
pub(super) const FOREVER: i32 = -2;

const IMAGE_TEXT_GAP_SLOTS: usize = 1;
const TEXT_COLOR: u32 = 0xff00_0000;

fn instance_field_slot(
    program: &IntProgram,
    class: ClassId,
    name: &[u8],
    descriptor: &[u8],
) -> Option<usize> {
    program
        .fields
        .iter()
        .find(|f| {
            !f.is_static
                && f.name == name
                && f.descriptor == descriptor
                && program
                    .class_environment
                    .is_class_assignable(class, f.owner)
        })
        .map(|f| f.slot)
}

pub(super) fn is_alert(
    environment: &ClassEnvironment,
    objects: &[ObjectRecord],
    id: ObjectId,
) -> bool {
    let Some(alert_class) = environment.id_for_name(ALERT_NAME) else {
        return false;
    };
    heap_object(objects, id).is_some_and(|object| {
        matches!(object.body, ObjectBody::Instance(_))
            && environment.is_class_assignable(object.class, alert_class)
    })
}

pub(super) fn dismiss_command_id(
    program: &IntProgram,
    static_fields: &[Value],
) -> Option<ObjectId> {
    let alert_class = program.class_environment.id_for_name(ALERT_NAME)?;
    let field = program.fields.iter().find(|f| {
        f.is_static
            && f.owner == alert_class
            && f.name == b"DISMISS_COMMAND"
            && f.descriptor == b"Ljavax/microedition/lcdui/Command;"
    })?;
    match static_fields.get(field.slot).copied() {
        Some(Value::Object(id)) => Some(id),
        _ => None,
    }
}

struct AlertFields {
    title: Option<ObjectId>,
    text: Option<ObjectId>,
    image: Option<ObjectId>,
    image_snapshot: Option<ObjectId>,
    timeout: i32,
}

fn read_fields(
    program: &IntProgram,
    objects: &[ObjectRecord],
    arena: &MidpObjectArena,
    id: ObjectId,
) -> Option<AlertFields> {
    if !is_alert(&program.class_environment, objects, id) {
        return None;
    }
    let object = heap_object(objects, id)?;
    let fields = object.instance_fields()?;
    let read_obj = |name: &[u8], desc: &[u8]| -> Option<ObjectId> {
        let slot = instance_field_slot(program, object.class, name, desc)?;
        match fields.get(slot).copied() {
            Some(Value::Object(oid)) => Some(oid),
            _ => None,
        }
    };
    let timeout = instance_field_slot(program, object.class, b"timeout", b"I")
        .and_then(|slot| match fields.get(slot).copied() {
            Some(Value::Int(t)) => Some(t),
            _ => None,
        })
        .unwrap_or(DEFAULT_TIMEOUT);
    Some(AlertFields {
        title: displayable::get_title(program, objects, arena, id),
        text: read_obj(b"text", b"Ljava/lang/String;"),
        image: read_obj(b"image", b"Ljavax/microedition/lcdui/Image;"),
        image_snapshot: read_obj(b"imageSnapshot", b"Ljavax/microedition/lcdui/Image;"),
        timeout,
    })
}

fn image<'a>(
    objects: &'a [ObjectRecord],
    arena: &'a MidpObjectArena,
    id: ObjectId,
    image_class: ClassId,
) -> Option<&'a RasterImage> {
    let object = heap_object(objects, id)?;
    let (tag, slot) = profile_handle(&object.body)?;
    (tag == TAG_IMAGE && object.construction_complete && object.class == image_class)
        .then(|| arena.image(slot))
        .flatten()
}

fn image_field<'a>(
    objects: &'a [ObjectRecord],
    arena: &'a MidpObjectArena,
    id: Option<ObjectId>,
    image_class: ClassId,
) -> Option<&'a RasterImage> {
    image(objects, arena, id?, image_class)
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

fn layout(
    objects: &[ObjectRecord],
    arena: &MidpObjectArena,
    fields: &AlertFields,
    screen: &Surface,
    image_class: ClassId,
) -> Layout {
    let font = BitmapFont::system();
    let (screen_width, screen_height) = screen.dimensions();
    let title = form::string(objects, fields.title);
    let viewport_height = form_render::content_height(screen, title);
    let content_top = screen_height.saturating_sub(viewport_height);
    let padding = form_render::side_padding(screen_width);
    let text_width = screen_width.saturating_sub(padding.saturating_mul(2));
    let line_step = font.height().saturating_add(LINE_GAP).max(1);
    let image_height = image_field(
        objects,
        arena,
        fields.image_snapshot.or(fields.image),
        image_class,
    )
    .map_or(0, |image| image.surface().dimensions().1);
    let image_slots = (image_height as usize).div_ceil(line_step as usize);
    let text_lines = text_line_count(form::string(objects, fields.text), text_width, font);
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

pub(super) fn effective_timeout(
    program: &IntProgram,
    objects: &[ObjectRecord],
    arena: &MidpObjectArena,
    screen_state: Option<&ui::ScreenState>,
    id: ObjectId,
    screen: &Surface,
) -> i32 {
    let Some(fields) = read_fields(program, objects, arena, id) else {
        return DEFAULT_TIMEOUT;
    };
    let command_count = screen_state.map_or(0, |s| s.commands.len());
    if fields.timeout == FOREVER || command_count > 1 {
        return FOREVER;
    }
    let image_class = program.class_environment.midp_id(MidpClass::Image);
    let layout = layout(objects, arena, &fields, screen, image_class);
    if layout.total_slots > layout.visible_slots {
        FOREVER
    } else {
        fields.timeout
    }
}

pub(super) fn paint(
    program: &IntProgram,
    objects: &[ObjectRecord],
    arena: &MidpObjectArena,
    id: ObjectId,
    screen: &mut Surface,
    requested_scroll: u32,
) -> Result<u32, ExecutionError> {
    let fields = read_fields(program, objects, arena, id)
        .ok_or(ExecutionError::UnsupportedClassOperation)?;
    let title = form::string(objects, fields.title);
    let rows = std::iter::empty::<form_render::ItemRow<'_>>();
    form_render::render(screen, title, rows, 0)?;

    let image_class = program.class_environment.midp_id(MidpClass::Image);
    let layout = layout(objects, arena, &fields, screen, image_class);
    let scroll = requested_scroll.min(layout.max_scroll);
    let scroll_pixels = scroll.saturating_mul(layout.line_step);
    let font = BitmapFont::system();
    let (screen_width, _) = screen.dimensions();
    let padding = form_render::side_padding(screen_width);
    let text_width = screen_width.saturating_sub(padding.saturating_mul(2));
    let image = image_field(
        objects,
        arena,
        fields.image_snapshot.or(fields.image),
        image_class,
    );
    let text = fields.text.and_then(|id| form::string(objects, Some(id)));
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

    if let Some(units) = text.filter(|units| !units.is_empty()) {
        graphics.state_mut().set_color(TEXT_COLOR);
        for (line_index, range) in WrappedLines::new(units, text_width, font).enumerate() {
            let slot = layout.text_start_slot.saturating_add(line_index);
            let y = i64::from(top) + (slot as i64).saturating_mul(i64::from(layout.line_step))
                - i64::from(scroll_pixels);
            if y + i64::from(font.height()) <= i64::from(top) {
                continue;
            }
            if y >= i64::from(top) + i64::from(layout.viewport_height) {
                break;
            }
            graphics
                .draw_text(
                    font,
                    &units[range],
                    Point {
                        x: i32::try_from(padding).map_err(|_| ExecutionError::InvalidHeapState)?,
                        y: i32::try_from(y).map_err(|_| ExecutionError::InvalidHeapState)?,
                    },
                    0,
                )
                .map_err(|_| ExecutionError::InvalidHeapState)?;
        }
    }
    Ok(scroll)
}

pub(crate) fn snapshot_image_allocation(
    frame: &IntFrame,
    objects: &[ObjectRecord],
    arena: &MidpObjectArena,
    image_class: ClassId,
) -> gc::AllocationNeed {
    let Some(Value::Object(id)) = frame.locals.first().copied().flatten() else {
        return gc::AllocationNeed::Object;
    };
    let Some(img) = image(objects, arena, id, image_class).filter(|img| img.is_mutable()) else {
        return gc::AllocationNeed::Object;
    };
    gc::AllocationNeed::ImageBatch {
        objects: 1,
        bytes: img.surface().pixels().len().saturating_mul(4),
    }
}

pub(crate) fn play_sound_allocation() -> gc::AllocationNeed {
    gc::AllocationNeed::Audio(16_000 * 2 * 250 / 1_000)
}

pub(crate) fn invoke_native(
    id: natives::NativeId,
    machine: &mut IntMachine,
    frame_index: usize,
    services: Option<&dyn SessionServiceHandler>,
) -> Result<Option<Value>, NativeFault> {
    let frame = machine
        .frames
        .get(frame_index)
        .ok_or(ExecutionError::InvalidHeapState)?;
    let arg0 = frame.locals.first().copied().flatten();
    let arg1 = frame.locals.get(1).copied().flatten();
    let arg2 = frame.locals.get(2).copied().flatten();
    match id {
        natives::NativeId::LcduiScreenNotifyDirty => {
            let Some(Value::Object(screen_id)) = arg0 else {
                return Ok(None);
            };
            let reset_scroll = matches!(arg1, Some(Value::Int(v)) if v != 0);
            let reset_timer = matches!(arg2, Some(Value::Int(v)) if v != 0);
            if let Some(ui) = machine.profile.ui_mut() {
                let state = ui.screen_state_mut(screen_id);
                state.dirty = true;
                state.painted_key = None;
                if reset_scroll {
                    state.scroll = 0;
                }
                if reset_timer {
                    ui.reset_alert_timer(screen_id);
                }
            }
            Ok(None)
        }
        natives::NativeId::LcduiSnapshotImage => {
            let source = match arg0 {
                Some(Value::Null) | None => None,
                Some(Value::Object(img_id)) => {
                    if image(
                        &machine.objects,
                        machine.profile.arena(),
                        img_id,
                        machine.midp_id(MidpClass::Image),
                    )
                    .is_none()
                    {
                        return Err(ExecutionError::UnsupportedClassOperation.into());
                    }
                    Some(img_id)
                }
                _ => return Err(ExecutionError::InvalidHeapState.into()),
            };
            let snapshot = machine.snapshot_image_for_display(source)?;
            Ok(Some(snapshot.map_or(Value::Null, Value::Object)))
        }
        natives::NativeId::LcduiEffectiveAlertTimeout => {
            let Some(Value::Object(alert_id)) = arg0 else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            let configured = match arg1 {
                Some(Value::Int(v)) => v,
                _ => DEFAULT_TIMEOUT,
            };
            let timeout = machine.profile.ui().map_or(configured, |ui| {
                effective_timeout(
                    &machine.program,
                    &machine.objects,
                    machine.profile.arena(),
                    ui.screen_state(alert_id),
                    alert_id,
                    &ui.screen,
                )
            });
            Ok(Some(Value::Int(timeout)))
        }
        natives::NativeId::LcduiAlertPlaySound => {
            let display_id = match arg0 {
                Some(Value::Object(did)) => did,
                Some(Value::Null) => return Err(NativeFault::Guest(ClassId::NullPointerException)),
                _ => return Err(ExecutionError::UnsupportedClassOperation.into()),
            };
            let valid_display = heap_object(&machine.objects, display_id).is_some_and(|obj| {
                obj.construction_complete
                    && machine
                        .program
                        .class_environment
                        .is_assignable(obj.class, machine.midp_id(MidpClass::Display))
            });
            if !valid_display {
                return Err(ExecutionError::UnsupportedClassOperation.into());
            }
            let kind = match arg1 {
                Some(Value::Int(k)) => k,
                _ => 3,
            };
            if media::uses(&machine.program) {
                if let Some(now) = services.map(SessionServiceHandler::now_nanos) {
                    let (note, duration_ms) = match kind {
                        0 => (84, 220), // ALARM
                        1 => (76, 120), // CONFIRMATION
                        2 => (52, 240), // ERROR
                        3 => (72, 110), // INFO
                        4 => (64, 180), // WARNING
                        _ => (72, 120),
                    };
                    let _ = machine.play_tone(note, duration_ms, 65, now);
                }
            }
            Ok(Some(Value::Int(1)))
        }
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}
