// SPDX-License-Identifier: MPL-2.0

use super::super::{alert, form, form_render, game_canvas, list, nokia_touch, nokia_ui};
use super::binding::{callback_signature, is_pointer};
use super::displayable;
use super::displayable::scroll_line;
use super::state::{AlertTimer, UiState};
use super::{
    COMMAND_EVENT, CUSTOM_ITEM_EVENT, CUSTOM_ITEM_PAINT_EVENT, ITEM_STATE_EVENT,
    KEY_REPEATED_EVENT, POINTER_DRAGGED, POINTER_PRESSED, POINTER_RELEASED,
};
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::natives;
use crate::profile::vm::{
    diagnostics, gc, heap_object, vm_prepared_callback as prepared_callback, ExecutionError,
    OwnedCallbackArgument, SchedulerMachine, SchedulerTerminalOutcome, SessionServiceHandler,
};
use kilox_host::{InputEvent, KeyInput, PointerInput};
use kilox_vm::class_library::string::JavaString;

pub(crate) trait DisplayEventsExt {
    fn pump_ui(&mut self, handler: &mut dyn SessionServiceHandler) -> Result<(), ExecutionError>;
    fn pump_ui_inner(
        &mut self,
        ui: &mut UiState,
        handler: &mut dyn SessionServiceHandler,
    ) -> Result<(), ExecutionError>;
}

