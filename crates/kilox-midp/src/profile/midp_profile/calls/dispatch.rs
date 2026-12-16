// SPDX-License-Identifier: GPL-3.0-only

use super::MidpCall;
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::midp_net_rms::http_connection;
use crate::profile::midp_ui::{command, ui, CommandCall, LcduiCall};
use crate::profile::vm::*;
use kilox_vm::class_library::string::JavaString;
use kilox_vm::execution::cldc::strings::StringFault;

pub(crate) fn invoke_call(
    id: ProfileCallId,
    machine: &mut IntMachine,
    current: usize,
    instruction: &Instruction,
    reserved_frames: usize,
    owns_monitor: bool,
    scheduler: Option<&mut SchedulerInstructionContext<'_, '_>>,
) -> Step {
    let call = machine
        .program
        .class_environment
        .profile_call(id)
        .and_then(ProfileCallSpec::operation::<MidpCall>);
    if let Some(step) = call.and_then(|call| {
        machine.step_midp_call(
            call,
            current,
            instruction,
            reserved_frames,
            owns_monitor,
            scheduler,
        )
    }) {
        return step;
    }
    let reason = ExecutionError::InvalidHeapState;
    machine.outcome = MachineOutcome::Failed(reason);
    Step::Failed(reason)
}

pub(crate) trait ProfileCallDispatchExt {
    fn step_midp_call(
        &mut self,
        operation: MidpCall,
        current: usize,
        instruction: &Instruction,
        reserved_frames: usize,
        owns_monitor: bool,
        scheduler: Option<&mut SchedulerInstructionContext<'_, '_>>,
    ) -> Option<Step>;
}

