// SPDX-License-Identifier: GPL-3.0-only
//! Inspection, formatting, layout slot tracking, and callback helpers for
//! classlib LCDUI `Item` subclasses (`Gauge`, `DateField`, `ImageItem`, `Spacer`,
//! and `CustomItem`).

use super::{form, form_binding, form_render, ui};
use crate::execution::natives;
use crate::execution::vm::{
    enqueue_bundle_method, gc, heap_object, heap_object_mut, is_host_callback_access,
    select_class_implementation, vm_prepared_callback as prepared_callback, BundleMethodQueue,
    ClassEnvironment, ClassId, ExecutionError, GraphicsTarget, HostObjectHandle, IntMachine,
    IntProgram, ObjectBody, ObjectId, ObjectRecord, OwnedCallbackArgument, PrepareError,
    SchedulerActivationError, SchedulerMachine, SessionServiceHandler, Value,
};
use crate::graphics::GraphicsState;
use crate::surface::{Point, Rect, Surface};
use kilox_host::{InputEvent, KeyInput, PointerInput};

pub(in crate::execution) const STRING_ITEM_NAME: &[u8] = b"javax/microedition/lcdui/StringItem";
pub(super) const TEXT_FIELD_NAME: &[u8] = b"javax/microedition/lcdui/TextField";
pub(super) const GAUGE_NAME: &[u8] = b"javax/microedition/lcdui/Gauge";
pub(super) const DATE_FIELD_NAME: &[u8] = b"javax/microedition/lcdui/DateField";
pub(in crate::execution) const IMAGE_ITEM_NAME: &[u8] = b"javax/microedition/lcdui/ImageItem";
pub(super) const SPACER_NAME: &[u8] = b"javax/microedition/lcdui/Spacer";
pub(super) const CUSTOM_ITEM_NAME: &[u8] = b"javax/microedition/lcdui/CustomItem";
pub(super) const DATE_NAME: &[u8] = b"java/util/Date";
pub(super) const FIXED_TIME_ZONE_NAME: &[u8] = b"java/util/FixedTimeZone";

pub(super) const CUSTOM_MEASURE: (&[u8], &[u8]) = (b"_kiloxMeasure", b"(II)V");
pub(super) const CUSTOM_PAINT: (&[u8], &[u8]) =
    (b"paint", b"(Ljavax/microedition/lcdui/Graphics;II)V");
pub(super) const CUSTOM_SHOW_NOTIFY: (&[u8], &[u8]) = (b"showNotify", b"()V");
pub(super) const CUSTOM_HIDE_NOTIFY: (&[u8], &[u8]) = (b"hideNotify", b"()V");
pub(super) const CUSTOM_KEY_PRESSED: (&[u8], &[u8]) = (b"keyPressed", b"(I)V");
pub(super) const CUSTOM_KEY_RELEASED: (&[u8], &[u8]) = (b"keyReleased", b"(I)V");
pub(super) const CUSTOM_KEY_REPEATED: (&[u8], &[u8]) = (b"keyRepeated", b"(I)V");
pub(super) const CUSTOM_POINTER_PRESSED: (&[u8], &[u8]) = (b"pointerPressed", b"(II)V");
pub(super) const CUSTOM_POINTER_DRAGGED: (&[u8], &[u8]) = (b"pointerDragged", b"(II)V");
pub(super) const CUSTOM_POINTER_RELEASED: (&[u8], &[u8]) = (b"pointerReleased", b"(II)V");

