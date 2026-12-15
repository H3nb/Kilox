// SPDX-License-Identifier: GPL-3.0-only

use super::super::*;

impl IntMachine {
    pub fn frames(&self) -> &[IntFrame] {
        &self.frames
    }
    pub fn frame_pc(&self, depth: usize) -> Option<usize> {
        let frame = self.frames.get(depth)?;
        let method = &self.program.methods[frame.method];
        Some(
            method
                .instructions
                .get(frame.position)
                .map_or(method.code_len, |instruction| instruction.pc),
        )
    }
    /// Return the exact prepared method identity for a frame depth.
    pub fn frame_method_signature(&self, depth: usize) -> Option<(&[u8], &[u8])> {
        let frame = self.frames.get(depth)?;
        let method = &self.program.methods[frame.method];
        Some((&method.name, &method.descriptor))
    }
    pub fn frame_owner_name(&self, depth: usize) -> Option<&[u8]> {
        let frame = self.frames.get(depth)?;
        self.program
            .class_environment
            .class_name(self.program.methods.get(frame.method)?.owner)
    }
    pub fn method_owner_name(&self, method_id: usize) -> Option<&[u8]> {
        self.program
            .class_environment
            .class_name(self.program.methods.get(method_id)?.owner)
    }
    pub fn object_class_name(&self, id: ObjectId) -> Option<&[u8]> {
        let object = heap_object(&self.objects, id)?;
        self.program.class_environment.class_name(object.class)
    }
    pub fn pc(&self) -> usize {
        self.frame_pc(self.frames.len().saturating_sub(1))
            .unwrap_or_else(|| {
                self.program
                    .methods
                    .get(self.program.entry)
                    .map_or(0, |method| method.code_len)
            })
    }
    pub fn operand_stack(&self) -> Vec<Value> {
        self.frames
            .last()
            .and_then(|frame| self.thread_stack.decode_frame_stack(frame).ok())
            .unwrap_or_default()
    }
    pub fn locals(&self) -> Vec<Option<Value>> {
        self.frames
            .last()
            .and_then(|frame| self.thread_stack.decode_frame_locals(frame).ok())
            .unwrap_or_default()
    }
    pub fn frame_operand_stack(&self, depth: usize) -> Option<Vec<Value>> {
        let frame = self.frames.get(depth)?;
        self.thread_stack.decode_frame_stack(frame).ok()
    }
    pub fn frame_locals(&self, depth: usize) -> Option<Vec<Option<Value>>> {
        let frame = self.frames.get(depth)?;
        self.thread_stack.decode_frame_locals(frame).ok()
    }
    #[inline(always)]
    pub fn frame_local(&self, frame_index: usize, slot: usize) -> Option<Value> {
        let frame = self.frames.get(frame_index)?;
        self.thread_stack.local(frame, slot)
    }
    #[inline(always)]
    pub fn frame_stack_peek(&self, frame_index: usize) -> Option<Value> {
        let frame = self.frames.get(frame_index)?;
        self.thread_stack.peek_top(frame)
    }
    #[inline]
    pub fn frame_stack_args(
        &self,
        frame_index: usize,
        count: usize,
        out: &mut [Value],
    ) -> Result<usize, ExecutionError> {
        let frame = self
            .frames
            .get(frame_index)
            .ok_or(ExecutionError::InvalidHeapState)?;
        self.thread_stack.peek_logical_args(frame, count, out)
    }
    #[inline]
    pub fn finish_stack_call(
        &mut self,
        frame_index: usize,
        start: usize,
        result: Option<Value>,
    ) -> Result<(), ExecutionError> {
        let frame = self
            .frames
            .get_mut(frame_index)
            .ok_or(ExecutionError::InvalidHeapState)?;
        frame.sp = start;
        if let Some(value) = result {
            self.thread_stack.push_value(frame, value)?;
        }
        frame.position += 1;
        Ok(())
    }
    /// Push a zero-copy callee frame overlapping the caller's top `arg_slots`
    /// operand slots on `self.thread_stack`. Reserves all storage before mutating
    /// any caller state.
    #[inline]
    pub fn push_zero_copy_frame(
        &mut self,
        caller_index: usize,
        target: usize,
        arg_slots: usize,
        invocation_receiver: Option<ObjectId>,
        call_site_pc: Option<usize>,
    ) -> Result<(), ExecutionError> {
        let callee = self
            .program
            .methods
            .get(target)
            .ok_or(ExecutionError::InternalInvariant("missing callee method"))?;
        if callee.max_locals < arg_slots {
            return Err(ExecutionError::InternalInvariant(
                "callee max_locals smaller than argument slots",
            ));
        }
        let caller = self
            .frames
            .get(caller_index)
            .ok_or(ExecutionError::InternalInvariant("missing caller frame"))?;
        let base_slot = caller
            .sp
            .checked_sub(arg_slots)
            .filter(|&b| b >= caller.stack_base)
            .ok_or(ExecutionError::InternalInvariant(
                "validated invocation stack",
            ))?;
        let stack_base = base_slot
            .checked_add(callee.max_locals)
            .ok_or(ExecutionError::AllocationFailed)?;
        let required_len = stack_base
            .checked_add(callee.max_stack)
            .ok_or(ExecutionError::AllocationFailed)?;
        self.frames
            .try_reserve(1)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        self.thread_stack.ensure_len(required_len)?;
        self.thread_stack
            .clear_range(base_slot + arg_slots, stack_base);
        let constructor_super_initialized = callee.constructor && callee.owner == ClassId::Object;
        self.frames[caller_index].sp = base_slot;
        self.frames[caller_index].position += 1;
        self.frames.push(IntFrame {
            method: target,
            position: 0,
            call_site_pc,
            invocation_receiver,
            constructor_super_initialized,
            base_slot,
            stack_base,
            sp: stack_base,
        });
        Ok(())
    }
    /// Push a frame initialized from explicit arguments on top of the active stack.
    pub fn push_explicit_frame(
        &mut self,
        target: usize,
        receiver: Option<Value>,
        arguments: &[Value],
        call_site_pc: Option<usize>,
    ) -> Result<(), ExecutionError> {
        let callee = self
            .program
            .methods
            .get(target)
            .ok_or(ExecutionError::InternalInvariant("missing callee method"))?;
        push_explicit_frame_into(
            &mut self.frames,
            &mut self.thread_stack,
            target,
            callee,
            receiver,
            arguments,
            call_site_pc,
        )
    }
    pub fn result(&self) -> Option<i32> {
        match self.outcome {
            MachineOutcome::Returned(value) => Some(value),
            MachineOutcome::Running
            | MachineOutcome::AwaitingHost
            | MachineOutcome::Failed(_)
            | MachineOutcome::Uncaught(_)
            | MachineOutcome::HostTerminated(_) => None,
        }
    }
    pub fn failure(&self) -> Option<ExecutionError> {
        match self.outcome {
            MachineOutcome::Failed(error) => Some(error),
            MachineOutcome::Running
            | MachineOutcome::AwaitingHost
            | MachineOutcome::Returned(_)
            | MachineOutcome::Uncaught(_)
            | MachineOutcome::HostTerminated(_) => None,
        }
    }
    /// Return the identity of an object that left the active frame chain uncaught.
    pub fn uncaught_exception(&self) -> Option<ObjectId> {
        match self.outcome {
            MachineOutcome::Uncaught(object) => Some(object),
            MachineOutcome::Running
            | MachineOutcome::AwaitingHost
            | MachineOutcome::Returned(_)
            | MachineOutcome::Failed(_)
            | MachineOutcome::HostTerminated(_) => None,
        }
    }
    pub fn host_terminal_outcome(&self) -> Option<HostTerminalOutcome> {
        match self.outcome {
            MachineOutcome::HostTerminated(outcome) => Some(outcome),
            _ => None,
        }
    }
    pub fn object_count(&self) -> usize {
        self.objects.len()
    }

