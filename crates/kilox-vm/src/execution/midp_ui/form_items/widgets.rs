// SPDX-License-Identifier: GPL-3.0-only
use super::super::form;
use crate::execution::vm::{
    heap_object, heap_object_mut, ClassEnvironment, ClassId, ExecutionError, IntMachine,
    IntProgram, MidpObjectArena, ObjectBody, ObjectId, ObjectRecord, Value,
};
use crate::surface::Surface;

use super::{
    CUSTOM_ITEM_NAME, DATE_FIELD_NAME, DATE_NAME, FIXED_TIME_ZONE_NAME, GAUGE_NAME,
    IMAGE_ITEM_NAME, SPACER_NAME, STRING_ITEM_NAME, TEXT_FIELD_NAME,
};

pub(in crate::execution::midp_ui) struct TextFieldInfo<'a> {
    pub text: Option<&'a [u16]>,
    pub max_size: usize,
    pub constraints: i32,
    pub text_slot: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution::midp_ui) struct GaugeInfo {
    pub interactive: bool,
    pub max_value: i32,
    pub value: i32,
    pub value_slot: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution::midp_ui) struct DateFieldInfo {
    pub mode: i32,
    pub millis: Option<i64>,
    pub raw_offset_ms: i32,
    pub date_slot: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution::midp_ui) struct CustomItemInfo {
    pub width: u32,
    pub height: u32,
    pub measured: bool,
    pub dirty: bool,
    pub dirty_slot: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) struct CustomItemSlot {
    pub id: ObjectId,
    pub origin_x: i32,
    pub origin_y: i32,
    pub width: u32,
    pub height: u32,
}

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

fn is_instance_of<'a>(
    environment: &ClassEnvironment,
    objects: &'a [ObjectRecord],
    id: ObjectId,
    class_name: &[u8],
) -> Option<(ClassId, &'a [Value])> {
    let base = environment.id_for_name(class_name)?;
    let object = heap_object(objects, id)?;
    if !object.construction_complete || !environment.is_class_assignable(object.class, base) {
        return None;
    }
    let fields = object.instance_fields()?;
    Some((object.class, fields))
}

pub(in crate::execution::midp_ui) fn gauge_info(
    program: &IntProgram,
    objects: &[ObjectRecord],
    id: ObjectId,
) -> Option<GaugeInfo> {
    let (class, fields) = is_instance_of(&program.class_environment, objects, id, GAUGE_NAME)?;
    let interactive_slot = instance_field_slot(program, class, b"interactive", b"Z")?;
    let max_slot = instance_field_slot(program, class, b"maxValue", b"I")?;
    let value_slot = instance_field_slot(program, class, b"value", b"I")?;
    let interactive =
        matches!(fields.get(interactive_slot).copied(), Some(Value::Int(v)) if v != 0);
    let max_value = match fields.get(max_slot).copied() {
        Some(Value::Int(v)) => v,
        _ => return None,
    };
    let value = match fields.get(value_slot).copied() {
        Some(Value::Int(v)) => v,
        _ => return None,
    };
    Some(GaugeInfo {
        interactive,
        max_value,
        value,
        value_slot,
    })
}

pub(in crate::execution::midp_ui) fn write_gauge_value(
    program: &IntProgram,
    objects: &mut [ObjectRecord],
    arena: &mut MidpObjectArena,
    id: ObjectId,
    value: i32,
) -> Option<bool> {
    let info = gauge_info(program, objects, id)?;
    if !info.interactive || info.max_value <= 0 {
        return None;
    }
    let clamped = value.clamp(0, info.max_value);
    if clamped == info.value {
        return Some(false);
    }
    let fields = heap_object_mut(objects, id).and_then(ObjectRecord::instance_fields_mut)?;
    let slot = fields.get_mut(info.value_slot)?;
    *slot = Value::Int(clamped);
    if let Some(owner) = form::item_owner(objects, id) {
        if let Some(form) = form::get_mut(objects, arena, owner) {
            form.dirty = true;
        }
    }
    Some(true)
}