const CUSTOM_ITEM_CALLBACKS: &[(&[u8], &[u8])] = &[
    CUSTOM_MEASURE,
    CUSTOM_PAINT,
    CUSTOM_SHOW_NOTIFY,
    CUSTOM_HIDE_NOTIFY,
    (b"sizeChanged", b"(II)V"),
    CUSTOM_KEY_PRESSED,
    CUSTOM_KEY_RELEASED,
    CUSTOM_KEY_REPEATED,
    CUSTOM_POINTER_PRESSED,
    CUSTOM_POINTER_DRAGGED,
    CUSTOM_POINTER_RELEASED,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct TextFieldInfo<'a> {
    pub text: Option<&'a [u16]>,
    pub max_size: usize,
    pub constraints: i32,
    pub text_slot: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct GaugeInfo {
    pub interactive: bool,
    pub max_value: i32,
    pub value: i32,
    pub value_slot: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct DateFieldInfo {
    pub mode: i32,
    pub millis: Option<i64>,
    pub raw_offset_ms: i32,
    pub date_slot: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct CustomItemInfo {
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

pub(super) fn gauge_info(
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

pub(super) fn write_gauge_value(
    program: &IntProgram,
    objects: &mut [ObjectRecord],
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
        if let Some(form) = form::get_mut(objects, owner) {
            form.dirty = true;
        }
    }
    Some(true)
}

pub(super) fn step_interactive_gauge(
    program: &IntProgram,
    objects: &mut [ObjectRecord],
    form_id: ObjectId,
    delta: i32,
) -> Option<ObjectId> {
    let items: Vec<ObjectId> = form::get(objects, form_id)?.items.clone();
    for item_id in items {
        let Some(info) = gauge_info(program, objects, item_id) else {
            continue;
        };
        if !info.interactive || info.max_value <= 0 {
            continue;
        }
        let target = info.value.saturating_add(delta).clamp(0, info.max_value);
        if write_gauge_value(program, objects, item_id, target) == Some(true) {
            return Some(item_id);
        }
        return None;
    }
    None
}

pub(super) fn date_field_info(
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

pub(super) fn allocate_date_object(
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

pub(super) fn write_date_field_object(
    program: &IntProgram,
    objects: &mut [ObjectRecord],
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
        if let Some(form) = form::get_mut(objects, owner) {
            form.dirty = true;
        }
    }
    true
}

/// Deterministic Gregorian date/time formatter for MIDP `DateField` rows.
pub(super) fn format_date_field(mode: i32, millis: Option<i64>, raw_offset_ms: i32) -> Vec<u16> {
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

pub(super) fn image_item_content<'a>(
    program: &IntProgram,
    objects: &'a [ObjectRecord],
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
        Some(Value::Object(img_id)) => match heap_object(objects, img_id).map(|o| &o.body) {
            Some(ObjectBody::Image(img)) => Some(img.surface()),
            _ => None,
        },
        _ => None,
    };
    let alt = match fields.get(alt_slot).copied() {
        Some(Value::Object(str_id)) => form::string(objects, Some(str_id)),
        _ => None,
    };
    Some((surface, alt))
}

pub(super) fn spacer_height(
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

pub(super) fn custom_item_info(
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

pub(super) fn set_custom_item_dirty(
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

pub(super) fn string_item_text<'a>(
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

pub(super) fn text_field_info<'a>(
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

pub(super) fn write_text_field_string(
    program: &IntProgram,
    objects: &mut [ObjectRecord],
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
        if let Some(form) = form::get_mut(objects, owner) {
            form.dirty = true;
        }
    }
    true
}

pub(in crate::execution) fn notify_item_dirty(machine: &mut IntMachine, item_arg: Option<Value>) {
    let Some(Value::Object(item_id)) = item_arg else {
        return;
    };
    if let Some(owner) = form::item_owner(&machine.objects, item_id) {
        if let Some(form) = form::get_mut(&mut machine.objects, owner) {
            form.dirty = true;
        }
    }
}

pub(in crate::execution) fn prepare_custom_item_callbacks(
    queue: &mut BundleMethodQueue<'_, '_>,
) -> Result<(), PrepareError> {
    let Some(base) = queue.environment.id_for_name(CUSTOM_ITEM_NAME) else {
        return Ok(());
    };
    let mut subclasses = Vec::new();
    for class_index in 0..queue.environment.users.len() {
        let info = &queue.environment.users[class_index];
        if info.is_interface || info.is_abstract {
            continue;
        }
        if queue.environment.is_class_assignable(info.id, base) {
            subclasses.push(info.id);
        }
    }
    for class in subclasses {
        for &(name, descriptor) in CUSTOM_ITEM_CALLBACKS {
            if let Some((declaring, member_index)) =
                select_class_implementation(queue.environment, class, name, descriptor)
            {
                let Some(declaration) = queue
                    .environment
                    .class(declaring)
                    .and_then(|c| c.methods.get(member_index))
                else {
                    continue;
                };
                if is_host_callback_access(declaration.access_flags) {
                    enqueue_bundle_method(declaring, member_index, queue, 0)?;
                }
            }
        }
    }
    Ok(())
}

impl SchedulerMachine {
    /// Updates an interactive definite `Gauge` on the foreground `Form` and notifies `ItemStateListener`.
    pub fn set_gauge_value(
        &mut self,
        gauge: HostObjectHandle,
        value: i32,
    ) -> Result<bool, SchedulerActivationError> {
        use SchedulerActivationError as Error;

        if self.failure.is_some() {
            return Err(Error::ExecutionFailed);
        }
        let id = self
            .engine
            .resolve_host_handle(gauge)
            .ok_or(Error::InvalidReceiver)?;
        let info = gauge_info(&self.engine.program, &self.engine.objects, id)
            .ok_or(Error::InvalidReceiver)?;
        if !info.interactive || info.max_value <= 0 {
            return Err(Error::InvalidArgument);
        }
        let owner = form::item_owner(&self.engine.objects, id);
        let displayable = self.visible_item_form(owner)?;
        let clamped = value.clamp(0, info.max_value);
        if clamped == info.value {
            return Ok(false);
        }
        self.start_item_state_change(displayable, id)?;
        write_gauge_value(&self.engine.program, &mut self.engine.objects, id, clamped);
        Ok(true)
    }

    /// Updates a `DateField` on the foreground `Form` (`None` clears the date) and notifies `ItemStateListener`.
    pub fn edit_date_field(
        &mut self,
        date_field: HostObjectHandle,
        millis: Option<i64>,
    ) -> Result<bool, SchedulerActivationError> {
        use SchedulerActivationError as Error;

        if self.failure.is_some() {
            return Err(Error::ExecutionFailed);
        }
        let id = self
            .engine
            .resolve_host_handle(date_field)
            .ok_or(Error::InvalidReceiver)?;
        let info = date_field_info(&self.engine.program, &self.engine.objects, id)
            .ok_or(Error::InvalidReceiver)?;
        let owner = form::item_owner(&self.engine.objects, id);
        let displayable = self.visible_item_form(owner)?;
        if info.millis == millis {
            return Ok(false);
        }
        let date_obj = match millis {
            Some(ms) => {
                let need = gc::AllocationNeed::Object;
                if gc::under_pressure(&self.engine, need) {
                    let plan = self
                        .engine
                        .plan_collection(&self.contexts, &self.monitors)
                        .map_err(|_| Error::AllocationFailed)?;
                    self.engine.apply_collection(
                        plan,
                        &mut self.monitors,
                        Some(&mut self.active_monitors),
                    );
                }
                Some(
                    allocate_date_object(&mut self.engine, ms)
                        .map_err(|_| Error::AllocationFailed)?,
                )
            }
            None => None,
        };
        if let Err(error) = self.start_item_state_change(displayable, id) {
            if let Some(allocated) = date_obj {
                if self
                    .engine
                    .objects
                    .last()
                    .is_some_and(|obj| obj.id == allocated)
                {
                    self.engine.objects.pop();
                    self.engine.next_object_id = allocated.0;
                }
            }
            return Err(error);
        }
        write_date_field_object(&self.engine.program, &mut self.engine.objects, id, date_obj);
        Ok(true)
    }

    pub(super) fn pump_form_hide_custom_items(
        &mut self,
        ui: &mut ui::UiState,
        target: Option<ObjectId>,
        foreground: bool,
    ) -> Result<bool, ExecutionError> {
        let mut hidden_form_item: Option<(ObjectId, ObjectId)> = None;
        for object in &self.engine.objects {
            if let ObjectBody::Form(form) = &object.body {
                if !form.shown_custom_items.is_empty() && (Some(object.id) != target || !foreground)
                {
                    if let Some(&item_id) = form.shown_custom_items.first() {
                        hidden_form_item = Some((object.id, item_id));
                        break;
                    }
                }
            }
        }
        let Some((form_id, item_id)) = hidden_form_item else {
            return Ok(false);
        };
        if let Some(form) = form::get_mut(&mut self.engine.objects, form_id) {
            form.shown_custom_items.retain(|&id| id != item_id);
        }
        self.start_custom_item_callback(
            ui,
            form_id,
            item_id,
            ui::CUSTOM_ITEM_EVENT,
            CUSTOM_HIDE_NOTIFY.0,
            OwnedCallbackArgument::None,
        )
    }

    pub(super) fn pump_form_custom_items(
        &mut self,
        ui: &mut ui::UiState,
        form_id: ObjectId,
        previous_visible: Option<ObjectId>,
        handler: &mut dyn SessionServiceHandler,
    ) -> Result<(), ExecutionError> {
        // 1. Deliver showNotify() once for each CustomItem on this foreground Form.
        let items_snapshot: Vec<ObjectId> = form::get(&self.engine.objects, form_id)
            .map(|f| f.items.clone())
            .unwrap_or_default();
        let shown_snapshot: Vec<ObjectId> = form::get(&self.engine.objects, form_id)
            .map(|f| f.shown_custom_items.clone())
            .unwrap_or_default();
        for &item_id in &items_snapshot {
            if custom_item_info(&self.engine.program, &self.engine.objects, item_id).is_some()
                && !shown_snapshot.contains(&item_id)
            {
                if let Some(form) = form::get_mut(&mut self.engine.objects, form_id) {
                    form.shown_custom_items.push(item_id);
                }
                if self.start_custom_item_callback(
                    ui,
                    form_id,
                    item_id,
                    ui::CUSTOM_ITEM_EVENT,
                    CUSTOM_SHOW_NOTIFY.0,
                    OwnedCallbackArgument::None,
                )? {
                    return Ok(());
                }
            }
        }

        // 2. Measure any unmeasured CustomItem via _kiloxMeasure(availW, availH).
        let (screen_w, _) = ui.screen.dimensions();
        let avail_w = screen_w
            .saturating_sub(form_render::side_padding(screen_w).saturating_mul(2))
            .max(1);
        let avail_h = form::get(&self.engine.objects, form_id)
            .map(|f| form::content_height(&self.engine.objects, f, &ui.screen))
            .unwrap_or(1)
            .max(1);
        for &item_id in &items_snapshot {
            if let Some(info) =
                custom_item_info(&self.engine.program, &self.engine.objects, item_id)
            {
                if !info.measured {
                    if let Some(form) = form::get_mut(&mut self.engine.objects, form_id) {
                        form.dirty = true;
                    }
                    if self.start_custom_item_callback(
                        ui,
                        form_id,
                        item_id,
                        ui::CUSTOM_ITEM_EVENT,
                        CUSTOM_MEASURE.0,
                        OwnedCallbackArgument::IntPair(avail_w as i32, avail_h as i32),
                    )? {
                        return Ok(());
                    }
                }
            }
        }

        // 3. Paint the Form background/widgets and compute CustomItem slots if dirty or newly visible.
        if let Some(form) = form::get(&self.engine.objects, form_id) {
            if form.dirty || previous_visible != Some(form_id) {
                let scroll = form.scroll;
                ui.cpu_write(self.engine.renderer_3d.as_deref_mut())?;
                form::paint(
                    &self.engine.program,
                    &mut self.engine.objects,
                    form_id,
                    &mut ui.screen,
                    scroll,
                )?;
            }
        }

        // 4. Paint any visible CustomItem whose slot is dirty.
        let slots: Vec<CustomItemSlot> = form::get(&self.engine.objects, form_id)
            .map(|f| f.custom_slots.clone())
            .unwrap_or_default();
        for slot in &slots {
            if custom_item_info(&self.engine.program, &self.engine.objects, slot.id)
                .is_some_and(|info| info.dirty)
            {
                set_custom_item_dirty(
                    &self.engine.program,
                    &mut self.engine.objects,
                    slot.id,
                    false,
                );
                if self.start_custom_item_paint(ui, form_id, *slot)? {
                    return Ok(());
                }
            }
        }

        // 5. Process queued UI input (interactive Gauge, CustomItem key/pointer, Form scroll).
        while let Some(event) = handler.ui_input() {
            natives::record_user_activity(&mut self.engine, handler.now_nanos());
            match event {
                InputEvent::Pointer(pointer) if handler.pointer_supported() => {
                    let (name, point) = match pointer {
                        PointerInput::Pressed(point) => (CUSTOM_POINTER_PRESSED.0, point),
                        PointerInput::Dragged(point) => (CUSTOM_POINTER_DRAGGED.0, point),
                        PointerInput::Released(point) => (CUSTOM_POINTER_RELEASED.0, point),
                        _ => {
                            handler.consume_ui_input();
                            continue;
                        }
                    };
                    let hit = slots.iter().find(|slot| {
                        point.x >= slot.origin_x
                            && point.y >= slot.origin_y
                            && point.x < slot.origin_x.saturating_add(slot.width as i32)
                            && point.y < slot.origin_y.saturating_add(slot.height as i32)
                    });
                    if let Some(slot) = hit {
                        let local_x = point.x - slot.origin_x;
                        let local_y = point.y - slot.origin_y;
                        let started = self.start_custom_item_callback(
                            ui,
                            form_id,
                            slot.id,
                            ui::CUSTOM_ITEM_EVENT,
                            name,
                            OwnedCallbackArgument::IntPair(local_x, local_y),
                        )?;
                        handler.consume_ui_input();
                        if started {
                            return Ok(());
                        }
                        continue;
                    }
                }
                InputEvent::MultiPointer(mp)
                    if handler.pointer_supported() && mp.pointer_id == 0 =>
                {
                    let (name, point) = match mp.pointer {
                        PointerInput::Pressed(point) => (CUSTOM_POINTER_PRESSED.0, point),
                        PointerInput::Dragged(point) => (CUSTOM_POINTER_DRAGGED.0, point),
                        PointerInput::Released(point) => (CUSTOM_POINTER_RELEASED.0, point),
                        _ => {
                            handler.consume_ui_input();
                            continue;
                        }
                    };
                    let hit = slots.iter().find(|slot| {
                        point.x >= slot.origin_x
                            && point.y >= slot.origin_y
                            && point.x < slot.origin_x.saturating_add(slot.width as i32)
                            && point.y < slot.origin_y.saturating_add(slot.height as i32)
                    });
                    if let Some(slot) = hit {
                        let local_x = point.x - slot.origin_x;
                        let local_y = point.y - slot.origin_y;
                        let started = self.start_custom_item_callback(
                            ui,
                            form_id,
                            slot.id,
                            ui::CUSTOM_ITEM_EVENT,
                            name,
                            OwnedCallbackArgument::IntPair(local_x, local_y),
                        )?;
                        handler.consume_ui_input();
                        if started {
                            return Ok(());
                        }
                        continue;
                    }
                }
                InputEvent::Key(key) => {
                    if let KeyInput::Pressed(code @ (-3 | -4)) = key {
                        let delta = if code == -3 { -1 } else { 1 };
                        if let Some(gauge_id) = step_interactive_gauge(
                            &self.engine.program,
                            &mut self.engine.objects,
                            form_id,
                            delta,
                        ) {
                            let scroll =
                                form::get(&self.engine.objects, form_id).map_or(0, |f| f.scroll);
                            ui.cpu_write(self.engine.renderer_3d.as_deref_mut())?;
                            form::paint(
                                &self.engine.program,
                                &mut self.engine.objects,
                                form_id,
                                &mut ui.screen,
                                scroll,
                            )?;
                            handler.consume_ui_input();
                            if let Some(receiver) =
                                form::get(&self.engine.objects, form_id).and_then(|f| f.listener)
                            {
                                if let Ok(context) = self.spawn_callback_owned(
                                    receiver,
                                    form_binding::ITEM_STATE_CHANGED.0,
                                    OwnedCallbackArgument::Item(gauge_id),
                                ) {
                                    ui.active = Some(ui::UiActivation {
                                        context,
                                        displayable: form_id,
                                        kind: ui::ITEM_STATE_EVENT,
                                        graphics: None,
                                        delivery: Some(ui::UiDelivery {
                                            receiver,
                                            argument: gauge_id,
                                        }),
                                    });
                                    return Ok(());
                                }
                            }
                            continue;
                        }
                    }

                    let custom_target = slots.first().map(|slot| slot.id).or_else(|| {
                        items_snapshot.iter().copied().find(|&id| {
                            custom_item_info(&self.engine.program, &self.engine.objects, id)
                                .is_some()
                        })
                    });
                    if let Some(custom_id) = custom_target {
                        let key_call = match key {
                            KeyInput::Pressed(code) => Some((CUSTOM_KEY_PRESSED.0, code)),
                            KeyInput::Released(code) => Some((CUSTOM_KEY_RELEASED.0, code)),
                            KeyInput::Repeated(code) => Some((CUSTOM_KEY_REPEATED.0, code)),
                            _ => None,
                        };
                        if let Some((name, code)) = key_call {
                            let started = self.start_custom_item_callback(
                                ui,
                                form_id,
                                custom_id,
                                ui::CUSTOM_ITEM_EVENT,
                                name,
                                OwnedCallbackArgument::Int(code),
                            )?;
                            if started {
                                handler.consume_ui_input();
                                return Ok(());
                            }
                        }
                    }

                    if let KeyInput::Pressed(code) = key {
                        if let Some(current_scroll) =
                            form::get(&self.engine.objects, form_id).map(|f| f.scroll)
                        {
                            let requested = ui::scroll_line(current_scroll, code);
                            if requested != current_scroll {
                                ui.cpu_write(self.engine.renderer_3d.as_deref_mut())?;
                                form::paint(
                                    &self.engine.program,
                                    &mut self.engine.objects,
                                    form_id,
                                    &mut ui.screen,
                                    requested,
                                )?;
                            }
                        }
                    }
                }
                _ => {}
            }
            handler.consume_ui_input();
        }
        Ok(())
    }

    fn start_custom_item_callback(
        &mut self,
        ui: &mut ui::UiState,
        form_id: ObjectId,
        item_id: ObjectId,
        kind: u8,
        name: &[u8],
        argument: OwnedCallbackArgument,
    ) -> Result<bool, ExecutionError> {
        let Some(class) = heap_object(&self.engine.objects, item_id).map(|o| o.class) else {
            return Ok(false);
        };
        let (descriptor, _, _) = argument.into_frame_arguments();
        if prepared_callback(&self.engine.program, class, name, descriptor).is_none() {
            return Ok(false);
        }
        let context = self
            .spawn_callback_owned(item_id, name, argument)
            .map_err(|_| ExecutionError::UnsupportedClassOperation)?;
        ui.active = Some(ui::UiActivation {
            context,
            displayable: form_id,
            kind,
            graphics: None,
            delivery: None,
        });
        Ok(true)
    }

    fn start_custom_item_paint(
        &mut self,
        ui: &mut ui::UiState,
        form_id: ObjectId,
        slot: CustomItemSlot,
    ) -> Result<bool, ExecutionError> {
        let Some(class) = heap_object(&self.engine.objects, slot.id).map(|o| o.class) else {
            return Ok(false);
        };
        if prepared_callback(&self.engine.program, class, CUSTOM_PAINT.0, CUSTOM_PAINT.1).is_none()
        {
            return Ok(false);
        }
        self.engine
            .objects
            .try_reserve(1)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        let graphics = self.engine.available_object_id()?;
        let clip = Rect {
            origin: Point {
                x: slot.origin_x,
                y: slot.origin_y,
            },
            width: slot.width,
            height: slot.height,
        };
        let state = GraphicsState::from_parts(
            ui.screen.dimensions(),
            Point {
                x: slot.origin_x,
                y: slot.origin_y,
            },
            clip,
            0xff00_0000,
        )
        .map_err(|_| ExecutionError::UnsupportedClassOperation)?;
        let lease = self.next_thread_id;
        self.engine.objects.push(ObjectRecord {
            id: graphics,
            class: ClassId::Graphics,
            construction_complete: true,
            throwable_trace: None,
            body: ObjectBody::Graphics {
                target: GraphicsTarget::Screen {
                    canvas: form_id,
                    lease,
                },
                state,
                font: None,
            },
        });
        let arg =
            OwnedCallbackArgument::GraphicsSize(graphics, slot.width as i32, slot.height as i32);
        let context = match self.spawn_callback_owned(slot.id, CUSTOM_PAINT.0, arg) {
            Ok(context) => context,
            Err(_) => {
                self.engine.objects.pop();
                return Err(ExecutionError::UnsupportedClassOperation);
            }
        };
        self.engine.consume_object_id(graphics);
        self.engine.record_non_user_heap_push();
        if self.engine.incomplete_scan_from == graphics.0 {
            self.engine.incomplete_scan_from = self.engine.next_object_id;
        }
        ui.active = Some(ui::UiActivation {
            context,
            displayable: form_id,
            kind: ui::CUSTOM_ITEM_PAINT_EVENT,
            graphics: Some(graphics),
            delivery: None,
        });
        Ok(true)
    }
}
