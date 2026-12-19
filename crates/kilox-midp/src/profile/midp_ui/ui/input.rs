// SPDX-License-Identifier: MPL-2.0

use super::super::{alert, form, form_render, list};
use super::binding::{callback_signature, is_pointer, uses_ui};
use super::state::{AlertTimer, UiActivation, UiServiceBatch, UiState};
use super::SERIAL_RUNNABLE_EVENT;
use crate::graphics::GraphicsState;
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::midp_media as media;
use crate::profile::vm::MidpClass;
use crate::profile::vm::{
    diagnostics, ExecutionError, GraphicsTarget, HostObjectHandle, ObjectBody, ObjectId,
    ObjectRecord, OwnedCallbackArgument, SchedulerActivationError, SchedulerMachine,
};
use crate::profile::MAX_VIRTUAL_NANOS;
use crate::surface::{Point, Rect, Surface};

pub(crate) trait DisplayTimingExt {
    fn alert_deadline(&self) -> Option<u64>;
    fn nokia_gesture_deadline(&self) -> Option<u64>;
    fn frame_animator_deadline(&self) -> Option<u64>;
    fn initial_canvas_startup(&self, ui: &UiState) -> Option<u64>;
    fn ui_work_ready(&self) -> bool;
    fn start_serial_runnable(
        &mut self,
        ui: &mut UiState,
        runnable: ObjectId,
    ) -> Result<(), ExecutionError>;
    fn pump_alert_timer(&mut self, ui: &mut UiState, now: u64) -> Result<(), ExecutionError>;
    fn pump_nokia_gesture_timer(
        &mut self,
        ui: &mut UiState,
        now: u64,
    ) -> Result<(), ExecutionError>;
    fn start_pending_service_batch(&mut self, ui: &mut UiState) -> Result<bool, ExecutionError>;
    fn start_canvas_paint(
        &mut self,
        ui: &mut UiState,
        current: ObjectId,
        dirty: Rect,
    ) -> Result<u64, ExecutionError>;
    fn start_ui_callback(
        &mut self,
        ui: &mut UiState,
        canvas: ObjectId,
        kind: u8,
        argument: OwnedCallbackArgument,
    ) -> Result<(), ExecutionError>;
}

