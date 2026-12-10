// SPDX-License-Identifier: GPL-3.0-only

use super::super::*;

impl IntMachine {
    pub(super) fn try_step_call_and_service_op(
        &mut self,
        current: usize,
        instruction: &Instruction,
        reserved_frames: usize,
        owns_monitor: bool,
        mut scheduler: Option<&mut SchedulerInstructionContext<'_, '_>>,
    ) -> Option<Step> {
        if let Op::Call(target) = instruction.op {
            let callee = &self.program.methods[target];
            if !callee.is_static && !callee.constructor {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Some(Step::Failed(ExecutionError::UnsupportedClassOperation));
            }
            if let Some(call) = ui::builtin_call(
                &self.program.methods[target],
                &self.program.class_environment,
            ) {
                let context_id = scheduler.as_ref().map(|context| context.thread_id);
                let services = scheduler.and_then(|context| context.session_services.as_deref());
                return Some(self.step_lcdui(
                    current,
                    LcduiCall::Ui(call),
                    instruction.pc,
                    owns_monitor,
                    context_id,
                    services,
                ));
            }
            if let Some(operation) = self.program.methods[target].native_hook {
                return Some(self.begin_host_call(current, target, operation, instruction.pc));
            }
            if self.frames.len().saturating_add(reserved_frames) >= MAX_FRAMES {
                self.outcome = MachineOutcome::Failed(ExecutionError::CallDepthExceeded);
                return Some(Step::Failed(ExecutionError::CallDepthExceeded));
            }
            let callee = &self.program.methods[target];
            let receiver_count = usize::from(callee.constructor);
            let argument_count = callee.parameters.len();
            let needed = receiver_count + argument_count;
            let start = self.frames[current]
                .stack
                .len()
                .checked_sub(needed)
                .expect("validated invocation stack");
            let receiver = if callee.constructor {
                Some(self.frames[current].stack[start])
            } else {
                None
            };
            if let Some(Value::UninitializedObject(id)) = receiver {
                let valid_receiver = heap_object(&self.objects, id).is_some_and(|object| {
                    !object.construction_complete
                        && self
                            .program
                            .class_environment
                            .is_assignable(object.class, callee.owner)
                });
                if !valid_receiver {
                    self.outcome =
                        MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                    return Some(Step::Failed(ExecutionError::UnsupportedClassOperation));
                }
            } else if receiver.is_some() {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Some(Step::Failed(ExecutionError::UnsupportedClassOperation));
            }
            let arguments_start = start + receiver_count;
            if self.frames[current].stack[arguments_start..]
                .iter()
                .zip(&callee.parameters)
                .any(|(value, expected)| {
                    !runtime_value_assignable(
                        *value,
                        *expected,
                        &self.program.class_environment,
                        &self.objects,
                    )
                })
            {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Some(Step::Failed(ExecutionError::UnsupportedClassOperation));
            }
            let need_trace =
                callee.constructor && self.program.class_environment.is_throwable(callee.owner);
            let callee_owner = callee.owner;
            let trace_capture = if need_trace {
                let Some(Value::UninitializedObject(id)) = receiver else {
                    unreachable!("verified exception constructor receiver")
                };
                let object = heap_object(&self.objects, id)
                    .expect("exception constructor allocation exists");
                if object.class == callee_owner && object.throwable_trace.is_none() {
                    debug_assert!(!object.construction_complete);
                    Some((id, self.creation_trace(instruction.pc)))
                } else {
                    None
                }
            } else {
                None
            };
            if uses_implicit_monitor(callee) {
                if let Some(context) = scheduler {
                    if self.frames.try_reserve(1).is_err() {
                        return Some(Step::Failed(ExecutionError::AllocationFailed));
                    }
                    match self.enter_static_monitor(current, callee_owner, context) {
                        Ok(Some(id)) => return Some(Step::MonitorBlocked(id)),
                        Ok(None) => {}
                        Err(reason) => return Some(Step::Failed(reason)),
                    }
                }
            }
            let scratch = self.frame_scratch.pop();
            let callee_frame = IntFrame::new_with_scratch(
                target,
                &self.program.methods[target],
                receiver,
                &self.frames[current].stack[arguments_start..],
                Some(instruction.pc),
                scratch,
            );
            // No caller state changes until the depth/argument/frame preflight
            // and callee frame construction have succeeded.
            if let Some((id, trace)) = trace_capture {
                heap_object_mut(&mut self.objects, id)
                    .expect("live object")
                    .throwable_trace = Some(trace.into_boxed_slice());
            }
            self.frames[current].position += 1;
            self.frames[current].stack.truncate(start);
            self.frames.push(callee_frame);
            return Some(Step::Advanced { next_pc: self.pc() });
        }
        if let Op::ProfileCall(ProfileCall::MidletNotify(notification, owner)) = instruction.op {
            let receiver = self.frames[current]
                .stack
                .last()
                .copied()
                .expect("verified receiver");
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
                .and_then(|services| services.notify_midlet(notification));
            if let Err(error) = result {
                self.outcome = MachineOutcome::Failed(error);
                return Some(Step::Failed(error));
            }
            self.frames[current].stack.pop();
            self.frames[current].position += 1;
            return Some(Step::Advanced { next_pc: self.pc() });
        }
        if let Op::ProfileCall(ProfileCall::MidletAppProperty(owner)) = instruction.op {
            let start = self.frames[current]
                .stack
                .len()
                .checked_sub(2)
                .expect("verified MIDlet.getAppProperty operands");
            let receiver = self.frames[current].stack[start];
            let key = self.frames[current].stack[start + 1];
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
                                crate::class_library::string::StringError::AllocationFailed => {
                                    ExecutionError::AllocationFailed
                                }
                                crate::class_library::string::StringError::LimitExceeded => {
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
            let frame = &mut self.frames[current];
            frame.stack.truncate(start);
            frame.stack.push(value);
            frame.position += 1;
            return Some(Step::Advanced { next_pc: self.pc() });
        }
        if let Op::ProfileCall(ProfileCall::MidletPlatformRequest(owner)) = instruction.op {
            let start = self.frames[current]
                .stack
                .len()
                .checked_sub(2)
                .expect("verified MIDlet.platformRequest operands");
            let receiver = self.frames[current].stack[start];
            let url = self.frames[current].stack[start + 1];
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
            let frame = &mut self.frames[current];
            frame.stack.truncate(start);
            frame.stack.push(Value::Int(i32::from(
                disposition == kilox_host::PlatformRequestDisposition::AfterMidletExit,
            )));
            frame.position += 1;
            return Some(Step::Advanced { next_pc: self.pc() });
        }
        if instruction.op == Op::CurrentTimeMillis {
            let millis = scheduler
                .as_ref()
                .and_then(|context| context.session_services.as_deref())
                .and_then(SessionServiceHandler::current_time_millis);
            let Some(millis) = millis else {
                self.outcome = MachineOutcome::Failed(ExecutionError::SessionServiceUnavailable);
                return Some(Step::Failed(ExecutionError::SessionServiceUnavailable));
            };
            let frame = &mut self.frames[current];
            frame.stack.push(Value::Long(millis));
            frame.position += 1;
            return Some(Step::Advanced { next_pc: self.pc() });
        }
        if instruction.op == Op::SystemGc {
            let (contexts, monitors, active_monitors) =
                scheduler.map_or((&[][..], &mut [][..], None), |context| {
                    (
                        context.contexts,
                        &mut *context.monitors,
                        Some(&mut *context.active_monitors),
                    )
                });
            let plan = match self.plan_collection(contexts, monitors) {
                Ok(plan) => plan,
                Err(reason) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Some(Step::Failed(reason));
                }
            };
            if plan.reclaimed > 0 {
                self.apply_collection(plan, monitors, active_monitors);
            }
            self.frames[current].position += 1;
            return Some(Step::Advanced { next_pc: self.pc() });
        }
        if let Op::NativeCall(id) = instruction.op {
            let services = scheduler
                .as_mut()
                .and_then(|context| context.reborrowed_session_services());
            match natives::invoke(id, self, current, services) {
                Ok(result) => {
                    let frame = &mut self.frames[current];
                    if let Some(value) = result {
                        frame.stack.push(value);
                    }
                    frame.position += 1;
                    return Some(Step::Advanced { next_pc: self.pc() });
                }
                Err(NativeFault::Guest(class)) => {
                    return Some(self.throw_implicit_exception(
                        class,
                        instruction.pc,
                        owns_monitor,
                    ));
                }
                Err(NativeFault::Host(reason)) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Some(Step::Failed(reason));
                }
            }
        }
        if let Op::SessionCall(service) = instruction.op {
            let Some(context) = scheduler.as_mut() else {
                self.outcome = MachineOutcome::Failed(ExecutionError::SessionServiceUnavailable);
                return Some(Step::Failed(ExecutionError::SessionServiceUnavailable));
            };
            let Some(handler) = context.session_services.as_deref_mut() else {
                self.outcome = MachineOutcome::Failed(ExecutionError::SessionServiceUnavailable);
                return Some(Step::Failed(ExecutionError::SessionServiceUnavailable));
            };
            if service == SessionService::HostEcho {
                return Some(self.register_host_call(current, HostOperation::Echo, instruction.pc));
            }
            let frame = &mut self.frames[current];
            let start = frame.stack.len() - service.argument_count();
            let mut arguments = [0; 3];
            for (argument, value) in arguments.iter_mut().zip(&frame.stack[start..]) {
                let Value::Int(value) = value else {
                    unreachable!("validated session service argument");
                };
                *argument = *value;
            }
            let (value, blocked) = match handler.call(service, arguments) {
                Ok(SessionCallOutcome::Returned(value)) => (value, None),
                Ok(SessionCallOutcome::DelayUntil(deadline)) => {
                    let sequence = *context.next_timer_sequence;
                    let Some(next) = sequence.checked_add(1) else {
                        self.outcome =
                            MachineOutcome::Failed(ExecutionError::SessionServiceRejected);
                        return Some(Step::Failed(ExecutionError::SessionServiceRejected));
                    };
                    *context.next_timer_sequence = next;
                    (0, Some(Step::TimerBlocked { deadline, sequence }))
                }
                Err(reason) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Some(Step::Failed(reason));
                }
            };
            frame.stack.truncate(start);
            frame.stack.push(Value::Int(value));
            frame.position += 1;
            return Some(blocked.unwrap_or_else(|| Step::Advanced { next_pc: self.pc() }));
        }
        if let Op::CallInstance(site_id) = instruction.op {
            let (start, receiver, receiver_id, target) = {
                let Some(site) = self.program.call_sites.get(site_id) else {
                    self.outcome =
                        MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                    return Some(Step::Failed(ExecutionError::UnsupportedClassOperation));
                };
                let needed = site.parameters.len() + 1;
                let start = self.frames[current]
                    .stack
                    .len()
                    .checked_sub(needed)
                    .expect("verified instance call stack");
                let receiver = self.frames[current].stack[start];
                let Value::Object(receiver_id) = receiver else {
                    if receiver == Value::Null {
                        return Some(self.throw_implicit_exception(
                            ClassId::NullPointerException,
                            instruction.pc,
                            owns_monitor,
                        ));
                    }
                    self.outcome =
                        MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                    return Some(Step::Failed(ExecutionError::UnsupportedClassOperation));
                };
                let Some(object) = heap_object(&self.objects, receiver_id) else {
                    self.outcome =
                        MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                    return Some(Step::Failed(ExecutionError::UnsupportedClassOperation));
                };
                let assignable = self
                    .program
                    .class_environment
                    .is_assignable(object.class, site.owner);
                let target = assignable
                    .then(|| resolve_instance_target(&self.program, site, object.class))
                    .flatten();
                let Some(target) = target else {
                    if site.kind == CallKind::Interface {
                        // CLDC 1.1 uses the nearest supported superclass of a linkage error.
                        return Some(self.throw_implicit_exception(
                            ClassId::Error,
                            instruction.pc,
                            owns_monitor,
                        ));
                    }
                    self.outcome =
                        MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                    return Some(Step::Failed(ExecutionError::UnsupportedClassOperation));
                };
                let callee = &self.program.methods[target];
                let arguments = &self.frames[current].stack[start + 1..];
                if callee.is_static
                    || callee.constructor
                    || callee.name != site.name
                    || callee.descriptor != site.descriptor
                    || arguments.len() != callee.parameters.len()
                    || arguments
                        .iter()
                        .zip(&callee.parameters)
                        .any(|(value, expected)| {
                            !runtime_value_assignable(
                                *value,
                                *expected,
                                &self.program.class_environment,
                                &self.objects,
                            )
                        })
                {
                    self.outcome =
                        MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                    return Some(Step::Failed(ExecutionError::UnsupportedClassOperation));
                }
                (start, receiver, receiver_id, target)
            };
            if let Some(call) = ui::builtin_call(
                &self.program.methods[target],
                &self.program.class_environment,
            ) {
                let context_id = scheduler.as_ref().map(|context| context.thread_id);
                let services = scheduler.and_then(|context| context.session_services.as_deref());
                return Some(self.step_lcdui(
                    current,
                    LcduiCall::Ui(call),
                    instruction.pc,
                    owns_monitor,
                    context_id,
                    services,
                ));
            }
            if let Some(call) = byte_io::native_call(&self.program.methods[target]) {
                return Some(self.step_byte_io(current, call, instruction.pc, owns_monitor));
            }
            if let Some(call) = http_connection::native_call(
                &self.program.methods[target],
                &self.program.class_environment,
            ) {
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
            if self.frames.len().saturating_add(reserved_frames) >= MAX_FRAMES {
                self.outcome = MachineOutcome::Failed(ExecutionError::CallDepthExceeded);
                return Some(Step::Failed(ExecutionError::CallDepthExceeded));
            }
            if self.frames.try_reserve(1).is_err() {
                self.outcome = MachineOutcome::Failed(ExecutionError::AllocationFailed);
                return Some(Step::Failed(ExecutionError::AllocationFailed));
            }
            if uses_implicit_monitor(&self.program.methods[target]) {
                if let Some(context) = scheduler {
                    match self.acquire_monitor(current, receiver_id, context) {
                        Ok(true) => {}
                        Ok(false) => return Some(Step::MonitorBlocked(receiver_id)),
                        Err(reason) => {
                            self.outcome = MachineOutcome::Failed(reason);
                            return Some(Step::Failed(reason));
                        }
                    }
                }
            }
            let scratch = self.frame_scratch.pop();
            let callee_frame = IntFrame::new_with_scratch(
                target,
                &self.program.methods[target],
                Some(receiver),
                &self.frames[current].stack[start + 1..],
                Some(instruction.pc),
                scratch,
            );
            self.frames[current].position += 1;
            self.frames[current].stack.truncate(start);
            self.frames.push(callee_frame);
            return Some(Step::Advanced { next_pc: self.pc() });
        }
        None
    }
}