pub(in crate::execution::midp_ui) fn step_interactive_gauge(
    program: &IntProgram,
    objects: &mut [ObjectRecord],
    arena: &mut MidpObjectArena,
    form_id: ObjectId,
    delta: i32,
) -> Option<ObjectId> {
    let items: Vec<ObjectId> = form::get(objects, arena, form_id)?.items.clone();
    for item_id in items {
        let Some(info) = gauge_info(program, objects, item_id) else {
            continue;
        };
        if !info.interactive || info.max_value <= 0 {
            continue;
        }
        let target = info.value.saturating_add(delta).clamp(0, info.max_value);
        if write_gauge_value(program, objects, arena, item_id, target) == Some(true) {
            return Some(item_id);
        }
        return None;
    }
    None
}

pub(in crate::execution::midp_ui) fn date_field_info(
    program: &IntProgram,
    objects: &[ObjectRecord],
    id: ObjectId,
) -> Option<DateFieldInfo> {
    let (class, fields) = is_instance_of(&program.class_environment, objects, id, DATE_FIELD_NAME)?;
    let mode_slot = instance_field_slot(program, class, b"mode", b"I")?;
    let date_slot = instance_field_slot(program, class, b"date", b"Ljava/util/Date;")?;
    let tz_slot = instance_field_slot(program, class, b"timeZone", b"Ljava/util/TimeZone;")?;
    let mode = match fields.get(mode_slot).copied() {
        Some(Value::Int(v)) => v,
        _ => return None,
    };
    let millis = match fields.get(date_slot).copied() {
        Some(Value::Object(date_id)) => read_date_millis(program, objects, date_id),
        _ => None,
    };
    let raw_offset_ms = match fields.get(tz_slot).copied() {
        Some(Value::Object(tz_id)) => read_timezone_offset(program, objects, tz_id).unwrap_or(0),
        _ => 0,
    };
    Some(DateFieldInfo {
        mode,
        millis,
        raw_offset_ms,
        date_slot,
    })
}

fn read_date_millis(program: &IntProgram, objects: &[ObjectRecord], id: ObjectId) -> Option<i64> {
    let (class, fields) = is_instance_of(&program.class_environment, objects, id, DATE_NAME)?;
    let slot = instance_field_slot(program, class, b"time", b"J")?;
    match fields.get(slot).copied() {
        Some(Value::Long(ms)) => Some(ms),
        _ => None,
    }
}

fn read_timezone_offset(
    program: &IntProgram,
    objects: &[ObjectRecord],
    id: ObjectId,
) -> Option<i32> {
    let (class, fields) = is_instance_of(
        &program.class_environment,
        objects,
        id,
        FIXED_TIME_ZONE_NAME,
    )?;
    let slot = instance_field_slot(program, class, b"rawOffset", b"I")?;
    match fields.get(slot).copied() {
        Some(Value::Int(offset)) => Some(offset),
        _ => None,
    }
}

pub(in crate::execution::midp_ui) fn allocate_date_object(
    machine: &mut IntMachine,
    millis: i64,
) -> Result<ObjectId, ExecutionError> {
    let date_class = machine
        .program
        .class_environment
        .id_for_name(DATE_NAME)
        .ok_or(ExecutionError::UnsupportedClassOperation)?;
    let field_count = machine
        .program
        .class_environment
        .class(date_class)
        .ok_or(ExecutionError::UnsupportedClassOperation)?
        .instance_field_count;
    let time_slot = instance_field_slot(&machine.program, date_class, b"time", b"J")
        .ok_or(ExecutionError::UnsupportedClassOperation)?;
    let mut fields = Vec::new();
    fields
        .try_reserve_exact(field_count)
        .map_err(|_| ExecutionError::AllocationFailed)?;
    fields.resize(field_count, Value::Int(0));
    if let Some(slot) = fields.get_mut(time_slot) {
        *slot = Value::Long(millis);
    } else {
        return Err(ExecutionError::InvalidHeapState);
    }
    machine
        .objects
        .try_reserve(1)
        .map_err(|_| ExecutionError::AllocationFailed)?;
    let id = machine.available_object_id()?;
    machine.objects.push(ObjectRecord {
        id,
        class: date_class,
        construction_complete: true,
        throwable_trace: None,
        body: ObjectBody::Instance(fields),
    });
    machine.consume_object_id(id);
    machine.user_instance_field_slots_total = None;
    if machine.incomplete_scan_from == id.0 {
        machine.incomplete_scan_from = machine.next_object_id;
    }
    Ok(id)
}

