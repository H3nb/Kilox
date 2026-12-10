// SPDX-License-Identifier: GPL-3.0-only
//! Shared Displayable (`title`, `ticker`), Canvas key-name, and pure-Java `Screen` helpers.

use super::super::{form, form_render, text_field_value};
use crate::classfile::{ClassFile, Constant};
use crate::execution::vm::MidpClass;
use crate::execution::vm::{
    error, heap_object, heap_object_mut, inherit_bootstrap_fields, method_reference,
    profile_handle, rebuild_instance_layouts, ClassEnvironment, ClassId, ExecutionError,
    FieldProgram, IntProgram, MidpObjectArena, ObjectBody, ObjectId, ObjectRecord, PrepareError,
    PrepareErrorKind, Value, ValueType, TAG_FORM,
};
use crate::surface::{Point, Rect, Surface};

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
    environment
        .class(environment.midp_id(MidpClass::Screen))
        .is_some()
        && heap_object(objects, id).is_some_and(|object| {
            matches!(object.body, ObjectBody::Instance(_))
                && environment
                    .is_class_assignable(object.class, environment.midp_id(MidpClass::Screen))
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
    if environment
        .class(environment.midp_id(MidpClass::Screen))
        .is_some()
        && environment.users.iter().any(|class| {
            environment.is_class_assignable(class.id, environment.midp_id(MidpClass::Screen))
        })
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
                            && owner != b"javax/microedition/lcdui/Form"
                    })
            })
    })
}

