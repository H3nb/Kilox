// SPDX-License-Identifier: GPL-3.0-only
//! Shared Displayable (`title`, `ticker`), Canvas key-name, and pure-Java `Screen` helpers.

use super::*;
use crate::surface::Surface;

pub(super) const TICKER_NAME: &[u8] = b"javax/microedition/lcdui/Ticker";
pub(super) const DISPLAYABLE_TITLE_FIELD: &[u8] = b"vm$title";
pub(super) const DISPLAYABLE_TICKER_FIELD: &[u8] = b"vm$ticker";

const PRINTABLE_ASCII: &str = " !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~";

pub(super) fn key_name(code: i32) -> Option<&'static str> {
    match code {
        -1 => Some("UP"),
        -2 => Some("DOWN"),
        -3 => Some("LEFT"),
        -4 => Some("RIGHT"),
        -5 => Some("SELECT"),
        -6 => Some("SOFT1"),
        -7 => Some("SOFT2"),
        -8 => Some("CLEAR"),
        -9 => Some("MENU"),
        -10 => Some("SEND"),
        -11 => Some("END"),
        32..=126 => {
            let offset = (code - 32) as usize;
            Some(&PRINTABLE_ASCII[offset..offset + 1])
        }
        _ => None,
    }
}

pub(super) fn ticker_class(environment: &ClassEnvironment) -> Option<ClassId> {
    environment.id_for_name(TICKER_NAME)
}

pub(super) fn is_screen_object(
    environment: &ClassEnvironment,
    objects: &[ObjectRecord],
    id: ObjectId,
) -> bool {
    environment.class(ClassId::Screen).is_some()
        && heap_object(objects, id).is_some_and(|object| {
            matches!(object.body, ObjectBody::Instance(_))
                && environment.is_class_assignable(object.class, ClassId::Screen)
        })
}

pub(super) fn is_screen_instance(
    environment: &ClassEnvironment,
    objects: &[ObjectRecord],
    id: ObjectId,
) -> bool {
    is_screen_object(environment, objects, id)
        && heap_object(objects, id).is_some_and(|object| object.construction_complete)
}

fn field_slot(program: &IntProgram, owner: ClassId, name: &[u8]) -> Option<usize> {
    program
        .fields
        .iter()
        .find(|field| !field.is_static && field.owner == owner && field.name == name)
        .map(|field| field.slot)
}

