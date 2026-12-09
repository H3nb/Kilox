// SPDX-License-Identifier: GPL-3.0-only
//! Guest-owned high-level Form container and shared Item metadata helpers.

use super::{
    choice, form_binding::Call, form_items, form_render, lcdui::LcduiFault,
    text_field_value as text_field, ui,
};
use crate::classfile::{ClassFile, Constant};
use crate::execution::vm::{
    heap_object, heap_object_mut, ClassEnvironment, ClassId, ExecutionError, IntMachine,
    IntProgram, MachineOutcome, ObjectBody, ObjectId, ObjectRecord, SchedulerActivationError,
    SchedulerMachine, SessionServiceHandler, Step, Value,
};
use crate::graphics::image::RasterImage;
use crate::surface::Surface;

const NAMES: &[&[u8]] = &[
    b"javax/microedition/lcdui/Screen",
    b"javax/microedition/lcdui/Form",
    b"javax/microedition/lcdui/Item",
];

const ITEM_STATE_LISTENER_NAMES: &[&[u8]] = &[b"javax/microedition/lcdui/ItemStateListener"];

pub(in crate::execution) fn referenced_in_bundle(classes: &[ClassFile<'_>]) -> (bool, bool) {
    let item_state_listener = references(classes, ITEM_STATE_LISTENER_NAMES);
    (
        item_state_listener || references(classes, NAMES),
        item_state_listener,
    )
}

pub(in crate::execution) fn references(classes: &[ClassFile<'_>], names: &[&[u8]]) -> bool {
    classes.iter().any(|class| {
        let uses_descriptor = |index| {
            class.utf8_bytes(index).is_some_and(|descriptor| {
                names.iter().any(|api| {
                    descriptor.windows(api.len() + 2).any(|part| {
                        part[0] == b'L'
                            && part[part.len() - 1] == b';'
                            && &part[1..part.len() - 1] == *api
                    })
                })
            })
        };
        class.constant_pool.iter().any(|entry| match entry {
            Constant::Class { name_index } => class.utf8_bytes(*name_index).is_some_and(|name| {
                names.contains(&name) || name.starts_with(b"[") && uses_descriptor(*name_index)
            }),
            Constant::NameAndType {
                descriptor_index, ..
            } => uses_descriptor(*descriptor_index),
            _ => false,
        }) || class
            .fields
            .iter()
            .chain(&class.methods)
            .any(|member| uses_descriptor(member.descriptor_index))
    })
}

pub(in crate::execution) fn uses(program: &IntProgram) -> bool {
    program.class_environment.class(ClassId::Form).is_some()
}

pub(in crate::execution) fn storage_class(
    environment: &ClassEnvironment,
    class: ClassId,
) -> Option<ClassId> {
    environment.class(ClassId::Form)?;
    environment
        .is_class_assignable(class, ClassId::Form)
        .then_some(ClassId::Form)
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(in crate::execution) struct FormState {
    pub fields: Vec<Value>,
    pub title: Option<ObjectId>,
    pub items: Vec<ObjectId>,
    pub listener: Option<ObjectId>,
    pub commands: Vec<ObjectId>,
    pub command_listener: Option<ObjectId>,
    pub scroll: u32,
    pub dirty: bool,
    pub custom_slots: Vec<form_items::CustomItemSlot>,
    pub shown_custom_items: Vec<ObjectId>,
    pub pending_state_items: Vec<ObjectId>,
}

impl FormState {
    pub(in crate::execution) fn object_edges(&self) -> impl Iterator<Item = ObjectId> + '_ {
        self.items
            .iter()
            .copied()
            .chain(self.title)
            .chain(self.listener)
            .chain(self.commands.iter().copied())
            .chain(self.command_listener)
            .chain(self.shown_custom_items.iter().copied())
            .chain(self.pending_state_items.iter().copied())
            .chain(self.custom_slots.iter().map(|slot| slot.id))
    }
}

pub(super) fn get(objects: &[ObjectRecord], id: ObjectId) -> Option<&FormState> {
    match &heap_object(objects, id)?.body {
        ObjectBody::Form(state) => Some(state),
        _ => None,
    }
}

pub(super) fn get_mut(objects: &mut [ObjectRecord], id: ObjectId) -> Option<&mut FormState> {
    match &mut heap_object_mut(objects, id)?.body {
        ObjectBody::Form(state) => Some(state),
        _ => None,
    }
}

fn is_item_object(environment: &ClassEnvironment, objects: &[ObjectRecord], id: ObjectId) -> bool {
    heap_object(objects, id).is_some_and(|obj| {
        environment.is_assignable(obj.class, ClassId::Item)
            && matches!(&obj.body, ObjectBody::Instance(fields) if fields.len() >= 3)
    })
}

pub(super) fn item_owner(objects: &[ObjectRecord], id: ObjectId) -> Option<ObjectId> {
    match heap_object(objects, id)?.body {
        ObjectBody::Instance(ref fields) => match fields.first().copied() {
            Some(Value::Object(owner)) => Some(owner),
            _ => None,
        },
        _ => None,
    }
}

fn set_item_owner(objects: &mut [ObjectRecord], id: ObjectId, owner: Option<ObjectId>) {
    if let Some(ObjectBody::Instance(fields)) = heap_object_mut(objects, id).map(|r| &mut r.body) {
        if let Some(slot) = fields.first_mut() {
            *slot = owner.map_or(Value::Null, Value::Object);
        }
    }
}

pub(super) fn item_label(objects: &[ObjectRecord], id: ObjectId) -> Option<ObjectId> {
    match heap_object(objects, id)?.body {
        ObjectBody::Instance(ref fields) => match fields.get(1).copied() {
            Some(Value::Object(label)) => Some(label),
            _ => None,
        },
        _ => None,
    }
}

fn set_item_label(objects: &mut [ObjectRecord], id: ObjectId, label: Option<ObjectId>) {
    if let Some(ObjectBody::Instance(fields)) = heap_object_mut(objects, id).map(|r| &mut r.body) {
        if let Some(slot) = fields.get_mut(1) {
            *slot = label.map_or(Value::Null, Value::Object);
        }
    }
}

const VALID_ITEM_LAYOUT_MASK: i32 = 0x7F33;

fn item_layout(objects: &[ObjectRecord], id: ObjectId) -> i32 {
    match heap_object(objects, id).map(|obj| &obj.body) {
        Some(ObjectBody::Instance(fields)) => match fields.get(2).copied() {
            Some(Value::Int(layout)) => layout,
            _ => 0,
        },
        _ => 0,
    }
}

fn set_item_layout(objects: &mut [ObjectRecord], id: ObjectId, layout: i32) {
    if let Some(ObjectBody::Instance(fields)) = heap_object_mut(objects, id).map(|r| &mut r.body) {
        if let Some(slot) = fields.get_mut(2) {
            *slot = Value::Int(layout);
        }
    }
}

pub(super) fn string(objects: &[ObjectRecord], id: Option<ObjectId>) -> Option<&[u16]> {
    match &heap_object(objects, id?)?.body {
        ObjectBody::String { value, .. } => Some(value.as_units()),
        _ => None,
    }
}

pub(super) fn content_height(objects: &[ObjectRecord], form: &FormState, screen: &Surface) -> u32 {
    form_render::content_height(screen, string(objects, form.title))
}

pub(super) fn paint(
    program: &IntProgram,
    objects: &mut [ObjectRecord],
    id: ObjectId,
    screen: &mut Surface,
    scroll: u32,
) -> Result<(), ExecutionError> {
    let objects_for_draw: &[ObjectRecord] = objects;
    let form = get(objects_for_draw, id).ok_or(ExecutionError::UnsupportedClassOperation)?;
    let formatted_dates: Vec<Option<Vec<u16>>> = form
        .items
        .iter()
        .map(|&item_id| {
            form_items::date_field_info(program, objects_for_draw, item_id).map(|info| {
                form_items::format_date_field(info.mode, info.millis, info.raw_offset_ms)
            })
        })
        .collect();
    let rows = form
        .items
        .iter()
        .enumerate()
        .flat_map(|(item_index, &item_id)| {
            let objects = objects_for_draw;
            let mut text = None;
            let mut widget = None;
            let mut read_only = false;
            let choice_view = choice::group_view(program, objects, item_id);
            if choice_view.is_none() {
                if let Some(tf) = form_items::text_field_info(program, objects, item_id) {
                    read_only = tf.constraints & text_field::UNEDITABLE != 0;
                    text = tf.text.map(|units| {
                        if tf.constraints & text_field::PASSWORD != 0 {
                            &text_field::PASSWORD_MASK[..units.len().min(text_field::MAX_CAPACITY)]
                        } else {
                            units
                        }
                    });
                } else if let Some(s) = form_items::string_item_text(program, objects, item_id) {
                    text = s;
                } else if let Some(gauge) = form_items::gauge_info(program, objects, item_id) {
                    widget = Some(form_render::WidgetRow::Gauge {
                        value: gauge.value,
                        max_value: gauge.max_value,
                        interactive: gauge.interactive,
                    });
                    read_only = !gauge.interactive;
                } else if let Some(formatted) = formatted_dates[item_index].as_deref() {
                    text = Some(formatted);
                } else if let Some((surface, alt)) =
                    form_items::image_item_content(program, objects, item_id)
                {
                    if let Some(surface) = surface {
                        widget = Some(form_render::WidgetRow::Image(surface));
                    } else {
                        text = alt;
                        read_only = true;
                    }
                } else if let Some(height) = form_items::spacer_height(program, objects, item_id) {
                    widget = Some(form_render::WidgetRow::Spacer(height));
                    read_only = true;
                } else if let Some(custom) = form_items::custom_item_info(program, objects, item_id)
                {
                    if custom.width > 0 && custom.height > 0 {
                        widget = Some(form_render::WidgetRow::Custom {
                            id: item_id,
                            width: custom.width,
                            height: custom.height,
                        });
                    }
                } else {
                    read_only = true;
                }
            }
            let item_row = form_render::ItemRow {
                label: string(objects, item_label(objects, item_id)),
                text,
                read_only,
                choice: None,
                widget,
            };
            let choice_rows = choice_view.into_iter().flat_map(move |group| {
                (0..group.len()).filter_map(move |index| {
                    let selected = group.is_selected(index).unwrap_or(false);
                    if group.kind == choice::ChoiceGroupKind::Popup && !selected {
                        return None;
                    }
                    Some(form_render::ItemRow {
                        label: None,
                        text: group.element_text(objects, index),
                        read_only: false,
                        choice: Some(form_render::ChoiceRow {
                            kind: group.kind,
                            focused: false,
                            selected,
                            image: group
                                .element_image(objects, index)
                                .map(RasterImage::surface),
                            wrap: group.fit != 2,
                        }),
                        widget: None,
                    })
                })
            });
            std::iter::once(item_row).chain(choice_rows)
        });
    let (scroll, custom_slots) =
        form_render::render_with_slots(screen, string(objects_for_draw, form.title), rows, scroll)?;
    let slot_ids: Vec<ObjectId> = custom_slots.iter().map(|s| s.id).collect();
    if let Some(form) = get_mut(objects, id) {
        form.scroll = scroll;
        form.dirty = false;
        form.custom_slots = custom_slots;
    }
    for custom_id in slot_ids {
        form_items::set_custom_item_dirty(program, objects, custom_id, true);
    }
    Ok(())
}

pub(super) fn nullable_object(value: Value) -> Option<ObjectId> {
    match value {
        Value::Null => None,
        Value::Object(id) => Some(id),
        _ => None,
    }
}

pub(super) fn int(value: Value) -> i32 {
    match value {
        Value::Int(value) => value,
        _ => 0,
    }
}

pub(super) fn index(value: Value, len: usize, insertion: bool) -> Result<usize, LcduiFault> {
    let Value::Int(value) = value else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    usize::try_from(value)
        .ok()
        .filter(|&index| index < len || insertion && index == len)
        .ok_or(LcduiFault::Guest(ClassId::IndexOutOfBoundsException))
}

impl IntMachine {
    pub(in crate::execution) fn step_form(
        &mut self,
        current: usize,
        call: Call,
        pc: usize,
        owns_monitor: bool,
        _services: Option<&dyn SessionServiceHandler>,
    ) -> Step {
        let len = self.program.methods[self.frames[current].method]
            .parameters
            .len()
            + 1;
        let base = self.frames[current].stack.len() - len;
        let mut arguments = [Value::Null; 5];
        arguments[..len].copy_from_slice(&self.frames[current].stack[base..]);
        match self.call_form(call, &arguments[..len]) {
            Ok(result) => {
                let frame = &mut self.frames[current];
                frame.stack.truncate(base);
                frame.stack.extend(result);
                frame.position += 1;
                Step::Advanced { next_pc: self.pc() }
            }
            Err(LcduiFault::Guest(class)) => self.throw_implicit_exception(class, pc, owns_monitor),
            Err(LcduiFault::Host(error)) => {
                self.outcome = MachineOutcome::Failed(error);
                Step::Failed(error)
            }
        }
    }

    fn call_form(&mut self, call: Call, args: &[Value]) -> Result<Option<Value>, LcduiFault> {
        let receiver =
            nullable_object(args[0]).ok_or(LcduiFault::Guest(ClassId::NullPointerException))?;
        match call {
            Call::FormInit | Call::FormInitItems => {
                let items = if let Some(array) = args.get(2).copied().and_then(nullable_object) {
                    self.form_initial_items(array)?
                } else {
                    Vec::new()
                };
                for &id in &items {
                    set_item_owner(&mut self.objects, id, Some(receiver));
                }
                let form =
                    get_mut(&mut self.objects, receiver).ok_or(ExecutionError::InvalidHeapState)?;
                form.title = nullable_object(args[1]);
                form.dirty = !items.is_empty();
                form.items = items;
                Ok(None)
            }
            Call::SetItemStateListener => {
                let form =
                    get_mut(&mut self.objects, receiver).ok_or(ExecutionError::InvalidHeapState)?;
                form.listener = nullable_object(args[1]);
                Ok(None)
            }
            Call::GetLabel => Ok(Some(
                item_label(&self.objects, receiver).map_or(Value::Null, Value::Object),
            )),
            Call::SetLabel => {
                let value = nullable_object(args[1]);
                set_item_label(&mut self.objects, receiver, value);
                if let Some(owner) = item_owner(&self.objects, receiver) {
                    if let Some(form) = get_mut(&mut self.objects, owner) {
                        form.dirty = true;
                    }
                }
                Ok(None)
            }
            Call::ItemGetLayout => Ok(Some(Value::Int(item_layout(&self.objects, receiver)))),
            Call::ItemSetLayout => {
                let layout = int(args[1]);
                if (layout & !VALID_ITEM_LAYOUT_MASK) != 0 {
                    return Err(LcduiFault::Guest(ClassId::IllegalArgumentException));
                }
                set_item_layout(&mut self.objects, receiver, layout);
                if let Some(owner) = item_owner(&self.objects, receiver) {
                    if let Some(form) = get_mut(&mut self.objects, owner) {
                        form.dirty = true;
                    }
                }
                Ok(None)
            }
            Call::ItemSetPreferredSize => {
                if int(args[1]) < -1 || int(args[2]) < -1 {
                    return Err(LcduiFault::Guest(ClassId::IllegalArgumentException));
                }
                if let Some(owner) = item_owner(&self.objects, receiver) {
                    if let Some(form) = get_mut(&mut self.objects, owner) {
                        form.dirty = true;
                    }
                }
                Ok(None)
            }
            Call::ItemGetPreferredWidth => Ok(Some(Value::Int(120))),
            Call::ItemGetPreferredHeight => Ok(Some(Value::Int(20))),
            Call::ItemGetMinimumWidth => Ok(Some(Value::Int(64))),
            Call::ItemGetMinimumHeight => Ok(Some(Value::Int(16))),
            Call::ItemAddCommand => {
                if nullable_object(args[1]).is_none() {
                    return Err(LcduiFault::Guest(ClassId::NullPointerException));
                }
                Ok(None)
            }
            Call::ItemRemoveCommand
            | Call::ItemSetDefaultCommand
            | Call::SetItemCommandListener => Ok(None),
            Call::ItemNotifyStateChanged => {
                let Some(owner) = item_owner(&self.objects, receiver) else {
                    return Err(LcduiFault::Guest(ClassId::IllegalStateException));
                };
                let Some(form) = get_mut(&mut self.objects, owner) else {
                    return Err(LcduiFault::Guest(ClassId::IllegalStateException));
                };
                form.dirty = true;
                if form.listener.is_some() && !form.pending_state_items.contains(&receiver) {
                    form.pending_state_items
                        .try_reserve(1)
                        .map_err(|_| ExecutionError::AllocationFailed)?;
                    form.pending_state_items.push(receiver);
                }
                Ok(None)
            }
            Call::Size => {
                let count = get(&self.objects, receiver)
                    .ok_or(ExecutionError::InvalidHeapState)?
                    .items
                    .len();
                Ok(Some(Value::Int(count as i32)))
            }
            Call::Get | Call::Delete => {
                let form =
                    get_mut(&mut self.objects, receiver).ok_or(ExecutionError::InvalidHeapState)?;
                let index = index(args[1], form.items.len(), false)?;
                if call == Call::Get {
                    return Ok(Some(Value::Object(form.items[index])));
                }
                let deleted = form.items.remove(index);
                form.pending_state_items.retain(|&id| id != deleted);
                form.dirty = true;
                set_item_owner(&mut self.objects, deleted, None);
                Ok(None)
            }
            Call::DeleteAll => {
                let form =
                    get_mut(&mut self.objects, receiver).ok_or(ExecutionError::InvalidHeapState)?;
                let removed = std::mem::take(&mut form.items);
                form.pending_state_items.clear();
                form.dirty = true;
                for id in removed {
                    set_item_owner(&mut self.objects, id, None);
                }
                Ok(None)
            }
            Call::AppendItem
            | Call::Insert
            | Call::Set
            | Call::AppendString
            | Call::AppendImage => self.put_form_item(call, receiver, args),
        }
    }

    fn form_initial_items(&self, array: ObjectId) -> Result<Vec<ObjectId>, LcduiFault> {
        let ObjectBody::ReferenceArray(values) = &heap_object(&self.objects, array)
            .ok_or(ExecutionError::InvalidHeapState)?
            .body
        else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        let mut items = Vec::new();
        items
            .try_reserve_exact(values.len().min(self.objects.len()))
            .map_err(|_| ExecutionError::AllocationFailed)?;
        // Validate the entire array before linking any item to this constructor's receiver.
        for &id in values {
            if id.0 == 0 {
                return Err(LcduiFault::Guest(ClassId::NullPointerException));
            }
            if !is_item_object(&self.program.class_environment, &self.objects, id) {
                return Err(ExecutionError::InvalidHeapState.into());
            }
            if item_owner(&self.objects, id).is_some() || items.contains(&id) {
                return Err(LcduiFault::Guest(ClassId::IllegalStateException));
            }
            items.push(id);
        }
        Ok(items)
    }

    fn allocate_classlib_item(
        &mut self,
        class_name: &[u8],
        field_name: &[u8],
        value: ObjectId,
    ) -> Result<ObjectId, LcduiFault> {
        let item_class = self
            .program
            .class_environment
            .id_for_name(class_name)
            .ok_or(ExecutionError::UnsupportedClassOperation)?;
        let field_slot = self
            .program
            .class_environment
            .class(item_class)
            .and_then(|info| {
                info.instance_layout.iter().find_map(|&field_id| {
                    let f = &self.program.fields[field_id];
                    (f.name == field_name).then_some(f.slot)
                })
            });
        let id = self.allocate_object(item_class)?;
        let record =
            heap_object_mut(&mut self.objects, id).ok_or(ExecutionError::InvalidHeapState)?;
        if let (Some(slot), ObjectBody::Instance(fields)) = (field_slot, &mut record.body) {
            if let Some(cell) = fields.get_mut(slot) {
                *cell = Value::Object(value);
            }
        }
        record.construction_complete = true;
        Ok(id)
    }

    fn put_form_item(
        &mut self,
        call: Call,
        receiver: ObjectId,
        args: &[Value],
    ) -> Result<Option<Value>, LcduiFault> {
        let len = get(&self.objects, receiver)
            .ok_or(ExecutionError::InvalidHeapState)?
            .items
            .len();
        let append = matches!(
            call,
            Call::AppendItem | Call::AppendString | Call::AppendImage
        );
        let index = if append {
            len
        } else {
            index(args[1], len, call == Call::Insert)?
        };
        let value = nullable_object(args[if append { 1 } else { 2 }])
            .ok_or(LcduiFault::Guest(ClassId::NullPointerException))?;
        if !matches!(call, Call::AppendString | Call::AppendImage)
            && item_owner(&self.objects, value).is_some()
        {
            return Err(LcduiFault::Guest(ClassId::IllegalStateException));
        }
        if call != Call::Set {
            get_mut(&mut self.objects, receiver)
                .ok_or(ExecutionError::InvalidHeapState)?
                .items
                .try_reserve(1)
                .map_err(|_| ExecutionError::AllocationFailed)?;
        }
        let new_item = if call == Call::AppendString {
            self.allocate_classlib_item(form_items::STRING_ITEM_NAME, b"text", value)?
        } else if call == Call::AppendImage {
            self.allocate_classlib_item(form_items::IMAGE_ITEM_NAME, b"image", value)?
        } else {
            value
        };
        let form = get_mut(&mut self.objects, receiver).ok_or(ExecutionError::InvalidHeapState)?;
        let replaced = if call == Call::Set {
            let old = std::mem::replace(&mut form.items[index], new_item);
            form.pending_state_items.retain(|&id| id != old);
            Some(old)
        } else {
            form.items.insert(index, new_item);
            None
        };
        form.dirty = true;
        if let Some(id) = replaced {
            set_item_owner(&mut self.objects, id, None);
        }
        set_item_owner(&mut self.objects, new_item, Some(receiver));
        Ok(append.then_some(Value::Int(index as i32)))
    }
}

impl SchedulerMachine {
    pub(super) fn pump_pending_item_state(
        &mut self,
        ui: &mut ui::UiState,
    ) -> Result<bool, ExecutionError> {
        let mut next: Option<(ObjectId, ObjectId)> = None;
        for &form_id in &ui.form_objects {
            if let Some(form) = get(&self.engine.objects, form_id) {
                if let Some(&item_id) = form.pending_state_items.first() {
                    next = Some((form_id, item_id));
                    break;
                }
            }
        }
        let Some((form_id, item_id)) = next else {
            return Ok(false);
        };
        if let Some(form) = get_mut(&mut self.engine.objects, form_id) {
            form.pending_state_items.retain(|&id| id != item_id);
        }
        let Some(receiver) = get(&self.engine.objects, form_id).and_then(|f| f.listener) else {
            return Ok(false);
        };
        match self.spawn_callback_owned(
            receiver,
            super::form_binding::ITEM_STATE_CHANGED.0,
            crate::execution::vm::OwnedCallbackArgument::Item(item_id),
        ) {
            Ok(context) => {
                ui.active = Some(ui::UiActivation {
                    context,
                    displayable: form_id,
                    kind: ui::ITEM_STATE_EVENT,
                    graphics: None,
                    delivery: Some(ui::UiDelivery {
                        receiver,
                        argument: item_id,
                    }),
                });
                Ok(true)
            }
            Err(SchedulerActivationError::AllocationFailed) => {
                Err(ExecutionError::AllocationFailed)
            }
            Err(_) => Ok(false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classfile::{Code, Constant, Member};
    use crate::execution::vm::{prepare_bundle_program_with_classlibs, BundleMode, ClasslibBundle};

    #[test]
    fn item_preferred_size_validation_executes_cleanly() {
        let mut pool = vec![Constant::Unusable];
        fn add<'a>(pool: &mut Vec<Constant<'a>>, c: Constant<'a>) -> u16 {
            let idx = pool.len() as u16;
            pool.push(c);
            idx
        }
        fn add_class<'a>(pool: &mut Vec<Constant<'a>>, name: &'a [u8]) -> u16 {
            let ni = add(pool, Constant::Utf8(name));
            add(pool, Constant::Class { name_index: ni })
        }
        fn add_method<'a>(
            pool: &mut Vec<Constant<'a>>,
            class_index: u16,
            name: &'a [u8],
            desc: &'a [u8],
        ) -> u16 {
            let ni = add(pool, Constant::Utf8(name));
            let di = add(pool, Constant::Utf8(desc));
            let nat = add(
                pool,
                Constant::NameAndType {
                    name_index: ni,
                    descriptor_index: di,
                },
            );
            add(
                pool,
                Constant::Methodref {
                    class_index,
                    name_and_type_index: nat,
                },
            )
        }
        let this_class = add_class(&mut pool, b"FormExtrasProbe");
        let super_class = add_class(&mut pool, b"javax/microedition/midlet/MIDlet");
        let midlet_init = add_method(&mut pool, super_class, b"<init>", b"()V");
        let _form_class = add_class(&mut pool, b"javax/microedition/lcdui/Form");
        let _string_item_class = add_class(&mut pool, b"javax/microedition/lcdui/StringItem");
        let init_n = add(&mut pool, Constant::Utf8(b"<init>"));
        let init_d = add(&mut pool, Constant::Utf8(b"()V"));
        let start_n = add(&mut pool, Constant::Utf8(b"startApp"));
        let pause_n = add(&mut pool, Constant::Utf8(b"pauseApp"));
        let destroy_n = add(&mut pool, Constant::Utf8(b"destroyApp"));
        let destroy_d = add(&mut pool, Constant::Utf8(b"(Z)V"));
        let init_code = Box::leak(Box::new([0x2a, 0xb7, 0, 0, 0xb1]));
        init_code[2..4].copy_from_slice(&midlet_init.to_be_bytes());
        let class = ClassFile {
            minor_version: 0,
            major_version: 45,
            constant_pool: pool,
            access_flags: 0x0021,
            this_class,
            super_class,
            interfaces: Vec::new(),
            fields: Vec::new(),
            methods: vec![
                Member {
                    access_flags: 0x0001,
                    name_index: init_n,
                    descriptor_index: init_d,
                    attributes: Vec::new(),
                    code: Some(Code {
                        max_stack: 1,
                        max_locals: 1,
                        instructions: init_code,
                        exceptions: Vec::new(),
                        attributes: Vec::new(),
                    }),
                },
                Member {
                    access_flags: 0x0004,
                    name_index: start_n,
                    descriptor_index: init_d,
                    attributes: Vec::new(),
                    code: Some(Code {
                        max_stack: 0,
                        max_locals: 1,
                        instructions: &[0xb1],
                        exceptions: Vec::new(),
                        attributes: Vec::new(),
                    }),
                },
                Member {
                    access_flags: 0x0004,
                    name_index: pause_n,
                    descriptor_index: init_d,
                    attributes: Vec::new(),
                    code: Some(Code {
                        max_stack: 0,
                        max_locals: 1,
                        instructions: &[0xb1],
                        exceptions: Vec::new(),
                        attributes: Vec::new(),
                    }),
                },
                Member {
                    access_flags: 0x0004,
                    name_index: destroy_n,
                    descriptor_index: destroy_d,
                    attributes: Vec::new(),
                    code: Some(Code {
                        max_stack: 0,
                        max_locals: 2,
                        instructions: &[0xb1],
                        exceptions: Vec::new(),
                        attributes: Vec::new(),
                    }),
                },
            ],
            attributes: Vec::new(),
        };
        let midp_bundle = ClasslibBundle::StaticArchive(include_bytes!(
            "../../../../../classlib/kilox-classlib-midp.jar"
        ));
        let program = prepare_bundle_program_with_classlibs(
            &[class],
            &[(b"FormExtrasProbe", b"<init>", b"()V")],
            &[],
            BundleMode::MidletSession,
            &[ClasslibBundle::Cldc, midp_bundle],
        )
        .unwrap();
        let probe_id = program
            .class_environment
            .id_for_name(b"javax/microedition/lcdui/StringItem")
            .unwrap();
        let mut machine = IntMachine::new(program);
        let item_id = machine.allocate_object(probe_id).unwrap();

        assert!(matches!(
            machine.call_form(
                Call::ItemSetPreferredSize,
                &[Value::Object(item_id), Value::Int(-2), Value::Int(10)],
            ),
            Err(LcduiFault::Guest(ClassId::IllegalArgumentException))
        ));
        assert!(machine
            .call_form(
                Call::ItemSetPreferredSize,
                &[Value::Object(item_id), Value::Int(100), Value::Int(30)],
            )
            .is_ok());
        assert_eq!(
            machine
                .call_form(Call::ItemGetPreferredWidth, &[Value::Object(item_id)])
                .ok()
                .flatten(),
            Some(Value::Int(120))
        );
    }
}