pub(in crate::execution::midp_ui) fn write_date_field_object(
    program: &IntProgram,
    objects: &mut [ObjectRecord],
    arena: &mut MidpObjectArena,
    id: ObjectId,
    date_obj: Option<ObjectId>,
) -> bool {
    let Some(info) = date_field_info(program, objects, id) else {
        return false;
    };
    let Some(fields) = heap_object_mut(objects, id).and_then(ObjectRecord::instance_fields_mut)
    else {
        return false;
    };
    let Some(slot) = fields.get_mut(info.date_slot) else {
        return false;
    };
    *slot = date_obj.map_or(Value::Null, Value::Object);
    if let Some(owner) = form::item_owner(objects, id) {
        if let Some(form) = form::get_mut(objects, arena, owner) {
            form.dirty = true;
        }
    }
    true
}

/// Deterministic Gregorian date/time formatter for MIDP `DateField` rows.
pub(in crate::execution::midp_ui) fn format_date_field(
    mode: i32,
    millis: Option<i64>,
    raw_offset_ms: i32,
) -> Vec<u16> {
    let text = match (mode, millis) {
        (1, None) => "---- -- --".to_string(),
        (2, None) => "--:--".to_string(),
        (_, None) => "---- -- -- --:--".to_string(),
        (_, Some(ms)) => {
            const MILLIS_PER_DAY: i64 = 86_400_000;
            let adjusted = ms.saturating_add(i64::from(raw_offset_ms));
            let days = adjusted.div_euclid(MILLIS_PER_DAY);
            let rem = adjusted.rem_euclid(MILLIS_PER_DAY);
            let total_minutes = (rem / 60_000) as u32;
            let hour = total_minutes / 60;
            let minute = total_minutes % 60;

            let (year, month, day) = civil_from_days(days);
            match mode {
                1 => format!("{year:04}-{month:02}-{day:02}"),
                2 => format!("{hour:02}:{minute:02}"),
                _ => format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}"),
            }
        }
    };
    text.encode_utf16().collect()
}

fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch.saturating_add(719_468);
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    if month <= 2 {
        year += 1;
    }
    (year, month, day)
}

pub(in crate::execution::midp_ui) fn image_item_content<'a>(
    program: &IntProgram,
    objects: &'a [ObjectRecord],
    arena: &'a MidpObjectArena,
    id: ObjectId,
) -> Option<(Option<&'a Surface>, Option<&'a [u16]>)> {
    let (class, fields) = is_instance_of(&program.class_environment, objects, id, IMAGE_ITEM_NAME)?;
    let img_slot = instance_field_slot(
        program,
        class,
        b"image",
        b"Ljavax/microedition/lcdui/Image;",
    )?;
    let alt_slot = instance_field_slot(program, class, b"altText", b"Ljava/lang/String;")?;
    let surface = match fields.get(img_slot).copied() {
        Some(Value::Object(img_id)) => {
            let object = heap_object(objects, img_id)?;
            let (tag, slot) = crate::execution::vm::profile_handle(&object.body)?;
            (tag == crate::execution::vm::TAG_IMAGE)
                .then(|| arena.image(slot).map(|img| img.surface()))
                .flatten()
        }
        _ => None,
    };
    let alt = match fields.get(alt_slot).copied() {
        Some(Value::Object(str_id)) => form::string(objects, Some(str_id)),
        _ => None,
    };
    Some((surface, alt))
}

pub(in crate::execution::midp_ui) fn spacer_height(
    program: &IntProgram,
    objects: &[ObjectRecord],
    id: ObjectId,
) -> Option<u32> {
    let (class, fields) = is_instance_of(&program.class_environment, objects, id, SPACER_NAME)?;
    let height_slot = instance_field_slot(program, class, b"minHeight", b"I")?;
    match fields.get(height_slot).copied() {
        Some(Value::Int(h)) if h >= 0 => Some(h as u32),
        _ => Some(0),
    }
}