impl ProfileCallDispatchExt for IntMachine {
    fn step_midp_call(
        &mut self,
        operation: MidpCall,
        current: usize,
        instruction: &Instruction,
        reserved_frames: usize,
        owns_monitor: bool,
        mut scheduler: Option<&mut SchedulerInstructionContext<'_, '_>>,
    ) -> Option<Step> {
        if operation == MidpCall::GameCanvasInit {
            return Some(match self.initialize_game_canvas(current) {
                Ok(()) => {
                    self.frames[current].position += 1;
                    Step::Advanced { next_pc: self.pc() }
                }
                Err(error) => {
                    self.outcome = MachineOutcome::Failed(error);
                    Step::Failed(error)
                }
            });
        }
        if let MidpCall::GameCanvas(call) = operation {
            return Some(self.step_game_canvas(
                current,
                call,
                instruction.pc,
                owns_monitor,
                scheduler.as_ref().map(|c| c.thread_id),
            ));
        }
        if let MidpCall::Form(call) = operation {
            let services = scheduler
                .as_ref()
                .and_then(|context| context.session_services.as_deref());
            return Some(self.step_form(current, call, instruction.pc, owns_monitor, services));
        }
        if let MidpCall::Media(call) = operation {
            let services = scheduler
                .as_ref()
                .and_then(|context| context.session_services.as_deref());
            return Some(self.step_media(current, call, instruction.pc, owns_monitor, services));
        }
        if let MidpCall::RmsCall(call) = operation {
            return Some(self.step_rms(
                current,
                call,
                instruction.pc,
                owns_monitor,
                reserved_frames,
                scheduler,
            ));
        }
        if let MidpCall::CommandInit(constructor) = operation {
            match self.initialize_command(current, constructor) {
                Ok(()) => {
                    self.frames[current].position += 1;
                    return Some(Step::Advanced { next_pc: self.pc() });
                }
                Err(command::CommandFault::Guest(class)) => {
                    return Some(self.throw_implicit_exception(
                        class,
                        instruction.pc,
                        owns_monitor,
                    ));
                }
                Err(command::CommandFault::Host(reason)) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Some(Step::Failed(reason));
                }
            }
        }
        if let MidpCall::CommandCall(call) = operation {
            return Some(self.step_command(current, call, instruction.pc, owns_monitor));
        }
        if let MidpCall::HttpCall(call) = operation {
            let services = scheduler
                .as_mut()
                .and_then(|context| context.reborrowed_session_services());
            return Some(http_connection::step(
                self,
                call,
                current,
                instruction.pc,
                owns_monitor,
                services,
            ));
        }
        if let MidpCall::Lcdui(call) = operation {
            let context_id = scheduler.as_ref().map(|context| context.thread_id);
            let services = scheduler.and_then(|context| context.session_services.as_deref());
            return Some(self.step_lcdui(
                current,
                call,
                instruction.pc,
                owns_monitor,
                context_id,
                services,
            ));
        }
        if let MidpCall::MidletNotify(notification, owner) = operation {
            let mut args = [Value::Null; 1];
            let Ok(start) = self.frame_stack_args(current, 1, &mut args) else {
                let reason = ExecutionError::InvalidHeapState;
                self.outcome = MachineOutcome::Failed(reason);
                return Some(Step::Failed(reason));
            };
            let receiver = args[0];
            if receiver == Value::Null {
                return Some(self.throw_implicit_exception(
                    ClassId::NullPointerException,
                    instruction.pc,
                    owns_monitor,
                ));
            }
            let valid_receiver = match receiver {
                // Constructor launch reserves the sole admitted MIDlet as object 1.
                Value::Object(ObjectId(1)) => {
                    heap_object(&self.objects, ObjectId(1)).is_some_and(|object| {
                        self.program
                            .class_environment
                            .is_assignable(object.class, owner)
                            && self
                                .program
                                .class_environment
                                .is_class_assignable(object.class, self.midp_id(MidpClass::Midlet))
                    })
                }
                _ => false,
            };
            if !valid_receiver {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Some(Step::Failed(ExecutionError::UnsupportedClassOperation));
            }
            let result = scheduler
                .as_mut()
                .and_then(|context| context.session_services.as_deref_mut())
                .ok_or(ExecutionError::SessionServiceUnavailable)
                .and_then(|services| services.notify_application(notification));
            if let Err(error) = result {
                self.outcome = MachineOutcome::Failed(error);
                return Some(Step::Failed(error));
            }
            if let Err(reason) = self.finish_stack_call(current, start, None) {
                return Some(self.fail_step(reason));
            }
            return Some(Step::Advanced { next_pc: self.pc() });
        }
        if let MidpCall::MidletAppProperty(owner) = operation {
            let mut args = [Value::Null; 2];
            let Ok(start) = self.frame_stack_args(current, 2, &mut args) else {
                let reason = ExecutionError::InvalidHeapState;
                self.outcome = MachineOutcome::Failed(reason);
                return Some(Step::Failed(reason));
            };
            let [receiver, key] = args;
            if receiver == Value::Null {
                return Some(self.throw_implicit_exception(
                    ClassId::NullPointerException,
                    instruction.pc,
                    owns_monitor,
                ));
            }
            let receiver_is_midlet = match receiver {
                Value::Object(id) => heap_object(&self.objects, id).is_some_and(|object| {
                    self.program
                        .class_environment
                        .is_assignable(object.class, owner)
                        && self
                            .program
                            .class_environment
                            .is_class_assignable(object.class, self.midp_id(MidpClass::Midlet))
                }),
                _ => false,
            };
            if !receiver_is_midlet {
                self.outcome = MachineOutcome::Failed(ExecutionError::InvalidHeapState);
                return Some(Step::Failed(ExecutionError::InvalidHeapState));
            }
            if key == Value::Null {
                return Some(self.throw_implicit_exception(
                    ClassId::NullPointerException,
                    instruction.pc,
                    owns_monitor,
                ));
            }
            let property = match self.string_value(key) {
                Ok(key) => scheduler
                    .as_deref()
                    .and_then(|context| context.session_services.as_deref())
                    .ok_or(ExecutionError::SessionServiceUnavailable)
                    .and_then(|services| {
                        let Some(value) = services.app_property(key.as_units()) else {
                            return Ok(None);
                        };
                        let unit_count = value.encode_utf16().count();
                        let mut units = Vec::new();
                        units
                            .try_reserve_exact(unit_count)
                            .map_err(|_| ExecutionError::AllocationFailed)?;
                        units.extend(value.encode_utf16());
                        JavaString::from_owned_units(units)
                            .map(Some)
                            .map_err(|error| match error {
                                kilox_vm::class_library::string::StringError::AllocationFailed => {
                                    ExecutionError::AllocationFailed
                                }
                                kilox_vm::class_library::string::StringError::LimitExceeded => {
                                    ExecutionError::StringLimitExceeded
                                }
                                _ => ExecutionError::InvalidHeapState,
                            })
                    }),
                Err(StringFault::Guest(class)) => {
                    return Some(self.throw_implicit_exception(
                        class,
                        instruction.pc,
                        owns_monitor,
                    ));
                }
                Err(StringFault::Host(reason)) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Some(Step::Failed(reason));
                }
            };
            let result = match property {
                Ok(Some(value)) => self.allocate_string(value, false).map(Value::Object),
                Ok(None) => Ok(Value::Null),
                Err(reason) => Err(StringFault::Host(reason)),
            };
            let value = match result {
                Ok(value) => value,
                Err(StringFault::Guest(class)) => {
                    return Some(self.throw_implicit_exception(
                        class,
                        instruction.pc,
                        owns_monitor,
                    ));
                }
                Err(StringFault::Host(reason)) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Some(Step::Failed(reason));
                }
            };
            if self.trace_enabled(TraceCategory::Property) {
                let key_text = self
                    .trace_value_string_preview(key)
                    .unwrap_or_else(|| "<non-string>".to_owned());
                let val_text = match value {
                    Value::Null => "null".to_owned(),
                    _ => self
                        .trace_value_string_preview(value)
                        .map_or_else(|| "<obj>".to_owned(), |s| format!("\"{s}\"")),
                };
                self.record_trace_at_frame(
                    TraceCategory::Property,
                    current,
                    Some(instruction.pc),
                    format!("MIDlet.getAppProperty(\"{key_text}\") -> {val_text}"),
                );
            }
            if let Err(reason) = self.finish_stack_call(current, start, Some(value)) {
                return Some(self.fail_step(reason));
            }
            return Some(Step::Advanced { next_pc: self.pc() });
        }
        if let MidpCall::MidletPlatformRequest(owner) = operation {
            let mut args = [Value::Null; 2];
            let Ok(start) = self.frame_stack_args(current, 2, &mut args) else {
                let reason = ExecutionError::InvalidHeapState;
                self.outcome = MachineOutcome::Failed(reason);
                return Some(Step::Failed(reason));
            };
            let [receiver, url] = args;
            if receiver == Value::Null {
                return Some(self.throw_implicit_exception(
                    ClassId::NullPointerException,
                    instruction.pc,
                    owns_monitor,
                ));
            }
            let receiver_is_midlet = match receiver {
                Value::Object(id) => heap_object(&self.objects, id).is_some_and(|object| {
                    self.program
                        .class_environment
                        .is_assignable(object.class, owner)
                        && self
                            .program
                            .class_environment
                            .is_class_assignable(object.class, self.midp_id(MidpClass::Midlet))
                }),
                _ => false,
            };
            if !receiver_is_midlet {
                self.outcome = MachineOutcome::Failed(ExecutionError::InvalidHeapState);
                return Some(Step::Failed(ExecutionError::InvalidHeapState));
            }
            if url == Value::Null {
                return Some(self.throw_implicit_exception(
                    ClassId::NullPointerException,
                    instruction.pc,
                    owns_monitor,
                ));
            }
            let disposition = match self.string_value(url) {
                Ok(url) => scheduler
                    .as_mut()
                    .and_then(|context| context.session_services.as_deref_mut())
                    .ok_or(ExecutionError::SessionServiceUnavailable)
                    .and_then(|services| services.platform_request(url.as_units())),
                Err(StringFault::Guest(class)) => {
                    return Some(self.throw_implicit_exception(
                        class,
                        instruction.pc,
                        owns_monitor,
                    ));
                }
                Err(StringFault::Host(reason)) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Some(Step::Failed(reason));
                }
            };
            let disposition = match disposition {
                Ok(Some(disposition)) => disposition,
                Ok(None) => {
                    return Some(self.throw_implicit_exception(
                        self.midp_id(MidpClass::ConnectionNotFoundException),
                        instruction.pc,
                        owns_monitor,
                    ));
                }
                Err(reason) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Some(Step::Failed(reason));
                }
            };
            let result = Value::Int(i32::from(
                disposition == kilox_host::PlatformRequestDisposition::AfterMidletExit,
            ));
            if let Err(reason) = self.finish_stack_call(current, start, Some(result)) {
                return Some(self.fail_step(reason));
            }
            return Some(Step::Advanced { next_pc: self.pc() });
        }
        None
    }
}

