// SPDX-License-Identifier: GPL-3.0-only

use super::super::*;

impl IntMachine {
    pub(in crate::execution) fn step_with_scheduler_context_inner(
        &mut self,
        reserved_frames: usize,
        mut scheduler: Option<&mut SchedulerInstructionContext<'_, '_>>,
    ) -> Step {
        match self.outcome {
            MachineOutcome::Running => {}
            MachineOutcome::AwaitingHost => return Step::AwaitingHost,
            MachineOutcome::Returned(value) => return Step::AlreadyReturned(value),
            MachineOutcome::Failed(error) => return Step::AlreadyFailed(error),
            MachineOutcome::Uncaught(object) => return Step::AlreadyUncaught(object),
            MachineOutcome::HostTerminated(outcome) => return Step::AlreadyHostTerminated(outcome),
        }
        let current = self.frames.len() - 1;
        let method_id = self.frames[current].method;
        let instruction =
            self.program.methods[method_id].instructions[self.frames[current].position].clone();
        if !self.has_pending_class_init
            && !self.has_erroneous_class_init
            && self.try_step_hot_op(current, instruction.op)
        {
            return Step::Advanced { next_pc: self.pc() };
        }
        if matches!(instruction.op, Op::ObjectMonitor(_)) {
            return self.throw_implicit_exception(
                ClassId::IllegalMonitorStateException,
                instruction.pc,
                false,
            );
        }
        if matches!(instruction.op, Op::MonitorEnter | Op::MonitorExit) {
            let Some(context) = scheduler.as_deref_mut() else {
                let method = &self.program.methods[method_id];
                // Classlib bytecode has structured monitor regions. An isolated
                // interpreter has no peer that can compete for these locks.
                let environment = &self.program.class_environment;
                let classlib = matches!(method.owner, ClassId::User(index)
                    if usize::from(index)
                        >= environment.guest_offset + environment.guest_class_count);
                if classlib || reader::generated_skip(method) {
                    let Some(value) = self.frames[current].stack.last().copied() else {
                        self.outcome = MachineOutcome::Failed(ExecutionError::InvalidMonitorState);
                        return Step::Failed(ExecutionError::InvalidMonitorState);
                    };
                    if value == Value::Null {
                        return self.throw_implicit_exception(
                            ClassId::NullPointerException,
                            instruction.pc,
                            false,
                        );
                    }
                    let Value::Object(id) = value else {
                        self.outcome = MachineOutcome::Failed(ExecutionError::InvalidMonitorState);
                        return Step::Failed(ExecutionError::InvalidMonitorState);
                    };
                    if !heap_object(&self.objects, id)
                        .is_some_and(|object| self.monitor_operand_is_ready(object, current))
                    {
                        self.outcome = MachineOutcome::Failed(ExecutionError::InvalidMonitorState);
                        return Step::Failed(ExecutionError::InvalidMonitorState);
                    }
                    let frame = &mut self.frames[current];
                    frame.stack.pop();
                    frame.position += 1;
                    return Step::Advanced { next_pc: self.pc() };
                }
                self.outcome = MachineOutcome::Failed(ExecutionError::SchedulerContextRequired);
                return Step::Failed(ExecutionError::SchedulerContextRequired);
            };
            return self.step_monitor_instruction(current, instruction, context);
        }
        let owns_monitor = scheduler
            .as_ref()
            .is_some_and(|context| context.owns_monitor);
        if self.has_pending_class_init || self.has_erroneous_class_init {
            let thread = scheduler.as_ref().map_or(0, |context| context.thread_id);
            let entry = class_init::entry_class(&self.program, &self.frames[current]);
            let active = class_init::operation_class(&self.program, instruction.op)
                .filter(|class| self.class_initialization.contains_key(class));
            for class in entry.into_iter().chain(active) {
                if let Some(step) = self.request_class_initialization(
                    class,
                    thread,
                    instruction.pc,
                    owns_monitor,
                    reserved_frames,
                ) {
                    return step;
                }
            }
        }
        if matches!(instruction.op, Op::InitializeClass(_)) {
            self.frames[current].position += 1;
            return Step::Advanced { next_pc: self.pc() };
        }
        if let Op::InitializeConstants(class) = instruction.op {
            for &field in &self
                .program
                .class_environment
                .class(class)
                .expect("linked class")
                .declared_fields
            {
                let field = &self.program.fields[field];
                if field.is_static
                    && matches!(field.constant_value, Some(FieldConstantValue::Primitive(_)))
                {
                    self.static_fields[field.slot] = field.initial_value();
                }
            }
            self.frames[current].position += 1;
            return Step::Advanced { next_pc: self.pc() };
        }
        if let Op::ProfileCall(id) = instruction.op {
            return super::super::super::midp_profile::calls::invoke_call(
                id,
                self,
                current,
                &instruction,
                reserved_frames,
                owns_monitor,
                scheduler,
            );
        }
        if let Some(step) = self.try_step_call_and_service_op(
            current,
            &instruction,
            reserved_frames,
            owns_monitor,
            scheduler.as_deref_mut(),
        ) {
            return step;
        }
        if let Some(step) =
            self.try_step_return_or_throw_op(current, method_id, &instruction, owns_monitor)
        {
            return step;
        }
        if let Some(step) = self.try_step_builtin_op(
            current,
            &instruction,
            reserved_frames,
            owns_monitor,
            scheduler,
        ) {
            return step;
        }
        if let Some(step) =
            self.try_step_object_and_array_op(current, method_id, &instruction, owns_monitor)
        {
            return step;
        }

        if self.try_step_hot_op(current, instruction.op) {
            return Step::Advanced { next_pc: self.pc() };
        }
        unreachable!("handled or rejected before execution")
    }

