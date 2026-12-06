// SPDX-License-Identifier: GPL-3.0-only
//! Guest-owned high-level screen and item state.

use super::{form_binding::Call, text_field_value as text_field, *};
use crate::surface::Surface;

const NAMES: &[&[u8]] = &[
    b"javax/microedition/lcdui/Screen",
    b"javax/microedition/lcdui/Form",
    b"javax/microedition/lcdui/Item",
    b"javax/microedition/lcdui/StringItem",
];

const TEXT_FIELD_NAMES: &[&[u8]] = &[
    b"javax/microedition/lcdui/TextField",
    b"javax/microedition/lcdui/ItemStateListener",
];
const CHOICE_NAMES: &[&[u8]] = &[
    b"javax/microedition/lcdui/Choice",
    b"javax/microedition/lcdui/ChoiceGroup",
];

const ALERT_NAMES: &[&[u8]] = &[
    b"javax/microedition/lcdui/Alert",
    b"javax/microedition/lcdui/AlertType",
];

pub(super) fn referenced_in_bundle(classes: &[ClassFile<'_>]) -> (bool, bool, bool, bool) {
    let text_fields = references(classes, TEXT_FIELD_NAMES);
    let choices = references(classes, CHOICE_NAMES);
    let alerts = references(classes, ALERT_NAMES);
    (
        text_fields || choices || alerts || references(classes, NAMES),
        text_fields,
        choices,
        alerts,
    )
}

pub(super) fn references(classes: &[ClassFile<'_>], names: &[&[u8]]) -> bool {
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

pub(super) fn uses(program: &IntProgram) -> bool {
    program.class_environment.class(ClassId::Form).is_some()
}

pub(super) fn uses_text(program: &IntProgram) -> bool {
    program
        .class_environment
        .class(ClassId::TextField)
        .is_some()
}

pub(super) fn uses_choice(program: &IntProgram) -> bool {
    program
        .class_environment
        .class(ClassId::ChoiceGroup)
        .is_some()
}

pub(super) fn uses_alerts(program: &IntProgram) -> bool {
    program.class_environment.class(ClassId::Alert).is_some()
}

pub(super) fn storage_class(environment: &ClassEnvironment, class: ClassId) -> Option<ClassId> {
    environment.class(ClassId::Form)?;
    [
        ClassId::Form,
        ClassId::StringItem,
        ClassId::TextField,
        ClassId::ChoiceGroup,
        ClassId::Alert,
        ClassId::List,
    ]
    .into_iter()
    .find(|&base| environment.is_class_assignable(class, base))
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct FormState {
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
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct ItemState {
    pub fields: Vec<Value>,
    pub label: Option<ObjectId>,
    pub text: Option<ObjectId>,
    pub owner: Option<ObjectId>,
    pub layout: i32,
    pub appearance_mode: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct TextFieldState {
    pub item: ItemState,
    pub max_size: usize,
    pub constraints: i32,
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

fn item(objects: &[ObjectRecord], id: ObjectId) -> Option<&ItemState> {
    match &heap_object(objects, id)?.body {
        ObjectBody::StringItem(state) => Some(state),
        ObjectBody::TextField(state) => Some(&state.item),
        ObjectBody::ChoiceGroup(state) => Some(&state.item),
        _ => None,
    }
}

fn item_mut(objects: &mut [ObjectRecord], id: ObjectId) -> &mut ItemState {
    match &mut heap_object_mut(objects, id).expect("live item").body {
        ObjectBody::StringItem(state) => state,
        ObjectBody::TextField(state) => &mut state.item,
        ObjectBody::ChoiceGroup(state) => &mut state.item,
        _ => unreachable!("verified Item"),
    }
}

fn is_item_object(environment: &ClassEnvironment, objects: &[ObjectRecord], id: ObjectId) -> bool {
    item(objects, id).is_some()
        || heap_object(objects, id).is_some_and(|obj| {
            environment.is_assignable(obj.class, ClassId::Item)
                && matches!(&obj.body, ObjectBody::Instance(fields) if fields.len() >= 2)
        })
}

pub(super) fn item_owner(objects: &[ObjectRecord], id: ObjectId) -> Option<ObjectId> {
    if let Some(state) = item(objects, id) {
        return state.owner;
    }
    match heap_object(objects, id)?.body {
        ObjectBody::Instance(ref fields) => match fields.first().copied() {
            Some(Value::Object(owner)) => Some(owner),
            _ => None,
        },
        _ => None,
    }
}

fn set_item_owner(objects: &mut [ObjectRecord], id: ObjectId, owner: Option<ObjectId>) {
    let record = heap_object_mut(objects, id).expect("live item");
    match &mut record.body {
        ObjectBody::StringItem(state) => state.owner = owner,
        ObjectBody::TextField(state) => state.item.owner = owner,
        ObjectBody::ChoiceGroup(state) => state.item.owner = owner,
        ObjectBody::Instance(fields) => {
            if let Some(slot) = fields.first_mut() {
                *slot = owner.map_or(Value::Null, Value::Object);
            }
        }
        _ => unreachable!("verified Item"),
    }
}

fn item_label(objects: &[ObjectRecord], id: ObjectId) -> Option<ObjectId> {
    if let Some(state) = item(objects, id) {
        return state.label;
    }
    match heap_object(objects, id)?.body {
        ObjectBody::Instance(ref fields) => match fields.get(1).copied() {
            Some(Value::Object(label)) => Some(label),
            _ => None,
        },
        _ => None,
    }
}

fn set_item_label(objects: &mut [ObjectRecord], id: ObjectId, label: Option<ObjectId>) {
    let record = heap_object_mut(objects, id).expect("live item");
    match &mut record.body {
        ObjectBody::StringItem(state) => state.label = label,
        ObjectBody::TextField(state) => state.item.label = label,
        ObjectBody::ChoiceGroup(state) => state.item.label = label,
        ObjectBody::Instance(fields) => {
            if let Some(slot) = fields.get_mut(1) {
                *slot = label.map_or(Value::Null, Value::Object);
            }
        }
        _ => unreachable!("verified Item"),
    }
}

const VALID_ITEM_LAYOUT_MASK: i32 = 0x7F33;

fn item_layout(objects: &[ObjectRecord], id: ObjectId) -> i32 {
    if let Some(state) = item(objects, id) {
        return state.layout;
    }
    match heap_object(objects, id).map(|obj| &obj.body) {
        Some(ObjectBody::Instance(fields)) => match fields.get(2).copied() {
            Some(Value::Int(layout)) => layout,
            _ => 0,
        },
        _ => 0,
    }
}

fn set_item_layout(objects: &mut [ObjectRecord], id: ObjectId, layout: i32) {
    let record = heap_object_mut(objects, id).expect("live item");
    match &mut record.body {
        ObjectBody::StringItem(state) => state.layout = layout,
        ObjectBody::TextField(state) => state.item.layout = layout,
        ObjectBody::ChoiceGroup(state) => state.item.layout = layout,
        ObjectBody::Instance(fields) => {
            if let Some(slot) = fields.get_mut(2) {
                *slot = Value::Int(layout);
            }
        }
        _ => unreachable!("verified Item"),
    }
}

pub(super) fn field(objects: &[ObjectRecord], id: ObjectId) -> Option<&TextFieldState> {
    match &heap_object(objects, id)?.body {
        ObjectBody::TextField(state) => Some(state),
        _ => None,
    }
}

fn field_mut(objects: &mut [ObjectRecord], id: ObjectId) -> &mut TextFieldState {
    match &mut heap_object_mut(objects, id).expect("live TextField").body {
        ObjectBody::TextField(state) => state,
        _ => unreachable!("verified TextField"),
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
            let item_state = item(objects, item_id);
            let constraints = field(objects, item_id).map_or(0, |field| field.constraints);
            let mut text = item_state.and_then(|s| {
                string(objects, s.text).map(|units| {
                    if constraints & text_field::PASSWORD != 0 {
                        &text_field::PASSWORD_MASK[..units.len()]
                    } else {
                        units
                    }
                })
            });
            let mut widget = None;
            let mut read_only = constraints & text_field::UNEDITABLE != 0;
            if item_state.is_none() {
                if let Some(gauge) = form_items::gauge_info(program, objects, item_id) {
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
            let choice_rows = choice::get(objects, item_id)
                .into_iter()
                .flat_map(move |group| {
                    group.elements.iter().filter_map(move |element| {
                        if group.kind == choice::ChoiceGroupKind::Popup && !element.selected {
                            return None;
                        }
                        Some(form_render::ItemRow {
                            label: None,
                            text: string(objects, Some(element.text)),
                            read_only: false,
                            choice: Some(form_render::ChoiceRow {
                                kind: group.kind,
                                focused: false,
                                selected: element.selected,
                                image: element.display_image(objects).map(RasterImage::surface),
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
        _ => unreachable!("verified reference"),
    }
}

pub(super) fn int(value: Value) -> i32 {
    match value {
        Value::Int(value) => value,
        _ => unreachable!("verified int"),
    }
}

const INVALID_TEXT: LcduiFault = LcduiFault::Guest(ClassId::IllegalArgumentException);

fn string_fault(error: StringFault) -> LcduiFault {
    match error {
        StringFault::Guest(class) => LcduiFault::Guest(class),
        StringFault::Host(error) => LcduiFault::Host(error),
    }
}

pub(super) fn allocation_need(
    call: Call,
    frame: &IntFrame,
    objects: &[ObjectRecord],
) -> gc::AllocationNeed {
    if call.owner() == ClassId::Alert {
        return alert::allocation_need(call, frame, objects);
    }
    let requested = match (call, frame.stack.as_slice()) {
        (Call::SetMaxSize, [.., Value::Object(id), Value::Int(size)]) => field(objects, *id)
            .and_then(|field| string(objects, field.item.text))
            .map(|units| (*size, units.len())),
        (Call::TextFieldInit, [.., Value::Object(text), Value::Int(size), Value::Int(_)]) => {
            string(objects, Some(*text)).map(|units| (*size, units.len()))
        }
        _ => None,
    };
    let mutation_bytes = match (call, frame.stack.as_slice()) {
        (Call::TextFieldDelete, [.., Value::Object(id), _, _]) => field(objects, *id)
            .and_then(|field| string(objects, field.item.text).map(|u| (u.len(), field.max_size)))
            .map(|(len, max)| len.min(max) * 2),
        (Call::TextFieldInsertString, [.., Value::Object(id), Value::Object(src), _]) => {
            field(objects, *id).and_then(|field| {
                let current = string(objects, field.item.text)?.len();
                let extra = string(objects, Some(*src))?.len();
                Some(current.saturating_add(extra).min(field.max_size) * 2)
            })
        }
        (Call::TextFieldInsertChars, [.., Value::Object(id), _, _, Value::Int(len), _]) => {
            field(objects, *id).and_then(|field| {
                let current = string(objects, field.item.text)?.len();
                let extra = usize::try_from(*len).ok()?;
                Some(current.saturating_add(extra).min(field.max_size) * 2)
            })
        }
        _ => None,
    };
    if let Some(bytes) = mutation_bytes {
        return gc::AllocationNeed::String(bytes);
    }
    requested
        .and_then(|(size, len)| text_field::capacity(size).filter(|&limit| len > limit))
        .map_or_else(
            || choice::allocation_need(call, frame, objects),
            |limit| gc::AllocationNeed::String(limit * 2),
        )
}

pub(super) fn index(value: Value, len: usize, insertion: bool) -> Result<usize, LcduiFault> {
    let Value::Int(value) = value else {
        unreachable!("verified Form index");
    };
    usize::try_from(value)
        .ok()
        .filter(|&index| index < len || insertion && index == len)
        .ok_or(LcduiFault::Guest(ClassId::IndexOutOfBoundsException))
}

impl IntMachine {
    pub(super) fn step_form(
        &mut self,
        current: usize,
        call: Call,
        pc: usize,
        owns_monitor: bool,
        services: Option<&dyn SessionServiceHandler>,
    ) -> Step {
        let len = self.program.methods[self.frames[current].method]
            .parameters
            .len()
            + 1;
        let base = self.frames[current].stack.len() - len;
        let mut arguments = [Value::Null; 5];
        arguments[..len].copy_from_slice(&self.frames[current].stack[base..]);
        match self.call_form(call, &arguments[..len], services) {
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

    fn call_form(
        &mut self,
        call: Call,
        args: &[Value],
        services: Option<&dyn SessionServiceHandler>,
    ) -> Result<Option<Value>, LcduiFault> {
        let receiver =
            nullable_object(args[0]).ok_or(LcduiFault::Guest(ClassId::NullPointerException))?;
        match call {
            Call::ListInit
            | Call::ListInitElements
            | Call::ListSetTitle
            | Call::ListSetSelectCommand => self.call_list(call, receiver, args),
            Call::FormInit | Call::FormInitItems => {
                let items = if let Some(array) = args.get(2).copied().and_then(nullable_object) {
                    self.form_initial_items(array)?
                } else {
                    Vec::new()
                };
                for &id in &items {
                    set_item_owner(&mut self.objects, id, Some(receiver));
                }
                let form = get_mut(&mut self.objects, receiver).expect("allocated Form");
                form.title = nullable_object(args[1]);
                form.dirty = !items.is_empty();
                form.items = items;
                Ok(None)
            }
            Call::StringItemInit => {
                let item = item_mut(&mut self.objects, receiver);
                item.label = nullable_object(args[1]);
                item.text = nullable_object(args[2]);
                item.appearance_mode = 0;
                Ok(None)
            }
            Call::StringItemInitAppearance => {
                let appearance = int(args[3]);
                if !(0..=2).contains(&appearance) {
                    return Err(LcduiFault::Guest(ClassId::IllegalArgumentException));
                }
                let item = item_mut(&mut self.objects, receiver);
                item.label = nullable_object(args[1]);
                item.text = nullable_object(args[2]);
                item.appearance_mode = appearance;
                Ok(None)
            }
            Call::StringItemGetAppearanceMode => {
                let item = item(&self.objects, receiver).expect("live StringItem");
                Ok(Some(Value::Int(item.appearance_mode)))
            }
            Call::SetItemStateListener => {
                get_mut(&mut self.objects, receiver)
                    .expect("live Form")
                    .listener = nullable_object(args[1]);
                Ok(None)
            }
            Call::TextFieldInit
            | Call::GetString
            | Call::SetString
            | Call::GetMaxSize
            | Call::SetMaxSize
            | Call::TextSize
            | Call::GetCaretPosition
            | Call::GetChars
            | Call::SetChars
            | Call::GetConstraints
            | Call::SetConstraints
            | Call::TextFieldDelete
            | Call::TextFieldInsertString
            | Call::TextFieldInsertChars => self.call_text_field(call, receiver, args),
            Call::GetLabel => Ok(Some(
                item_label(&self.objects, receiver).map_or(Value::Null, Value::Object),
            )),
            Call::GetText => {
                let item = item(&self.objects, receiver).expect("live item");
                Ok(Some(item.text.map_or(Value::Null, Value::Object)))
            }
            Call::SetLabel => {
                let value = nullable_object(args[1]);
                set_item_label(&mut self.objects, receiver, value);
                if let Some(owner) = item_owner(&self.objects, receiver) {
                    get_mut(&mut self.objects, owner).expect("live owner").dirty = true;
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
                    get_mut(&mut self.objects, owner).expect("live owner").dirty = true;
                }
                Ok(None)
            }
            Call::ItemSetPreferredSize => {
                if int(args[1]) < -1 || int(args[2]) < -1 {
                    return Err(LcduiFault::Guest(ClassId::IllegalArgumentException));
                }
                if let Some(owner) = item_owner(&self.objects, receiver) {
                    get_mut(&mut self.objects, owner).expect("live owner").dirty = true;
                }
                Ok(None)
            }
            Call::ItemGetPreferredWidth => Ok(Some(Value::Int(120))),
            Call::ItemGetPreferredHeight => Ok(Some(Value::Int(20))),
            Call::ItemGetMinimumWidth => Ok(Some(Value::Int(64))),
            Call::ItemGetMinimumHeight => Ok(Some(Value::Int(16))),
            Call::SetText => {
                let item = item_mut(&mut self.objects, receiver);
                let value = nullable_object(args[1]);
                item.text = value;
                if let Some(owner) = item.owner {
                    get_mut(&mut self.objects, owner).expect("live owner").dirty = true;
                }
                Ok(None)
            }
            Call::StringItemSetFont => {
                if let Some(owner) = item_owner(&self.objects, receiver) {
                    get_mut(&mut self.objects, owner).expect("live owner").dirty = true;
                }
                Ok(None)
            }
            Call::StringItemGetFont => Ok(Some(Value::Null)),
            Call::ItemAddCommand => {
                if nullable_object(args[1]).is_none() {
                    return Err(LcduiFault::Guest(ClassId::NullPointerException));
                }
                Ok(None)
            }
            Call::ItemRemoveCommand
            | Call::ItemSetDefaultCommand
            | Call::SetItemCommandListener => Ok(None),
            Call::AlertInit
            | Call::AlertInitContents
            | Call::AlertGetDefaultTimeout
            | Call::AlertGetTimeout
            | Call::AlertSetTimeout
            | Call::AlertGetString
            | Call::AlertSetString
            | Call::AlertGetImage
            | Call::AlertSetImage
            | Call::AlertGetType
            | Call::AlertSetType
            | Call::AlertTypePlaySound => {
                let value = self.call_alert(call, receiver, args, services)?;
                if call == Call::AlertSetTimeout {
                    if let Some(ui) = &mut self.ui {
                        ui.reset_alert_timer(receiver);
                    }
                }
                Ok(value)
            }
            Call::ChoiceGroupInit
            | Call::ChoiceGroupInitElements
            | Call::ChoiceAppend
            | Call::ChoiceInsert
            | Call::ChoiceSet
            | Call::ChoiceDelete
            | Call::ChoiceDeleteAll
            | Call::ChoiceSize
            | Call::ChoiceGetString
            | Call::ChoiceGetImage
            | Call::ChoiceIsSelected
            | Call::ChoiceGetSelectedIndex
            | Call::ChoiceSetSelectedIndex
            | Call::ChoiceGetSelectedFlags
            | Call::ChoiceSetSelectedFlags
            | Call::ChoiceGetFitPolicy
            | Call::ChoiceSetFitPolicy
            | Call::ChoiceSetFont
            | Call::ChoiceGetFont => self.call_choice(call, receiver, args),
            Call::Size => {
                let count = get(&self.objects, receiver).expect("live Form").items.len();
                Ok(Some(Value::Int(count as i32)))
            }
            Call::Get | Call::Delete => {
                let form = get_mut(&mut self.objects, receiver).expect("live Form");
                let index = index(args[1], form.items.len(), false)?;
                if call == Call::Get {
                    return Ok(Some(Value::Object(form.items[index])));
                }
                let deleted = form.items.remove(index);
                form.dirty = true;
                set_item_owner(&mut self.objects, deleted, None);
                Ok(None)
            }
            Call::DeleteAll => {
                let form = get_mut(&mut self.objects, receiver).expect("live Form");
                if !form.items.is_empty() {
                    let removed = std::mem::take(&mut form.items);
                    form.dirty = true;
                    for id in removed {
                        set_item_owner(&mut self.objects, id, None);
                    }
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

    fn call_text_field(
        &mut self,
        call: Call,
        receiver: ObjectId,
        args: &[Value],
    ) -> Result<Option<Value>, LcduiFault> {
        let state = field(&self.objects, receiver).expect("live TextField");
        let current = state.item.text;
        let units = string(&self.objects, current).unwrap_or_default();
        let constraints = state.constraints;
        let max_size = state.max_size;
        match call {
            Call::TextFieldInit => {
                let text = nullable_object(args[2]);
                let requested = int(args[3]);
                let max_size = text_field::capacity(requested).ok_or(INVALID_TEXT)?;
                let constraints = int(args[4]);
                self.validate_text_field(text, requested as usize, constraints)?;
                let units = string(&self.objects, text).unwrap_or_default();
                let text = if units.len() > max_size {
                    let prefix = &units[..max_size];
                    if text_field::valid_text(constraints, prefix) {
                        let value = JavaString::from_units(prefix)
                            .map_err(|error| string_fault(error.into()))?;
                        self.allocate_string(value, false).map_err(string_fault)?
                    } else {
                        self.nonnull_text(None)?
                    }
                } else {
                    self.nonnull_text(text)?
                };
                let field = field_mut(&mut self.objects, receiver);
                field.item.label = nullable_object(args[1]);
                field.item.text = Some(text);
                field.max_size = max_size;
                field.constraints = constraints;
                Ok(None)
            }
            Call::GetString => Ok(Some(Value::Object(
                current.ok_or(ExecutionError::InvalidHeapState)?,
            ))),
            Call::TextSize => Ok(Some(Value::Int(units.len() as i32))),
            Call::GetCaretPosition => Ok(Some(Value::Int(units.len() as i32))),
            Call::GetChars => {
                if args[1] == Value::Null {
                    return Err(LcduiFault::Guest(ClassId::NullPointerException));
                }
                let Value::Object(array_id) = args[1] else {
                    return Err(ExecutionError::UnsupportedClassOperation.into());
                };
                let copied = units.to_vec();
                let Some(ObjectBody::CharArray(chars)) =
                    heap_object_mut(&mut self.objects, array_id).map(|o| &mut o.body)
                else {
                    return Err(ExecutionError::UnsupportedClassOperation.into());
                };
                if chars.len() < copied.len() {
                    return Err(LcduiFault::Guest(ClassId::ArrayIndexOutOfBoundsException));
                }
                chars[..copied.len()].copy_from_slice(&copied);
                Ok(Some(Value::Int(copied.len() as i32)))
            }
            Call::SetChars => {
                if args[1] == Value::Null {
                    let id = self.nonnull_text(None)?;
                    self.update_text_field(receiver, id);
                    return Ok(None);
                }
                let Value::Object(array_id) = args[1] else {
                    return Err(ExecutionError::UnsupportedClassOperation.into());
                };
                let offset = int(args[2]);
                let length = int(args[3]);
                let slice: Vec<u16> = {
                    let Some(ObjectBody::CharArray(chars)) =
                        heap_object(&self.objects, array_id).map(|o| &o.body)
                    else {
                        return Err(ExecutionError::UnsupportedClassOperation.into());
                    };
                    if offset < 0
                        || length < 0
                        || (offset as usize)
                            .checked_add(length as usize)
                            .is_none_or(|end| end > chars.len())
                    {
                        return Err(LcduiFault::Guest(ClassId::ArrayIndexOutOfBoundsException));
                    }
                    chars[offset as usize..offset as usize + length as usize].to_vec()
                };
                self.commit_text_field_units(receiver, constraints, max_size, &slice)?;
                Ok(None)
            }
            Call::TextFieldDelete => {
                let offset = int(args[1]);
                let length = int(args[2]);
                let valid_end = usize::try_from(offset)
                    .ok()
                    .zip(usize::try_from(length).ok())
                    .and_then(|(start, count)| start.checked_add(count).map(|end| (start, end)))
                    .filter(|&(_, end)| end <= units.len());
                let Some((start, end)) = valid_end else {
                    return Err(LcduiFault::Guest(ClassId::StringIndexOutOfBoundsException));
                };
                let mut updated = Vec::with_capacity(units.len() - (end - start));
                updated.extend_from_slice(&units[..start]);
                updated.extend_from_slice(&units[end..]);
                self.commit_text_field_units(receiver, constraints, max_size, &updated)?;
                Ok(None)
            }
            Call::TextFieldInsertString => {
                let src = nullable_object(args[1])
                    .ok_or(LcduiFault::Guest(ClassId::NullPointerException))?;
                let insert_units = string(&self.objects, Some(src))
                    .unwrap_or_default()
                    .to_vec();
                self.insert_text_field_units(
                    receiver,
                    current,
                    constraints,
                    max_size,
                    &insert_units,
                    int(args[2]),
                )
            }
            Call::TextFieldInsertChars => {
                let array_id = nullable_object(args[1])
                    .ok_or(LcduiFault::Guest(ClassId::NullPointerException))?;
                let offset = int(args[2]);
                let length = int(args[3]);
                let insert_units: Vec<u16> = {
                    let Some(ObjectBody::CharArray(chars)) =
                        heap_object(&self.objects, array_id).map(|o| &o.body)
                    else {
                        return Err(ExecutionError::UnsupportedClassOperation.into());
                    };
                    let valid = usize::try_from(offset)
                        .ok()
                        .zip(usize::try_from(length).ok())
                        .and_then(|(start, count)| start.checked_add(count).map(|end| (start, end)))
                        .filter(|&(_, end)| end <= chars.len());
                    let Some((start, end)) = valid else {
                        return Err(LcduiFault::Guest(ClassId::ArrayIndexOutOfBoundsException));
                    };
                    chars[start..end].to_vec()
                };
                self.insert_text_field_units(
                    receiver,
                    current,
                    constraints,
                    max_size,
                    &insert_units,
                    int(args[4]),
                )
            }
            Call::GetConstraints => Ok(Some(Value::Int(constraints))),
            Call::GetMaxSize => Ok(Some(Value::Int(max_size as i32))),
            Call::SetString => {
                let text = nullable_object(args[1]);
                self.validate_text_field(text, max_size, constraints)?;
                let id = self.nonnull_text(text)?;
                self.update_text_field(receiver, id);
                Ok(None)
            }
            Call::SetMaxSize => {
                let max_size = text_field::capacity(int(args[1])).ok_or(INVALID_TEXT)?;
                if units.len() > max_size {
                    let prefix = &units[..max_size];
                    if !text_field::valid_text(constraints, prefix) {
                        return Err(INVALID_TEXT);
                    }
                    let value = JavaString::from_units(prefix)
                        .map_err(|error| string_fault(error.into()))?;
                    let id = self.allocate_string(value, false).map_err(string_fault)?;
                    self.update_text_field(receiver, id);
                }
                field_mut(&mut self.objects, receiver).max_size = max_size;
                Ok(Some(Value::Int(max_size as i32)))
            }
            Call::SetConstraints => {
                let constraints = int(args[1]);
                if !text_field::valid_constraints(constraints) {
                    return Err(INVALID_TEXT);
                }
                if !text_field::valid_text(constraints, units) {
                    let id = self.nonnull_text(None)?;
                    self.update_text_field(receiver, id);
                }
                let field = field_mut(&mut self.objects, receiver);
                field.constraints = constraints;
                if let Some(owner) = field.item.owner {
                    get_mut(&mut self.objects, owner).expect("live owner").dirty = true;
                }
                Ok(None)
            }
            _ => unreachable!("TextField call"),
        }
    }

    fn insert_text_field_units(
        &mut self,
        receiver: ObjectId,
        current: Option<ObjectId>,
        constraints: i32,
        max_size: usize,
        insert_units: &[u16],
        position: i32,
    ) -> Result<Option<Value>, LcduiFault> {
        let existing = string(&self.objects, current).unwrap_or_default();
        let pos = if position <= 0 {
            0
        } else {
            (position as usize).min(existing.len())
        };
        let mut updated = Vec::with_capacity(existing.len() + insert_units.len());
        updated.extend_from_slice(&existing[..pos]);
        updated.extend_from_slice(insert_units);
        updated.extend_from_slice(&existing[pos..]);
        self.commit_text_field_units(receiver, constraints, max_size, &updated)?;
        Ok(None)
    }

    fn commit_text_field_units(
        &mut self,
        receiver: ObjectId,
        constraints: i32,
        max_size: usize,
        units: &[u16],
    ) -> Result<(), LcduiFault> {
        if units.len() > max_size || !text_field::valid_text(constraints, units) {
            return Err(INVALID_TEXT);
        }
        let value = JavaString::from_units(units).map_err(|error| string_fault(error.into()))?;
        let id = self.allocate_string(value, false).map_err(string_fault)?;
        self.update_text_field(receiver, id);
        Ok(())
    }

    fn validate_text_field(
        &self,
        text: Option<ObjectId>,
        max_size: usize,
        constraints: i32,
    ) -> Result<(), LcduiFault> {
        let units = string(&self.objects, text).unwrap_or_default();
        if !text_field::valid_constraints(constraints)
            || units.len() > max_size
            || !text_field::valid_text(constraints, units)
        {
            return Err(INVALID_TEXT);
        }
        Ok(())
    }

    fn nonnull_text(&mut self, text: Option<ObjectId>) -> Result<ObjectId, LcduiFault> {
        if let Some(id) = text.or_else(|| self.canonical_string(&[])) {
            return Ok(id);
        }
        self.allocate_string(JavaString::empty(), true)
            .map_err(string_fault)
    }

    pub(super) fn update_text_field(&mut self, id: ObjectId, text: ObjectId) {
        let field = field_mut(&mut self.objects, id);
        field.item.text = Some(text);
        if let Some(owner) = field.item.owner {
            get_mut(&mut self.objects, owner).expect("live owner").dirty = true;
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

    fn put_form_item(
        &mut self,
        call: Call,
        receiver: ObjectId,
        args: &[Value],
    ) -> Result<Option<Value>, LcduiFault> {
        let len = get(&self.objects, receiver).expect("live Form").items.len();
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
                .expect("live Form")
                .items
                .try_reserve(1)
                .map_err(|_| ExecutionError::AllocationFailed)?;
        }
        let new_item = if call == Call::AppendString {
            let id = self.allocate_object(ClassId::StringItem)?;
            let record = heap_object_mut(&mut self.objects, id).expect("new item");
            record.construction_complete = true;
            item_mut(&mut self.objects, id).text = Some(value);
            id
        } else if call == Call::AppendImage {
            if let Some(image_item_class) = self
                .program
                .class_environment
                .id_for_name(b"javax/microedition/lcdui/ImageItem")
            {
                let image_slot = self
                    .program
                    .class_environment
                    .class(image_item_class)
                    .and_then(|info| {
                        info.instance_layout.iter().find_map(|&field_id| {
                            let f = &self.program.fields[field_id];
                            (f.name == b"image").then_some(f.slot)
                        })
                    });
                let id = self.allocate_object(image_item_class)?;
                let record = heap_object_mut(&mut self.objects, id).expect("new ImageItem");
                if let (Some(slot), ObjectBody::Instance(fields)) = (image_slot, &mut record.body) {
                    if let Some(cell) = fields.get_mut(slot) {
                        *cell = Value::Object(value);
                    }
                }
                record.construction_complete = true;
                id
            } else {
                let id = self.allocate_object(ClassId::StringItem)?;
                let record = heap_object_mut(&mut self.objects, id).expect("new item");
                record.construction_complete = true;
                id
            }
        } else {
            value
        };
        let form = get_mut(&mut self.objects, receiver).expect("live Form");
        let replaced = if call == Call::Set {
            Some(std::mem::replace(&mut form.items[index], new_item))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_field_insert_delete_item_sizes_and_list_font_execute_cleanly() {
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
            n: &'a [u8],
            d: &'a [u8],
        ) -> u16 {
            let ni = add(pool, Constant::Utf8(n));
            let di = add(pool, Constant::Utf8(d));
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
        let tf_class = add_class(&mut pool, b"javax/microedition/lcdui/TextField");
        let list_class = add_class(&mut pool, b"javax/microedition/lcdui/List");
        let _font_class = add_class(&mut pool, b"javax/microedition/lcdui/Font");
        let _ = add_method(
            &mut pool,
            tf_class,
            b"<init>",
            b"(Ljava/lang/String;Ljava/lang/String;II)V",
        );
        let _ = add_method(&mut pool, list_class, b"<init>", b"(Ljava/lang/String;I)V");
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
        let program = prepare_bundle_program(
            &[class],
            &[(b"FormExtrasProbe", b"<init>", b"()V")],
            &[],
            BundleMode::MidletSession,
        )
        .unwrap();
        let mut machine = IntMachine::new(program);

        let tf_id = machine.allocate_object(ClassId::TextField).unwrap();
        let init_str = machine
            .allocate_string(JavaString::from_units(&units("abc")).unwrap(), false)
            .unwrap();
        assert!(machine
            .call_form(
                Call::TextFieldInit,
                &[
                    Value::Object(tf_id),
                    Value::Null,
                    Value::Object(init_str),
                    Value::Int(8),
                    Value::Int(0),
                ],
                None,
            )
            .is_ok());
        let ins_str = machine
            .allocate_string(JavaString::from_units(&units("XY")).unwrap(), false)
            .unwrap();
        assert!(machine
            .call_form(
                Call::TextFieldInsertString,
                &[Value::Object(tf_id), Value::Object(ins_str), Value::Int(1)],
                None,
            )
            .is_ok());
        let chars_id = machine.allocate_array(ClassId::CharArray, 2).unwrap();
        if let ObjectBody::CharArray(chars) = &mut heap_object_mut(&mut machine.objects, chars_id)
            .unwrap()
            .body
        {
            chars.copy_from_slice(&units("!#"));
        }
        assert!(machine
            .call_form(
                Call::TextFieldInsertChars,
                &[
                    Value::Object(tf_id),
                    Value::Object(chars_id),
                    Value::Int(1),
                    Value::Int(1),
                    Value::Int(99),
                ],
                None,
            )
            .is_ok());
        assert!(machine
            .call_form(
                Call::TextFieldDelete,
                &[Value::Object(tf_id), Value::Int(1), Value::Int(2)],
                None,
            )
            .is_ok());
        assert_eq!(
            string(
                &machine.objects,
                field(&machine.objects, tf_id).unwrap().item.text
            ),
            Some(units("abc#").as_slice())
        );

        assert!(matches!(
            machine.call_form(
                Call::ItemSetPreferredSize,
                &[Value::Object(tf_id), Value::Int(-2), Value::Int(10)],
                None,
            ),
            Err(LcduiFault::Guest(ClassId::IllegalArgumentException))
        ));
        assert!(machine
            .call_form(
                Call::ItemSetPreferredSize,
                &[Value::Object(tf_id), Value::Int(100), Value::Int(30)],
                None,
            )
            .is_ok());
        assert_eq!(
            machine
                .call_form(Call::ItemGetPreferredWidth, &[Value::Object(tf_id)], None)
                .ok()
                .flatten(),
            Some(Value::Int(120))
        );

        let list_id = machine.allocate_object(ClassId::List).unwrap();
        assert!(machine
            .call_form(
                Call::ListInit,
                &[Value::Object(list_id), Value::Null, Value::Int(3)],
                None,
            )
            .is_ok());
        let elem = machine
            .allocate_string(JavaString::from_units(&units("row0")).unwrap(), false)
            .unwrap();
        assert!(machine
            .call_form(
                Call::ChoiceAppend,
                &[Value::Object(list_id), Value::Object(elem), Value::Null],
                None,
            )
            .is_ok());
        assert_eq!(
            machine
                .call_form(
                    Call::ChoiceSetFont,
                    &[Value::Object(list_id), Value::Int(0), Value::Null],
                    None,
                )
                .ok()
                .flatten(),
            None
        );
        assert_eq!(
            machine
                .call_form(
                    Call::ChoiceGetFont,
                    &[Value::Object(list_id), Value::Int(0)],
                    None,
                )
                .ok()
                .flatten(),
            Some(Value::Null)
        );
        assert!(matches!(
            machine.call_form(
                Call::ChoiceGetFont,
                &[Value::Object(list_id), Value::Int(1)],
                None,
            ),
            Err(LcduiFault::Guest(ClassId::IndexOutOfBoundsException))
        ));
    }

    fn units(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }
}
