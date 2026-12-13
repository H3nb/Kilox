// SPDX-License-Identifier: GPL-3.0-only

use super::super::{alert, form, form_render, game_canvas};
use super::binding::UiCall;
use super::displayable;
use super::displayable::{clipped_region, union};
use super::state::{UiServiceBatch, UiServiceWaiter};
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::MidpClass;
use crate::profile::vm::{
    heap_object, ClassId, DisplayProfile, ExecutionError, GraphicsTarget, IntMachine, NativeFault,
    ObjectBody, ObjectId, ObjectRecord, SessionServiceHandler, TraceCategory, Value, TAG_DISPLAY,
};
use crate::surface::{Point, Rect};
use kilox_vm::class_library::string::JavaString;
use kilox_vm::execution::cldc::strings;

pub(crate) trait DisplayDispatchExt {
    fn ui_object(&self, value: Value, class: ClassId) -> Result<ObjectId, NativeFault>;
    fn call_ui(
        &mut self,
        call: UiCall,
        arguments: &[Value],
        services: Option<&dyn SessionServiceHandler>,
    ) -> Result<Option<Value>, NativeFault>;
    fn service_repaints_pending(
        &self,
        arguments: &[Value],
        context: Option<u64>,
    ) -> Result<Option<ObjectId>, NativeFault>;
    fn queue_service_repaints(
        &mut self,
        context: u64,
        canvas: ObjectId,
    ) -> Result<(), ExecutionError>;
}