impl DisplayEventsExt for SchedulerMachine {
    fn pump_ui(&mut self, handler: &mut dyn SessionServiceHandler) -> Result<(), ExecutionError> {
        if let Some(ui) = self.engine.profile.ui() {
            if self.initial_canvas_startup(ui).is_some() {
                // startApp may poll getCurrent before it can finish initializing the Canvas.
                // Apply the selection here while keeping the first presentation deferred.
                if let Some(ui) = self.engine.profile.ui_mut() {
                    ui.apply_pending_selection(
                        &self.engine.program.class_environment,
                        &self.engine.objects,
                    );
                }
                return Ok(());
            }
            // Fast path: when a UI callback (e.g. Canvas.paint) is actively executing
            // and no serviceRepaints waiter is attached, pumping UI is a no-op.
            if let Some(active) = ui.active {
                if ui.service_waiters.is_empty()
                    && self.thread_terminal_outcome(active.context).is_none()
                {
                    return Ok(());
                }
            } else if ui.service_waiters.is_empty()
                && ui.pending.is_none()
                && ui.serial_runnables.is_empty()
                && ui.alert.is_none()
                && ui.pending_orientation_event.is_none()
                && !ui
                    .nokia_gesture_deadline
                    .is_some_and(|deadline| deadline <= handler.now_nanos())
                && !ui
                    .frame_animator_next_tick_nanos
                    .is_some_and(|deadline| deadline <= handler.now_nanos())
                && handler.ui_input().is_none()
            {
                let allowed = self.foreground_override().unwrap_or(ui.started);
                if ui.foreground && ui.desired_foreground && allowed && ui.display_state_active {
                    if let Some(current) = ui.current {
                        if let Some(canvas) = ui.canvas(current) {
                            let dimensions = canvas.dimensions(ui.screen.dimensions());
                            if canvas.shown
                                && canvas.dirty.is_none()
                                && canvas.reported_height == Some(dimensions.1)
                                && !ui.canvases.iter().any(|c| c.shown && c.id != current)
                            {
                                return Ok(());
                            }
                        }
                    }
                }
            }
        } else {
            return Ok(());
        }
        let Some(mut ui) = self
            .engine
            .profile
            .midp_mut()
            .and_then(|profile| profile.ui.take())
        else {
            return Ok(());
        };
        let mut result = self.pump_ui_inner(&mut ui, handler);
        if result.is_ok() && !ui.is_painting() {
            result = ui.publish_raster(
                self.engine
                    .profile
                    .renderer_3d_mut()
                    .map(|renderer| &mut **renderer),
            );
        }
        if result.is_ok() && ui.active.is_none() {
            if let Some(runnable) = ui.serial_runnables.pop_front() {
                result = self.start_serial_runnable(&mut ui, runnable);
            }
        }
        if let Some(profile) = self.engine.profile.midp_mut() {
            profile.ui = Some(ui);
        }
        result
    }
    fn pump_ui_inner(
        &mut self,
        ui: &mut UiState,
        handler: &mut dyn SessionServiceHandler,
    ) -> Result<(), ExecutionError> {
        let mut completed_input = false;
        let mut completed_nokia_touch = false;
        let mut completed_overlay_input = false;
        if let Some(active) = ui.active {
            let terminal = self.thread_terminal_outcome(active.context);
            let Some(terminal) = terminal else {
                if ui
                    .service_waiters
                    .iter()
                    .any(|waiter| waiter.context == active.context)
                {
                    self.start_pending_service_batch(ui)?;
                }
                return Ok(());
            };
            // The completion record also supplies the bounded input/paint alternation.
            completed_nokia_touch = active.kind == nokia_touch::NOKIA_TOUCH_EVENT;
            completed_input = matches!(
                active.kind,
                3 | 4 | COMMAND_EVENT | ITEM_STATE_EVENT | CUSTOM_ITEM_EVENT
            ) || is_pointer(active.kind);
            // Terminal contexts cannot reuse a lease, even on unsupported exits.
            ui.active = None;
            if !matches!(
                terminal,
                SchedulerTerminalOutcome::ReturnedVoid | SchedulerTerminalOutcome::Uncaught(_)
            ) && !nokia_ui::is_valid_overlay_terminal(active.kind, &terminal)
            {
                diagnostics::record_runtime_detail(format!(
                    "pump_ui active kind={} terminal={terminal:?}",
                    active.kind
                ));
                return Err(ExecutionError::UnsupportedClassOperation);
            }
            self.retire_callback(active.context).map_err(|e| {
                diagnostics::record_runtime_detail(format!("pump_ui retire_callback: {e:?}"));
                ExecutionError::UnsupportedClassOperation
            })?;
            nokia_ui::finish_overlay_input_terminal(
                active.kind,
                &terminal,
                handler,
                &mut completed_input,
                &mut completed_overlay_input,
            );
            if self.maybe_start_nokia_overlay_paint(ui, active)? {
                return Ok(());
            }
            if let Some(batch) = ui
                .service_batches
                .pop_if(|batch| batch.paint_context == active.context)
            {
                ui.active = batch.parent;
                self.wake_service_repaints(
                    batch
                        .waiters
                        .iter()
                        .map(|waiter| (waiter.context, waiter.canvas)),
                )?;
                return Ok(());
            }
            if matches!(
                active.kind,
                2 | CUSTOM_ITEM_PAINT_EVENT | nokia_ui::NOKIA_OVERLAY_PAINT_EVENT
            ) {
                ui.raster.pending_cpu = true;
                ui.publish_raster(
                    self.engine
                        .profile
                        .renderer_3d_mut()
                        .map(|renderer| &mut **renderer),
                )?;
            }
            if active.kind == 1 {
                let display = ui.screen.dimensions();
                let canvas = ui
                    .canvases
                    .iter_mut()
                    .find(|c| c.id == active.displayable)
                    .ok_or(ExecutionError::UnsupportedClassOperation)?;
                canvas.shown = true;
                canvas.repaint_all(display);
            }
            if self.maybe_notify_nokia_overlay_visibility(ui, active)? {
                return Ok(());
            }
        }
        if self.start_pending_service_batch(ui)? {
            return Ok(());
        }
        self.pump_alert_timer(ui, handler.now_nanos())?;
        if ui.active.is_some() {
            return Ok(());
        }
        self.pump_nokia_gesture_timer(ui, handler.now_nanos())?;
        if ui.active.is_some() {
            return Ok(());
        }
        if self.pump_nokia_frame_animator(ui, handler.now_nanos())? {
            return Ok(());
        }
        if self.pump_nokia_orientation(ui)? {
            return Ok(());
        }
        // AMS grants are host controls; application selection cannot undo a denial.
        // A pending setCurrent is a replacement request.
        let target = ui.pending.flatten().or(ui.current);
        let foreground = ui.desired_foreground
            && self.foreground_override().unwrap_or(ui.started)
            && target.is_some_and(|id| {
                ui.can_show(&self.engine.objects, self.engine.profile.arena(), id)
            });
        if let Some(shown) = ui.canvases.iter().find(|c| c.shown).map(|c| c.id) {
            if Some(shown) != target || !foreground {
                self.start_ui_callback(ui, shown, 5, OwnedCallbackArgument::None)?;
                let hidden = ui
                    .canvases
                    .iter_mut()
                    .find(|c| c.id == shown)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                hidden.shown = false;
                hidden.dirty = None;
                if let Some(game) = &mut hidden.game {
                    game.clear_keys();
                }
                return Ok(());
            }
        }
        if self.pump_form_hide_custom_items(ui, target, foreground)? {
            return Ok(());
        }
        let previous_visible = ui.current.filter(|_| ui.foreground);
        ui.apply_pending_selection(&self.engine.program.class_environment, &self.engine.objects);
        ui.foreground = foreground;
        if self.pump_nokia_display_state(ui)? {
            return Ok(());
        }
        let Some(current) = ui.current.filter(|_| ui.foreground) else {
            while handler.ui_input().is_some() {
                handler.consume_ui_input();
            }
            return Ok(());
        };
        if alert::is_alert(
            &self.engine.program.class_environment,
            &self.engine.objects,
            current,
        ) {
            let (dirty, mut scroll) = ui
                .screen_state(current)
                .map_or((true, 0), |s| (s.dirty, s.scroll));
            if dirty || previous_visible != Some(current) {
                let profile = self
                    .engine
                    .profile
                    .midp_mut()
                    .ok_or(ExecutionError::InvalidHeapState)?;
                scroll = alert::paint(
                    &self.engine.program,
                    &self.engine.objects,
                    &profile.arena,
                    current,
                    &mut form_render::ScreenTarget::Resident {
                        ui,
                        renderer: profile.renderer_3d.as_deref_mut(),
                    },
                    scroll,
                )?;
                let state = ui.screen_state_mut(current);
                state.scroll = scroll;
                state.dirty = false;
            }
            while let Some(event) = handler.ui_input() {
                if let InputEvent::Key(KeyInput::Pressed(code)) = event {
                    let requested = scroll_line(scroll, code);
                    if requested != scroll {
                        let profile = self
                            .engine
                            .profile
                            .midp_mut()
                            .ok_or(ExecutionError::InvalidHeapState)?;
                        scroll = alert::paint(
                            &self.engine.program,
                            &self.engine.objects,
                            &profile.arena,
                            current,
                            &mut form_render::ScreenTarget::Resident {
                                ui,
                                renderer: profile.renderer_3d.as_deref_mut(),
                            },
                            requested,
                        )?;
                        let state = ui.screen_state_mut(current);
                        state.scroll = scroll;
                        state.dirty = false;
                    }
                }
                handler.consume_ui_input();
            }
            if ui
                .alert
                .is_some_and(|alert| alert.timer == AlertTimer::Idle)
            {
                self.pump_alert_timer(ui, handler.now_nanos())?;
            }
            return Ok(());
        }
        if list::is_list(
            &self.engine.program.class_environment,
            &self.engine.objects,
            current,
        ) {
            let (dirty, mut scroll) = ui
                .screen_state(current)
                .map_or((true, 0), |s| (s.dirty, s.scroll));
            if dirty || previous_visible != Some(current) {
                let profile = self
                    .engine
                    .profile
                    .midp_mut()
                    .ok_or(ExecutionError::InvalidHeapState)?;
                scroll = list::paint(
                    &self.engine.program,
                    &self.engine.objects,
                    &profile.arena,
                    current,
                    &mut form_render::ScreenTarget::Resident {
                        ui,
                        renderer: profile.renderer_3d.as_deref_mut(),
                    },
                    scroll,
                )?;
                let state = ui.screen_state_mut(current);
                state.scroll = scroll;
                state.dirty = false;
            }
            while let Some(event) = handler.ui_input() {
                if let InputEvent::Key(KeyInput::Pressed(code)) = event {
                    let mut changed = false;
                    match code {
                        -1 | 50 => {
                            changed = list::move_focus(
                                &self.engine.program,
                                &mut self.engine.objects,
                                self.engine.profile.arena(),
                                current,
                                false,
                            );
                        }
                        -2 | 56 => {
                            changed = list::move_focus(
                                &self.engine.program,
                                &mut self.engine.objects,
                                self.engine.profile.arena(),
                                current,
                                true,
                            );
                        }
                        -5 | 53 => {
                            if let Some(lv) = list::view(
                                &self.engine.program,
                                &self.engine.objects,
                                self.engine.profile.arena(),
                                current,
                            ) {
                                if !lv.choices.is_empty() {
                                    let index = lv.focus;
                                    let listener =
                                        ui.screen_state(current).and_then(|s| s.listener);
                                    ui.active = self
                                        .apply_list_selection(listener, current, index)
                                        .map_err(|_| ExecutionError::UnsupportedClassOperation)?;
                                    changed = true;
                                }
                            }
                        }
                        _ => {}
                    }
                    if changed {
                        ui.screen_state_mut(current).dirty = true;
                    }
                    if ui.screen_state(current).is_some_and(|s| s.dirty) {
                        let profile = self
                            .engine
                            .profile
                            .midp_mut()
                            .ok_or(ExecutionError::InvalidHeapState)?;
                        scroll = list::paint(
                            &self.engine.program,
                            &self.engine.objects,
                            &profile.arena,
                            current,
                            &mut form_render::ScreenTarget::Resident {
                                ui,
                                renderer: profile.renderer_3d.as_deref_mut(),
                            },
                            scroll,
                        )?;
                        let state = ui.screen_state_mut(current);
                        state.scroll = scroll;
                        state.dirty = false;
                    }
                }
                handler.consume_ui_input();
                if ui.active.is_some() {
                    break;
                }
            }
            return Ok(());
        }
        if form::get(&self.engine.objects, self.engine.profile.arena(), current).is_some() {
            return self.pump_form_custom_items(
                ui,
                current,
                previous_visible,
                completed_nokia_touch,
                completed_overlay_input,
                handler,
            );
        }
        if displayable::is_screen_instance(
            &self.engine.program.class_environment,
            &self.engine.objects,
            current,
        ) {
            let mut scroll = ui.screen_state(current).map_or(0, |s| s.scroll);
            let key = displayable::screen_paint_key(
                &self.engine.program,
                &self.engine.objects,
                self.engine.profile.arena(),
                current,
                scroll,
            );
            let painted_key = ui.screen_state(current).and_then(|s| s.painted_key);
            if previous_visible != Some(current) || painted_key != Some(key) {
                let profile = self
                    .engine
                    .profile
                    .midp_mut()
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let (painted, clamped) = displayable::paint_screen_instance(
                    &self.engine.program,
                    &self.engine.objects,
                    &profile.arena,
                    current,
                    &mut form_render::ScreenTarget::Resident {
                        ui,
                        renderer: profile.renderer_3d.as_deref_mut(),
                    },
                    scroll,
                )?;
                let state = ui.screen_state_mut(current);
                state.scroll = clamped;
                state.painted_key = Some(painted);
                scroll = clamped;
            }
            while let Some(event) = handler.ui_input() {
                if let InputEvent::Key(KeyInput::Pressed(code) | KeyInput::Repeated(code)) = event {
                    let requested = scroll_line(scroll, code);
                    if requested != scroll {
                        let profile = self
                            .engine
                            .profile
                            .midp_mut()
                            .ok_or(ExecutionError::InvalidHeapState)?;
                        let (painted, clamped) = displayable::paint_screen_instance(
                            &self.engine.program,
                            &self.engine.objects,
                            &profile.arena,
                            current,
                            &mut form_render::ScreenTarget::Resident {
                                ui,
                                renderer: profile.renderer_3d.as_deref_mut(),
                            },
                            requested,
                        )?;
                        let state = ui.screen_state_mut(current);
                        state.scroll = clamped;
                        state.painted_key = Some(painted);
                        scroll = clamped;
                    } else if let Some(next_units) = displayable::text_box_key_edit(
                        &self.engine.program,
                        &self.engine.objects,
                        self.engine.profile.arena(),
                        current,
                        code,
                    ) {
                        if let Ok(value) = JavaString::from_units(&next_units) {
                            let need = gc::AllocationNeed::String(next_units.len() * 2);
                            if gc::under_pressure(&self.engine, need) {
                                if let Ok(plan) =
                                    self.engine.plan_collection(&self.contexts, &self.monitors)
                                {
                                    self.engine.apply_collection(
                                        plan,
                                        &mut self.monitors,
                                        Some(&mut self.active_monitors),
                                    );
                                }
                            }
                            if let Ok(value_id) = self.engine.allocate_string(value, false) {
                                if displayable::write_text_box_string(
                                    &self.engine.program,
                                    &mut self.engine.objects,
                                    self.engine.profile.arena_mut()?,
                                    current,
                                    value_id,
                                ) {
                                    let profile = self
                                        .engine
                                        .profile
                                        .midp_mut()
                                        .ok_or(ExecutionError::InvalidHeapState)?;
                                    let (painted, clamped) = displayable::paint_screen_instance(
                                        &self.engine.program,
                                        &self.engine.objects,
                                        &profile.arena,
                                        current,
                                        &mut form_render::ScreenTarget::Resident {
                                            ui,
                                            renderer: profile.renderer_3d.as_deref_mut(),
                                        },
                                        scroll,
                                    )?;
                                    let state = ui.screen_state_mut(current);
                                    state.scroll = clamped;
                                    state.painted_key = Some(painted);
                                    scroll = clamped;
                                }
                            }
                        }
                    }
                }
                handler.consume_ui_input();
            }
            return Ok(());
        }
        let canvas = ui
            .canvas(current)
            .ok_or(ExecutionError::UnsupportedClassOperation)?;
        let dimensions = canvas.dimensions(ui.screen.dimensions());
        if canvas.reported_height != Some(dimensions.1) {
            self.start_ui_callback(
                ui,
                current,
                0,
                OwnedCallbackArgument::IntPair(dimensions.0 as i32, dimensions.1 as i32),
            )?;
            ui.canvas_mut(current)
                .ok_or(ExecutionError::InvalidHeapState)?
                .reported_height = Some(dimensions.1);
            return Ok(());
        }
        if !canvas.shown {
            return self.start_ui_callback(ui, current, 1, OwnedCallbackArgument::None);
        }
        let dirty = canvas.dirty;
        while let Some(event) = handler.ui_input() {
            if completed_input && dirty.is_some() {
                break;
            }
            natives::record_user_activity(&mut self.engine, handler.now_nanos());
            if !completed_overlay_input
                && ui.nokia_overlays_active
                && self.dispatch_nokia_overlay_canvas_event(ui, current, event, handler)?
            {
                return Ok(());
            }
            completed_overlay_input = false;
            let key = match event {
                InputEvent::Key(key) => key,
                InputEvent::Pointer(pointer)
                | InputEvent::MultiPointer(kilox_host::MultiPointerInput { pointer, .. })
                    if handler.pointer_supported() =>
                {
                    let pointer_id = match event {
                        InputEvent::MultiPointer(mp) => mp.pointer_id,
                        _ => 0,
                    };
                    if !completed_nokia_touch
                        && handler.multitouch_supported()
                        && self.dispatch_nokia_touch(
                            ui,
                            current,
                            pointer_id,
                            pointer,
                            handler.now_nanos(),
                        )?
                    {
                        if pointer_id != 0 {
                            handler.consume_ui_input();
                        }
                        return Ok(());
                    }
                    completed_nokia_touch = false;
                    if pointer_id != 0 {
                        handler.consume_ui_input();
                        continue;
                    }
                    let (kind, point) = match pointer {
                        PointerInput::Pressed(point) => (POINTER_PRESSED, point),
                        PointerInput::Dragged(point) => (POINTER_DRAGGED, point),
                        PointerInput::Released(point) => (POINTER_RELEASED, point),
                        _ => {
                            handler.consume_ui_input();
                            continue;
                        }
                    };
                    let class = heap_object(&self.engine.objects, current)
                        .ok_or(ExecutionError::InvalidHeapState)?
                        .class;
                    let (name, descriptor) =
                        callback_signature(kind).ok_or(ExecutionError::InvalidHeapState)?;
                    if prepared_callback(&self.engine.program, class, name, descriptor).is_some() {
                        self.start_ui_callback(
                            ui,
                            current,
                            kind,
                            OwnedCallbackArgument::IntPair(point.x, point.y),
                        )?;
                        handler.consume_ui_input();
                        return Ok(());
                    }
                    handler.consume_ui_input();
                    continue;
                }
                _ => {
                    handler.consume_ui_input();
                    continue;
                }
            };
            let (kind, transition, code) = match key {
                KeyInput::Pressed(code) => (3, Some(true), code),
                KeyInput::Released(code) => (4, Some(false), code),
                KeyInput::Repeated(code) => (KEY_REPEATED_EVENT, None, code),
                _ => {
                    handler.consume_ui_input();
                    continue;
                }
            };
            let profile = crate::session::DeviceProfile::from_services(Some(&*handler));
            let suppress = ui
                .canvas(current)
                .and_then(|canvas| canvas.game.as_ref())
                .is_some_and(|game| game.suppress && game_canvas::is_game_key(profile, code));
            if !suppress {
                self.start_ui_callback(ui, current, kind, OwnedCallbackArgument::Int(code))?;
            }
            if let (Some(pressed), Some(game)) = (
                transition,
                ui.canvas_mut(current)
                    .and_then(|canvas| canvas.game.as_mut()),
            ) {
                game.note_key_for(profile, pressed, code);
            }
            handler.consume_ui_input();
            if !suppress {
                return Ok(());
            }
        }
        if let Some(dirty) = dirty {
            self.start_canvas_paint(ui, current, dirty)?;
            return Ok(());
        }
        Ok(())
    }
}
