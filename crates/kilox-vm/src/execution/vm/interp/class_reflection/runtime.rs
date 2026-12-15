// SPDX-License-Identifier: GPL-3.0-only
use super::super::*;

use super::class_tag;
use super::factories::{
    factory_target, find_class_mirror, represented_class, resolve_name, resource_path,
};
use super::ClassCall;

impl IntMachine {
    fn reflected_object(&self, reference: Value) -> Result<&ObjectRecord, StringFault> {
        match reference {
            Value::Null => Err(StringFault::Guest(ClassId::NullPointerException)),
            // The verifier admits ordinary reference use after the superclass
            // call returns, while the most-derived constructor may still run.
            Value::Object(id) => {
                heap_object(&self.objects, id).ok_or(ExecutionError::InvalidHeapState.into())
            }
            _ => Err(ExecutionError::InvalidHeapState.into()),
        }
    }

    pub(super) fn mirror_type(&self, value: Value) -> Result<ClassId, StringFault> {
        represented_class(
            &self.program.class_environment,
            self.reflected_object(value)?,
        )
        .ok_or(ExecutionError::InvalidHeapState.into())
    }

    fn class_mirror(&mut self, class: ClassId) -> Result<Value, StringFault> {
        Ok(Value::Object(self.get_or_create_class_mirror(class)?))
    }

    pub fn get_or_create_class_mirror(
        &mut self,
        class: ClassId,
    ) -> Result<ObjectId, ExecutionError> {
        if let Some(id) = find_class_mirror(&self.program.class_environment, &self.objects, class) {
            return Ok(id);
        }
        let id = self.allocate_object(ClassId::Class)?;
        let object = self
            .objects
            .last_mut()
            .ok_or(ExecutionError::InvalidHeapState)?;
        let tag = object
            .instance_fields_mut()
            .and_then(|fields| fields.first_mut())
            .ok_or(ExecutionError::InvalidHeapState)?;
        *tag = encode_int_field(i32::from(class_tag(class)));
        object.construction_complete = true;
        Ok(id)
    }

    fn class_call(
        &mut self,
        call: ClassCall,
        receiver: Value,
        arg: Value,
        services: Option<&dyn SessionServiceHandler>,
    ) -> Result<Value, StringFault> {
        let environment = &self.program.class_environment;
        if let ClassCall::Literal(class) = call {
            return self.class_mirror(class);
        }
        if matches!(call, ClassCall::GetClass(_)) {
            return self.class_mirror(self.reflected_object(receiver)?.class);
        }
        let class = self.mirror_type(receiver)?;
        let info = environment
            .class(class)
            .ok_or(ExecutionError::InternalInvariant("validated Class type"))?;
        let flag = match call {
            ClassCall::IsArray => is_array_class(class),
            ClassCall::IsInterface => info.is_interface,
            ClassCall::IsInstance if arg == Value::Null => false,
            ClassCall::IsInstance => {
                environment.is_assignable(self.reflected_object(arg)?.class, class)
            }
            ClassCall::IsAssignableFrom => environment.is_assignable(self.mirror_type(arg)?, class),
            ClassCall::GetName | ClassCall::ToString => {
                let name = JavaString::from_modified_utf8(&info.name)?;
                let prefix = if call == ClassCall::GetName {
                    ""
                } else if info.is_interface {
                    "interface "
                } else {
                    "class "
                };
                let mut units = Vec::new();
                units
                    .try_reserve_exact(prefix.len() + name.as_units().len())
                    .map_err(|_| ExecutionError::AllocationFailed)?;
                units.extend(prefix.encode_utf16());
                units.extend(name.as_units().iter().map(|&unit| {
                    if unit == u16::from(b'/') {
                        u16::from(b'.')
                    } else {
                        unit
                    }
                }));
                return Ok(Value::Object(
                    self.allocate_string(JavaString::from_owned_units(units)?, false)?,
                ));
            }
            ClassCall::GetResourceAsStream => {
                let Some(path) = resource_path(environment, class, self.string_value(arg)?) else {
                    return Ok(Value::Null);
                };
                let services = services.ok_or(ExecutionError::SessionServiceUnavailable)?;
                return Ok(self
                    .open_package_input(path, services)?
                    .map_or(Value::Null, Value::Object));
            }
            ClassCall::GetClass(_)
            | ClassCall::Literal(_)
            | ClassCall::ForName
            | ClassCall::NewInstance => {
                unreachable!("handled by dedicated dispatch")
            }
        };
        Ok(Value::Int(i32::from(flag)))
    }

