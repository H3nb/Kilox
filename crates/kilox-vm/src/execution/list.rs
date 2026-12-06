// SPDX-License-Identifier: GPL-3.0-only
//! MIDP List display state, platform select command, and guest operations.

use crate::surface::Surface;

use super::{choice::ChoiceGroupKind, form_binding::Call, ui::UiCall, *};

pub(super) const NAME: &[u8] = b"javax/microedition/lcdui/List";
pub(super) const SELECT: &[u8] = b"SELECT_COMMAND";
const COMMAND: &[u8] = b"Ljavax/microedition/lcdui/Command;";
const IMPLICIT: i32 = 3;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct State {
    pub fields: Vec<Value>,
    pub title: Option<ObjectId>,
    pub choices: choice::State,
    pub implicit: bool,
    pub commands: Vec<ObjectId>,
    pub listener: Option<ObjectId>,
    pub select: Option<ObjectId>,
    pub focus: usize,
    pub scroll: u32,
    pub dirty: bool,
}

impl State {
    pub(super) fn choices_changed(&mut self) {
        self.focus = if self.implicit {
            self.choices.selected_index().unwrap_or(0)
        } else {
            self.focus
                .min(self.choices.elements.len().saturating_sub(1))
        };
        self.dirty = true;
    }

    pub(super) fn move_focus(&mut self, forward: bool) {
        let old = self.focus;
        self.focus = if forward {
            self.focus
                .saturating_add(1)
                .min(self.choices.elements.len().saturating_sub(1))
        } else {
            self.focus.saturating_sub(1)
        };
        if self.focus != old {
            if self.implicit {
                self.choices.set_selection(self.focus, true);
            }
            self.dirty = true;
        }
    }

    pub(super) fn visible_select(&self) -> Option<ObjectId> {
        self.select.filter(|_| !self.choices.elements.is_empty())
    }
}

pub(super) fn get(objects: &[ObjectRecord], id: ObjectId) -> Option<&State> {
    match &heap_object(objects, id)?.body {
        ObjectBody::List(state) => Some(state),
        _ => None,
    }
}

pub(super) fn get_mut(objects: &mut [ObjectRecord], id: ObjectId) -> Option<&mut State> {
    match &mut heap_object_mut(objects, id)?.body {
        ObjectBody::List(state) => Some(state),
        _ => None,
    }
}

pub(super) fn uses(program: &IntProgram) -> bool {
    program.class_environment.class(ClassId::List).is_some()
}

pub(super) fn register_class(environment: &mut ClassEnvironment) {
    environment.by_name.insert(NAME.to_vec(), ClassId::List);
    environment.bootstrap.push(ClassInfo {
        id: ClassId::List,
        name: NAME.to_vec(),
        access_flags: 1,
        superclass: Some(ClassId::Screen),
        interfaces: vec![ClassId::Choice],
        is_interface: false,
        is_abstract: false,
        instance_field_count: 0,
        instance_layout: Vec::new(),
        declared_fields: Vec::new(),
        methods: Vec::new(),
    });
}

fn select_id(environment: &ClassEnvironment) -> ObjectId {
    if environment.class(ClassId::Alert).is_some() {
        ObjectId(alert_constants::DISMISS_COMMAND.0 + 1)
    } else {
        ObjectId(3)
    }
}