    fn try_step_return_or_throw_op(
        &mut self,
        current: usize,
        method_id: usize,
        instruction: &Instruction,
        owns_monitor: bool,
    ) -> Option<Step> {
        if instruction.op == Op::LinkageError {
            return Some(self.throw_implicit_exception(
                ClassId::NoClassDefFoundError,
                instruction.pc,
                owns_monitor,
            ));
        }
        if instruction.op == Op::Throw {
            match self.frames[current]
                .stack
                .last()
                .copied()
                .expect("verified athrow operand")
            {
                Value::Null => {
                    return Some(self.throw_implicit_exception(
                        ClassId::NullPointerException,
                        instruction.pc,
                        owns_monitor,
                    ));
                }
                Value::Object(id) => {
                    return Some(self.dispatch_throw(id, instruction.pc, owns_monitor))
                }
                _ => unreachable!("verified athrow operand"),
            }
        }
        if instruction.op == Op::ReturnReference {
            let method = &self.program.methods[method_id];
            let ReturnType::Reference(expected) = method.return_type else {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Some(Step::Failed(ExecutionError::UnsupportedClassOperation));
            };
            let value = *self.frames[current]
                .stack
                .last()
                .expect("verified reference return");
            if !runtime_value_assignable(
                value,
                ValueType::Reference(expected),
                &self.program.class_environment,
                &self.objects,
            ) {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Some(Step::Failed(ExecutionError::UnsupportedClassOperation));
            }
        }
        if matches!(
            instruction.op,
            Op::ReturnInt
                | Op::ReturnLong
                | Op::ReturnFloat
                | Op::ReturnDouble
                | Op::ReturnReference
        ) {
            if self.frames.len() == 1 && owns_monitor {
                self.outcome =
                    MachineOutcome::Failed(ExecutionError::UnsupportedMonitorTermination);
                return Some(Step::Failed(ExecutionError::UnsupportedMonitorTermination));
            }
            let value = self.frames[current]
                .stack
                .pop()
                .expect("validated return value");
            let returning = self.frames.pop().expect("returned frame");
            self.finish_exited_frame(returning);
            if let Some(caller) = self.frames.last_mut() {
                caller.stack.push(value);
                return Some(Step::Advanced { next_pc: self.pc() });
            }
            let Value::Int(value) = value else {
                unreachable!("the only entry method returns int")
            };
            self.outcome = MachineOutcome::Returned(value);
            return Some(Step::Returned(value));
        }
        if instruction.op == Op::ReturnVoid {
            if self.frames.len() == 1 && owns_monitor {
                self.outcome =
                    MachineOutcome::Failed(ExecutionError::UnsupportedMonitorTermination);
                return Some(Step::Failed(ExecutionError::UnsupportedMonitorTermination));
            }
            let active = &self.frames[current];
            let method = &self.program.methods[active.method];
            if method.constructor
                && self
                    .program
                    .class_environment
                    .class(method.owner)
                    .is_some_and(|info| info.superclass.is_some())
                && !active.constructor_super_initialized
            {
                self.outcome = MachineOutcome::Failed(ExecutionError::InvalidConstructorState);
                return Some(Step::Failed(ExecutionError::InvalidConstructorState));
            }
            if method.owner == self.midp_id(MidpClass::Canvas) && method.constructor {
                let id = active.invocation_receiver.expect("Canvas receiver");
                let Some(ui) = self.profile.ui_mut() else {
                    self.outcome =
                        MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                    return Some(Step::Failed(ExecutionError::UnsupportedClassOperation));
                };
                if ui.canvases.iter().any(|c| c.id == id) {
                    self.outcome = MachineOutcome::Failed(ExecutionError::InvalidConstructorState);
                    return Some(Step::Failed(ExecutionError::InvalidConstructorState));
                }
                if ui.canvases.try_reserve(1).is_err() {
                    self.outcome = MachineOutcome::Failed(ExecutionError::AllocationFailed);
                    return Some(Step::Failed(ExecutionError::AllocationFailed));
                }
                ui.canvases.push(ui::CanvasState::new(id));
            }
            let returning = self.frames.pop().expect("active frame");
            self.finish_class_initialization(&returning);
            let returning_method = returning.method;
            let returning_receiver = returning.invocation_receiver;
            self.finish_exited_frame(returning);
            let method = &self.program.methods[returning_method];
            if method.constructor {
                let id = returning_receiver
                    .expect("constructor frame retains original receiver identity");
                let returns_to_delegating_constructor = self.frames.last().is_some_and(|caller| {
                    let caller_method = &self.program.methods[caller.method];
                    caller_method.constructor
                        && caller.invocation_receiver == Some(id)
                        && self
                            .program
                            .class_environment
                            .is_constructor_delegation(caller_method.owner, method.owner)
                });
                if returns_to_delegating_constructor {
                    let caller = self
                        .frames
                        .last_mut()
                        .expect("superconstructor caller exists");
                    caller.constructor_super_initialized = true;
                    promote_frame_reference(caller, id);
                } else {
                    let object = heap_object_mut(&mut self.objects, id)
                        .expect("constructor receiver exists in heap");
                    debug_assert_eq!(object.class, method.owner);
                    debug_assert!(!object.construction_complete);
                    object.construction_complete = true;
                    self.advance_incomplete_scan_after_complete(id);
                    for frame in &mut self.frames {
                        promote_frame_reference(frame, id);
                    }
                }
            }
            return Some(Step::Advanced { next_pc: self.pc() });
        }

        None
    }
}