pub(in crate::execution::midp_ui) fn custom_item_info(
    program: &IntProgram,
    objects: &[ObjectRecord],
    id: ObjectId,
) -> Option<CustomItemInfo> {
    let (class, fields) =
        is_instance_of(&program.class_environment, objects, id, CUSTOM_ITEM_NAME)?;
    let w_slot = instance_field_slot(program, class, b"_kiloxW", b"I")?;
    let h_slot = instance_field_slot(program, class, b"_kiloxH", b"I")?;
    let measured_slot = instance_field_slot(program, class, b"_kiloxMeasured", b"Z")?;
    let dirty_slot = instance_field_slot(program, class, b"_kiloxDirty", b"Z")?;
    let width = match fields.get(w_slot).copied() {
        Some(Value::Int(w)) if w > 0 => w as u32,
        _ => 0,
    };
    let height = match fields.get(h_slot).copied() {
        Some(Value::Int(h)) if h > 0 => h as u32,
        _ => 0,
    };
    let measured = matches!(fields.get(measured_slot).copied(), Some(Value::Int(v)) if v != 0);
    let dirty = matches!(fields.get(dirty_slot).copied(), Some(Value::Int(v)) if v != 0);
    Some(CustomItemInfo {
        width,
        height,
        measured,
        dirty,
        dirty_slot,
    })
}

pub(in crate::execution::midp_ui) fn set_custom_item_dirty(
    program: &IntProgram,
    objects: &mut [ObjectRecord],
    id: ObjectId,
    dirty: bool,
) {
    let Some(info) = custom_item_info(program, objects, id) else {
        return;
    };
    if let Some(fields) = heap_object_mut(objects, id).and_then(ObjectRecord::instance_fields_mut) {
        if let Some(slot) = fields.get_mut(info.dirty_slot) {
            *slot = Value::Int(i32::from(dirty));
        }
    }
}

pub(in crate::execution::midp_ui) fn string_item_text<'a>(
    program: &IntProgram,
    objects: &'a [ObjectRecord],
    id: ObjectId,
) -> Option<Option<&'a [u16]>> {
    let (class, fields) =
        is_instance_of(&program.class_environment, objects, id, STRING_ITEM_NAME)?;
    let slot = instance_field_slot(program, class, b"text", b"Ljava/lang/String;")?;
    let text_id = match fields.get(slot).copied() {
        Some(Value::Object(str_id)) => Some(str_id),
        _ => None,
    };
    Some(form::string(objects, text_id))
}

pub(in crate::execution::midp_ui) fn text_field_info<'a>(
    program: &IntProgram,
    objects: &'a [ObjectRecord],
    id: ObjectId,
) -> Option<TextFieldInfo<'a>> {
    let (class, fields) = is_instance_of(&program.class_environment, objects, id, TEXT_FIELD_NAME)?;
    let text_slot = instance_field_slot(program, class, b"text", b"Ljava/lang/String;")?;
    let max_slot = instance_field_slot(program, class, b"maxSize", b"I")?;
    let constraints_slot = instance_field_slot(program, class, b"constraints", b"I")?;
    let text_id = match fields.get(text_slot).copied() {
        Some(Value::Object(str_id)) => Some(str_id),
        _ => None,
    };
    let max_size = match fields.get(max_slot).copied() {
        Some(Value::Int(v)) if v > 0 => v as usize,
        _ => return None,
    };
    let constraints = match fields.get(constraints_slot).copied() {
        Some(Value::Int(v)) => v,
        _ => return None,
    };
    Some(TextFieldInfo {
        text: form::string(objects, text_id),
        max_size,
        constraints,
        text_slot,
    })
}

pub(in crate::execution::midp_ui) fn write_text_field_string(
    program: &IntProgram,
    objects: &mut [ObjectRecord],
    arena: &mut MidpObjectArena,
    id: ObjectId,
    text_id: ObjectId,
) -> bool {
    let Some(slot) = text_field_info(program, objects, id).map(|info| info.text_slot) else {
        return false;
    };
    let Some(fields) = heap_object_mut(objects, id).and_then(ObjectRecord::instance_fields_mut)
    else {
        return false;
    };
    let Some(cell) = fields.get_mut(slot) else {
        return false;
    };
    *cell = Value::Object(text_id);
    if let Some(owner) = form::item_owner(objects, id) {
        if let Some(form) = form::get_mut(objects, arena, owner) {
            form.dirty = true;
        }
    }
    true
}
