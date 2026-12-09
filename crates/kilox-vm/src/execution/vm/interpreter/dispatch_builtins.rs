// SPDX-License-Identifier: GPL-3.0-only

use super::super::*;

impl IntMachine {
    pub(in crate::execution) fn step_lcdui(
        &mut self,
        current: usize,
        call: LcduiCall,
        pc: usize,
        owns_monitor: bool,
        context_id: Option<u64>,
        services: Option<&dyn SessionServiceHandler>,
    ) -> Step {
        let count = call.parameters().len() + usize::from(!call.is_static());
        let start = self.frames[current].stack.len() - count;
        let mut arguments = [Value::Null; 64];
        arguments[..count].copy_from_slice(&self.frames[current].stack[start..]);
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
                    let frame = &mut self.frames[current];
                    frame.stack.truncate(start);
                    frame.position += 1;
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
        };
        let frame = &mut self.frames[current];
        frame.stack.truncate(start);
        if let Some(result) = result {
            frame.stack.push(result);
        }
        frame.position += 1;
        Step::Advanced { next_pc: self.pc() }
    }

    pub(in crate::execution) fn step_command(
        &mut self,
        current: usize,
        call: CommandCall,
        pc: usize,
        owns_monitor: bool,
    ) -> Step {
        let count = 1;
        let start = self.frames[current].stack.len() - count;
        let arguments = [self.frames[current].stack[start]];
        match self.call_command(call, &arguments) {
            Ok(Some(value)) => {
                let frame = &mut self.frames[current];
                frame.stack.truncate(start);
                frame.stack.push(value);
                frame.position += 1;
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

    pub(in crate::execution) fn call_double_text(
        &mut self,
        call: DoubleTextCall,
        argument: Value,
    ) -> Result<Value, StringFault> {
        match call {
            DoubleTextCall::ParseDouble => {
                let source = self.string_value(argument)?;
                match double_text::parse(source.as_units())? {
                    Some(bits) => Ok(Value::Double(bits)),
                    None => Err(StringFault::Guest(ClassId::NumberFormatException)),
                }
            }
            DoubleTextCall::ToString => {
                let Value::Double(bits) = argument else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                let units = double_text::format(bits)?;
                let string = JavaString::from_owned_units(units)?;
                self.allocate_string(string, false).map(Value::Object)
            }
        }
    }

    pub(in crate::execution) fn call_float_text(
        &mut self,
        argument: Value,
    ) -> Result<Value, StringFault> {
        let Value::Float(bits) = argument else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        let units = double_text::format_float(bits)?;
        let value = JavaString::from_owned_units(units)?;
        self.allocate_string(value, false).map(Value::Object)
    }

    pub(in crate::execution) fn call_scalar_bits(
        &self,
        call: ScalarBitsCall,
        argument: Value,
    ) -> Result<Value, ExecutionError> {
        match (call, argument) {
            (ScalarBitsCall::FloatToIntBits, Value::Float(bits)) => {
                let bits = if bits & 0x7f80_0000 == 0x7f80_0000 && bits & 0x007f_ffff != 0 {
                    0x7fc0_0000
                } else {
                    bits
                };
                Ok(Value::Int(bits as i32))
            }
            (ScalarBitsCall::IntBitsToFloat, Value::Int(bits)) => Ok(Value::Float(bits as u32)),
            (ScalarBitsCall::DoubleToLongBits, Value::Double(bits)) => {
                let bits = if bits & 0x7ff0_0000_0000_0000 == 0x7ff0_0000_0000_0000
                    && bits & 0x000f_ffff_ffff_ffff != 0
                {
                    0x7ff8_0000_0000_0000
                } else {
                    bits
                };
                Ok(Value::Long(bits as i64))
            }
            (ScalarBitsCall::LongBitsToDouble, Value::Long(bits)) => Ok(Value::Double(bits as u64)),
            _ => Err(ExecutionError::InvalidHeapState),
        }
    }

    pub(super) fn try_step_builtin_op(
        &mut self,
        current: usize,
        instruction: &Instruction,
        reserved_frames: usize,
        owns_monitor: bool,
        mut scheduler: Option<&mut SchedulerInstructionContext<'_, '_>>,
    ) -> Option<Step> {
        if instruction.op == Op::ProfileCall(ProfileCall::GameCanvasInit) {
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
        if let Op::ProfileCall(ProfileCall::GameCanvas(call)) = instruction.op {
            return Some(self.step_game_canvas(
                current,
                call,
                instruction.pc,
                owns_monitor,
                scheduler.as_ref().map(|c| c.thread_id),
            ));
        }
        if let Op::ProfileCall(ProfileCall::Form(call)) = instruction.op {
            let services = scheduler
                .as_ref()
                .and_then(|context| context.session_services.as_deref());
            return Some(self.step_form(current, call, instruction.pc, owns_monitor, services));
        }
        if let Op::ProfileCall(ProfileCall::Media(call)) = instruction.op {
            let services = scheduler
                .as_ref()
                .and_then(|context| context.session_services.as_deref());
            return Some(self.step_media(current, call, instruction.pc, owns_monitor, services));
        }
        if let Op::ClassCall(call) = instruction.op {
            if call == ClassCall::ForName {
                return Some(self.step_for_name(
                    current,
                    instruction.pc,
                    owns_monitor,
                    scheduler.as_ref().map_or(0, |context| context.thread_id),
                    reserved_frames,
                ));
            }
            if call == ClassCall::NewInstance {
                return Some(self.step_reflective_new(
                    current,
                    instruction.pc,
                    owns_monitor,
                    reserved_frames,
                ));
            }
            let services = scheduler
                .as_ref()
                .and_then(|context| context.session_services.as_deref());
            return Some(self.step_class(current, call, instruction.pc, owns_monitor, services));
        }
        if matches!(
            instruction.op,
            Op::ThrowableTraceLength | Op::ThrowableTraceFrame
        ) {
            return Some(checked_exception::step_trace(self, current, instruction.op));
        }
        if let Op::ProfileCall(ProfileCall::RmsCall(call)) = instruction.op {
            return Some(self.step_rms(
                current,
                call,
                instruction.pc,
                owns_monitor,
                reserved_frames,
                scheduler,
            ));
        }
        if matches!(
            instruction.op,
            Op::StringLiteral(_) | Op::StringCall(_) | Op::StringInit(_)
        ) {
            let result: Result<Option<Value>, StringFault> = match instruction.op {
                Op::StringLiteral(index) => {
                    let cached = self
                        .literal_string_ids
                        .get(index)
                        .and_then(|cached| *cached)
                        .filter(|&id| {
                            heap_object(&self.objects, id).is_some_and(|object| {
                                matches!(object.body, ObjectBody::String { interned: true, .. })
                            })
                        });
                    if let Some(id) = cached {
                        Ok(Some(Value::Object(id)))
                    } else {
                        let value = &self.program.string_literals[index];
                        let resolved = if let Some(id) = self.canonical_string(value.as_units()) {
                            Ok(id)
                        } else {
                            self.string_budget(value.as_units().len() * 2)
                                .and_then(|()| {
                                    JavaString::from_units(value.as_units())
                                        .map_err(StringFault::from)
                                })
                                .and_then(|v| self.allocate_string(v, true))
                        };
                        resolved.map(|id| {
                            if let Some(slot) = self.literal_string_ids.get_mut(index) {
                                *slot = Some(id);
                            }
                            Some(Value::Object(id))
                        })
                    }
                }
                Op::StringCall(call) => {
                    let count = call.argument_count();
                    let stack = &self.frames[current].stack;
                    let mut args = [Value::Null; 6];
                    args[..count].copy_from_slice(&stack[stack.len() - count..]);
                    self.call_string(call, &args[..count])
                }
                Op::StringInit(ctor) => self.initialize_string(current, ctor).map(|()| None),
                _ => unreachable!(),
            };
            let result = match result {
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
            let frame = &mut self.frames[current];
            if let Op::StringCall(call) = instruction.op {
                frame
                    .stack
                    .truncate(frame.stack.len() - call.argument_count());
            }
            if let Some(value) = result {
                frame.stack.push(value);
            }
            frame.position += 1;
            return Some(Step::Advanced { next_pc: self.pc() });
        }
        if matches!(
            instruction.op,
            Op::DoubleText(_)
                | Op::FloatText(_)
                | Op::ScalarBits(_)
                | Op::BoxedIntegral(_)
                | Op::SystemCall(_)
        ) {
            let stack = &self.frames[current].stack;
            let count = match instruction.op {
                Op::BoxedIntegral(call) => call.arguments().len(),
                _ => 1,
            };
            let start = stack.len() - count;
            let mut arguments = [Value::Null; 2];
            arguments[..count].copy_from_slice(&stack[start..]);
            let result = match instruction.op {
                Op::DoubleText(call) => self.call_double_text(call, arguments[0]).map(Some),
                Op::FloatText(_) => self.call_float_text(arguments[0]).map(Some),
                Op::ScalarBits(call) => self
                    .call_scalar_bits(call, arguments[0])
                    .map(Some)
                    .map_err(StringFault::Host),
                Op::BoxedIntegral(call) => self
                    .call_boxed_integral(call, &arguments[..count])
                    .map(Some),
                Op::SystemCall(call) => self.call_system(
                    call,
                    arguments[0],
                    scheduler
                        .as_ref()
                        .and_then(|context| context.session_services.as_deref()),
                ),
                _ => unreachable!(),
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
            let frame = &mut self.frames[current];
            frame.stack.truncate(start);
            if let Some(value) = value {
                frame.stack.push(value);
            }
            frame.position += 1;
            return Some(Step::Advanced { next_pc: self.pc() });
        }
        if let Op::ProfileCall(ProfileCall::CommandInit(constructor)) = instruction.op {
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
        if let Op::ProfileCall(ProfileCall::CommandCall(call)) = instruction.op {
            return Some(self.step_command(current, call, instruction.pc, owns_monitor));
        }
        if let Op::ByteIo(call) = instruction.op {
            return Some(self.step_byte_io(current, call, instruction.pc, owns_monitor));
        }
        if let Op::ProfileCall(ProfileCall::HttpCall(call)) = instruction.op {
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
        if let Op::ThreadInit(constructor) = instruction.op {
            let Some(receiver) = self.frames[current].invocation_receiver else {
                self.outcome = MachineOutcome::Failed(ExecutionError::InvalidConstructorState);
                return Some(Step::Failed(ExecutionError::InvalidConstructorState));
            };
            let target = if matches!(
                constructor,
                ThreadConstructor::Runnable | ThreadConstructor::RunnableNamed
            ) {
                match self.frames[current].locals.get(1).copied().flatten() {
                    Some(target) => target,
                    None => {
                        self.outcome =
                            MachineOutcome::Failed(ExecutionError::InvalidConstructorState);
                        return Some(Step::Failed(ExecutionError::InvalidConstructorState));
                    }
                }
            } else {
                Value::Null
            };
            let name = match constructor {
                ThreadConstructor::Named => self.frames[current]
                    .locals
                    .get(1)
                    .copied()
                    .flatten()
                    .unwrap_or(Value::Null),
                ThreadConstructor::RunnableNamed => self.frames[current]
                    .locals
                    .get(2)
                    .copied()
                    .flatten()
                    .unwrap_or(Value::Null),
                ThreadConstructor::Default | ThreadConstructor::Runnable => Value::Null,
            };
            let creator_priority = scheduler
                .as_ref()
                .and_then(|context| context.current_thread)
                .and_then(|id| java_thread::priority(&self.program, &self.objects, id))
                .unwrap_or(java_thread::NORM_PRIORITY);
            match java_thread::initialize(
                &self.program,
                &mut self.objects,
                receiver,
                constructor,
                target,
                name,
                creator_priority,
            ) {
                Ok(()) => {
                    self.frames[current].position += 1;
                    return Some(Step::Advanced { next_pc: self.pc() });
                }
                Err(reason) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Some(Step::Failed(reason));
                }
            }
        }
        if let Op::JavaThread(call) = instruction.op {
            use java_thread::ThreadCall::{GetName, GetPriority, IsAlive, SetName, SetPriority};
            let frame = &self.frames[current];
            let start =
                frame.stack.len() - call.parameters().len() - usize::from(!call.is_static());
            let result: Result<Option<Value>, ExecutionError> = match call {
                IsAlive => java_thread::is_alive(&self.program, &self.objects, frame.stack[start])
                    .map(|alive| Some(Value::Int(alive))),
                GetPriority => {
                    let Value::Object(id) = frame.stack[start] else {
                        unreachable!("verified Thread receiver");
                    };
                    java_thread::priority(&self.program, &self.objects, id)
                        .map(|priority| Some(Value::Int(priority)))
                        .ok_or(ExecutionError::InvalidHeapState)
                }
                SetPriority => {
                    let [Value::Object(id), Value::Int(value)] = frame.stack[start..] else {
                        unreachable!("verified Thread receiver and priority");
                    };
                    if !java_thread::valid_priority(value) {
                        return Some(self.throw_implicit_exception(
                            ClassId::IllegalArgumentException,
                            instruction.pc,
                            owns_monitor,
                        ));
                    }
                    java_thread::set_priority(&self.program, &mut self.objects, id, value)
                        .map(|()| None)
                }
                GetName => {
                    let Value::Object(id) = frame.stack[start] else {
                        unreachable!("verified Thread receiver");
                    };
                    match java_thread::thread_name(&self.program, &self.objects, id) {
                        Ok(Some(name_id)) => Ok(Some(Value::Object(name_id))),
                        Ok(None) => {
                            const DEFAULT_NAME: [u16; 6] = [
                                b'T' as u16,
                                b'h' as u16,
                                b'r' as u16,
                                b'e' as u16,
                                b'a' as u16,
                                b'd' as u16,
                            ];
                            let cached = self.canonical_string(&DEFAULT_NAME);
                            let allocated = match cached {
                                Some(id) => Ok(id),
                                None => {
                                    let text = JavaString::from_units(&DEFAULT_NAME)
                                        .map_err(|_| ExecutionError::InvalidHeapState);
                                    match text {
                                        Ok(text) => self.allocate_string(text, true).map_err(
                                            |err| match err {
                                                StringFault::Host(host) => host,
                                                StringFault::Guest(_) => {
                                                    ExecutionError::InvalidHeapState
                                                }
                                            },
                                        ),
                                        Err(err) => Err(err),
                                    }
                                }
                            };
                            allocated.and_then(|name_id| {
                                java_thread::set_thread_name(
                                    &self.program,
                                    &mut self.objects,
                                    id,
                                    name_id,
                                )?;
                                Ok(Some(Value::Object(name_id)))
                            })
                        }
                        Err(err) => Err(err),
                    }
                }
                SetName => {
                    let [Value::Object(id), value] = frame.stack[start..] else {
                        unreachable!("verified Thread receiver and name");
                    };
                    let Value::Object(name_id) = value else {
                        return Some(self.throw_implicit_exception(
                            ClassId::NullPointerException,
                            instruction.pc,
                            owns_monitor,
                        ));
                    };
                    java_thread::set_thread_name(&self.program, &mut self.objects, id, name_id)
                        .map(|()| None)
                }
                _ => Err(if scheduler.is_none() {
                    ExecutionError::SchedulerContextRequired
                } else {
                    ExecutionError::UnsupportedClassOperation
                }),
            };
            return Some(match result {
                Ok(result) => {
                    let frame = &mut self.frames[current];
                    frame.stack.truncate(start);
                    frame.stack.extend(result);
                    frame.position += 1;
                    Step::Advanced { next_pc: self.pc() }
                }
                Err(reason) => {
                    self.outcome = MachineOutcome::Failed(reason);
                    Step::Failed(reason)
                }
            });
        }
        if let Op::ProfileCall(ProfileCall::Lcdui(call)) = instruction.op {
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
        None
    }
}