impl DisplayDispatchExt for IntMachine {
    fn ui_object(&self, value: Value, class: ClassId) -> Result<ObjectId, NativeFault> {
        if value == Value::Null {
            return Err(NativeFault::Guest(ClassId::NullPointerException));
        }
        let Value::Object(id) = value else {
            return Err(ExecutionError::UnsupportedClassOperation.into());
        };
        let Some(object) = heap_object(&self.objects, id) else {
            return Err(ExecutionError::UnsupportedClassOperation.into());
        };
        if !self
            .program
            .class_environment
            .is_assignable(object.class, class)
        {
            return Err(ExecutionError::UnsupportedClassOperation.into());
        }
        Ok(id)
    }
    fn call_ui(
        &mut self,
        call: UiCall,
        arguments: &[Value],
        services: Option<&dyn SessionServiceHandler>,
    ) -> Result<Option<Value>, NativeFault> {
        let receiver = self.ui_object(
            arguments[0],
            if call == UiCall::GetDisplay {
                self.midp_id(MidpClass::Midlet)
            } else {
                call.owner(&self.program.class_environment)
            },
        )?;
        let ui = self
            .profile
            .ui()
            .ok_or(ExecutionError::UnsupportedClassOperation)?;
        match call {
            UiCall::GetDisplay => {
                if let Some(id) = ui.display {
                    if self
                        .profile_display(id)
                        .is_none_or(|display| display.midlet != receiver)
                    {
                        return Err(ExecutionError::UnsupportedClassOperation.into());
                    }
                    return Ok(Some(Value::Object(id)));
                }
                if self.objects.len() >= self.heap_limits.object_records {
                    return Err(ExecutionError::ObjectLimitExceeded.into());
                }
                self.objects
                    .try_reserve(1)
                    .map_err(|_| ExecutionError::AllocationFailed)?;
                let id = self.available_object_id()?;
                let slot = self
                    .profile
                    .arena_mut()?
                    .insert_display(DisplayProfile { midlet: receiver });
                self.push_non_user_object(ObjectRecord {
                    id,
                    class: self.midp_id(MidpClass::Display),
                    construction_complete: true,
                    body: ObjectBody::ProfileHandle {
                        tag: TAG_DISPLAY,
                        slot,
                    },
                    throwable_trace: None,
                })?;
                self.profile
                    .ui_mut()
                    .ok_or(ExecutionError::InvalidHeapState)?
                    .display = Some(id);
                Ok(Some(Value::Object(id)))
            }
            UiCall::GetCurrent => Ok(Some(ui.current.map_or(Value::Null, Value::Object))),
            UiCall::SetCurrent | UiCall::SetAlert => {
                let next = if call == UiCall::SetAlert {
                    let alert_class = self
                        .program
                        .class_environment
                        .id_for_name(alert::ALERT_NAME)
                        .ok_or(ExecutionError::UnsupportedClassOperation)?;
                    Some(self.ui_object(arguments[1], alert_class)?)
                } else if arguments[1] == Value::Null {
                    None
                } else {
                    Some(self.ui_object(arguments[1], self.midp_id(MidpClass::Displayable))?)
                };
                if next.is_some_and(|id| {
                    !ui.knows_displayable(
                        &self.program.class_environment,
                        &self.objects,
                        self.profile.arena(),
                        id,
                    )
                }) {
                    return Err(ExecutionError::UnsupportedClassOperation.into());
                }
                let return_to = if call == UiCall::SetAlert {
                    Some(self.ui_object(arguments[2], self.midp_id(MidpClass::Displayable))?)
                } else {
                    next.filter(|&id| {
                        alert::is_alert(&self.program.class_environment, &self.objects, id)
                    })
                    .and(ui.current)
                };
                if let Some(id) = return_to {
                    if alert::is_alert(&self.program.class_environment, &self.objects, id) {
                        return Err(NativeFault::Guest(ClassId::IllegalArgumentException));
                    }
                    if !ui.knows_displayable(
                        &self.program.class_environment,
                        &self.objects,
                        self.profile.arena(),
                        id,
                    ) {
                        return Err(ExecutionError::UnsupportedClassOperation.into());
                    }
                }
                let ui = self
                    .profile
                    .ui_mut()
                    .ok_or(ExecutionError::InvalidHeapState)?;
                ui.pending = Some(next);
                ui.pending_alert_return = return_to;
                ui.desired_foreground = next.is_some();
                if self.trace_enabled(TraceCategory::Lcdui) {
                    let target = next
                        .map_or_else(|| "null".to_owned(), |id| self.trace_object_class_name(id));
                    let summary = if call == UiCall::SetAlert {
                        let ret = return_to.map_or_else(
                            || "null".to_owned(),
                            |id| self.trace_object_class_name(id),
                        );
                        format!("Display.setCurrent(alert={target}, next={ret})")
                    } else {
                        format!("Display.setCurrent({target})")
                    };
                    self.record_trace(TraceCategory::Lcdui, None, summary);
                }
                Ok(None)
            }
            UiCall::SetCurrentItem => {
                let item = self.ui_object(arguments[1], self.midp_id(MidpClass::Item))?;
                if let Some(owner) = form::item_owner(&self.objects, item) {
                    let ui = self
                        .profile
                        .ui_mut()
                        .ok_or(ExecutionError::InvalidHeapState)?;
                    ui.pending = Some(Some(owner));
                    ui.pending_alert_return = None;
                    ui.desired_foreground = true;
                    if self.trace_enabled(TraceCategory::Lcdui) {
                        let owner_name = self.trace_object_class_name(owner);
                        self.record_trace(
                            TraceCategory::Lcdui,
                            None,
                            format!("Display.setCurrentItem(form={owner_name})"),
                        );
                    }
                }
                Ok(None)
            }
            UiCall::Width | UiCall::Height => {
                let form = form::get(&self.objects, self.profile.arena(), receiver);
                if !ui.knows_displayable(
                    &self.program.class_environment,
                    &self.objects,
                    self.profile.arena(),
                    receiver,
                ) {
                    return Err(ExecutionError::UnsupportedClassOperation.into());
                }
                let (width, height) = ui.screen.dimensions();
                let size = if call == UiCall::Width {
                    width
                } else {
                    if let Some(form) = form {
                        form::content_height(&self.objects, form, &ui.screen)
                    } else if displayable::is_screen_object(
                        &self.program.class_environment,
                        &self.objects,
                        receiver,
                    ) {
                        let title = displayable::get_title(
                            &self.program,
                            &self.objects,
                            self.profile.arena(),
                            receiver,
                        );
                        form_render::content_height(&ui.screen, form::string(&self.objects, title))
                    } else {
                        ui.canvas(receiver)
                            .map_or(height, |canvas| canvas.dimensions((width, height)).1)
                    }
                };
                Ok(Some(Value::Int(size as i32)))
            }
            UiCall::IsShown => {
                let shown = ui.canvas(receiver).is_some_and(|c| c.shown)
                    || ui.foreground
                        && ui.current == Some(receiver)
                        && (form::get(&self.objects, self.profile.arena(), receiver).is_some()
                            || displayable::is_screen_instance(
                                &self.program.class_environment,
                                &self.objects,
                                receiver,
                            ));
                if !shown && ui.pending.unwrap_or(ui.current) == Some(receiver) {
                    if let Some(ui) = self.profile.ui_mut() {
                        ui.startup_polled_shown = true;
                    }
                }
                Ok(Some(Value::Int(i32::from(shown))))
            }
            UiCall::GetTitle => {
                if !ui.knows_displayable(
                    &self.program.class_environment,
                    &self.objects,
                    self.profile.arena(),
                    receiver,
                ) {
                    return Err(ExecutionError::UnsupportedClassOperation.into());
                }
                Ok(Some(
                    displayable::get_title(
                        &self.program,
                        &self.objects,
                        self.profile.arena(),
                        receiver,
                    )
                    .map_or(Value::Null, Value::Object),
                ))
            }
            UiCall::SetTitle => {
                if !ui.knows_displayable(
                    &self.program.class_environment,
                    &self.objects,
                    self.profile.arena(),
                    receiver,
                ) {
                    return Err(ExecutionError::UnsupportedClassOperation.into());
                }
                let title = if arguments[1] == Value::Null {
                    None
                } else {
                    Some(self.ui_object(arguments[1], ClassId::String)?)
                };
                displayable::set_title(
                    &self.program,
                    &mut self.objects,
                    self.profile.arena_mut()?,
                    receiver,
                    title,
                );
                if displayable::is_screen_object(
                    &self.program.class_environment,
                    &self.objects,
                    receiver,
                ) {
                    if let Some(ui) = self.profile.ui_mut() {
                        let screen = ui.screen_state_mut(receiver);
                        screen.dirty = true;
                        screen.painted_key = None;
                    }
                }
                Ok(None)
            }
            UiCall::GetTicker => {
                if !ui.knows_displayable(
                    &self.program.class_environment,
                    &self.objects,
                    self.profile.arena(),
                    receiver,
                ) {
                    return Err(ExecutionError::UnsupportedClassOperation.into());
                }
                Ok(Some(displayable::get_ticker(
                    &self.program,
                    &self.objects,
                    self.profile.arena(),
                    receiver,
                )))
            }
            UiCall::SetTicker => {
                if !ui.knows_displayable(
                    &self.program.class_environment,
                    &self.objects,
                    self.profile.arena(),
                    receiver,
                ) {
                    return Err(ExecutionError::UnsupportedClassOperation.into());
                }
                let ticker = if arguments[1] == Value::Null {
                    Value::Null
                } else {
                    let ticker_class = displayable::ticker_class(&self.program.class_environment)
                        .ok_or(ExecutionError::UnsupportedClassOperation)?;
                    Value::Object(self.ui_object(arguments[1], ticker_class)?)
                };
                displayable::set_ticker(
                    &self.program,
                    &mut self.objects,
                    self.profile.arena_mut()?,
                    receiver,
                    ticker,
                );
                Ok(None)
            }
            UiCall::AddCommand | UiCall::RemoveCommand | UiCall::SetCommandListener => {
                let argument = if arguments[1] == Value::Null && call != UiCall::AddCommand {
                    None
                } else {
                    Some(self.ui_object(
                        arguments[1],
                        if call == UiCall::SetCommandListener {
                            self.midp_id(MidpClass::CommandListener)
                        } else {
                            self.midp_id(MidpClass::Command)
                        },
                    )?)
                };
                let display = ui.screen.dimensions();
                if let Some(form) =
                    form::get_mut(&self.objects, self.profile.arena_mut()?, receiver)
                {
                    register_command(
                        call,
                        argument,
                        &mut form.commands,
                        &mut form.command_listener,
                    )?;
                } else if displayable::is_screen_object(
                    &self.program.class_environment,
                    &self.objects,
                    receiver,
                ) {
                    let is_alert =
                        alert::is_alert(&self.program.class_environment, &self.objects, receiver);
                    let dismiss = is_alert
                        .then(|| alert::dismiss_command_id(&self.program, &self.static_fields))
                        .flatten();
                    if !(is_alert && dismiss.is_some() && argument == dismiss) {
                        let screen = self
                            .profile
                            .ui_mut()
                            .ok_or(ExecutionError::InvalidHeapState)?
                            .screen_state_mut(receiver);
                        let previous_modal = screen.commands.len() > 1;
                        register_command(
                            call,
                            argument,
                            &mut screen.commands,
                            &mut screen.listener,
                        )?;
                        if is_alert && previous_modal != (screen.commands.len() > 1) {
                            screen.dirty = true;
                        }
                    }
                } else {
                    let canvas = self
                        .profile
                        .ui_mut()
                        .ok_or(ExecutionError::InvalidHeapState)?
                        .canvas_mut(receiver)
                        .ok_or(ExecutionError::UnsupportedClassOperation)?;
                    let count = canvas.commands.len();
                    let had_row = canvas.dimensions(display) != display;
                    register_command(call, argument, &mut canvas.commands, &mut canvas.listener)?;
                    if canvas.shown
                        && canvas.commands.len() != count
                        && (had_row || canvas.dimensions(display) != display)
                    {
                        canvas.repaint_all(display);
                    }
                }
                Ok(None)
            }
            UiCall::GetGameAction | UiCall::GetKeyCode => {
                let Value::Int(code) = arguments[1] else {
                    return Err(ExecutionError::UnsupportedClassOperation.into());
                };
                let result = if call == UiCall::GetGameAction {
                    game_canvas::game_action(code)
                } else {
                    game_canvas::key_code(code)
                };
                result
                    .map(|value| Some(Value::Int(value)))
                    .ok_or(NativeFault::Guest(ClassId::IllegalArgumentException))
            }
            UiCall::GetKeyName => {
                let Value::Int(code) = arguments[1] else {
                    return Err(ExecutionError::UnsupportedClassOperation.into());
                };
                let name = displayable::key_name(code)
                    .ok_or(NativeFault::Guest(ClassId::IllegalArgumentException))?;
                let text = JavaString::from_modified_utf8(name.as_bytes())
                    .map_err(|_| ExecutionError::UnsupportedClassOperation)?;
                let id = self.allocate_string(text, false).map_err(|err| match err {
                    strings::StringFault::Guest(c) => NativeFault::Guest(c),
                    strings::StringFault::Host(h) => NativeFault::Host(h),
                })?;
                Ok(Some(Value::Object(id)))
            }
            UiCall::SetFullScreenMode => {
                let Value::Int(enabled) = arguments[1] else {
                    return Err(ExecutionError::UnsupportedClassOperation.into());
                };
                let ui = self
                    .profile
                    .ui_mut()
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let display = ui.screen.dimensions();
                let canvas = ui
                    .canvas_mut(receiver)
                    .ok_or(ExecutionError::UnsupportedClassOperation)?;
                let previous = canvas.dimensions(display);
                canvas.full_screen = enabled != 0;
                if canvas.shown && canvas.dimensions(display) != previous {
                    canvas.repaint_all(display);
                }
                Ok(None)
            }
            UiCall::Vibrate | UiCall::FlashBacklight => {
                let Value::Int(duration) = arguments[1] else {
                    return Err(ExecutionError::UnsupportedClassOperation.into());
                };
                super::super::invoke_display_feedback(call == UiCall::Vibrate, duration, services)
            }
            UiCall::CallSerially => {
                if arguments[1] == Value::Null {
                    return Ok(None);
                }
                let runnable = self.ui_object(arguments[1], ClassId::Runnable)?;
                let ui = self
                    .profile
                    .ui_mut()
                    .ok_or(ExecutionError::InvalidHeapState)?;
                if ui.serial_runnables.len() >= 256 {
                    return Err(ExecutionError::AllocationFailed.into());
                }
                ui.serial_runnables.push_back(runnable);
                Ok(None)
            }
            UiCall::IsColor => Ok(Some(Value::Int(1))),
            UiCall::NumColors => Ok(Some(Value::Int(16_777_216))),
            UiCall::NumAlphaLevels => Ok(Some(Value::Int(256))),
            UiCall::GetColor => {
                let Value::Int(specifier) = arguments[1] else {
                    return Err(ExecutionError::UnsupportedClassOperation.into());
                };
                let color = match specifier {
                    0 => 0x00ff_ffff,
                    1 => 0x0000_0000,
                    2 => 0x0000_0080,
                    3 => 0x00ff_ffff,
                    4 => 0x0080_8080,
                    5 => 0x0000_0080,
                    _ => return Err(NativeFault::Guest(ClassId::IllegalArgumentException)),
                };
                Ok(Some(Value::Int(color)))
            }
            UiCall::GetBestImageWidth | UiCall::GetBestImageHeight => {
                let Value::Int(image_type) = arguments[1] else {
                    return Err(ExecutionError::UnsupportedClassOperation.into());
                };
                let (width, height) = form_render::best_image_size(&ui.screen, image_type)
                    .ok_or(NativeFault::Guest(ClassId::IllegalArgumentException))?;
                let dim = if call == UiCall::GetBestImageWidth {
                    width
                } else {
                    height
                };
                Ok(Some(Value::Int(dim)))
            }
            UiCall::HasPointerEvents | UiCall::HasPointerMotionEvents => Ok(Some(Value::Int(
                i32::from(services.is_none_or(|service| service.pointer_supported())),
            ))),
            UiCall::IsDoubleBuffered => Ok(Some(Value::Int(1))),
            UiCall::HasRepeatEvents => Ok(Some(Value::Int(i32::from(
                services.is_some_and(|service| service.key_repeat_supported()),
            )))),
            UiCall::ServiceRepaints => Ok(None),
            UiCall::Repaint | UiCall::RepaintRegion => {
                let canvas = ui
                    .canvas(receiver)
                    .ok_or(ExecutionError::UnsupportedClassOperation)?;
                let (width, height) = canvas.dimensions(ui.screen.dimensions());
                let rect = if call == UiCall::Repaint {
                    Some(Rect {
                        origin: Point { x: 0, y: 0 },
                        width,
                        height,
                    })
                } else {
                    clipped_region(arguments, width, height)
                };
                let canvas = self
                    .profile
                    .ui_mut()
                    .ok_or(ExecutionError::InvalidHeapState)?
                    .canvas_mut(receiver)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                if canvas.shown {
                    canvas.dirty = union(canvas.dirty, rect);
                }
                Ok(None)
            }
        }
    }
    fn service_repaints_pending(
        &self,
        arguments: &[Value],
        context: Option<u64>,
    ) -> Result<Option<ObjectId>, NativeFault> {
        let receiver = self.ui_object(arguments[0], self.midp_id(MidpClass::Canvas))?;
        let ui = self
            .profile
            .ui()
            .ok_or(ExecutionError::UnsupportedClassOperation)?;
        let canvas = ui
            .canvas(receiver)
            .ok_or(ExecutionError::UnsupportedClassOperation)?;
        let painting = ui
            .active
            .filter(|active| active.kind == 2 && active.displayable == receiver);
        if painting.is_some_and(|paint| Some(paint.context) == context) {
            // A paint cannot wait for another paint of the same Canvas. Leave
            // its repaint request queued until the current callback returns.
            return Ok(None);
        }
        Ok((canvas.shown && (canvas.dirty.is_some() || painting.is_some())).then_some(receiver))
    }
    fn queue_service_repaints(
        &mut self,
        context: u64,
        canvas: ObjectId,
    ) -> Result<(), ExecutionError> {
        let ui = self
            .profile
            .ui_mut()
            .ok_or(ExecutionError::UnsupportedClassOperation)?;
        if ui
            .service_waiters
            .iter()
            .any(|waiter| waiter.context == context)
            || ui
                .service_batches
                .iter()
                .any(|batch| batch.waiters.iter().any(|waiter| waiter.context == context))
        {
            return Err(ExecutionError::InvalidHeapState);
        }
        let waiter = UiServiceWaiter { context, canvas };
        if ui
            .canvas(canvas)
            .is_some_and(|canvas| canvas.dirty.is_none())
        {
            let active = ui.active.ok_or(ExecutionError::InvalidHeapState)?;
            // The repaint was already dispatched. Wait for the outer paint to finish
            // without taking responsibility for any future repaint requests.
            let paint_context = ui.service_batches.first().map_or(active.context, |batch| {
                batch
                    .parent
                    .filter(|parent| parent.kind == 2 && parent.displayable == canvas)
                    .map_or(batch.paint_context, |parent| parent.context)
            });
            if let Some(batch) = ui
                .service_batches
                .iter_mut()
                .find(|batch| batch.paint_context == paint_context)
            {
                batch
                    .waiters
                    .try_reserve(1)
                    .map_err(|_| ExecutionError::AllocationFailed)?;
                batch.waiters.push(waiter);
            } else {
                ui.service_batches
                    .try_reserve(1)
                    .map_err(|_| ExecutionError::AllocationFailed)?;
                let mut waiters = Vec::new();
                waiters
                    .try_reserve(1)
                    .map_err(|_| ExecutionError::AllocationFailed)?;
                waiters.push(waiter);
                ui.service_batches.insert(
                    0,
                    UiServiceBatch {
                        paint_context,
                        parent: None,
                        waiters,
                    },
                );
            }
            return Ok(());
        }
        ui.service_waiters
            .try_reserve(1)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        ui.service_waiters.push(waiter);
        Ok(())
    }
}

