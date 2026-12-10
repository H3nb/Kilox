// SPDX-License-Identifier: GPL-3.0-only

use super::super::*;
use super::hot_fallback::is_incomplete_value;

impl IntMachine {
    pub fn finish_exited_frame(&mut self, returning: IntFrame) {
        self.finish_exited_frame_inner(returning, true);
    }

    pub fn finish_exited_frame_inner(&mut self, returning: IntFrame, record_monitor: bool) {
        let method = &self.program.methods[returning.method];
        if record_monitor && self.has_synchronized_methods {
            if let Some(monitor) = monitors::frame_monitor(&self.program, &self.objects, &returning)
            {
                self.exited_method_monitors.push(monitor);
            }
        }
        if self.incomplete_clean && self.incomplete_scan_from < self.next_object_id {
            // A normal constructor return either completes this receiver or
            // returns it to the still-live delegating constructor.
            let constructor_receiver = returning.invocation_receiver.filter(|_| method.constructor);
            let may_be_orphaned = |&value: &Value| match value {
                Value::Object(id) | Value::UninitializedObject(id)
                    if Some(id) == constructor_receiver =>
                {
                    false
                }
                _ => is_incomplete_value(&self.objects, value),
            };
            self.incomplete_clean = !returning
                .stack
                .iter()
                .chain(returning.locals.iter().flatten())
                .any(may_be_orphaned);
        }
        if self.frame_scratch.len() < 64
            && returning.stack.capacity() <= 256
            && returning.locals.capacity() <= 512
        {
            let mut stack = returning.stack;
            let mut locals = returning.locals;
            stack.clear();
            locals.clear();
            self.frame_scratch.push((stack, locals));
        }
    }

    pub fn creation_trace(
        &self,
        current_pc: usize,
    ) -> Result<Vec<ThrowableTraceFrame>, ExecutionError> {
        self.creation_trace_from(self.frames.len(), current_pc)
    }

    fn creation_trace_from(
        &self,
        depth: usize,
        current_pc: usize,
    ) -> Result<Vec<ThrowableTraceFrame>, ExecutionError> {
        let frames = &self.frames[..depth];
        frames
            .iter()
            .enumerate()
            .map(|(index, frame)| {
                let pc = match frames.get(index + 1) {
                    Some(callee) => {
                        callee
                            .call_site_pc
                            .ok_or(ExecutionError::InternalInvariant(
                                "suspended caller has no invocation PC",
                            ))?
                    }
                    None => current_pc,
                };
                Ok(ThrowableTraceFrame {
                    method_id: frame.method,
                    pc,
                })
            })
            .collect()
    }

    pub fn throw_implicit_exception(
        &mut self,
        class: ClassId,
        fault_pc: usize,
        owns_monitor: bool,
    ) -> Step {
        // Malformed bytecode must not terminate with explicit monitor claims.
        // Implicit synchronized-method claims are drained by the scheduler.
        if owns_monitor {
            match self.exception_route(class, fault_pc) {
                Ok(route) if route.handler.is_none() => {
                    return self.fail_step(ExecutionError::UnsupportedMonitorTermination)
                }
                Ok(_) => {}
                Err(error) => return self.fail_step(error),
            }
        }
        if self.objects.len() >= self.heap_limits.object_records {
            self.outcome = MachineOutcome::Failed(ExecutionError::ObjectLimitExceeded);
            return Step::Failed(ExecutionError::ObjectLimitExceeded);
        }
        let trace = match self.creation_trace(fault_pc) {
            Ok(trace) => trace.into_boxed_slice(),
            Err(error) => return self.fail_step(error),
        };
        let id = match self.allocate_object(class) {
            Ok(id) => id,
            Err(reason) => {
                self.outcome = MachineOutcome::Failed(reason);
                return Step::Failed(reason);
            }
        };
        let Some(object) = self.objects.last_mut() else {
            return self.fail_step(ExecutionError::InternalInvariant(
                "allocated exception is absent",
            ));
        };
        object.construction_complete = true;
        object.throwable_trace = Some(trace);
        self.dispatch_throw(id, fault_pc, owns_monitor)
    }

