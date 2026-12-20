// SPDX-License-Identifier: MPL-2.0

use super::super::{
    alert,
    choice::{self, ChoiceGroupKind},
    command, form, form_binding, form_items, list, text_field_value,
};
use super::displayable;
use super::state::{AlertTimer, UiActivation, UiDelivery};
use super::{COMMAND_EVENT, ITEM_STATE_EVENT};
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::{
    gc, HostObjectHandle, ObjectId, OwnedCallbackArgument, SchedulerActivationError,
    SchedulerMachine,
};
use kilox_vm::class_library::string::JavaString;

use super::inspection_types::*;

pub(crate) struct CommandTarget<'a> {
    id: ObjectId,
    commands: &'a [ObjectId],
    listener: Option<ObjectId>,
    implicit_dismiss: Option<ObjectId>,
}

pub(crate) trait VisibleDisplayExt {
    fn visible_displayable_for_input(&self) -> Option<ObjectId>;
    fn visible_command_target(&self) -> Option<CommandTarget<'_>>;
    fn apply_list_selection(
        &mut self,
        listener: Option<ObjectId>,
        id: ObjectId,
        index: usize,
    ) -> Result<Option<UiActivation>, SchedulerActivationError>;
    fn visible_item_form(
        &self,
        owner: Option<ObjectId>,
    ) -> Result<ObjectId, SchedulerActivationError>;
    fn start_item_state_change(
        &mut self,
        displayable: ObjectId,
        item: ObjectId,
    ) -> Result<(), SchedulerActivationError>;
    fn prepare_command_delivery(
        &mut self,
        receiver: ObjectId,
        command: ObjectId,
        displayable: ObjectId,
    ) -> Result<UiActivation, SchedulerActivationError>;
}