    /// Bind callback authority using identities supplied by the embedding.
    /// A pending pure Echo call is returned for dispatch with its new token.
    pub fn bind_host<P: HostIdentityProvider>(
        &mut self,
        provider: &mut P,
    ) -> Result<Option<HostRequest>, HostBindingError> {
        match self.host_binding {
            HostBindingState::Bound { .. } => return Err(HostBindingError::AlreadyBound),
            HostBindingState::Retired => return Err(HostBindingError::Retired),
            HostBindingState::Unbound => {}
        }
        if !matches!(
            self.outcome,
            MachineOutcome::Running | MachineOutcome::AwaitingHost
        ) {
            return Err(HostBindingError::MachineNotRunning);
        }
        if self
            .pending_host_call
            .is_some_and(|call| call.operation == HostOperation::UnsupportedResource)
        {
            return Err(HostBindingError::UnsupportedPendingResource);
        }
        let owner = provider
            .reserve_owner()
            .map_err(|_| HostBindingError::IdentityUnavailable)?;
        let activation = provider
            .reserve_activation(owner)
            .map_err(|_| HostBindingError::IdentityUnavailable)?;
        self.host_binding = HostBindingState::Bound { owner, activation };
        Ok(self.pending_host_request())
    }

    /// Retire callback authority when the embedding stops or disposes a VM.
    /// The logical guest state is retained for inspection but cannot be rebound.
    pub fn retire_host(&mut self) -> Result<(), HostBindingError> {
        match self.host_binding {
            HostBindingState::Retired => Err(HostBindingError::Retired),
            HostBindingState::Unbound | HostBindingState::Bound { .. } => {
                self.host_binding = HostBindingState::Retired;
                Ok(())
            }
        }
    }