    pub fn exception_route(
        &self,
        mut thrown_class: ClassId,
        mut throwing_pc: usize,
    ) -> Result<class_init::ExceptionRoute, ExecutionError> {
        let mut wrapper = None;
        for frame_index in (0..self.frames.len()).rev() {
            let frame = &self.frames[frame_index];
            let method = &self.program.methods[frame.method];
            if frame_index == 0
                && class_init::entry_class(&self.program, frame).is_some_and(|class| {
                    self.class_initialization[&class] == class_init::Status::Erroneous
                        || self.frames.get(1).is_some_and(|child| {
                            self.program.class_environment.initializers.get(&class)
                                == Some(&child.method)
                        })
                })
            {
                break;
            }
            if let Some(handler_index) = method
                .exception_handlers
                .iter()
                .find(|handler| {
                    throwing_pc >= handler.start_pc
                        && throwing_pc < handler.end_pc
                        && handler.catch_class.is_none_or(|catch| {
                            self.program
                                .class_environment
                                .is_assignable(thrown_class, catch)
                        })
                })
                .map(|handler| handler.handler_index)
            {
                return Ok(class_init::ExceptionRoute {
                    handler: Some((frame_index, handler_index)),
                    wrapper,
                });
            }
            if class_init::initializer_fault_site(method, throwing_pc)
                && !self
                    .program
                    .class_environment
                    .is_assignable(thrown_class, ClassId::Error)
            {
                wrapper = Some((frame_index, throwing_pc));
                thrown_class = ClassId::Error;
            }
            if frame_index > 0 {
                throwing_pc = frame.call_site_pc.ok_or(ExecutionError::InternalInvariant(
                    "suspended caller has no invocation PC",
                ))?;
            }
        }
        Ok(class_init::ExceptionRoute {
            handler: None,
            wrapper,
        })
    }

    fn complete_unwound_guest_objects(&mut self, keep: usize) -> Result<(), ExecutionError> {
        let (retained, unwound) = self.frames.split_at(keep);
        for frame in unwound {
            if !frame.constructor_super_initialized
                || !self.program.methods[frame.method].constructor
            {
                continue;
            }
            let id = frame
                .invocation_receiver
                .ok_or(ExecutionError::InternalInvariant(
                    "constructor has no receiver",
                ))?;
            if retained.iter().any(|frame| {
                frame.invocation_receiver == Some(id)
                    && self.program.methods[frame.method].constructor
            }) {
                continue;
            }
            let object = heap_object_mut(&mut self.objects, id).ok_or(
                ExecutionError::InternalInvariant("constructor receiver is absent"),
            )?;
            if self.program.class_environment.is_bundle_class(object.class) {
                // A superclass can publish its initialized view of this even
                // when a more derived constructor never returns. Preserve
                // that view without promoting any uninitialized caller aliases.
                object.construction_complete = true;
            }
        }
        Ok(())
    }

