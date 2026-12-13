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
            let arg_slots = parameter_local_slots(&callee.parameters, callee.constructor);
            if callee.max_locals < arg_slots {
                return Err(ExecutionError::InternalInvariant(
                    "callee max_locals smaller than argument slots",
                ));
            }
            let start = self.frames[current]
                .sp
                .checked_sub(arg_slots)
                .filter(|&s| s >= self.frames[current].stack_base)
                .ok_or(ExecutionError::InternalInvariant(
                    "validated invocation stack",
                ))?;
            let receiver = if callee.constructor {
                Some(
                    self.thread_stack
                        .read_slot(start)
                        .ok_or(ExecutionError::UnsupportedClassOperation)?,
                )
            } else {
                None
            };
            let invocation_receiver = if let Some(Value::UninitializedObject(id)) = receiver {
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
                Some(id)
            } else if receiver.is_some() {
                return Err(ExecutionError::UnsupportedClassOperation);
            } else {
                None
            };
            let mut arg_cursor = start + usize::from(callee.constructor);
            for &expected in &callee.parameters {
                let Some(value) = self.thread_stack.read_slot(arg_cursor) else {
                    return Err(ExecutionError::UnsupportedClassOperation);
                };
                if !runtime_value_assignable(
                    value,
                    expected,
                    &self.program.class_environment,
                    &self.objects,
                ) {
                    return Err(ExecutionError::UnsupportedClassOperation);
                }
                let width = expected.local_slots();
                if width == 2
                    && self.thread_stack.tags.get(arg_cursor + 1).copied()
                        != Some(SlotTag::WideTail as u8)
                {
                    return Err(ExecutionError::UnsupportedClassOperation);
                }
                arg_cursor += width;
            }
            debug_assert_eq!(arg_cursor, self.frames[current].sp);
            let need_trace =
                callee.constructor && self.program.class_environment.is_throwable(callee.owner);
            let callee_owner = callee.owner;
            let callee_max_locals = callee.max_locals;
            let callee_max_stack = callee.max_stack;
            let callee_sync = uses_implicit_monitor(callee);
            let trace_capture = if need_trace {
                let Some(id) = invocation_receiver else {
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
            let required_len = start
                .checked_add(callee_max_locals)
                .and_then(|s| s.checked_add(callee_max_stack))
                .ok_or(ExecutionError::AllocationFailed)?;
            if self.frames.try_reserve(1).is_err()
                || self.thread_stack.ensure_len(required_len).is_err()
            {
                return Ok(Some(Step::Failed(ExecutionError::AllocationFailed)));
            }
            if callee_sync {
                if let Some(context) = scheduler {
                    match self.enter_static_monitor(current, callee_owner, context) {
                        Ok(Some(id)) => return Ok(Some(Step::MonitorBlocked(id))),
                        Ok(None) => {}
                        Err(reason) => return Ok(Some(Step::Failed(reason))),
                    }
                }
            }
            // No caller state changes until depth/argument/reserve/monitor preflights succeed.
            if let Some((id, trace)) = trace_capture {
                heap_object_mut(&mut self.objects, id)
                    .ok_or(ExecutionError::InternalInvariant("live object"))?
                    .throwable_trace = Some(trace.into_boxed_slice());
            }
            self.push_zero_copy_frame(
                current,
                target,
                arg_slots,
                invocation_receiver,
                Some(instruction.pc),
            )?;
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
            self.thread_stack.push_value(frame, Value::Long(millis))?;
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
                        self.thread_stack.push_value(frame, value)?;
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
            let count = service.argument_count();
            let mut raw_args = [Value::Null; 3];
            let start = self.frame_stack_args(current, count, &mut raw_args)?;
            let mut arguments = [0; 3];
            for (argument, value) in arguments.iter_mut().zip(&raw_args[..count]) {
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
            self.finish_stack_call(current, start, Some(Value::Int(value)))?;
            return Ok(Some(
                blocked.unwrap_or_else(|| Step::Advanced { next_pc: self.pc() }),
            ));
        }
        if let Op::CallInstance(site_id) = instruction.op {
            let (start, arg_slots, receiver_id, target) = {
                let Some(site) = self.program.call_sites.get(site_id) else {
                    return Err(ExecutionError::UnsupportedClassOperation);
                };
                let arg_slots = parameter_local_slots(&site.parameters, true);
                let start = self.frames[current]
                    .sp
                    .checked_sub(arg_slots)
                    .filter(|&s| s >= self.frames[current].stack_base)
                    .ok_or(ExecutionError::InternalInvariant(
                        "verified instance call stack",
                    ))?;
                let receiver = self
                    .thread_stack
                    .read_slot(start)
                    .ok_or(ExecutionError::UnsupportedClassOperation)?;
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
                if callee.is_static
                    || callee.constructor
                    || callee.name != site.name
                    || callee.descriptor != site.descriptor
                    || callee.parameters.len() != site.parameters.len()
                    || parameter_local_slots(&callee.parameters, true) != arg_slots
                {
                    return Err(ExecutionError::UnsupportedClassOperation);
                }
                let mut arg_cursor = start + 1;
                for &expected in &callee.parameters {
                    let Some(value) = self.thread_stack.read_slot(arg_cursor) else {
                        return Err(ExecutionError::UnsupportedClassOperation);
                    };
                    if !runtime_value_assignable(
                        value,
                        expected,
                        &self.program.class_environment,
                        &self.objects,
                    ) {
                        return Err(ExecutionError::UnsupportedClassOperation);
                    }
                    let width = expected.local_slots();
                    if width == 2
                        && self.thread_stack.tags.get(arg_cursor + 1).copied()
                            != Some(SlotTag::WideTail as u8)
                    {
                        return Err(ExecutionError::UnsupportedClassOperation);
                    }
                    arg_cursor += width;
                }
                debug_assert_eq!(arg_cursor, self.frames[current].sp);
                (start, arg_slots, receiver_id, target)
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
            let callee = &self.program.methods[target];
            if callee.max_locals < arg_slots {
                return Err(ExecutionError::InternalInvariant(
                    "callee max_locals smaller than argument slots",
                ));
            }
            let required_len = start
                .checked_add(callee.max_locals)
                .and_then(|s| s.checked_add(callee.max_stack))
                .ok_or(ExecutionError::AllocationFailed)?;
            if self.frames.try_reserve(1).is_err() {
                return Err(ExecutionError::AllocationFailed);
            }
            self.thread_stack.ensure_len(required_len)?;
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
            self.push_zero_copy_frame(
                current,
                target,
                arg_slots,
                Some(receiver_id),
                Some(instruction.pc),
            )?;
            return Ok(Some(Step::Advanced { next_pc: self.pc() }));
        }
        Ok(None)
    }
}