    /// Return the currently dispatchable request, if this machine has both a
    /// pending call and live callback authority.
    pub fn pending_host_request(&self) -> Option<HostRequest> {
        self.host_binding.request(self.pending_host_call?)
    }

    /// Deliver a controlled integer result for the current request. Echo is
    /// deterministic and only accepts the saved argument; the synthetic
    /// unsupported-resource hook has no deterministic result promise.
    pub fn complete_host_request(
        &mut self,
        token: HostToken,
        result: i32,
    ) -> Result<(), HostEventError> {
        let pending = self
            .pending_host_call
            .ok_or(HostEventError::NoPendingRequest)?;
        self.validate_host_token(token, pending)?;
        push_host_result(
            &mut self.thread_stack,
            self.frames.last_mut(),
            &self.program,
            pending,
            result,
        )?;
        self.pending_host_call = None;
        self.outcome = MachineOutcome::Running;
        Ok(())
    }

    pub fn fail_host_request(
        &mut self,
        token: HostToken,
        host_code: u16,
    ) -> Result<(), HostEventError> {
        let pending = self
            .pending_host_call
            .ok_or(HostEventError::NoPendingRequest)?;
        self.validate_host_token(token, pending)?;
        self.pending_host_call = None;
        self.outcome = MachineOutcome::HostTerminated(HostTerminalOutcome::Failed(host_code));
        Ok(())
    }

    pub fn cancel_host_request(&mut self, token: HostToken) -> Result<(), HostEventError> {
        let pending = self
            .pending_host_call
            .ok_or(HostEventError::NoPendingRequest)?;
        self.validate_host_token(token, pending)?;
        self.pending_host_call = None;
        self.outcome = MachineOutcome::HostTerminated(HostTerminalOutcome::Cancelled);
        Ok(())
    }

    pub fn validate_host_token(
        &self,
        token: HostToken,
        pending: PendingHostCall,
    ) -> Result<(), HostEventError> {
        let HostBindingState::Bound { owner, activation } = self.host_binding else {
            return Err(HostEventError::NoCallbackAuthority);
        };
        let expected = HostToken {
            owner,
            activation,
            sequence: pending.sequence,
        };
        if token != expected {
            return Err(HostEventError::StaleToken);
        }
        Ok(())
    }