pub(super) fn register_command(
    call: UiCall,
    argument: Option<ObjectId>,
    commands: &mut Vec<ObjectId>,
    listener: &mut Option<ObjectId>,
) -> Result<(), NativeFault> {
    match call {
        UiCall::AddCommand => {
            let command = argument.ok_or(ExecutionError::InvalidHeapState)?;
            if !commands.contains(&command) {
                commands
                    .try_reserve(1)
                    .map_err(|_| ExecutionError::AllocationFailed)?;
                commands.push(command);
            }
        }
        UiCall::RemoveCommand => commands.retain(|id| Some(*id) != argument),
        UiCall::SetCommandListener => *listener = argument,
        _ => unreachable!("command registration"),
    }
    Ok(())
}

pub(crate) trait ScreenGraphicsExt {
    fn validate_screen_graphics(
        &self,
        index: usize,
        _context: Option<u64>,
    ) -> Result<(), ExecutionError>;
}

impl ScreenGraphicsExt for IntMachine {
    fn validate_screen_graphics(
        &self,
        index: usize,
        _context: Option<u64>,
    ) -> Result<(), ExecutionError> {
        let object_id = self.objects[index].id;
        let is_screen = self
            .profile_graphics(object_id)
            .is_some_and(|graphics| matches!(graphics.target, GraphicsTarget::Screen { .. }));
        if !is_screen {
            return Ok(());
        }
        if self.profile.ui().is_some() {
            Ok(())
        } else {
            Err(ExecutionError::UnsupportedClassOperation)
        }
    }
}