    pub fn dispatch_throw(
        &mut self,
        mut id: ObjectId,
        throwing_pc: usize,
        owns_monitor: bool,
    ) -> Step {
        let Some(object) = heap_object(&self.objects, id) else {
            return self.fail_step(ExecutionError::InternalInvariant(
                "Throwable object is absent",
            ));
        };
        let thrown_class = object.class;
        debug_assert!(self.program.class_environment.is_throwable(thrown_class));
        let route = match self.exception_route(thrown_class, throwing_pc) {
            Ok(route) => route,
            Err(error) => return self.fail_step(error),
        };
        if self.trace_enabled(TraceCategory::ExceptionCaught) {
            self.trace_throw(id, thrown_class, throwing_pc, route.handler);
        }
        if route.handler.is_none() && owns_monitor {
            self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedMonitorTermination);
            return Step::Failed(ExecutionError::UnsupportedMonitorTermination);
        }
        if let Some((frame_index, pc)) = route.wrapper {
            // CLDC permits throwing the nearest supported Error superclass.
            let trace = match self.creation_trace_from(frame_index + 1, pc) {
                Ok(trace) => trace.into_boxed_slice(),
                Err(error) => return self.fail_step(error),
            };
            id = match self.allocate_object(ClassId::Error) {
                Ok(id) => id,
                Err(reason) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            };
            let Some(wrapper) = self.objects.last_mut() else {
                return self.fail_step(ExecutionError::InternalInvariant(
                    "allocated Error is absent",
                ));
            };
            wrapper.construction_complete = true;
            wrapper.throwable_trace = Some(trace);
        }
        let keep = route.handler.map_or(0, |(frame, _)| frame + 1);
        if let Err(error) = self.complete_unwound_guest_objects(keep) {
            return self.fail_step(error);
        }
        if let Err(error) = class_init::fail_frames(
            &self.program,
            &mut self.class_initialization,
            &self.frames[keep..],
        ) {
            return self.fail_step(error);
        }
        self.refresh_class_init_flags();
        if self.has_synchronized_methods {
            for frame in &self.frames[keep..] {
                if let Some(monitor) = monitors::frame_monitor(&self.program, &self.objects, frame)
                {
                    self.exited_method_monitors.push(monitor);
                }
            }
        }
        if let Some((frame_index, handler_index)) = route.handler {
            self.frames.truncate(frame_index + 1);
            let Some(frame) = self.frames.last_mut() else {
                return self
                    .fail_step(ExecutionError::InternalInvariant("handler frame is absent"));
            };
            frame.stack.clear();
            frame.stack.push(Value::Object(id));
            frame.position = handler_index;
            self.incomplete_clean = false;
            Step::Advanced { next_pc: self.pc() }
        } else {
            self.frames.clear();
            self.incomplete_clean = false;
            self.outcome = MachineOutcome::Uncaught(id);
            Step::Uncaught(id)
        }
    }

    pub fn reader_skip_lock_is_initialized_constructor_receiver(
        &self,
        frame_index: usize,
        object_id: ObjectId,
    ) -> bool {
        let Some(frame) = self.frames.get(frame_index) else {
            return false;
        };
        let Some(method) = self.program.methods.get(frame.method) else {
            return false;
        };
        reader::generated_skip(method)
            && frame.locals.get(reader::SKIP_LOCK_LOCAL).copied().flatten()
                == Some(Value::Object(object_id))
            && self.frames.iter().any(|frame| {
                frame.invocation_receiver == Some(object_id)
                    && frame.constructor_super_initialized
                    && self
                        .program
                        .methods
                        .get(frame.method)
                        .is_some_and(|method| method.constructor)
            })
    }

    pub fn monitor_operand_is_ready(&self, object: &ObjectRecord, frame_index: usize) -> bool {
        object.construction_complete
            || matches!(object.class, ClassId::User(_))
            || self.reader_skip_lock_is_initialized_constructor_receiver(frame_index, object.id)
    }

    pub fn acquire_monitor(
        &mut self,
        frame_index: usize,
        object_id: ObjectId,
        context: &mut SchedulerInstructionContext<'_, '_>,
    ) -> Result<bool, ExecutionError> {
        let Some(object_index) = object_index(&self.objects, object_id) else {
            return Err(ExecutionError::InvalidMonitorState);
        };
        if !self.monitor_operand_is_ready(&self.objects[object_index], frame_index) {
            diagnostics::record_runtime_detail(format!(
                "acquire_monitor: operand {:?} (class={:?}) construction_complete={}",
                object_id,
                self.objects[object_index].class,
                self.objects[object_index].construction_complete
            ));
            return Err(ExecutionError::InvalidMonitorState);
        }
        let Some(monitor_slot) = context.monitors.get_mut(object_index) else {
            return Err(ExecutionError::InvalidMonitorState);
        };
        match monitor_slot {
            None => {
                *monitor_slot = Some(MonitorRecord {
                    owner_thread: Some(context.thread_id),
                    reentry_count: 1,
                    entry_queue: VecDeque::new(),
                });
                if let Err(pos) = context.active_monitors.binary_search(&object_index) {
                    context.active_monitors.insert(pos, object_index);
                }
            }
            Some(monitor) if monitor.owner_thread == Some(context.thread_id) => {
                monitor.reentry_count = monitor
                    .reentry_count
                    .checked_add(1)
                    .ok_or(ExecutionError::MonitorReentryLimitExceeded)?;
            }
            Some(monitor) if monitor.owner_thread.is_some() => {
                if monitor.entry_queue.contains(&context.thread_id)
                    || monitor.entry_queue.len() >= context.contexts.len()
                    || monitor.entry_queue.try_reserve(1).is_err()
                {
                    return Err(ExecutionError::MonitorQueueLimitExceeded);
                }
                monitor.entry_queue.push_back(context.thread_id);
                return Ok(false);
            }
            Some(monitor) if monitor.entry_queue.is_empty() => {
                monitor.owner_thread = Some(context.thread_id);
                monitor.reentry_count = 1;
            }
            Some(_) => return Err(ExecutionError::InvalidMonitorState),
        }
        Ok(true)
    }

    pub fn step_monitor_instruction(
        &mut self,
        frame_index: usize,
        instruction: Instruction,
        context: &mut SchedulerInstructionContext<'_, '_>,
    ) -> Step {
        let Some(value) = self.frames[frame_index].stack.last().copied() else {
            unreachable!("verified monitor operand")
        };
        if value == Value::Null {
            return self.throw_implicit_exception(
                ClassId::NullPointerException,
                instruction.pc,
                context.owns_monitor,
            );
        }
        let Value::Object(object_id) = value else {
            unreachable!("verified monitor reference")
        };
        match instruction.op {
            Op::MonitorEnter => match self.acquire_monitor(frame_index, object_id, context) {
                Ok(true) => {}
                Ok(false) => return Step::MonitorBlocked(object_id),
                Err(reason) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            },
            Op::MonitorExit => {
                let Some(object_index) = object_index(&self.objects, object_id) else {
                    self.outcome = MachineOutcome::Failed(ExecutionError::InvalidMonitorState);
                    return Step::Failed(ExecutionError::InvalidMonitorState);
                };
                if !self.monitor_operand_is_ready(&self.objects[object_index], frame_index) {
                    self.outcome = MachineOutcome::Failed(ExecutionError::InvalidMonitorState);
                    return Step::Failed(ExecutionError::InvalidMonitorState);
                }
                let Some(monitor_slot) = context.monitors.get_mut(object_index) else {
                    self.outcome = MachineOutcome::Failed(ExecutionError::InvalidMonitorState);
                    return Step::Failed(ExecutionError::InvalidMonitorState);
                };
                let Some(monitor) = monitor_slot.as_mut() else {
                    return self.throw_implicit_exception(
                        ClassId::IllegalMonitorStateException,
                        instruction.pc,
                        context.owns_monitor,
                    );
                };
                if monitor.owner_thread != Some(context.thread_id) {
                    return self.throw_implicit_exception(
                        ClassId::IllegalMonitorStateException,
                        instruction.pc,
                        context.owns_monitor,
                    );
                }
                let implicit_claims = self.synchronized_claim_count(object_id);
                if (monitor.reentry_count as usize) < implicit_claims {
                    self.outcome = MachineOutcome::Failed(ExecutionError::InvalidMonitorState);
                    return Step::Failed(ExecutionError::InvalidMonitorState);
                }
                if monitor.reentry_count as usize == implicit_claims {
                    return self.throw_implicit_exception(
                        ClassId::IllegalMonitorStateException,
                        instruction.pc,
                        context.owns_monitor,
                    );
                }
                if monitor.reentry_count > 1 {
                    monitor.reentry_count -= 1;
                } else {
                    monitor.owner_thread = None;
                    monitor.reentry_count = 0;
                }
            }
            _ => unreachable!("only monitor instructions use this path"),
        }

        let frame = &mut self.frames[frame_index];
        frame.stack.pop();
        frame.position += 1;
        Step::Advanced { next_pc: self.pc() }
    }
}