impl DisplayTimingExt for SchedulerMachine {
    fn alert_deadline(&self) -> Option<u64> {
        let ui = self.engine.profile.ui()?;
        if !ui.foreground
            || ui.pending.is_some()
            || !ui.desired_foreground
            || !self.foreground_override().unwrap_or(ui.started)
        {
            return None;
        }
        match ui.alert?.timer {
            AlertTimer::Armed(deadline) => Some(deadline),
            _ => None,
        }
    }
    fn nokia_gesture_deadline(&self) -> Option<u64> {
        self.engine.profile.ui()?.nokia_gesture_deadline
    }
    fn frame_animator_deadline(&self) -> Option<u64> {
        self.engine.profile.ui()?.frame_animator_next_tick_nanos
    }
    fn initial_canvas_startup(&self, ui: &UiState) -> Option<u64> {
        if self.foreground_override().is_some()
            || !ui.started
            || ui.startup_polled_shown
            || ui.foreground
            || !ui.desired_foreground
            || ui.active.is_some()
            || !ui.service_waiters.is_empty()
            || !ui.serial_runnables.is_empty()
            || !ui
                .pending
                .unwrap_or(ui.current)
                .is_some_and(|id| ui.canvas(id).is_some())
        {
            return None;
        }
        // Let runnable startup finish preparing its first Canvas. If startApp
        // blocks, the display can proceed and satisfy any dependency on paint.
        let id = self.thread_id_at(0)?;
        let root = self.context(id)?;
        (root.blocked.is_none()
            && root.terminal.is_none()
            && self.engine.program.methods[root.root_method].name == b"startApp")
            .then_some(id)
    }
    fn ui_work_ready(&self) -> bool {
        let Some(ui) = self.engine.profile.ui() else {
            return false;
        };
        if self.initial_canvas_startup(ui).is_some() {
            return false;
        }
        if let Some(active) = ui.active {
            return ui
                .service_waiters
                .iter()
                .any(|waiter| waiter.context == active.context)
                || self.thread_terminal_outcome(active.context).is_some();
        }
        if !ui.service_waiters.is_empty() {
            return true;
        }
        if ui.pending.is_some()
            || ui.pending_orientation_event.is_some()
            || ui.display_state_active != (ui.foreground && ui.current.is_some())
        {
            return true;
        }
        let Some(id) = ui.current else {
            return false;
        };
        let allowed = self.foreground_override().unwrap_or(ui.started);
        if alert::is_alert(
            &self.engine.program.class_environment,
            &self.engine.objects,
            id,
        ) || list::is_list(
            &self.engine.program.class_environment,
            &self.engine.objects,
            id,
        ) {
            let foreground = ui.desired_foreground
                && allowed
                && ui.can_show(&self.engine.objects, self.engine.profile.arena(), id);
            let dirty = ui.screen_state(id).is_none_or(|s| s.dirty);
            return foreground != ui.foreground || foreground && dirty;
        }
        if let Some(form) = form::get(&self.engine.objects, self.engine.profile.arena(), id) {
            let foreground = ui.desired_foreground
                && allowed
                && ui.can_show(&self.engine.objects, self.engine.profile.arena(), id);
            return foreground != ui.foreground || foreground && form.dirty;
        }
        if ui
            .canvases
            .iter()
            .any(|canvas| canvas.shown && (!ui.desired_foreground || !allowed))
        {
            return true;
        }
        let Some(current) = ui.canvas(id) else {
            return false;
        };
        if current.shown {
            return current.dirty.is_some()
                || current.reported_height != Some(current.dimensions(ui.screen.dimensions()).1);
        }
        ui.desired_foreground
            && allowed
            && ui.can_show(
                &self.engine.objects,
                self.engine.profile.arena(),
                current.id,
            )
    }
    fn start_serial_runnable(
        &mut self,
        ui: &mut UiState,
        runnable: ObjectId,
    ) -> Result<(), ExecutionError> {
        let context = self
            .spawn_callback_owned(runnable, b"run", OwnedCallbackArgument::None)
            .map_err(|error| {
                diagnostics::record_runtime_detail(format!("start_serial_runnable: {error:?}"));
                match error {
                    SchedulerActivationError::AllocationFailed => ExecutionError::AllocationFailed,
                    _ => ExecutionError::UnsupportedClassOperation,
                }
            })?;
        ui.active = Some(UiActivation {
            context,
            displayable: runnable,
            kind: SERIAL_RUNNABLE_EVENT,
            graphics: None,
            delivery: None,
        });
        Ok(())
    }
    fn pump_alert_timer(&mut self, ui: &mut UiState, now: u64) -> Result<(), ExecutionError> {
        let Some(mut timer) = ui.alert.map(|presentation| presentation.timer) else {
            return Ok(());
        };
        if timer == AlertTimer::Fired {
            return Ok(());
        }
        if !ui.foreground
            || !ui.desired_foreground
            || !self.foreground_override().unwrap_or(ui.started)
        {
            if let Some(presentation) = &mut ui.alert {
                presentation.timer = AlertTimer::Idle;
            }
            return Ok(());
        }
        if ui.pending.is_some() {
            return Ok(());
        }
        let id = ui.current.ok_or(ExecutionError::InvalidHeapState)?;
        let screen = ui.screen_state(id);
        let screen_dirty = screen.is_none_or(|s| s.dirty);
        let screen_listener = screen.and_then(|s| s.listener);
        let first_command = screen.and_then(|s| s.commands.first().copied());
        if timer == AlertTimer::Idle || screen_dirty {
            let timeout = alert::effective_timeout(
                &self.engine.program,
                &self.engine.objects,
                self.engine.profile.arena(),
                screen,
                id,
                &ui.screen,
            );
            if timeout == alert::FOREVER {
                if let Some(presentation) = &mut ui.alert {
                    presentation.timer = AlertTimer::Modal;
                }
                return Ok(());
            }
            if !matches!(timer, AlertTimer::Armed(_)) {
                let nanos = (timeout as u64) * 1_000_000;
                timer = AlertTimer::Armed(now.saturating_add(nanos).min(MAX_VIRTUAL_NANOS));
                if let Some(presentation) = &mut ui.alert {
                    presentation.timer = timer;
                }
            }
        }
        match timer {
            AlertTimer::Armed(deadline) if deadline <= now => {
                if let Some(presentation) = &mut ui.alert {
                    presentation.timer = AlertTimer::Fired;
                }
                if let Some(listener) = screen_listener {
                    let command = first_command
                        .or_else(|| {
                            alert::dismiss_command_id(
                                &self.engine.program,
                                &self.engine.static_fields,
                            )
                        })
                        .ok_or(ExecutionError::InvalidHeapState)?;
                    ui.active = Some(
                        self.prepare_command_delivery(listener, command, id)
                            .map_err(|_| ExecutionError::UnsupportedClassOperation)?,
                    );
                } else {
                    ui.schedule_alert_return()?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn pump_nokia_gesture_timer(
        &mut self,
        ui: &mut UiState,
        now: u64,
    ) -> Result<(), ExecutionError> {
        let Some(deadline) = ui.nokia_gesture_deadline else {
            return Ok(());
        };
        if now < deadline {
            return Ok(());
        }
        ui.nokia_gesture_deadline = None;
        let Some(displayable) = ui.current.or(ui.display) else {
            return Ok(());
        };
        let _ = self.dispatch_nokia_touch_tick(ui, displayable, now)?;
        Ok(())
    }
    fn start_pending_service_batch(&mut self, ui: &mut UiState) -> Result<bool, ExecutionError> {
        if ui.service_waiters.is_empty() {
            return Ok(false);
        }
        let (parent, canvas) = match ui.active {
            Some(active) => match ui
                .service_waiters
                .iter()
                .find(|waiter| waiter.context == active.context)
            {
                Some(waiter) => (Some(active), waiter.canvas),
                None => return Ok(false),
            },
            None => (None, ui.service_waiters[0].canvas),
        };
        let mut waiters = Vec::new();
        let mut remaining = Vec::new();
        for waiter in std::mem::take(&mut ui.service_waiters) {
            if waiter.canvas == canvas {
                waiters.push(waiter);
            } else {
                remaining.push(waiter);
            }
        }
        ui.service_waiters = remaining;
        let pending = ui
            .canvas(canvas)
            .is_some_and(|canvas| canvas.shown && canvas.dirty.is_some());
        if !pending {
            self.wake_service_repaints(
                waiters.iter().map(|waiter| (waiter.context, waiter.canvas)),
            )?;
            return Ok(true);
        }
        ui.service_batches
            .try_reserve(1)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        let dirty = ui
            .canvas(canvas)
            .and_then(|canvas| canvas.dirty)
            .ok_or(ExecutionError::InvalidHeapState)?;
        let paint_context = self.start_canvas_paint(ui, canvas, dirty)?;
        ui.service_batches.push(UiServiceBatch {
            paint_context,
            parent,
            waiters,
        });
        Ok(true)
    }
    fn start_canvas_paint(
        &mut self,
        ui: &mut UiState,
        current: ObjectId,
        dirty: Rect,
    ) -> Result<u64, ExecutionError> {
        if self.engine.objects.len() >= self.engine.heap_limits.object_records {
            return Err(ExecutionError::ObjectLimitExceeded);
        }
        self.engine
            .objects
            .try_reserve(1)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        let graphics = self.engine.available_object_id()?;
        let dimensions = ui
            .canvas(current)
            .ok_or(ExecutionError::UnsupportedClassOperation)?
            .dimensions(ui.screen.dimensions());
        let state = GraphicsState::from_parts(dimensions, Point { x: 0, y: 0 }, dirty, 0xff00_0000)
            .map_err(|_| ExecutionError::UnsupportedClassOperation)?;
        if !ui.is_painting() && !ui.raster.published_gpu {
            let (width, height) = ui.screen.dimensions();
            let previous = match &mut ui.last_completed_screen {
                Some(previous) => previous,
                slot @ None => slot.insert(
                    Surface::new(width, height, 0).map_err(|_| ExecutionError::AllocationFailed)?,
                ),
            };
            previous.pixels_mut().copy_from_slice(ui.screen.pixels());
        }
        let lease = self.next_thread_id;
        let graphics_slot =
            self.engine
                .profile
                .arena_mut()?
                .insert_graphics(crate::profile::vm::GraphicsProfile {
                    target: GraphicsTarget::Screen {
                        canvas: current,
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
        if let Err(error) = self.start_ui_callback(
            ui,
            current,
            2,
            OwnedCallbackArgument::Reference(super::PAINT_CALLBACK.1, graphics),
        ) {
            self.engine.objects.pop();
            self.engine
                .profile
                .arena_mut()?
                .reclaim(crate::profile::vm::TAG_GRAPHICS, graphics_slot);
            return Err(error);
        }
        self.engine.consume_object_id(graphics)?;
        self.engine.record_non_user_heap_push();
        if self.engine.incomplete_scan_from == graphics.0 {
            self.engine.incomplete_scan_from = self.engine.next_object_id;
        }
        ui.canvas_mut(current)
            .ok_or(ExecutionError::InvalidHeapState)?
            .dirty = None;
        let active = ui.active.as_mut().ok_or(ExecutionError::InvalidHeapState)?;
        debug_assert_eq!(active.context, lease);
        active.graphics = Some(graphics);
        if dimensions.1 < ui.screen.dimensions().1 {
            let label = ui
                .canvas(current)
                .ok_or(ExecutionError::InvalidHeapState)?
                .commands
                .iter()
                .filter_map(|&id| {
                    super::super::command::command_data(
                        &self.engine.program,
                        &self.engine.objects,
                        id,
                    )
                })
                .min_by_key(|data| data.priority)
                .ok_or_else(|| {
                    diagnostics::record_runtime_detail("start_canvas_paint: missing command_data");
                    ExecutionError::InvalidHeapState
                })?
                .short_label;
            form_render::paint_canvas_command_row(
                ui,
                self.engine
                    .profile
                    .renderer_3d_mut()
                    .map(|renderer| &mut **renderer),
                dimensions.1,
                label,
            )?;
        }
        Ok(lease)
    }
    fn start_ui_callback(
        &mut self,
        ui: &mut UiState,
        canvas: ObjectId,
        kind: u8,
        argument: OwnedCallbackArgument,
    ) -> Result<(), ExecutionError> {
        let (name, _) = callback_signature(kind).ok_or(ExecutionError::InvalidHeapState)?;
        let context = self
            .spawn_callback_owned(canvas, name, argument)
            .map_err(|error| {
                diagnostics::record_runtime_detail(format!(
                    "start_ui_callback kind={kind} name={} err={error:?}",
                    diagnostics::fmt_name(name)
                ));
                match error {
                    SchedulerActivationError::AllocationFailed => ExecutionError::AllocationFailed,
                    _ => ExecutionError::UnsupportedClassOperation,
                }
            })?;
        ui.active = Some(UiActivation {
            context,
            displayable: canvas,
            kind,
            graphics: None,
            delivery: None,
        });
        // Visibility lifecycle callbacks (`sizeChanged`, `showNotify`, `hideNotify`)
        // must complete promptly before background worker threads observe a
        // half-transitioned `Canvas.isShown()` state.
        if matches!(kind, 0 | 1 | 5) {
            self.promote_ready_context(context);
        }
        Ok(())
    }
}

pub trait CanvasInputExt {
    fn configure_ui(&mut self, surface: Surface) -> Option<Surface>;
    fn ui_surface(&self) -> Option<&Surface>;
    fn frame_generation(&self) -> u64;
    fn presented_ui_surface(&self) -> Option<&Surface>;
    fn has_active_pointer(&self) -> bool;
    fn current_canvas(&self) -> Option<HostObjectHandle>;
    fn current_displayable(&self) -> Option<HostObjectHandle>;
    fn display_object(&self) -> Option<HostObjectHandle>;
    fn canvas_is_shown(&self, canvas: HostObjectHandle) -> bool;
    fn set_ui_foreground(&mut self, foreground: bool) -> Result<(), SchedulerActivationError>;
    fn enable_lifecycle_ui_control(&mut self);
    fn ui_started(&self) -> Option<bool>;
    fn mark_ui_started(&mut self);
    fn lifecycle_contexts_valid(&self) -> bool;
}

impl CanvasInputExt for SchedulerMachine {
    fn configure_ui(&mut self, mut surface: Surface) -> Option<Surface> {
        if uses_ui(&self.engine.program) {
            for pixel in surface.pixels_mut() {
                *pixel |= 0xff00_0000;
            }
            let Some(profile) = self.engine.profile.midp_mut() else {
                return Some(surface);
            };
            profile.ui = Some(UiState::new(surface));
            None
        } else {
            Some(surface)
        }
    }
    fn ui_surface(&self) -> Option<&Surface> {
        self.engine.profile.ui().map(|ui| &ui.screen)
    }
    fn frame_generation(&self) -> u64 {
        self.engine
            .profile
            .ui()
            .map_or(0, |ui| ui.raster.generation)
    }
    fn presented_ui_surface(&self) -> Option<&Surface> {
        let ui = self.engine.profile.ui()?;
        if ui.raster.published_gpu {
            None
        } else if ui.is_painting() {
            ui.last_completed_screen.as_ref()
        } else {
            Some(&ui.screen)
        }
    }
    fn has_active_pointer(&self) -> bool {
        self.engine
            .profile
            .ui()
            .and_then(|ui| ui.active)
            .is_some_and(|active| is_pointer(active.kind))
    }
    fn current_canvas(&self) -> Option<HostObjectHandle> {
        let ui = self.engine.profile.ui()?;
        let id = ui.current?;
        ui.canvas(id).map(|_| self.engine.host_handle(id))
    }
    fn current_displayable(&self) -> Option<HostObjectHandle> {
        let id = self.engine.profile.ui()?.current?;
        Some(self.engine.host_handle(id))
    }
    fn display_object(&self) -> Option<HostObjectHandle> {
        self.engine
            .profile
            .ui()?
            .display
            .map(|id| self.engine.host_handle(id))
    }
    fn canvas_is_shown(&self, canvas: HostObjectHandle) -> bool {
        let Some(canvas) = self.engine.resolve_host_handle(canvas) else {
            return false;
        };
        self.engine
            .profile
            .ui()
            .and_then(|ui| ui.canvas(canvas))
            .is_some_and(|c| c.shown)
    }
    fn set_ui_foreground(&mut self, foreground: bool) -> Result<(), SchedulerActivationError> {
        if self.failure.is_some() {
            return Err(SchedulerActivationError::ExecutionFailed);
        }
        self.set_foreground_override(Some(foreground));
        let ui = self
            .engine
            .profile
            .ui_mut()
            .ok_or(SchedulerActivationError::InvalidContext)?;
        if foreground {
            ui.desired_foreground = true;
        }
        Ok(())
    }
    fn enable_lifecycle_ui_control(&mut self) {
        self.set_foreground_override(None);
    }
    fn ui_started(&self) -> Option<bool> {
        self.engine.profile.ui().map(|ui| ui.started)
    }
    fn mark_ui_started(&mut self) {
        if let Some(ui) = self.engine.profile.ui_mut() {
            ui.started = true;
        }
    }
    fn lifecycle_contexts_valid(&self) -> bool {
        let Some(ui) = self.engine.profile.ui() else {
            return self
                .contexts
                .iter()
                .skip(1)
                .find(|context| {
                    context.guest_thread.is_none()
                        && !media::owns_context(
                            &self.engine.objects,
                            self.engine.profile.arena(),
                            context.id,
                        )
                })
                .is_none();
        };
        let ui_contexts = ui
            .service_batches
            .iter()
            .filter_map(|batch| batch.parent.map(|parent| parent.context))
            .chain(ui.active.map(|active| active.context));
        self.contexts
            .iter()
            .skip(1)
            .filter(|context| {
                context.guest_thread.is_none()
                    && !media::owns_context(
                        &self.engine.objects,
                        self.engine.profile.arena(),
                        context.id,
                    )
            })
            .map(|context| context.id)
            .eq(ui_contexts)
    }
}