    /// Return the immutable logical creation trace for a completed Throwable.
    /// Object references and incomplete constructor chains have no trace view.
    pub fn throwable_trace(&self, id: ObjectId) -> Option<&[ThrowableTraceFrame]> {
        let object = heap_object(&self.objects, id)?;
        if !self.program.class_environment.is_throwable(object.class)
            || !object.construction_complete
        {
            return None;
        }
        object.throwable_trace.as_deref()
    }

    /// Inspect the completed throwable's detail message.
    pub fn throwable_message(&self, id: ObjectId) -> Option<Value> {
        let object = heap_object(&self.objects, id)?;
        if !self.program.class_environment.is_throwable(object.class)
            || !object.construction_complete
        {
            return None;
        }
        let field = self
            .program
            .class_environment
            .class(ClassId::Throwable)
            .and_then(|class| class.instance_layout.first())
            .map(|&id| &self.program.fields[id]);
        match field {
            Some(field) => object.instance_value(field.slot, field.value_type),
            None => Some(Value::Null),
        }
    }

    /// Decodes a completed throwable's `detailMessage` `String` to UTF-8.
    pub fn throwable_message_string(&self, id: ObjectId) -> Option<String> {
        let Value::Object(str_id) = self.throwable_message(id)? else {
            return None;
        };
        let obj = heap_object(&self.objects, str_id)?;
        if obj.class != ClassId::String || !obj.construction_complete {
            return None;
        }
        let ObjectBody::String { value, .. } = &obj.body else {
            return None;
        };
        Some(String::from_utf16_lossy(value.as_units()))
    }

