// SPDX-License-Identifier: GPL-3.0-only
use super::super::{form, form_binding, form_render, ui};
use crate::graphics::GraphicsState;
use crate::profile::natives;
use crate::profile::vm::MidpClass;
use crate::profile::vm::{
    enqueue_bundle_method, gc, heap_object, is_host_callback_access, select_class_implementation,
    vm_prepared_callback as prepared_callback, BundleMethodQueue, ExecutionError, GraphicsTarget,
    HostObjectHandle, IntMachine, ObjectBody, ObjectId, ObjectRecord, OwnedCallbackArgument,
    PrepareError, SchedulerActivationError, SchedulerMachine, SessionServiceHandler, Value,
};
use crate::surface::{Point, Rect};
use kilox_host::{InputEvent, KeyInput, PointerInput};

use super::{
    CUSTOM_HIDE_NOTIFY, CUSTOM_ITEM_CALLBACKS, CUSTOM_ITEM_NAME, CUSTOM_KEY_PRESSED,
    CUSTOM_KEY_RELEASED, CUSTOM_KEY_REPEATED, CUSTOM_MEASURE, CUSTOM_PAINT, CUSTOM_POINTER_DRAGGED,
    CUSTOM_POINTER_PRESSED, CUSTOM_POINTER_RELEASED, CUSTOM_SHOW_NOTIFY,
};
#[allow(unused_imports)]
use crate::profile::extensions::*;

use super::widgets::{
    allocate_date_object, custom_item_info, date_field_info, gauge_info, set_custom_item_dirty,
    step_interactive_gauge, write_date_field_object, write_gauge_value, CustomItemSlot,
};

pub(crate) fn notify_item_dirty(machine: &mut IntMachine, item_arg: Option<Value>) {
    let Some(Value::Object(item_id)) = item_arg else {
        return;
    };
    if let Some(owner) = form::item_owner(&machine.objects, item_id) {
        if let Ok(arena) = machine.profile.arena_mut() {
            if let Some(form) = form::get_mut(&machine.objects, arena, owner) {
                form.dirty = true;
            }
        }
    }
}

