// SPDX-License-Identifier: GPL-3.0-only
//! MIDP Choice inspection and selection mutation helpers for classlib
//! `ChoiceGroup` and `List` instances (`ObjectBody::Instance`).

use super::form;
use crate::graphics::image::RasterImage;
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::{
    heap_object, heap_object_mut, profile_handle, ClassEnvironment, ClassId, IntMachine,
    IntProgram, MidpObjectArena, ObjectBody, ObjectId, ObjectRecord, Value, TAG_IMAGE,
};

pub(super) const CHOICE_GROUP_NAME: &[u8] = b"javax/microedition/lcdui/ChoiceGroup";
const CHOICE_DATA_DESC: &[u8] = b"Ljavax/microedition/lcdui/ChoiceData;";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(i32)]
pub enum ChoiceGroupKind {
    #[default]
    Exclusive = 1,
    Multiple = 2,
    Popup = 4,
}

impl ChoiceGroupKind {
    pub(super) fn from_int(value: i32) -> Option<Self> {
        match value {
            1 => Some(Self::Exclusive),
            2 => Some(Self::Multiple),
            4 => Some(Self::Popup),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct ChoiceView<'a> {
    pub kind: ChoiceGroupKind,
    pub fit: i32,
    pub size: usize,
    pub strings: &'a [ObjectId],
    pub images: &'a [ObjectId],
    pub snapshots: &'a [ObjectId],
    pub selected: &'a [bool],
}

impl<'a> ChoiceView<'a> {
    pub(super) fn len(&self) -> usize {
        self.size.min(self.strings.len()).min(self.selected.len())
    }

    pub(super) fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub(super) fn selected_index(&self) -> Option<usize> {
        if self.kind == ChoiceGroupKind::Multiple {
            return None;
        }
        self.selected[..self.len()]
            .iter()
            .position(|&selected| selected)
    }

    pub(super) fn is_selected(&self, index: usize) -> Option<bool> {
        (index < self.len()).then(|| self.selected[index])
    }

    pub(super) fn changes_selection(&self, index: usize, selected: bool) -> Option<bool> {
        let current = self.is_selected(index)?;
        Some((self.kind == ChoiceGroupKind::Multiple || selected) && current != selected)
    }

    pub(super) fn element_text(
        &self,
        objects: &'a [ObjectRecord],
        index: usize,
    ) -> Option<&'a [u16]> {
        let id = *self.strings.get(index)?;
        (id.0 != 0)
            .then(|| form::string(objects, Some(id)))
            .flatten()
    }

    pub(super) fn element_image(
        &self,
        objects: &'a [ObjectRecord],
        arena: &'a MidpObjectArena,
        index: usize,
    ) -> Option<&'a RasterImage> {
        let snap = self.snapshots.get(index).copied().filter(|id| id.0 != 0);
        let src = self.images.get(index).copied().filter(|id| id.0 != 0);
        image(objects, arena, snap.or(src)?)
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

fn object_field(
    program: &IntProgram,
    class: ClassId,
    fields: &[Value],
    name: &[u8],
    descriptor: &[u8],
) -> Option<ObjectId> {
    let slot = instance_field_slot(program, class, name, descriptor)?;
    match fields.get(slot).copied() {
        Some(Value::Object(id)) => Some(id),
        _ => None,
    }
}

fn int_field(program: &IntProgram, class: ClassId, fields: &[Value], name: &[u8]) -> Option<i32> {
    let slot = instance_field_slot(program, class, name, b"I")?;
    match fields.get(slot).copied() {
        Some(Value::Int(v)) => Some(v),
        _ => None,
    }
}

fn reference_array(objects: &[ObjectRecord], id: ObjectId) -> Option<&[ObjectId]> {
    match &heap_object(objects, id)?.body {
        ObjectBody::ReferenceArray(values) => Some(values),
        _ => None,
    }
}

fn boolean_array(objects: &[ObjectRecord], id: ObjectId) -> Option<&[bool]> {
    match &heap_object(objects, id)?.body {
        ObjectBody::BooleanArray(values) => Some(values),
        _ => None,
    }
}

fn image<'a>(
    objects: &'a [ObjectRecord],
    arena: &'a MidpObjectArena,
    id: ObjectId,
) -> Option<&'a RasterImage> {
    let object = heap_object(objects, id)?;
    let (tag, slot) = profile_handle(&object.body)?;
    (tag == TAG_IMAGE && object.construction_complete).then(|| arena.image(slot))?
}