pub(in crate::execution) fn install_displayable_fields(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
    class_files: &[ClassFile<'_>],
) -> Result<(), PrepareError> {
    if environment
        .class(environment.midp_id(MidpClass::Displayable))
        .is_none()
    {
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
            .class(environment.midp_id(MidpClass::Displayable))
            .ok_or_else(|| error(0, PrepareErrorKind::InvalidClassReference))?
            .instance_field_count;
        let id = fields.len();
        fields.push(FieldProgram {
            owner: environment.midp_id(MidpClass::Displayable),
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            value_type,
            constant_value: None,
            access_flags: 0x0002,
            is_static: false,
            slot,
        });
        let displayable = environment
            .class_mut(environment.midp_id(MidpClass::Displayable))
            .ok_or_else(|| error(0, PrepareErrorKind::InvalidClassReference))?;
        displayable.declared_fields.push(id);
        displayable.instance_layout.push(id);
        displayable.instance_field_count += 1;
    }
    if fields.len() > start {
        inherit_bootstrap_fields(
            environment,
            environment.midp_id(MidpClass::Displayable),
            &[
                environment.midp_id(MidpClass::Canvas),
                environment.midp_id(MidpClass::GameCanvas),
                environment.midp_id(MidpClass::Screen),
                environment.midp_id(MidpClass::Form),
            ],
        );
        rebuild_instance_layouts(environment, fields)?;
    }
    Ok(())
}

pub(in crate::execution::midp_ui) fn get_title(
    program: &IntProgram,
    objects: &[ObjectRecord],
    arena: &MidpObjectArena,
    receiver: ObjectId,
) -> Option<ObjectId> {
    if let Some(form) = form::get(objects, arena, receiver) {
        return form.title;
    }
    let slot = field_slot(
        program,
        program.class_environment.midp_id(MidpClass::Displayable),
        DISPLAYABLE_TITLE_FIELD,
    )?;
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
    arena: &mut MidpObjectArena,
    receiver: ObjectId,
    title: Option<ObjectId>,
) {
    if let Some(form) = form::get_mut(objects, arena, receiver) {
        form.title = title;
        form.dirty = true;
        return;
    }
    let Some(slot) = field_slot(
        program,
        program.class_environment.midp_id(MidpClass::Displayable),
        DISPLAYABLE_TITLE_FIELD,
    ) else {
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
    arena: &MidpObjectArena,
    receiver: ObjectId,
) -> Value {
    let Some(slot) = field_slot(
        program,
        program.class_environment.midp_id(MidpClass::Displayable),
        DISPLAYABLE_TICKER_FIELD,
    ) else {
        return Value::Null;
    };
    let fields = match heap_object(objects, receiver).map(|object| &object.body) {
        Some(ObjectBody::Instance(values)) => values.as_slice(),
        Some(ObjectBody::ProfileHandle {
            tag: TAG_FORM,
            slot: form_slot,
        }) => match arena.form(*form_slot) {
            Some(form) => form.fields.as_slice(),
            None => return Value::Null,
        },
        _ => return Value::Null,
    };
    fields.get(slot).copied().unwrap_or(Value::Null)
}

pub(super) fn set_ticker(
    program: &IntProgram,
    objects: &mut [ObjectRecord],
    arena: &mut MidpObjectArena,
    receiver: ObjectId,
    ticker: Value,
) {
    let Some(slot) = field_slot(
        program,
        program.class_environment.midp_id(MidpClass::Displayable),
        DISPLAYABLE_TICKER_FIELD,
    ) else {
        return;
    };
    let form_slot = match heap_object(objects, receiver).map(|object| &object.body) {
        Some(ObjectBody::ProfileHandle {
            tag: TAG_FORM,
            slot,
        }) => Some(*slot),
        Some(ObjectBody::Instance(_)) => None,
        _ => return,
    };
    if let Some(form_slot) = form_slot {
        if let Some(form) = arena.form_mut(form_slot) {
            if let Some(cell) = form.fields.get_mut(slot) {
                *cell = ticker;
            }
        }
        return;
    }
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
    arena: &MidpObjectArena,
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
    let title = form::string(objects, get_title(program, objects, arena, id));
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
    arena: &MidpObjectArena,
    id: ObjectId,
    key_code: i32,
) -> Option<Vec<u16>> {
    let info = text_box_info(program, objects, arena, id)?;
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
    arena: &mut MidpObjectArena,
    id: ObjectId,
    value: ObjectId,
) -> bool {
    let Some(slot) = text_box_info(program, objects, arena, id).map(|info| info.text_slot) else {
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
    arena: &MidpObjectArena,
    id: ObjectId,
    scroll: u32,
) -> ScreenPaintKey {
    let title_id = get_title(program, objects, arena, id);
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
    let constraints = text_box_info(program, objects, arena, id).map_or(0, |info| info.constraints);
    (title_id, text_id, constraints, scroll)
}

pub(super) fn paint_screen_instance(
    program: &IntProgram,
    objects: &[ObjectRecord],
    arena: &MidpObjectArena,
    id: ObjectId,
    screen: &mut Surface,
    requested_scroll: u32,
) -> Result<(ScreenPaintKey, u32), ExecutionError> {
    let (title_id, text_id, constraints, _) =
        screen_paint_key(program, objects, arena, id, requested_scroll);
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

pub(in crate::execution::midp_ui) fn scroll_line(current: u32, code: i32) -> u32 {
    match code {
        -1 | 50 => current.saturating_sub(1),
        -2 | 56 => current.saturating_add(1),
        _ => current,
    }
}

pub(in crate::execution::midp_ui) fn clipped_region(
    arguments: &[Value],
    width: u32,
    height: u32,
) -> Option<Rect> {
    let [_, Value::Int(x), Value::Int(y), Value::Int(w), Value::Int(h)] = arguments else {
        return None;
    };
    if *w <= 0 || *h <= 0 {
        return None;
    }
    let left = i64::from(*x).max(0);
    let top = i64::from(*y).max(0);
    let right = (i64::from(*x) + i64::from(*w)).min(i64::from(width));
    let bottom = (i64::from(*y) + i64::from(*h)).min(i64::from(height));
    (left < right && top < bottom).then_some(Rect {
        origin: Point {
            x: left as i32,
            y: top as i32,
        },
        width: (right - left) as u32,
        height: (bottom - top) as u32,
    })
}

pub(in crate::execution::midp_ui) fn union(a: Option<Rect>, b: Option<Rect>) -> Option<Rect> {
    match (a, b) {
        (None, other) | (other, None) => other,
        (Some(a), Some(b)) => {
            let x = a.origin.x.min(b.origin.x);
            let y = a.origin.y.min(b.origin.y);
            let right = (a.origin.x as u32 + a.width).max(b.origin.x as u32 + b.width);
            let bottom = (a.origin.y as u32 + a.height).max(b.origin.y as u32 + b.height);
            Some(Rect {
                origin: Point { x, y },
                width: right - x as u32,
                height: bottom - y as u32,
            })
        }
    }
}

pub(in crate::execution) fn init_object_body(
    environment: &ClassEnvironment,
    class: ClassId,
    fields: Vec<Value>,
    arena: &mut MidpObjectArena,
) -> ObjectBody {
    match form::storage_class(environment, class).unwrap_or(class) {
        ClassId::String => ObjectBody::String {
            value: crate::class_library::string::JavaString::empty(),
            interned: false,
        },
        class if class == environment.midp_id(MidpClass::Form) => {
            let slot = arena.insert_form(form::FormState {
                fields,
                ..Default::default()
            });
            ObjectBody::ProfileHandle {
                tag: TAG_FORM,
                slot,
            }
        }
        _ => ObjectBody::Instance(fields),
    }
}

impl super::UiState {
    pub(in crate::execution) fn register_if_form(&mut self, id: ObjectId, body: &ObjectBody) {
        if matches!(profile_handle(body), Some((TAG_FORM, _))) {
            self.form_objects.push(id);
        }
    }

    pub(in crate::execution) fn with_rebuilt_forms(mut self, objects: &[ObjectRecord]) -> Self {
        self.form_objects = objects
            .iter()
            .filter(|o| matches!(profile_handle(&o.body), Some((TAG_FORM, _))))
            .map(|o| o.id)
            .collect();
        self
    }

    pub(in crate::execution) fn retain_live_objects(
        &mut self,
        objects: &crate::execution::vm::heap::ObjectHeap,
    ) {
        self.canvases
            .retain(|canvas| heap_object(objects, canvas.id).is_some());
        self.screens
            .retain(|screen| heap_object(objects, screen.id).is_some());
        self.form_objects
            .retain(|&id| heap_object(objects, id).is_some());
        self.raster
            .hd_images
            .retain(|&id| heap_object(objects, id).is_some());
    }
}