pub(crate) fn prepare_custom_item_callbacks(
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

pub trait FormItemEditExt {
    fn set_gauge_value(
        &mut self,
        gauge: HostObjectHandle,
        value: i32,
    ) -> Result<bool, SchedulerActivationError>;
    fn edit_date_field(
        &mut self,
        date_field: HostObjectHandle,
        millis: Option<i64>,
    ) -> Result<bool, SchedulerActivationError>;
}

impl FormItemEditExt for SchedulerMachine {
    fn set_gauge_value(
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
        write_gauge_value(
            &self.engine.program,
            &mut self.engine.objects,
            self.engine
                .profile
                .arena_mut()
                .map_err(|_| SchedulerActivationError::ExecutionFailed)?,
            id,
            clamped,
        );
        Ok(true)
    }
    fn edit_date_field(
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
        write_date_field_object(
            &self.engine.program,
            &mut self.engine.objects,
            self.engine
                .profile
                .arena_mut()
                .map_err(|_| SchedulerActivationError::ExecutionFailed)?,
            id,
            date_obj,
        );
        Ok(true)
    }
}

pub(crate) trait CustomItemEventsExt {
    fn pump_form_hide_custom_items(
        &mut self,
        ui: &mut ui::UiState,
        target: Option<ObjectId>,
        foreground: bool,
    ) -> Result<bool, ExecutionError>;
    fn pump_form_custom_items(
        &mut self,
        ui: &mut ui::UiState,
        form_id: ObjectId,
        previous_visible: Option<ObjectId>,
        handler: &mut dyn SessionServiceHandler,
    ) -> Result<(), ExecutionError>;
    fn start_custom_item_callback(
        &mut self,
        ui: &mut ui::UiState,
        form_id: ObjectId,
        item_id: ObjectId,
        kind: u8,
        name: &[u8],
        argument: OwnedCallbackArgument,
    ) -> Result<bool, ExecutionError>;
    fn start_custom_item_paint(
        &mut self,
        ui: &mut ui::UiState,
        form_id: ObjectId,
        slot: CustomItemSlot,
    ) -> Result<bool, ExecutionError>;
}

impl CustomItemEventsExt for SchedulerMachine {
    fn pump_form_hide_custom_items(
        &mut self,
        ui: &mut ui::UiState,
        target: Option<ObjectId>,
        foreground: bool,
    ) -> Result<bool, ExecutionError> {
        if self.pump_pending_item_state(ui)? {
            return Ok(true);
        }
        let Some((form_id, item_id)) = ui.form_objects.iter().find_map(|&form_id| {
            if Some(form_id) == target && foreground {
                return None;
            }
            let form = form::get(&self.engine.objects, self.engine.profile.arena(), form_id)?;
            form.shown_custom_items.first().map(|&id| (form_id, id))
        }) else {
            return Ok(false);
        };
        if let Some(form) = form::get_mut(
            &self.engine.objects,
            self.engine.profile.arena_mut()?,
            form_id,
        ) {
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
    fn pump_form_custom_items(
        &mut self,
        ui: &mut ui::UiState,
        form_id: ObjectId,
        previous_visible: Option<ObjectId>,
        handler: &mut dyn SessionServiceHandler,
    ) -> Result<(), ExecutionError> {
        // 1. Deliver showNotify() once for each CustomItem on this foreground Form.
        let items_snapshot: Vec<ObjectId> =
            form::get(&self.engine.objects, self.engine.profile.arena(), form_id)
                .map(|f| f.items.clone())
                .unwrap_or_default();
        let shown_snapshot: Vec<ObjectId> =
            form::get(&self.engine.objects, self.engine.profile.arena(), form_id)
                .map(|f| f.shown_custom_items.clone())
                .unwrap_or_default();
        for &item_id in &items_snapshot {
            if custom_item_info(&self.engine.program, &self.engine.objects, item_id).is_some()
                && !shown_snapshot.contains(&item_id)
            {
                if let Some(form) = form::get_mut(
                    &self.engine.objects,
                    self.engine.profile.arena_mut()?,
                    form_id,
                ) {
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
        let avail_h = form::get(&self.engine.objects, self.engine.profile.arena(), form_id)
            .map(|f| form::content_height(&self.engine.objects, f, &ui.screen))
            .unwrap_or(1)
            .max(1);
        for &item_id in &items_snapshot {
            if let Some(info) =
                custom_item_info(&self.engine.program, &self.engine.objects, item_id)
            {
                if !info.measured {
                    if let Some(form) = form::get_mut(
                        &self.engine.objects,
                        self.engine.profile.arena_mut()?,
                        form_id,
                    ) {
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
        if let Some(form) = form::get(&self.engine.objects, self.engine.profile.arena(), form_id) {
            if form.dirty || previous_visible != Some(form_id) {
                let scroll = form.scroll;
                ui.cpu_write(
                    self.engine
                        .profile
                        .renderer_3d_mut()
                        .map(|renderer| &mut **renderer),
                )?;
                form::paint(
                    &self.engine.program,
                    &mut self.engine.objects,
                    self.engine.profile.arena_mut()?,
                    form_id,
                    &mut ui.screen,
                    scroll,
                )?;
            }
        }

        // 4. Paint any visible CustomItem whose slot is dirty.
        let slots: Vec<CustomItemSlot> =
            form::get(&self.engine.objects, self.engine.profile.arena(), form_id)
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
                            self.engine.profile.arena_mut()?,
                            form_id,
                            delta,
                        ) {
                            let scroll = form::get(
                                &self.engine.objects,
                                self.engine.profile.arena(),
                                form_id,
                            )
                            .map_or(0, |f| f.scroll);
                            ui.cpu_write(
                                self.engine
                                    .profile
                                    .renderer_3d_mut()
                                    .map(|renderer| &mut **renderer),
                            )?;
                            form::paint(
                                &self.engine.program,
                                &mut self.engine.objects,
                                self.engine.profile.arena_mut()?,
                                form_id,
                                &mut ui.screen,
                                scroll,
                            )?;
                            handler.consume_ui_input();
                            if let Some(receiver) = form::get(
                                &self.engine.objects,
                                self.engine.profile.arena(),
                                form_id,
                            )
                            .and_then(|f| f.listener)
                            {
                                if let Ok(context) = self.spawn_callback_owned(
                                    receiver,
                                    form_binding::ITEM_STATE_CHANGED.0,
                                    OwnedCallbackArgument::Reference(
                                        form_binding::ITEM_STATE_CHANGED.1,
                                        gauge_id,
                                    ),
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
                            form::get(&self.engine.objects, self.engine.profile.arena(), form_id)
                                .map(|f| f.scroll)
                        {
                            let requested = ui::scroll_line(current_scroll, code);
                            if requested != current_scroll {
                                ui.cpu_write(
                                    self.engine
                                        .profile
                                        .renderer_3d_mut()
                                        .map(|renderer| &mut **renderer),
                                )?;
                                form::paint(
                                    &self.engine.program,
                                    &mut self.engine.objects,
                                    self.engine.profile.arena_mut()?,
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
        let graphics_slot =
            self.engine
                .profile
                .arena_mut()?
                .insert_graphics(crate::profile::vm::GraphicsProfile {
                    target: GraphicsTarget::Screen {
                        canvas: form_id,
                        lease,
                    },
                    state,
                    font: None,
                });
        self.engine.objects.push(ObjectRecord {
            id: graphics,
            class: self.engine.midp_id(MidpClass::Graphics),
            construction_complete: true,
            throwable_trace: None,
            body: ObjectBody::ProfileHandle {
                tag: crate::profile::vm::TAG_GRAPHICS,
                slot: graphics_slot,
            },
        });
        let arg = OwnedCallbackArgument::ReferenceAndInts(
            CUSTOM_PAINT.1,
            graphics,
            slot.width as i32,
            slot.height as i32,
        );
        let context = match self.spawn_callback_owned(slot.id, CUSTOM_PAINT.0, arg) {
            Ok(context) => context,
            Err(_) => {
                self.engine.objects.pop();
                self.engine
                    .profile
                    .arena_mut()?
                    .reclaim(crate::profile::vm::TAG_GRAPHICS, graphics_slot);
                return Err(ExecutionError::UnsupportedClassOperation);
            }
        };
        self.engine.consume_object_id(graphics)?;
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