pub(super) fn register_constant(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
) -> Result<(), PrepareError> {
    if fields.len() >= environment.bundle_limits().fields {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    fields
        .try_reserve(1)
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    let value = Value::Object(select_id(environment));
    environment
        .class_mut(ClassId::List)
        .expect("List type")
        .declared_fields
        .push(fields.len());
    fields.push(FieldProgram {
        owner: ClassId::List,
        name: SELECT.to_vec(),
        descriptor: COMMAND.to_vec(),
        value_type: ValueType::Reference(ClassId::Command),
        constant_value: Some(FieldConstantValue::Primitive(value)),
        access_flags: 0x0019,
        is_static: true,
        slot: fields.iter().filter(|field| field.is_static).count(),
    });
    Ok(())
}

fn select_records(environment: &ClassEnvironment) -> impl Iterator<Item = ObjectRecord> {
    let id = select_id(environment);
    let alerts = environment.class(ClassId::Alert).is_some();
    let label = if alerts {
        alert_constants::EMPTY_LABEL
    } else {
        ObjectId(id.0 - 1)
    };
    let label_record = (!alerts).then(|| ObjectRecord {
        id: label,
        class: ClassId::String,
        construction_complete: true,
        throwable_trace: None,
        body: ObjectBody::String {
            value: JavaString::empty(),
            interned: true,
        },
    });
    label_record
        .into_iter()
        .chain([command::constant_record(id, label, 1)])
}

pub(super) fn install_constant(engine: &mut IntMachine) -> Result<(), PrepareError> {
    let environment = &engine.program.class_environment;
    engine
        .objects
        .try_reserve_exact(2)
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    for record in select_records(environment) {
        debug_assert_eq!(engine.next_object_id, record.id.0);
        engine.push_non_user_object(record);
    }
    Ok(())
}

impl IntMachine {
    pub(super) fn call_list(
        &mut self,
        call: Call,
        receiver: ObjectId,
        args: &[Value],
    ) -> Result<Option<Value>, LcduiFault> {
        use form::{int, nullable_object};
        match call {
            Call::ListInit | Call::ListInitElements => {
                let list_type = int(args[2]);
                let kind = match list_type {
                    1 | IMPLICIT => ChoiceGroupKind::Exclusive,
                    2 => ChoiceGroupKind::Multiple,
                    _ => return Err(LcduiFault::Guest(ClassId::IllegalArgumentException)),
                };
                let arrays = (call == Call::ListInitElements).then(|| (args[3], args[4]));
                let choices = self.prepare_choices(kind, arrays)?;
                let implicit = list_type == IMPLICIT;
                let select = implicit.then(|| select_id(&self.program.class_environment));
                let state = get_mut(&mut self.objects, receiver).expect("allocated List");
                state.title = nullable_object(args[1]);
                state.choices = choices;
                state.implicit = implicit;
                state.select = select;
                state.choices_changed();
            }
            Call::ListSetTitle => {
                let state = get_mut(&mut self.objects, receiver).expect("live List");
                state.title = nullable_object(args[1]);
                state.dirty = true;
            }
            Call::ListSetSelectCommand => {
                let state = get_mut(&mut self.objects, receiver).expect("live List");
                if state.implicit {
                    let command = nullable_object(args[1]);
                    if let Some(id) =
                        command.filter(|id| *id != select_id(&self.program.class_environment))
                    {
                        ui::register_command(
                            UiCall::AddCommand,
                            Some(id),
                            &mut state.commands,
                            &mut state.listener,
                        )?;
                    }
                    state.select = command;
                }
            }
            _ => unreachable!("List call"),
        }
        Ok(None)
    }
}

pub(super) fn paint(
    objects: &mut [ObjectRecord],
    id: ObjectId,
    screen: &mut Surface,
) -> Result<(), ExecutionError> {
    let state = get(objects, id).expect("live List");
    let title = form::string(objects, state.title);
    let rows = state
        .choices
        .elements
        .iter()
        .enumerate()
        .map(|(index, element)| form_render::ItemRow {
            label: None,
            text: form::string(objects, Some(element.text)),
            read_only: false,
            choice: Some(form_render::ChoiceRow {
                kind: state.choices.kind,
                selected: element.selected,
                image: element.display_image(objects).map(RasterImage::surface),
                wrap: state.choices.fit == 1,
                focused: state.focus == index,
            }),
            widget: None,
        });
    let scroll = form_render::reveal_row(screen, title, rows.clone(), state.focus, state.scroll);
    let scroll = form_render::render(screen, title, rows, scroll)?;
    let state = get_mut(objects, id).expect("live List");
    state.scroll = scroll;
    state.dirty = false;
    Ok(())
}