pub(super) fn is_choice_group(
    environment: &ClassEnvironment,
    objects: &[ObjectRecord],
    id: ObjectId,
) -> bool {
    let Some(base) = environment.id_for_name(CHOICE_GROUP_NAME) else {
        return false;
    };
    heap_object(objects, id).is_some_and(|object| {
        object.construction_complete
            && matches!(object.body, ObjectBody::Instance(_))
            && environment.is_class_assignable(object.class, base)
    })
}

fn choice_data_id(
    program: &IntProgram,
    objects: &[ObjectRecord],
    id: ObjectId,
) -> Option<ObjectId> {
    let object = heap_object(objects, id)?;
    if !object.construction_complete {
        return None;
    }
    let fields = object.instance_fields()?;
    object_field(program, object.class, fields, b"choices", CHOICE_DATA_DESC)
}

pub(super) fn view<'a>(
    program: &IntProgram,
    objects: &'a [ObjectRecord],
    id: ObjectId,
) -> Option<ChoiceView<'a>> {
    let data_id = choice_data_id(program, objects, id)?;
    let data = heap_object(objects, data_id)?;
    let fields = data.instance_fields()?;
    let kind = ChoiceGroupKind::from_int(int_field(program, data.class, fields, b"kind")?)?;
    let fit = int_field(program, data.class, fields, b"fitPolicy")?;
    let size = usize::try_from(int_field(program, data.class, fields, b"size")?).ok()?;
    if size == 0 {
        return Some(ChoiceView {
            kind,
            fit,
            size: 0,
            strings: &[],
            images: &[],
            snapshots: &[],
            selected: &[],
        });
    }
    let strings_id = object_field(
        program,
        data.class,
        fields,
        b"strings",
        b"[Ljava/lang/String;",
    )?;
    let images_id = object_field(
        program,
        data.class,
        fields,
        b"images",
        b"[Ljavax/microedition/lcdui/Image;",
    )?;
    let snapshots_id = object_field(
        program,
        data.class,
        fields,
        b"snapshots",
        b"[Ljavax/microedition/lcdui/Image;",
    )?;
    let selected_id = object_field(program, data.class, fields, b"selected", b"[Z")?;
    Some(ChoiceView {
        kind,
        fit,
        size,
        strings: reference_array(objects, strings_id)?,
        images: reference_array(objects, images_id)?,
        snapshots: reference_array(objects, snapshots_id)?,
        selected: boolean_array(objects, selected_id)?,
    })
}

pub(super) fn group_view<'a>(
    program: &IntProgram,
    objects: &'a [ObjectRecord],
    id: ObjectId,
) -> Option<ChoiceView<'a>> {
    if !is_choice_group(&program.class_environment, objects, id) {
        return None;
    }
    view(program, objects, id)
}

pub(super) fn set_selection(
    program: &IntProgram,
    objects: &mut [ObjectRecord],
    id: ObjectId,
    index: usize,
    selected: bool,
) -> bool {
    let (kind, size, selected_id) = {
        let Some(data_id) = choice_data_id(program, objects, id) else {
            return false;
        };
        let Some(data) = heap_object(objects, data_id) else {
            return false;
        };
        let Some(fields) = data.instance_fields() else {
            return false;
        };
        let Some(kind) =
            int_field(program, data.class, fields, b"kind").and_then(ChoiceGroupKind::from_int)
        else {
            return false;
        };
        let Some(size) =
            int_field(program, data.class, fields, b"size").and_then(|v| usize::try_from(v).ok())
        else {
            return false;
        };
        let Some(selected_id) = object_field(program, data.class, fields, b"selected", b"[Z")
        else {
            return false;
        };
        (kind, size, selected_id)
    };
    let Some(ObjectRecord {
        body: ObjectBody::BooleanArray(flags),
        ..
    }) = heap_object_mut(objects, selected_id)
    else {
        return false;
    };
    let len = size.min(flags.len());
    if index >= len {
        return false;
    }
    if kind == ChoiceGroupKind::Multiple {
        flags[index] = selected;
    } else if selected {
        for (position, slot) in flags[..len].iter_mut().enumerate() {
            *slot = position == index;
        }
    }
    true
}

pub(crate) trait ChoiceSelectionExt {
    fn update_choice_selection(&mut self, id: ObjectId, index: usize, selected: bool);
}

impl ChoiceSelectionExt for IntMachine {
    fn update_choice_selection(&mut self, id: ObjectId, index: usize, selected: bool) {
        if !set_selection(&self.program, &mut self.objects, id, index, selected) {
            return;
        }
        if let Some(owner) = form::item_owner(&self.objects, id) {
            if let Ok(arena) = self.profile.arena_mut() {
                if let Some(form) = form::get_mut(&self.objects, arena, owner) {
                    form.dirty = true;
                }
            }
        }
    }
}