impl VisibleDisplayExt for SchedulerMachine {
    fn visible_displayable_for_input(&self) -> Option<ObjectId> {
        let ui = self.engine.profile.ui()?;
        if !ui.foreground
            || !ui.desired_foreground
            || !self.foreground_override().unwrap_or(ui.started)
            || ui.pending.is_some()
        {
            return None;
        }
        ui.current
    }
    fn visible_command_target(&self) -> Option<CommandTarget<'_>> {
        let id = self.visible_displayable_for_input()?;
        if let Some(form) = form::get(&self.engine.objects, self.engine.profile.arena(), id) {
            return Some(CommandTarget {
                id,
                commands: &form.commands,
                listener: form.command_listener,
                implicit_dismiss: None,
            });
        }
        if displayable::is_screen_object(
            &self.engine.program.class_environment,
            &self.engine.objects,
            id,
        ) {
            let ui = self.engine.profile.ui()?;
            let (commands, listener) = ui
                .screen_state(id)
                .map_or((&[][..], None), |s| (s.commands.as_slice(), s.listener));
            let implicit_dismiss = (alert::is_alert(
                &self.engine.program.class_environment,
                &self.engine.objects,
                id,
            ) && commands.is_empty())
            .then(|| alert::dismiss_command_id(&self.engine.program, &self.engine.static_fields))
            .flatten();
            return Some(CommandTarget {
                id,
                commands,
                listener,
                implicit_dismiss,
            });
        }
        let ui = self.engine.profile.ui()?;
        let canvas = ui.canvas(id).filter(|canvas| canvas.shown)?;
        Some(CommandTarget {
            id,
            commands: &canvas.commands,
            listener: canvas.listener,
            implicit_dismiss: None,
        })
    }
    fn apply_list_selection(
        &mut self,
        listener: Option<ObjectId>,
        id: ObjectId,
        index: usize,
    ) -> Result<Option<UiActivation>, SchedulerActivationError> {
        use SchedulerActivationError as Error;
        let (selected, implicit, len, command) = {
            let state = list::view(
                &self.engine.program,
                &self.engine.objects,
                self.engine.profile.arena(),
                id,
            )
            .ok_or(Error::InvalidReceiver)?;
            let current = state
                .choices
                .is_selected(index)
                .ok_or(Error::InvalidArgument)?;
            let selected = state.choices.kind != ChoiceGroupKind::Multiple || !current;
            (
                selected,
                state.implicit,
                state.choices.len(),
                state.visible_select(),
            )
        };
        let callback = match command.zip(listener) {
            Some((command, listener)) => {
                Some(self.prepare_command_delivery(listener, command, id)?)
            }
            None => None,
        };
        choice::set_selection(
            &self.engine.program,
            &mut self.engine.objects,
            id,
            index,
            selected,
        );
        let next_focus = if implicit {
            choice::view(&self.engine.program, &self.engine.objects, id)
                .and_then(|c| c.selected_index())
                .unwrap_or(0)
        } else {
            index.min(len.saturating_sub(1))
        };
        list::set_focus(
            &self.engine.program,
            &mut self.engine.objects,
            id,
            next_focus,
        );
        Ok(callback)
    }
    fn visible_item_form(
        &self,
        owner: Option<ObjectId>,
    ) -> Result<ObjectId, SchedulerActivationError> {
        use SchedulerActivationError as Error;
        let displayable = self
            .visible_displayable_for_input()
            .filter(|&displayable| owner == Some(displayable))
            .ok_or(Error::InvalidContext)?;
        if self
            .engine
            .profile
            .ui()
            .ok_or(SchedulerActivationError::InvalidContext)?
            .active
            .is_some()
        {
            return Err(Error::ContextStillActive);
        }
        Ok(displayable)
    }
    fn start_item_state_change(
        &mut self,
        displayable: ObjectId,
        item: ObjectId,
    ) -> Result<(), SchedulerActivationError> {
        let Some(receiver) = form::get(
            &self.engine.objects,
            self.engine.profile.arena(),
            displayable,
        )
        .ok_or(SchedulerActivationError::InvalidContext)?
        .listener
        else {
            return Ok(());
        };
        let context = self.spawn_callback_owned(
            receiver,
            form_binding::ITEM_STATE_CHANGED.0,
            OwnedCallbackArgument::Reference(form_binding::ITEM_STATE_CHANGED.1, item),
        )?;
        self.engine
            .profile
            .ui_mut()
            .ok_or(SchedulerActivationError::InvalidContext)?
            .active = Some(UiActivation {
            context,
            displayable,
            kind: ITEM_STATE_EVENT,
            graphics: None,
            delivery: Some(UiDelivery {
                receiver,
                argument: item,
            }),
        });
        Ok(())
    }
    fn prepare_command_delivery(
        &mut self,
        receiver: ObjectId,
        command: ObjectId,
        displayable: ObjectId,
    ) -> Result<UiActivation, SchedulerActivationError> {
        let context = self.spawn_callback_owned(
            receiver,
            command::ACTION.0,
            OwnedCallbackArgument::ReferencePair(command::ACTION.1, command, displayable),
        )?;
        Ok(UiActivation {
            context,
            displayable,
            kind: COMMAND_EVENT,
            graphics: None,
            delivery: Some(UiDelivery {
                receiver,
                argument: command,
            }),
        })
    }
}

pub trait DisplayInspectionExt {
    /// Selection epoch, foreground kind and borrowed title.
    fn display_summary(&self) -> (u64, crate::session::DisplayableKind, Option<&[u16]>);
    fn visible_list(&self) -> Option<DisplayList<'_>>;
    fn select_list_element(
        &mut self,
        list: HostObjectHandle,
        index: usize,
    ) -> Result<(), SchedulerActivationError>;
    fn visible_text_box(&self) -> Option<DisplayTextField<'_>>;
    fn edit_text_box(
        &mut self,
        text_box: HostObjectHandle,
        text: &[u16],
    ) -> Result<bool, SchedulerActivationError>;
    fn visible_text_fields(&self) -> impl Iterator<Item = DisplayTextField<'_>>;
    fn visible_choice_groups(&self) -> impl Iterator<Item = DisplayChoiceGroup<'_>>;
    fn select_choice(
        &mut self,
        group: HostObjectHandle,
        index: usize,
        selected: bool,
    ) -> Result<bool, SchedulerActivationError>;
    fn edit_text_field(
        &mut self,
        field: HostObjectHandle,
        text: &[u16],
    ) -> Result<bool, SchedulerActivationError>;
    fn visible_commands(&self) -> impl Iterator<Item = DisplayCommand<'_>>;
    fn activate_command(
        &mut self,
        displayable: HostObjectHandle,
        command: HostObjectHandle,
    ) -> Result<(), SchedulerActivationError>;
}

