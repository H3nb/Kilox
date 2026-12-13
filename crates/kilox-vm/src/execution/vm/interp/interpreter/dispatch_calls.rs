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
    ) -> Result<Option<Step>, ExecutionError> {
        if let Op::Call(target) = instruction.op {
            let callee = &self.program.methods[target];
            if !callee.is_static && !callee.constructor {
                return Err(ExecutionError::UnsupportedClassOperation);
            }
            if let Some(id) = self
                .program
                .direct_profile_call(&self.program.methods[target])
            {
                if let Some(invoke) = self.profile.invoke_call() {
                    return Ok(Some(invoke(
                        id,
                        self,
                        current,
                        instruction,
                        reserved_frames,
                        owns_monitor,
                        scheduler,
                    )));
                }
            }
            if let Some(operation) = self.program.methods[target].native_hook {
                return Ok(Some(self.begin_host_call(
                    current,
                    target,
                    operation,
                    instruction.pc,
                )));
            }
            if self.frames.len().saturating_add(reserved_frames) >= MAX_FRAMES {
                return Err(ExecutionError::CallDepthExceeded);
            }
            let callee = &self.program.methods[target];
            let receiver_count = usize::from(callee.constructor);
            let argument_count = callee.parameters.len();
            let needed = receiver_count + argument_count;
            let start = self.frames[current].stack.len().checked_sub(needed).ok_or(
                ExecutionError::InternalInvariant("validated invocation stack"),
            )?;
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
                    return Err(ExecutionError::UnsupportedClassOperation);
                }
            } else if receiver.is_some() {
                return Err(ExecutionError::UnsupportedClassOperation);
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
                return Err(ExecutionError::UnsupportedClassOperation);
            }
            let need_trace =
                callee.constructor && self.program.class_environment.is_throwable(callee.owner);
            let callee_owner = callee.owner;
            let trace_capture = if need_trace {
                let Some(Value::UninitializedObject(id)) = receiver else {
                    unreachable!("verified exception constructor receiver")
                };
                let object = heap_object(&self.objects, id).ok_or(
                    ExecutionError::InternalInvariant("exception constructor allocation exists"),
                )?;
                if object.class == callee_owner && object.throwable_trace.is_none() {
                    debug_assert!(!object.construction_complete);
                    Some((id, self.creation_trace(instruction.pc)?))
                } else {
                    None
                }
            } else {
                None
            };
            if uses_implicit_monitor(callee) {
                if let Some(context) = scheduler {
                    if self.frames.try_reserve(1).is_err() {
                        return Ok(Some(Step::Failed(ExecutionError::AllocationFailed)));
                    }
                    match self.enter_static_monitor(current, callee_owner, context) {
                        Ok(Some(id)) => return Ok(Some(Step::MonitorBlocked(id))),
                        Ok(None) => {}
                        Err(reason) => return Ok(Some(Step::Failed(reason))),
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
                    .ok_or(ExecutionError::InternalInvariant("live object"))?
                    .throwable_trace = Some(trace.into_boxed_slice());
            }
            self.frames[current].position += 1;
            self.frames[current].stack.truncate(start);
            self.frames.push(callee_frame);
            return Ok(Some(Step::Advanced { next_pc: self.pc() }));
        }

        if instruction.op == Op::CurrentTimeMillis {
            let millis = scheduler
                .as_ref()
                .and_then(|context| context.session_services.as_deref())
                .and_then(SessionServiceHandler::current_time_millis);
            let Some(millis) = millis else {
                return Err(ExecutionError::SessionServiceUnavailable);
            };
            let frame = &mut self.frames[current];
            frame.stack.push(Value::Long(millis));
            frame.position += 1;
            return Ok(Some(Step::Advanced { next_pc: self.pc() }));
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
                    return Err(reason);
                }
            };
            if plan.reclaimed > 0 {
                self.apply_collection(plan, monitors, active_monitors);
            } else {
                self.recycle_collection_plan(plan);
            }
            self.frames[current].position += 1;
            return Ok(Some(Step::Advanced { next_pc: self.pc() }));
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
                    return Ok(Some(Step::Advanced { next_pc: self.pc() }));
                }
                Err(NativeFault::Guest(class)) => {
                    return Ok(Some(self.throw_implicit_exception(
                        class,
                        instruction.pc,
                        owns_monitor,
                    )));
                }
                Err(NativeFault::Host(reason)) => {
                    return Err(reason);
                }
            }
        }
        if let Op::SessionCall(service) = instruction.op {
            let Some(context) = scheduler.as_mut() else {
                return Err(ExecutionError::SessionServiceUnavailable);
            };
            let Some(handler) = context.session_services.as_deref_mut() else {
                return Err(ExecutionError::SessionServiceUnavailable);
            };
            if service == SessionService::HostEcho {
                return Ok(Some(self.register_host_call(
                    current,
                    HostOperation::Echo,
                    instruction.pc,
                )));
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
                        return Err(ExecutionError::SessionServiceRejected);
                    };
                    *context.next_timer_sequence = next;
                    (0, Some(Step::TimerBlocked { deadline, sequence }))
                }
                Err(reason) => {
                    return Err(reason);
                }
            };
            frame.stack.truncate(start);
            frame.stack.push(Value::Int(value));
            frame.position += 1;
            return Ok(Some(
                blocked.unwrap_or_else(|| Step::Advanced { next_pc: self.pc() }),
            ));
        }
        if let Op::CallInstance(site_id) = instruction.op {
            let (start, receiver, receiver_id, target) = {
                let Some(site) = self.program.call_sites.get(site_id) else {
                    return Err(ExecutionError::UnsupportedClassOperation);
                };
                let needed = site.parameters.len() + 1;
                let start = self.frames[current].stack.len().checked_sub(needed).ok_or(
                    ExecutionError::InternalInvariant("verified instance call stack"),
                )?;
                let receiver = self.frames[current].stack[start];
                let Value::Object(receiver_id) = receiver else {
                    if receiver == Value::Null {
                        return Ok(Some(self.throw_implicit_exception(
                            ClassId::NullPointerException,
                            instruction.pc,
                            owns_monitor,
                        )));
                    }
                    return Err(ExecutionError::UnsupportedClassOperation);
                };
                let Some(object) = heap_object(&self.objects, receiver_id) else {
                    return Err(ExecutionError::UnsupportedClassOperation);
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
                        return Ok(Some(self.throw_implicit_exception(
                            ClassId::Error,
                            instruction.pc,
                            owns_monitor,
                        )));
                    }
                    return Err(ExecutionError::UnsupportedClassOperation);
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
                    return Err(ExecutionError::UnsupportedClassOperation);
                }
                (start, receiver, receiver_id, target)
            };
            if let Some(id) = self
                .program
                .direct_profile_call(&self.program.methods[target])
            {
                if let Some(invoke) = self.profile.invoke_call() {
                    return Ok(Some(invoke(
                        id,
                        self,
                        current,
                        instruction,
                        reserved_frames,
                        owns_monitor,
                        scheduler,
                    )));
                }
            }
            if let Some(call) = byte_io::native_call(&self.program.methods[target]) {
                return Ok(Some(self.step_byte_io(
                    current,
                    call,
                    instruction.pc,
                    owns_monitor,
                )));
            }

            if self.frames.len().saturating_add(reserved_frames) >= MAX_FRAMES {
                return Err(ExecutionError::CallDepthExceeded);
            }
            if self.frames.try_reserve(1).is_err() {
                return Err(ExecutionError::AllocationFailed);
            }
            if uses_implicit_monitor(&self.program.methods[target]) {
                if let Some(context) = scheduler {
                    match self.acquire_monitor(current, receiver_id, context) {
                        Ok(true) => {}
                        Ok(false) => return Ok(Some(Step::MonitorBlocked(receiver_id))),
                        Err(reason) => {
                            return Err(reason);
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
            return Ok(Some(Step::Advanced { next_pc: self.pc() }));
        }
        Ok(None)
    }
}