fn needs_displayable_title_field(
    environment: &ClassEnvironment,
    class_files: &[ClassFile<'_>],
) -> bool {
    if environment.class(ClassId::Screen).is_some()
        && environment
            .users
            .iter()
            .any(|class| environment.is_class_assignable(class.id, ClassId::Screen))
    {
        return true;
    }
    class_files.iter().any(|class| {
        class
            .constant_pool
            .iter()
            .enumerate()
            .any(|(index, entry)| {
                matches!(entry, Constant::Methodref { .. })
                    && method_reference(class, index as u16, 0).is_ok_and(|(owner, name, desc)| {
                        (name == b"setTitle" && desc == b"(Ljava/lang/String;)V"
                            || name == b"getTitle" && desc == b"()Ljava/lang/String;")
                            && !matches!(
                                owner,
                                b"javax/microedition/lcdui/Form"
                                    | b"javax/microedition/lcdui/List"
                                    | b"javax/microedition/lcdui/Alert"
                            )
                    })
            })
    })
}

pub(in crate::execution) fn install_displayable_fields(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
    class_files: &[ClassFile<'_>],
) -> Result<(), PrepareError> {
    if environment.class(ClassId::Displayable).is_none() {
        return Ok(());
    }
    let mut specs: Vec<(&[u8], &[u8], ValueType)> = Vec::new();
    if needs_displayable_title_field(environment, class_files) {
        specs.push((
            DISPLAYABLE_TITLE_FIELD,
            b"Ljava/lang/String;",
            ValueType::Reference(ClassId::String),
        ));
    }
    if let Some(ticker) = ticker_class(environment) {
        specs.push((
            DISPLAYABLE_TICKER_FIELD,
            b"Ljavax/microedition/lcdui/Ticker;",
            ValueType::Reference(ticker),
        ));
    }
    if specs.is_empty() {
        return Ok(());
    }
    if fields.len() + specs.len() > environment.bundle_limits().fields {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    fields
        .try_reserve(specs.len())
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    let start = fields.len();
    for (name, descriptor, value_type) in specs {
        let slot = environment
            .class(ClassId::Displayable)
            .ok_or_else(|| error(0, PrepareErrorKind::InvalidClassReference))?
            .instance_field_count;
        let id = fields.len();
        fields.push(FieldProgram {
            owner: ClassId::Displayable,
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            value_type,
            constant_value: None,
            access_flags: 0x0002,
            is_static: false,
            slot,
        });
        let displayable = environment
            .class_mut(ClassId::Displayable)
            .ok_or_else(|| error(0, PrepareErrorKind::InvalidClassReference))?;
        displayable.declared_fields.push(id);
        displayable.instance_layout.push(id);
        displayable.instance_field_count += 1;
    }
    if fields.len() > start {
        inherit_bootstrap_fields(
            environment,
            ClassId::Displayable,
            &[
                ClassId::Canvas,
                ClassId::GameCanvas,
                ClassId::Screen,
                ClassId::Form,
                ClassId::List,
                ClassId::Alert,
            ],
        );
        rebuild_instance_layouts(environment, fields)?;
    }
    Ok(())
}

pub(super) fn get_title(
    program: &IntProgram,
    objects: &[ObjectRecord],
    receiver: ObjectId,
) -> Option<ObjectId> {
    if let Some(form) = form::get(objects, receiver) {
        return form.title;
    }
    if let Some(alert) = alert::get(objects, receiver) {
        return alert.title;
    }
    if let Some(list) = list::get(objects, receiver) {
        return list.title;
    }
    let slot = field_slot(program, ClassId::Displayable, DISPLAYABLE_TITLE_FIELD)?;
    match heap_object(objects, receiver)?
        .instance_fields()?
        .get(slot)?
    {
        Value::Object(id) => Some(*id),
        _ => None,
    }
}

pub(super) fn set_title(
    program: &IntProgram,
    objects: &mut [ObjectRecord],
    receiver: ObjectId,
    title: Option<ObjectId>,
) {
    if let Some(form) = form::get_mut(objects, receiver) {
        form.title = title;
        form.dirty = true;
        return;
    }
    if let Some(alert) = alert::get_mut(objects, receiver) {
        alert.title = title;
        alert.dirty = true;
        return;
    }
    if let Some(list) = list::get_mut(objects, receiver) {
        list.title = title;
        list.dirty = true;
        return;
    }
    let Some(slot) = field_slot(program, ClassId::Displayable, DISPLAYABLE_TITLE_FIELD) else {
        return;
    };
    if let Some(fields) =
        heap_object_mut(objects, receiver).and_then(ObjectRecord::instance_fields_mut)
    {
        if let Some(cell) = fields.get_mut(slot) {
            *cell = title.map_or(Value::Null, Value::Object);
        }
    }
}

pub(super) fn get_ticker(
    program: &IntProgram,
    objects: &[ObjectRecord],
    receiver: ObjectId,
) -> Value {
    let Some(slot) = field_slot(program, ClassId::Displayable, DISPLAYABLE_TICKER_FIELD) else {
        return Value::Null;
    };
    heap_object(objects, receiver)
        .and_then(ObjectRecord::instance_fields)
        .and_then(|fields| fields.get(slot))
        .copied()
        .unwrap_or(Value::Null)
}

pub(super) fn set_ticker(
    program: &IntProgram,
    objects: &mut [ObjectRecord],
    receiver: ObjectId,
    ticker: Value,
) {
    let Some(slot) = field_slot(program, ClassId::Displayable, DISPLAYABLE_TICKER_FIELD) else {
        return;
    };
    if let Some(fields) =
        heap_object_mut(objects, receiver).and_then(ObjectRecord::instance_fields_mut)
    {
        if let Some(cell) = fields.get_mut(slot) {
            *cell = ticker;
        }
    }
}

pub(super) const TEXT_BOX_NAME: &[u8] = b"javax/microedition/lcdui/TextBox";

pub(super) type ScreenPaintKey = (Option<ObjectId>, Option<ObjectId>, i32, u32);

pub(super) struct TextBoxInfo<'a> {
    pub text_slot: usize,
    pub text: Option<&'a [u16]>,
    pub title: Option<&'a [u16]>,
    pub max_size: usize,
    pub constraints: i32,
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

pub(super) fn text_box_info<'a>(
    program: &IntProgram,
    objects: &'a [ObjectRecord],
    id: ObjectId,
) -> Option<TextBoxInfo<'a>> {
    let text_box_class = program.class_environment.id_for_name(TEXT_BOX_NAME)?;
    let object = heap_object(objects, id)?;
    if !object.construction_complete
        || !program
            .class_environment
            .is_class_assignable(object.class, text_box_class)
    {
        return None;
    }
    let fields = object.instance_fields()?;
    let text_slot = instance_field_slot(program, object.class, b"text", b"Ljava/lang/String;")?;
    let max_slot = instance_field_slot(program, object.class, b"maxSize", b"I")?;
    let constraints_slot = instance_field_slot(program, object.class, b"constraints", b"I")?;
    let text_id = match fields.get(text_slot).copied() {
        Some(Value::Object(sid)) => Some(sid),
        _ => None,
    };
    let max_size = match fields.get(max_slot).copied() {
        Some(Value::Int(v)) if v > 0 => v as usize,
        _ => return None,
    };
    let constraints = match fields.get(constraints_slot).copied() {
        Some(Value::Int(v)) => v,
        _ => 0,
    };
    let title = form::string(objects, get_title(program, objects, id));
    Some(TextBoxInfo {
        text_slot,
        text: form::string(objects, text_id),
        title,
        max_size,
        constraints,
    })
}

pub(super) fn text_box_key_edit(
    program: &IntProgram,
    objects: &[ObjectRecord],
    id: ObjectId,
    key_code: i32,
) -> Option<Vec<u16>> {
    let info = text_box_info(program, objects, id)?;
    if info.constraints & text_field_value::UNEDITABLE != 0 {
        return None;
    }
    let current = info.text.unwrap_or(&[]);
    let mut next = Vec::new();
    match key_code {
        // Backspace (ASCII BS) or MIDP CLEAR (-8)
        8 | -8 => {
            if current.is_empty() {
                return None;
            }
            next.try_reserve_exact(current.len() - 1).ok()?;
            next.extend_from_slice(&current[..current.len() - 1]);
            if !text_field_value::valid_text(info.constraints, &next) {
                if next == [b'-' as u16] && text_field_value::valid_text(info.constraints, &[]) {
                    next.clear();
                } else {
                    return None;
                }
            }
            Some(next)
        }
        32..=126 => {
            if current.len() >= info.max_size {
                return None;
            }
            next.try_reserve_exact(current.len() + 1).ok()?;
            next.extend_from_slice(current);
            next.push(key_code as u16);
            if !text_field_value::valid_text(info.constraints, &next) {
                return None;
            }
            Some(next)
        }
        _ => None,
    }
}

pub(super) fn write_text_box_string(
    program: &IntProgram,
    objects: &mut [ObjectRecord],
    id: ObjectId,
    value: ObjectId,
) -> bool {
    let Some(slot) = text_box_info(program, objects, id).map(|info| info.text_slot) else {
        return false;
    };
    if let Some(fields) = heap_object_mut(objects, id).and_then(ObjectRecord::instance_fields_mut) {
        if let Some(cell) = fields.get_mut(slot) {
            *cell = Value::Object(value);
            return true;
        }
    }
    false
}

pub(super) fn screen_paint_key(
    program: &IntProgram,
    objects: &[ObjectRecord],
    id: ObjectId,
    scroll: u32,
) -> ScreenPaintKey {
    let title_id = get_title(program, objects, id);
    let receiver_class = heap_object(objects, id).map(|object| object.class);
    let text_id = receiver_class
        .and_then(|class| instance_field_slot(program, class, b"text", b"Ljava/lang/String;"))
        .and_then(|slot| {
            heap_object(objects, id)
                .and_then(ObjectRecord::instance_fields)
                .and_then(|vals| vals.get(slot))
                .and_then(|v| match v {
                    Value::Object(sid) => Some(*sid),
                    _ => None,
                })
        });
    let constraints = text_box_info(program, objects, id).map_or(0, |info| info.constraints);
    (title_id, text_id, constraints, scroll)
}

pub(super) fn paint_screen_instance(
    program: &IntProgram,
    objects: &[ObjectRecord],
    id: ObjectId,
    screen: &mut Surface,
    requested_scroll: u32,
) -> Result<(ScreenPaintKey, u32), ExecutionError> {
    let (title_id, text_id, constraints, _) =
        screen_paint_key(program, objects, id, requested_scroll);
    let title = form::string(objects, title_id);
    let raw_text = form::string(objects, text_id);
    let text = raw_text.map(|units| {
        if constraints & text_field_value::PASSWORD != 0 {
            let masked_len = units.len().min(text_field_value::PASSWORD_MASK.len());
            &text_field_value::PASSWORD_MASK[..masked_len]
        } else {
            units
        }
    });
    let row = form_render::ItemRow {
        label: None,
        text,
        read_only: constraints & text_field_value::UNEDITABLE != 0,
        choice: None,
        widget: None,
    };
    let rows = text.is_some().then_some(row).into_iter();
    let clamped_scroll = form_render::render(screen, title, rows, requested_scroll)?;
    Ok((
        (title_id, text_id, constraints, clamped_scroll),
        clamped_scroll,
    ))
}