    /// Inspect a built-in exception's actual class name without exposing a guest `Class` API.
    pub fn exception_class_name(&self, id: ObjectId) -> Option<&'static str> {
        let object = heap_object(&self.objects, id)?;
        let environment = &self.program.class_environment;
        if !environment.is_throwable(object.class) {
            return None;
        }
        class_name(object.class).or_else(|| {
            environment
                .profile_factory
                .bootstrap()
                .named_exception(environment, object.class)
        })
    }

    /// Read one admitted static field by its exact class-file signature.
    pub fn static_field(&self, name: &[u8], descriptor: &[u8]) -> Option<Value> {
        let field = self.program.fields.iter().find(|field| {
            field.is_static && field.name == name && field.descriptor == descriptor
        })?;
        self.static_fields.get(field.slot).copied()
    }

    pub fn static_field_for_class(
        &self,
        class_name: &[u8],
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<Value> {
        let owner = self.program.class_environment.id_for_name(class_name)?;
        let field_id = self.program.class_environment.resolve_field(
            &self.program.fields,
            owner,
            name,
            descriptor,
        )?;
        let field = &self.program.fields[field_id];
        field
            .is_static
            .then(|| self.static_fields.get(field.slot).copied())
            .flatten()
    }

    /// Read one admitted instance field from a machine-owned guest object.
    pub fn instance_field(&self, id: ObjectId, name: &[u8], descriptor: &[u8]) -> Option<Value> {
        let object = heap_object(&self.objects, id)?;
        let mut current = Some(object.class);
        let field = loop {
            let class = current?;
            let info = self.program.class_environment.class(class)?;
            if let Some(field_id) = info.declared_fields.iter().find(|field_id| {
                let field = &self.program.fields[**field_id];
                !field.is_static && field.name == name && field.descriptor == descriptor
            }) {
                break &self.program.fields[*field_id];
            }
            current = info.superclass;
        };
        let raw = *self.profile_instance_fields(id)?.get(field.slot)?;
        Some(decode_field_value(field.value_type, raw))
    }

    pub fn instance_field_for_class(
        &self,
        id: ObjectId,
        class_name: &[u8],
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<Value> {
        let object = heap_object(&self.objects, id)?;
        let owner = self.program.class_environment.id_for_name(class_name)?;
        if !self
            .program
            .class_environment
            .is_assignable(object.class, owner)
        {
            return None;
        }
        let field_id = self.program.class_environment.resolve_field(
            &self.program.fields,
            owner,
            name,
            descriptor,
        )?;
        let field = &self.program.fields[field_id];
        (!field.is_static)
            .then(|| {
                let raw = *self.profile_instance_fields(id)?.get(field.slot)?;
                Some(decode_field_value(field.value_type, raw))
            })
            .flatten()
    }

    /// Read the VM-owned CLDC Thread lifecycle value for a completed Thread.
    pub fn thread_state(&self, id: ObjectId) -> Option<i32> {
        java_thread::state(&self.program, &self.objects, id)
    }

    /// Set the VM-owned CLDC Thread lifecycle value on a completed Thread.
    pub fn set_thread_state(&mut self, id: ObjectId, state: i32) -> Result<(), ExecutionError> {
        java_thread::set_state(&self.program, &mut self.objects, id, state)
    }

    pub fn begin_host_call(
        &mut self,
        frame_index: usize,
        method_id: usize,
        operation: HostOperation,
        call_site_pc: usize,
    ) -> Step {
        let method = &self.program.methods[method_id];
        debug_assert_eq!(method.native_hook, Some(operation));
        debug_assert_eq!(method.parameters, [ValueType::Int]);
        debug_assert_eq!(method.return_type, ReturnType::Int);
        self.register_host_call(frame_index, operation, call_site_pc)
    }

    pub fn register_host_call(
        &mut self,
        frame_index: usize,
        operation: HostOperation,
        call_site_pc: usize,
    ) -> Step {
        match self.host_binding {
            HostBindingState::Unbound => {
                return Step::HostPrecondition(HostPreconditionFailure::ActivationRequired);
            }
            HostBindingState::Retired => {
                return Step::HostPrecondition(HostPreconditionFailure::ActivationRetired);
            }
            HostBindingState::Bound { .. } => {}
        }
        if self.next_request_sequence == u64::MAX {
            return Step::HostPrecondition(HostPreconditionFailure::RequestSequenceExhausted);
        }

        let frame = &self.frames[frame_index];
        let Some(Value::Int(argument)) = self.thread_stack.peek_top(frame) else {
            unreachable!("verified native argument")
        };
        let Some(continuation) = self.program.methods[frame.method]
            .instructions
            .get(frame.position + 1)
        else {
            return self.fail_step(ExecutionError::InternalInvariant(
                "native call has no continuation",
            ));
        };
        let pending = PendingHostCall {
            operation,
            argument,
            sequence: self.next_request_sequence,
            caller_method: frame.method,
            call_site_pc,
            continuation_pc: continuation.pc,
        };

        let frame = &mut self.frames[frame_index];
        frame.sp -= 1;
        frame.position += 1;
        self.next_request_sequence += 1;
        self.pending_host_call = Some(pending);
        self.outcome = MachineOutcome::AwaitingHost;
        match self.pending_host_request() {
            Some(request) => Step::HostRequested(request),
            None => self.fail_step(ExecutionError::InternalInvariant(
                "host request has no live binding",
            )),
        }
    }
}

pub fn push_host_result(
    thread_stack: &mut ThreadStack,
    frame: Option<&mut IntFrame>,
    program: &IntProgram,
    pending: PendingHostCall,
    result: i32,
) -> Result<(), HostEventError> {
    if pending.operation == HostOperation::Echo && result != pending.argument {
        return Err(HostEventError::MismatchedEchoResult);
    }
    let frame = frame.ok_or(HostEventError::NoPendingRequest)?;
    if frame.method != pending.caller_method
        || frame.stack_words() >= program.methods[frame.method].max_stack
    {
        return Err(HostEventError::NoPendingRequest);
    }
    thread_stack
        .push_value(frame, Value::Int(result))
        .map_err(|_| HostEventError::AllocationFailed)?;
    Ok(())
}