pub(crate) trait LcduiStepExt {
    fn step_lcdui(
        &mut self,
        current: usize,
        call: LcduiCall,
        pc: usize,
        owns_monitor: bool,
        context_id: Option<u64>,
        services: Option<&dyn SessionServiceHandler>,
    ) -> Step;
    fn step_command(
        &mut self,
        current: usize,
        call: CommandCall,
        pc: usize,
        owns_monitor: bool,
    ) -> Step;
}

impl LcduiStepExt for IntMachine {
    fn step_lcdui(
        &mut self,
        current: usize,
        call: LcduiCall,
        pc: usize,
        owns_monitor: bool,
        context_id: Option<u64>,
        services: Option<&dyn SessionServiceHandler>,
    ) -> Step {
        let count = call.parameters().len() + usize::from(!call.is_static());
        if let Some(midp) = self.profile.midp_mut() {
            match call {
                LcduiCall::GetRgb => {
                    midp.perf_stats.get_rgb_calls = midp.perf_stats.get_rgb_calls.saturating_add(1);
                }
                LcduiCall::DrawRgb => {
                    midp.perf_stats.draw_rgb_calls =
                        midp.perf_stats.draw_rgb_calls.saturating_add(1);
                }
                _ => {}
            }
        }
        let mut arguments = [Value::Null; 64];
        let start = match self.frame_stack_args(current, count, &mut arguments) {
            Ok(start) => start,
            Err(reason) => return self.fail_step(reason),
        };
        if call == LcduiCall::Ui(ui::UiCall::ServiceRepaints) {
            match self.service_repaints_pending(&arguments[..count], context_id) {
                Ok(Some(canvas)) => {
                    let Some(context) = context_id.filter(|_| services.is_some()) else {
                        let reason = if context_id.is_none() {
                            ExecutionError::SchedulerContextRequired
                        } else {
                            ExecutionError::UnsupportedClassOperation
                        };
                        self.outcome = MachineOutcome::Failed(reason);
                        return Step::Failed(reason);
                    };
                    if let Err(reason) = self.queue_service_repaints(context, canvas) {
                        self.outcome = MachineOutcome::Failed(reason);
                        return Step::Failed(reason);
                    }
                    if let Err(reason) = self.finish_stack_call(current, start, None) {
                        return self.fail_step(reason);
                    }
                    return Step::Advanced { next_pc: self.pc() };
                }
                Ok(None) => {}
                Err(NativeFault::Guest(exception)) => {
                    return self.throw_implicit_exception(exception, pc, owns_monitor);
                }
                Err(NativeFault::Host(reason)) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
                Err(_) => {
                    let reason = ExecutionError::InvalidHeapState;
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            }
        }
        let caller = self.program.methods[self.frames[current].method].owner;
        let result = match self.call_lcdui_with_services(
            call,
            &arguments[..count],
            context_id,
            caller,
            services,
        ) {
            Ok(result) => result,
            Err(NativeFault::Guest(exception)) => {
                return self.throw_implicit_exception(exception, pc, owns_monitor);
            }
            Err(NativeFault::Host(reason)) => {
                self.outcome = MachineOutcome::Failed(reason);
                return Step::Failed(reason);
            }
            Err(_) => {
                let reason = ExecutionError::InvalidHeapState;
                self.outcome = MachineOutcome::Failed(reason);
                return Step::Failed(reason);
            }
        };
        if let Err(reason) = self.finish_stack_call(current, start, result) {
            return self.fail_step(reason);
        }
        Step::Advanced { next_pc: self.pc() }
    }
    fn step_command(
        &mut self,
        current: usize,
        call: CommandCall,
        pc: usize,
        owns_monitor: bool,
    ) -> Step {
        let mut arguments = [Value::Null; 1];
        let start = match self.frame_stack_args(current, 1, &mut arguments) {
            Ok(start) => start,
            Err(reason) => return self.fail_step(reason),
        };
        match self.call_command(call, &arguments) {
            Ok(Some(value)) => {
                if let Err(reason) = self.finish_stack_call(current, start, Some(value)) {
                    return self.fail_step(reason);
                }
                Step::Advanced { next_pc: self.pc() }
            }
            Ok(None) => {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                Step::Failed(ExecutionError::UnsupportedClassOperation)
            }
            Err(command::CommandFault::Guest(class)) => {
                self.throw_implicit_exception(class, pc, owns_monitor)
            }
            Err(command::CommandFault::Host(reason)) => {
                self.outcome = MachineOutcome::Failed(reason);
                Step::Failed(reason)
            }
        }
    }
}