impl DisplayInspectionExt for SchedulerMachine {
    fn display_summary(&self) -> (u64, crate::session::DisplayableKind, Option<&[u16]>) {
        use crate::session::DisplayableKind as Kind;
        let epoch = self.engine.profile.ui().map_or(0, |ui| ui.raster.selection);
        let Some(id) = self.visible_displayable_for_input() else {
            return (epoch, Kind::None, None);
        };
        let objects = &self.engine.objects;
        let program = &self.engine.program;
        let arena = self.engine.profile.arena();
        let kind = if self.current_canvas().is_some() {
            Kind::Canvas
        } else if form::get(objects, arena, id).is_some() {
            Kind::Form
        } else if alert::is_alert(&program.class_environment, objects, id) {
            Kind::Alert
        } else if let Some(list) = self.visible_list() {
            return (epoch, Kind::List, list.title);
        } else if let Some(field) = self.visible_text_box() {
            return (epoch, Kind::TextBox, field.label);
        } else {
            Kind::Other
        };
        (
            epoch,
            kind,
            form::string(objects, displayable::get_title(program, objects, arena, id)),
        )
    }
    fn visible_list(&self) -> Option<DisplayList<'_>> {
        let id = self.visible_displayable_for_input()?;
        let objects = &self.engine.objects;
        let state = list::view(
            &self.engine.program,
            objects,
            self.engine.profile.arena(),
            id,
        )?;
        let kind = if state.implicit {
            DisplayListKind::Implicit
        } else if state.choices.kind == ChoiceGroupKind::Multiple {
            DisplayListKind::Multiple
        } else {
            DisplayListKind::Exclusive
        };
        Some(DisplayList {
            handle: self.engine.host_handle(id),
            title: state.title,
            kind,
            focus: (!state.choices.is_empty()).then_some(state.focus),
            select_command: state.visible_select().map(|id| self.engine.host_handle(id)),
            choices: state.choices,
            objects,
            arena: self.engine.profile.arena(),
        })
    }
    fn select_list_element(
        &mut self,
        list: HostObjectHandle,
        index: usize,
    ) -> Result<(), SchedulerActivationError> {
        use SchedulerActivationError as Error;
        if self.failure.is_some() {
            return Err(Error::ExecutionFailed);
        }
        let id = self
            .engine
            .resolve_host_handle(list)
            .ok_or(Error::InvalidReceiver)?;
        if self.visible_displayable_for_input() != Some(id) {
            return Err(Error::InvalidContext);
        }
        let ui = self.engine.profile.ui().ok_or(Error::InvalidContext)?;
        if ui.active.is_some() {
            return Err(Error::ContextStillActive);
        }
        let listener = ui.screen_state(id).and_then(|s| s.listener);
        let activation = self.apply_list_selection(listener, id, index)?;
        if let Some(ui) = self.engine.profile.ui_mut() {
            ui.screen_state_mut(id).dirty = true;
            ui.active = activation;
        }
        Ok(())
    }
    fn visible_text_box(&self) -> Option<DisplayTextField<'_>> {
        let id = self.visible_displayable_for_input()?;
        let info = displayable::text_box_info(
            &self.engine.program,
            &self.engine.objects,
            self.engine.profile.arena(),
            id,
        )?;
        let password = info.constraints & text_field_value::PASSWORD != 0;
        Some(DisplayTextField {
            handle: self.engine.host_handle(id),
            label: info.title,
            text: if password { None } else { info.text },
            max_size: info.max_size,
            constraints: info.constraints,
        })
    }
    fn edit_text_box(
        &mut self,
        text_box: HostObjectHandle,
        text: &[u16],
    ) -> Result<bool, SchedulerActivationError> {
        use SchedulerActivationError as Error;

        if self.failure.is_some() {
            return Err(Error::ExecutionFailed);
        }
        let id = self
            .engine
            .resolve_host_handle(text_box)
            .ok_or(Error::InvalidReceiver)?;
        if self.visible_displayable_for_input() != Some(id) {
            return Err(Error::InvalidContext);
        }
        if self
            .engine
            .profile
            .ui()
            .is_some_and(|ui| ui.active.is_some())
        {
            return Err(Error::ContextStillActive);
        }
        let info = displayable::text_box_info(
            &self.engine.program,
            &self.engine.objects,
            self.engine.profile.arena(),
            id,
        )
        .ok_or(Error::InvalidReceiver)?;
        if info.constraints & text_field_value::UNEDITABLE != 0
            || text.len() > info.max_size
            || !text_field_value::valid_text(info.constraints, text)
        {
            return Err(Error::InvalidArgument);
        }
        if info.text == Some(text) {
            return Ok(false);
        }
        let value = JavaString::from_units(text).map_err(|_| Error::AllocationFailed)?;
        let need = gc::AllocationNeed::String(text.len() * 2);
        if gc::under_pressure(&self.engine, need) {
            let plan = self
                .engine
                .plan_collection(&self.contexts, &self.monitors)
                .map_err(|_| Error::AllocationFailed)?;
            self.engine
                .apply_collection(plan, &mut self.monitors, Some(&mut self.active_monitors));
        }
        let value_id = self
            .engine
            .allocate_string(value, false)
            .map_err(|_| Error::AllocationFailed)?;
        if !displayable::write_text_box_string(
            &self.engine.program,
            &mut self.engine.objects,
            self.engine
                .profile
                .arena_mut()
                .map_err(|_| SchedulerActivationError::ExecutionFailed)?,
            id,
            value_id,
        ) {
            return Err(Error::InvalidReceiver);
        }
        if let Some(ui) = self.engine.profile.ui_mut() {
            ui.screen_state_mut(id).painted_key = None;
        }
        Ok(true)
    }
    fn visible_text_fields(&self) -> impl Iterator<Item = DisplayTextField<'_>> {
        let program = &self.engine.program;
        let objects = &self.engine.objects;
        let arena = self.engine.profile.arena();
        self.visible_displayable_for_input()
            .and_then(|id| form::get(objects, arena, id))
            .into_iter()
            .flat_map(|form| form.items.iter().copied())
            .filter_map(|id| {
                let info = form_items::text_field_info(program, objects, id)?;
                let password = info.constraints & text_field_value::PASSWORD != 0;
                Some(DisplayTextField {
                    handle: self.engine.host_handle(id),
                    label: form::string(objects, form::item_label(objects, id)),
                    text: if password { None } else { info.text },
                    max_size: info.max_size,
                    constraints: info.constraints,
                })
            })
    }
    fn visible_choice_groups(&self) -> impl Iterator<Item = DisplayChoiceGroup<'_>> {
        let program = &self.engine.program;
        let objects = &self.engine.objects;
        let arena = self.engine.profile.arena();
        self.visible_displayable_for_input()
            .and_then(|id| form::get(objects, arena, id))
            .into_iter()
            .flat_map(|form| form.items.iter().copied())
            .filter_map(|id| {
                let choices = choice::group_view(program, objects, id)?;
                Some(DisplayChoiceGroup {
                    handle: self.engine.host_handle(id),
                    label: form::string(objects, form::item_label(objects, id)),
                    kind: choices.kind,
                    choices,
                    objects,
                    arena,
                })
            })
    }
    fn select_choice(
        &mut self,
        group: HostObjectHandle,
        index: usize,
        selected: bool,
    ) -> Result<bool, SchedulerActivationError> {
        use SchedulerActivationError as Error;
        if self.failure.is_some() {
            return Err(Error::ExecutionFailed);
        }
        let id = self
            .engine
            .resolve_host_handle(group)
            .ok_or(Error::InvalidReceiver)?;
        let choices = choice::group_view(&self.engine.program, &self.engine.objects, id)
            .ok_or(Error::InvalidReceiver)?;
        let owner = form::item_owner(&self.engine.objects, id);
        let displayable = self.visible_item_form(owner)?;
        if !choices
            .changes_selection(index, selected)
            .ok_or(Error::InvalidArgument)?
        {
            return Ok(false);
        }
        self.start_item_state_change(displayable, id)?;
        self.engine.update_choice_selection(id, index, selected);
        Ok(true)
    }
    fn edit_text_field(
        &mut self,
        field: HostObjectHandle,
        text: &[u16],
    ) -> Result<bool, SchedulerActivationError> {
        use SchedulerActivationError as Error;

        if self.failure.is_some() {
            return Err(Error::ExecutionFailed);
        }
        let id = self
            .engine
            .resolve_host_handle(field)
            .ok_or(Error::InvalidReceiver)?;
        let info = form_items::text_field_info(&self.engine.program, &self.engine.objects, id)
            .ok_or(Error::InvalidReceiver)?;
        let owner = form::item_owner(&self.engine.objects, id);
        let displayable = self.visible_item_form(owner)?;
        if info.constraints & text_field_value::UNEDITABLE != 0
            || text.len() > info.max_size
            || !text_field_value::valid_text(info.constraints, text)
        {
            return Err(Error::InvalidArgument);
        }
        if info.text == Some(text) {
            return Ok(false);
        }
        let value = JavaString::from_units(text).map_err(|_| Error::AllocationFailed)?;
        let need = gc::AllocationNeed::String(text.len() * 2);
        if gc::under_pressure(&self.engine, need) {
            let plan = self
                .engine
                .plan_collection(&self.contexts, &self.monitors)
                .map_err(|_| Error::AllocationFailed)?;
            self.engine
                .apply_collection(plan, &mut self.monitors, Some(&mut self.active_monitors));
        }
        let value = self
            .engine
            .allocate_string(value, false)
            .map_err(|_| Error::AllocationFailed)?;
        if let Err(error) = self.start_item_state_change(displayable, id) {
            if self
                .engine
                .objects
                .last()
                .is_none_or(|object| object.id != value)
            {
                return Err(Error::ExecutionFailed);
            }
            let discarded = self.engine.objects.pop().ok_or(Error::ExecutionFailed)?;
            self.engine.string_bytes -= discarded.string_bytes();
            self.engine.next_object_id = value.0;
            return Err(error);
        }
        form_items::write_text_field_string(
            &self.engine.program,
            &mut self.engine.objects,
            self.engine
                .profile
                .arena_mut()
                .map_err(|_| SchedulerActivationError::ExecutionFailed)?,
            id,
            value,
        );
        Ok(true)
    }
    fn visible_commands(&self) -> impl Iterator<Item = DisplayCommand<'_>> {
        self.visible_command_target()
            .into_iter()
            .flat_map(|target| {
                let list = list::view(
                    &self.engine.program,
                    &self.engine.objects,
                    self.engine.profile.arena(),
                    target.id,
                );
                let configured_select = list.as_ref().and_then(|l| l.select);
                let select = list.as_ref().and_then(list::ListView::visible_select);
                target
                    .commands
                    .iter()
                    .copied()
                    .filter(move |&command| {
                        !(configured_select == Some(command) && select.is_none())
                    })
                    .chain(select.filter(|id| !target.commands.contains(id)))
                    .chain(target.implicit_dismiss)
            })
            .filter_map(|id| {
                let data = self.engine.command_data(id)?;
                Some(DisplayCommand {
                    handle: self.engine.host_handle(id),
                    short_label: data.short_label,
                    long_label: data.long_label,
                    command_type: data.command_type,
                    priority: data.priority,
                })
            })
    }
    fn activate_command(
        &mut self,
        displayable: HostObjectHandle,
        command: HostObjectHandle,
    ) -> Result<(), SchedulerActivationError> {
        let displayable = self
            .engine
            .resolve_host_handle(displayable)
            .ok_or(SchedulerActivationError::InvalidReceiver)?;
        let command = self
            .engine
            .resolve_host_handle(command)
            .ok_or(SchedulerActivationError::InvalidArgument)?;
        let target = self
            .visible_command_target()
            .filter(|target| target.id == displayable)
            .ok_or(SchedulerActivationError::InvalidContext)?;
        let list = list::view(
            &self.engine.program,
            &self.engine.objects,
            self.engine.profile.arena(),
            displayable,
        );
        let configured_select = list.as_ref().and_then(|l| l.select);
        let visible_select = list.as_ref().and_then(list::ListView::visible_select);
        if (configured_select == Some(command) && visible_select.is_none())
            || !target.commands.contains(&command)
                && target.implicit_dismiss != Some(command)
                && visible_select != Some(command)
        {
            return Err(SchedulerActivationError::InvalidArgument);
        }
        let ui = self
            .engine
            .profile
            .ui()
            .ok_or(SchedulerActivationError::InvalidContext)?;
        if ui.active.is_some() {
            return Err(SchedulerActivationError::ContextStillActive);
        }
        let activation = if let Some(receiver) = target.listener {
            Some(self.prepare_command_delivery(receiver, command, displayable)?)
        } else if ui.alert.is_some() {
            None
        } else {
            return Err(SchedulerActivationError::InvalidContext);
        };
        let ui = self
            .engine
            .profile
            .ui_mut()
            .ok_or(SchedulerActivationError::InvalidContext)?;
        if let Some(alert) = &mut ui.alert {
            alert.timer = AlertTimer::Fired;
            if activation.is_none() {
                ui.schedule_alert_return()
                    .map_err(|_| SchedulerActivationError::InvalidContext)?;
            }
        }
        ui.active = activation;
        Ok(())
    }
}