    pub fn step_reflective_new(
        &mut self,
        current: usize,
        pc: usize,
        owns_monitor: bool,
        reserved_frames: usize,
    ) -> Step {
        let Some(receiver) = self.frame_stack_peek(current) else {
            return self.fail_step(ExecutionError::InternalInvariant("missing Class receiver"));
        };
        let owner = self.program.methods[self.frames[current].method].owner;
        let target = match self
            .mirror_type(receiver)
            .and_then(|class| factory_target(&self.program.class_environment, class, owner))
        {
            Ok(target) => target,
            Err(StringFault::Guest(class)) => {
                return self.throw_implicit_exception(class, pc, owns_monitor)
            }
            Err(StringFault::Host(reason)) => {
                self.outcome = MachineOutcome::Failed(reason);
                return Step::Failed(reason);
            }
        };
        if self.frames.len().saturating_add(reserved_frames) >= MAX_FRAMES {
            self.outcome = MachineOutcome::Failed(ExecutionError::CallDepthExceeded);
            return Step::Failed(ExecutionError::CallDepthExceeded);
        }
        if let Err(reason) = self.push_zero_copy_frame(current, target, 1, None, Some(pc)) {
            return self.fail_step(reason);
        }
        Step::Advanced { next_pc: self.pc() }
    }

    pub fn step_class(
        &mut self,
        current: usize,
        call: ClassCall,
        pc: usize,
        owns_monitor: bool,
        services: Option<&dyn SessionServiceHandler>,
    ) -> Step {
        let count = call.parameters().len();
        let mut args = [Value::Null; 2];
        let start = match self.frame_stack_args(current, count, &mut args) {
            Ok(start) => start,
            Err(reason) => return self.fail_step(reason),
        };
        let result = self.class_call(call, args[0], args[1], services);
        self.complete_class_call(current, start, pc, owns_monitor, result)
    }

    pub fn step_for_name(
        &mut self,
        current: usize,
        pc: usize,
        owns_monitor: bool,
        thread: u64,
        reserved_frames: usize,
    ) -> Step {
        let mut args = [Value::Null; 1];
        let start = match self.frame_stack_args(current, 1, &mut args) {
            Ok(start) => start,
            Err(reason) => return self.fail_step(reason),
        };
        let name_val = args[0];
        let target = self
            .string_value(name_val)
            .and_then(|name| resolve_name(&self.program.class_environment, name));
        if let Ok(class) = target {
            if self.class_initialization.contains_key(&class) {
                if let Some(step) = self.request_class_initialization(
                    class,
                    thread,
                    pc,
                    owns_monitor,
                    reserved_frames,
                ) {
                    return step;
                }
            }
        }
        let result = target.and_then(|class| self.class_mirror(class));
        if self.trace_enabled(TraceCategory::Reflection) {
            let name_text = self
                .trace_value_string_preview(name_val)
                .unwrap_or_else(|| "null".to_owned());
            let outcome = match &result {
                Ok(_) => "ok".to_owned(),
                Err(StringFault::Guest(class)) => self.trace_class_name(*class),
                Err(StringFault::Host(err)) => format!("host error: {err:?}"),
            };
            self.record_trace_at_frame(
                TraceCategory::Reflection,
                current,
                Some(pc),
                format!("Class.forName(\"{name_text}\") -> {outcome}"),
            );
        }
        if matches!(
            result,
            Err(StringFault::Guest(ClassId::ClassNotFoundException))
        ) {
            let dropped_reason = self
                .string_value(name_val)
                .ok()
                .and_then(|name| {
                    super::factories::binary_name_to_internal(name.as_units())
                        .ok()
                        .flatten()
                })
                .and_then(|internal| {
                    self.program
                        .class_environment
                        .dropped_class_reasons
                        .get(&internal)
                        .cloned()
                });
            if let Some(reason) = dropped_reason {
                return self.throw_implicit_exception_with_message(
                    ClassId::ClassNotFoundException,
                    Some(&reason),
                    pc,
                    owns_monitor,
                );
            }
            return self.throw_implicit_exception_with_string_value(
                ClassId::ClassNotFoundException,
                matches!(name_val, Value::Object(_)).then_some(name_val),
                pc,
                owns_monitor,
            );
        }
        self.complete_class_call(current, start, pc, owns_monitor, result)
    }

    fn complete_class_call(
        &mut self,
        current: usize,
        start: usize,
        pc: usize,
        owns_monitor: bool,
        result: Result<Value, StringFault>,
    ) -> Step {
        match result {
            Ok(value) => {
                if let Err(reason) = self.finish_stack_call(current, start, Some(value)) {
                    return self.fail_step(reason);
                }
                Step::Advanced { next_pc: self.pc() }
            }
            Err(StringFault::Guest(class)) => {
                self.throw_implicit_exception(class, pc, owns_monitor)
            }
            Err(StringFault::Host(reason)) => {
                self.outcome = MachineOutcome::Failed(reason);
                Step::Failed(reason)
            }
        }
    }
}
