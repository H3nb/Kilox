// SPDX-License-Identifier: GPL-3.0-only
//! MIDP List inspection, navigation, and rasterization helpers for classlib
//! `javax.microedition.lcdui.List` instances (`ObjectBody::Instance`).

use super::{choice, form, form_render, ui::displayable};
use crate::graphics::image::RasterImage;
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::{
    heap_object, heap_object_mut, ClassEnvironment, ClassId, ExecutionError, IntProgram,
    MidpObjectArena, ObjectBody, ObjectId, ObjectRecord, Value,
};
use crate::surface::Surface;

pub(super) const NAME: &[u8] = b"javax/microedition/lcdui/List";

pub(super) struct ListView<'a> {
    pub title: Option<&'a [u16]>,
    pub choices: choice::ChoiceView<'a>,
    pub implicit: bool,
    pub select: Option<ObjectId>,
    pub focus: usize,
}

impl<'a> ListView<'a> {
    pub(super) fn visible_select(&self) -> Option<ObjectId> {
        self.select.filter(|_| !self.choices.is_empty())
    }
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

pub(super) fn is_list(
    environment: &ClassEnvironment,
    objects: &[ObjectRecord],
    id: ObjectId,
) -> bool {
    let Some(base) = environment.id_for_name(NAME) else {
        return false;
    };
    heap_object(objects, id).is_some_and(|object| {
        object.construction_complete
            && matches!(object.body, ObjectBody::Instance(_))
            && environment.is_class_assignable(object.class, base)
    })
}

pub(super) fn view<'a>(
    program: &IntProgram,
    objects: &'a [ObjectRecord],
    arena: &MidpObjectArena,
    id: ObjectId,
) -> Option<ListView<'a>> {
    if !is_list(&program.class_environment, objects, id) {
        return None;
    }
    let object = heap_object(objects, id)?;
    let fields = object.instance_fields()?;
    let choices = choice::view(program, objects, id)?;
    let implicit_slot = instance_field_slot(program, object.class, b"implicit", b"Z")?;
    let implicit = matches!(fields.get(implicit_slot).copied(), Some(Value::Int(v)) if v != 0);
    let select_slot = instance_field_slot(
        program,
        object.class,
        b"selectCommand",
        b"Ljavax/microedition/lcdui/Command;",
    )?;
    let select = match fields.get(select_slot).copied() {
        Some(Value::Object(cmd)) => Some(cmd),
        _ => None,
    };
    let focus_slot = instance_field_slot(program, object.class, b"focus", b"I")?;
    let focus = match fields.get(focus_slot).copied() {
        Some(Value::Int(v)) if v >= 0 => (v as usize).min(choices.len().saturating_sub(1)),
        _ => 0,
    };
    let title = form::string(objects, displayable::get_title(program, objects, arena, id));
    Some(ListView {
        title,
        choices,
        implicit,
        select,
        focus,
    })
}

pub(super) fn set_focus(
    program: &IntProgram,
    objects: &mut [ObjectRecord],
    id: ObjectId,
    focus: usize,
) -> bool {
    let Some(class) = heap_object(objects, id).map(|o| o.class) else {
        return false;
    };
    let Some(slot) = instance_field_slot(program, class, b"focus", b"I") else {
        return false;
    };
    let Some(fields) = heap_object_mut(objects, id).and_then(ObjectRecord::instance_fields_mut)
    else {
        return false;
    };
    let Some(cell) = fields.get_mut(slot) else {
        return false;
    };
    *cell = Value::Int(i32::try_from(focus).unwrap_or(i32::MAX));
    true
}

pub(super) fn move_focus(
    program: &IntProgram,
    objects: &mut [ObjectRecord],
    arena: &MidpObjectArena,
    id: ObjectId,
    forward: bool,
) -> bool {
    let Some((old, next, implicit)) = view(program, objects, arena, id).map(|lv| {
        let next = if forward {
            lv.focus
                .saturating_add(1)
                .min(lv.choices.len().saturating_sub(1))
        } else {
            lv.focus.saturating_sub(1)
        };
        (lv.focus, next, lv.implicit)
    }) else {
        return false;
    };
    if next == old {
        return false;
    }
    if !set_focus(program, objects, id, next) {
        return false;
    }
    if implicit {
        choice::set_selection(program, objects, id, next, true);
    }
    true
}

pub(super) fn paint(
    program: &IntProgram,
    objects: &[ObjectRecord],
    arena: &MidpObjectArena,
    id: ObjectId,
    screen: &mut Surface,
    current_scroll: u32,
) -> Result<u32, ExecutionError> {
    let state =
        view(program, objects, arena, id).ok_or(ExecutionError::UnsupportedClassOperation)?;
    let count = state.choices.len();
    let choices = state.choices;
    let rows = (0..count).map(|index| form_render::ItemRow {
        label: None,
        text: choices.element_text(objects, index),
        read_only: false,
        choice: Some(form_render::ChoiceRow {
            kind: choices.kind,
            selected: choices.is_selected(index).unwrap_or(false),
            image: choices
                .element_image(objects, arena, index)
                .map(RasterImage::surface),
            wrap: choices.fit == 1,
            focused: state.focus == index,
        }),
        widget: None,
    });
    let scroll = form_render::reveal_row(
        screen,
        state.title,
        rows.clone(),
        state.focus,
        current_scroll,
    );
    form_render::render(screen, state.title, rows, scroll)
}
