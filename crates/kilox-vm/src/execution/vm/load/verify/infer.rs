// SPDX-License-Identifier: MPL-2.0

use super::super::*;

impl MethodProgram {
    pub(super) fn infer_frame_states(
        &self,
        methods: &[MethodProgram],
        fields: &[FieldProgram],
        environment: &ClassEnvironment,
        call_sites: &[CallSiteProgram],
    ) -> Result<Vec<Option<FrameShape>>, PrepareError> {
        let instructions = &self.instructions;
        let mut entry = FrameShape {
            stack: Vec::new(),
            locals: vec![None; self.max_locals],
            constructor_super_initialized: self.constructor
                && environment
                    .class(self.owner)
                    .is_some_and(|class| class.superclass.is_none()),
        };
        let mut first_parameter = 0;
        if !self.is_static {
            entry.locals[0] = Some(if self.constructor {
                VerificationValue::UninitializedThis(self.owner)
            } else {
                VerificationValue::Reference(self.owner)
            });
            first_parameter = 1;
        }
        for parameter in &self.parameters {
            entry.locals[first_parameter] = Some(verification_value_type(*parameter));
            if parameter.local_slots() == 2 {
                entry.locals[first_parameter + 1] = Some(VerificationValue::WideTail);
            }
            first_parameter += parameter.local_slots();
        }

        let mut states = vec![None::<FrameShape>; instructions.len()];
        states[0] = Some(entry);
        let mut pending = VecDeque::from([0]);
        let mut in_queue = vec![false; instructions.len()];
        if !in_queue.is_empty() {
            in_queue[0] = true;
        }
        let max_steps = instructions.len().saturating_mul(64).max(4_096);
        let mut steps = 0usize;
        while let Some(index) = pending.pop_front() {
            in_queue[index] = false;
            steps += 1;
            if steps > max_steps {
                return Err(error(
                    instructions[index].pc,
                    PrepareErrorKind::UnsupportedMethod("verification worklist limit exceeded"),
                ));
            }
            let instruction = &instructions[index];
            let mut out = states[index]
                .as_ref()
                .ok_or(prepare_invariant(instruction.pc, "queued state"))?
                .clone();
            let successors = self.step_inferred_op(
                instruction,
                index,
                &mut out,
                methods,
                fields,
                environment,
                call_sites,
            )?;
            if verification_stack_words(&out.stack) > self.max_stack {
                return Err(error(instruction.pc, PrepareErrorKind::StackOverflow));
            }
            self.propagate_successors_and_handlers(
                instruction,
                index,
                &out,
                successors,
                &mut states,
                &mut pending,
                &mut in_queue,
                environment,
            )?;
        }
        Ok(states)
    }

    #[allow(clippy::too_many_arguments)]
    fn step_inferred_op(
        &self,
        instruction: &Instruction,
        index: usize,
        out: &mut FrameShape,
        methods: &[MethodProgram],
        fields: &[FieldProgram],
        environment: &ClassEnvironment,
        call_sites: &[CallSiteProgram],
    ) -> Result<Vec<usize>, PrepareError> {
        let instructions = &self.instructions;
        let successors = match instruction.op {
            Op::Nop => vec![index + 1],
            Op::Push(_) => {
                out.stack.push(VerificationValue::Int);
                vec![index + 1]
            }
            Op::PushLong(_) => {
                out.stack.push(VerificationValue::Long);
                vec![index + 1]
            }
            Op::PushFloat(_) => {
                out.stack.push(VerificationValue::Float);
                vec![index + 1]
            }
            Op::PushDouble(_) => {
                out.stack.push(VerificationValue::Double);
                vec![index + 1]
            }
            Op::PushNull => {
                out.stack.push(VerificationValue::Null);
                vec![index + 1]
            }
            Op::LoadInt(local) | Op::LoadFloat(local) => {
                let value = out.locals[local]
                    .ok_or_else(|| error(instruction.pc, PrepareErrorKind::UninitializedLocal))?;
                let expected = match instruction.op {
                    Op::LoadFloat(_) => VerificationValue::Float,
                    _ => VerificationValue::Int,
                };
                if value != expected {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                out.stack.push(value);
                vec![index + 1]
            }
            Op::LoadLong(local) | Op::LoadDouble(local) => {
                let expected = if matches!(instruction.op, Op::LoadLong(_)) {
                    VerificationValue::Long
                } else {
                    VerificationValue::Double
                };
                if out.locals[local] != Some(expected)
                    || out.locals[local + 1] != Some(VerificationValue::WideTail)
                {
                    return Err(error(instruction.pc, PrepareErrorKind::UninitializedLocal));
                }
                out.stack.push(expected);
                vec![index + 1]
            }
            Op::LoadReference(local) => {
                let value = out.locals[local]
                    .ok_or_else(|| error(instruction.pc, PrepareErrorKind::UninitializedLocal))?;
                if !is_reference_value(value) {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                out.stack.push(value);
                vec![index + 1]
            }
            Op::StoreInt(local) | Op::StoreFloat(local) => {
                let value = pop_type(&mut out.stack, instruction.pc)?;
                let expected = match instruction.op {
                    Op::StoreFloat(_) => VerificationValue::Float,
                    _ => VerificationValue::Int,
                };
                if value != expected {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                store_verifier_local(&mut out.locals, local, value, 1);
                vec![index + 1]
            }
            Op::StoreLong(local) | Op::StoreDouble(local) => {
                let expected = if matches!(instruction.op, Op::StoreLong(_)) {
                    VerificationValue::Long
                } else {
                    VerificationValue::Double
                };
                if pop_type(&mut out.stack, instruction.pc)? != expected {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                store_verifier_local(&mut out.locals, local, expected, 2);
                vec![index + 1]
            }
            Op::StoreReference(local) => {
                let value = pop_type(&mut out.stack, instruction.pc)?;
                if !is_reference_value(value) && !is_uninitialized(value) {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                store_verifier_local(&mut out.locals, local, value, 1);
                vec![index + 1]
            }
            Op::Increment(local, _) => {
                if out.locals[local] != Some(VerificationValue::Int) {
                    return Err(error(instruction.pc, PrepareErrorKind::UninitializedLocal));
                }
                vec![index + 1]
            }
            Op::IntToByte | Op::IntToChar | Op::IntToShort | Op::Negate => {
                if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Int {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                out.stack.push(VerificationValue::Int);
                vec![index + 1]
            }
            Op::InstanceOfMissing => {
                if !is_initialized_reference(pop_type(&mut out.stack, instruction.pc)?) {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                out.stack.push(VerificationValue::Int);
                vec![index + 1]
            }
            Op::CheckCast(target) | Op::InstanceOf(target) => {
                if environment.class(target).is_none()
                    || !is_initialized_reference(pop_type(&mut out.stack, instruction.pc)?)
                {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                out.stack
                    .push(if matches!(instruction.op, Op::CheckCast(_)) {
                        VerificationValue::Reference(target)
                    } else {
                        VerificationValue::Int
                    });
                vec![index + 1]
            }
            Op::NewArray(_) | Op::NewTypedArray(_) => {
                if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Int {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                let array = match instruction.op {
                    Op::NewArray(kind) => kind.class(),
                    Op::NewTypedArray(array) => array,
                    _ => unreachable!(),
                };
                out.stack.push(VerificationValue::Reference(array));
                vec![index + 1]
            }
            Op::NewMultiArray { class, dimensions } => {
                for _ in 0..dimensions {
                    if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Int {
                        return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                    }
                }
                out.stack.push(VerificationValue::Reference(class));
                vec![index + 1]
            }
            Op::InitializeClass(_) | Op::InitializeConstants(_) => vec![index + 1],
            Op::ProfileCall(id) => {
                self.verify_profile_call(id, instruction.pc, out, environment)?;
                vec![index + 1]
            }
            Op::StringLiteral(_)
            | Op::StringInit(_)
            | Op::ThreadInit(_)
            | Op::ByteIo(_)
            | Op::ThrowableTraceLength
            | Op::ThrowableTraceFrame
            | Op::JavaThread(_)
            | Op::StringCall(_)
            | Op::DoubleText(_)
            | Op::FloatText(_)
            | Op::ScalarBits(_)
            | Op::BoxedIntegral(_)
            | Op::Math(_)
            | Op::ClassCall(_) => {
                return self.step_builtin_op(instruction, index, out, environment);
            }
            Op::ArrayCopy
            | Op::ArrayLength
            | Op::ArrayLoad(_)
            | Op::ArrayStore(_)
            | Op::Add
            | Op::Subtract
            | Op::Multiply
            | Op::Divide
            | Op::Remainder
            | Op::And
            | Op::Or
            | Op::Xor
            | Op::ShiftLeft
            | Op::ShiftRight
            | Op::UnsignedShiftRight
            | Op::AddLong
            | Op::SubtractLong
            | Op::MultiplyLong
            | Op::DivideLong
            | Op::RemainderLong
            | Op::AndLong
            | Op::OrLong
            | Op::XorLong
            | Op::ShiftLeftLong
            | Op::ShiftRightLong
            | Op::UnsignedShiftRightLong
            | Op::NegateLong
            | Op::IntToLong
            | Op::LongToInt
            | Op::CompareLong
            | Op::AddFloat
            | Op::SubtractFloat
            | Op::MultiplyFloat
            | Op::DivideFloat
            | Op::RemainderFloat
            | Op::CompareFloat { .. }
            | Op::AddDouble
            | Op::SubtractDouble
            | Op::MultiplyDouble
            | Op::DivideDouble
            | Op::RemainderDouble
            | Op::CompareDouble { .. }
            | Op::NegateFloat
            | Op::IntToFloat
            | Op::LongToFloat
            | Op::FloatToInt
            | Op::FloatToLong
            | Op::NegateDouble
            | Op::IntToDouble
            | Op::LongToDouble
            | Op::FloatToDouble
            | Op::DoubleToInt
            | Op::DoubleToLong
            | Op::DoubleToFloat
            | Op::GetStatic(_)
            | Op::PutStatic(_)
            | Op::GetField(_, _)
            | Op::PutField(_, _)
            | Op::MonitorEnter
            | Op::MonitorExit
            | Op::ObjectMonitor(_) => {
                return self.step_scalar_and_field_op(instruction, index, out, fields, environment);
            }
            Op::CompareBranch(_, target) => {
                let rhs = pop_type(&mut out.stack, instruction.pc)?;
                let lhs = pop_type(&mut out.stack, instruction.pc)?;
                if lhs != VerificationValue::Int || rhs != VerificationValue::Int {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                check_uninitialized_back_edge(out, instructions, index, target, instruction.pc)?;
                vec![target, index + 1]
            }
            Op::ZeroBranch(_, target) => {
                let value = pop_type(&mut out.stack, instruction.pc)?;
                if value != VerificationValue::Int {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                check_uninitialized_back_edge(out, instructions, index, target, instruction.pc)?;
                vec![target, index + 1]
            }
            Op::ReferenceCompareBranch(_, target) => {
                let rhs = pop_type(&mut out.stack, instruction.pc)?;
                let lhs = pop_type(&mut out.stack, instruction.pc)?;
                if !is_initialized_reference(lhs) || !is_initialized_reference(rhs) {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                check_uninitialized_back_edge(out, instructions, index, target, instruction.pc)?;
                vec![target, index + 1]
            }
            Op::NullBranch(_, target) => {
                let value = pop_type(&mut out.stack, instruction.pc)?;
                if !is_initialized_reference(value) {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                check_uninitialized_back_edge(out, instructions, index, target, instruction.pc)?;
                vec![target, index + 1]
            }
            Op::Goto(target) => {
                check_uninitialized_back_edge(out, instructions, index, target, instruction.pc)?;
                vec![target]
            }
            Op::Switch(id) => {
                if pop_type(&mut out.stack, instruction.pc)? != VerificationValue::Int {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                let table = self
                    .switches
                    .get(id)
                    .ok_or_else(|| error(instruction.pc, PrepareErrorKind::InvalidSwitch))?;
                for target in table.targets() {
                    check_uninitialized_back_edge(
                        out,
                        instructions,
                        index,
                        target,
                        instruction.pc,
                    )?;
                }
                table.targets().collect()
            }
            Op::AllocateObject(class) => {
                out.stack.push(VerificationValue::Uninitialized {
                    site: instruction.pc,
                    class,
                });
                vec![index + 1]
            }
            Op::Pop
            | Op::Pop2
            | Op::Duplicate
            | Op::Duplicate2
            | Op::DuplicateUnder { .. }
            | Op::Swap => {
                apply_stack_operation(instruction.op, &mut out.stack, |value| value.is_wide())
                    .map_err(|kind| error(instruction.pc, kind))?;
                vec![index + 1]
            }

            Op::SessionCall(_)
            | Op::CurrentTimeMillis
            | Op::SystemGc
            | Op::NativeCall(_)
            | Op::SystemCall(_)
            | Op::Call(_)
            | Op::CallInstance(_) => {
                return self.step_call_op(
                    instruction,
                    index,
                    out,
                    methods,
                    environment,
                    call_sites,
                );
            }
            Op::ReturnInt | Op::ReturnFloat | Op::ReturnLong | Op::ReturnDouble => {
                let (return_type, expected) = match instruction.op {
                    Op::ReturnFloat => (ReturnType::Float, VerificationValue::Float),
                    Op::ReturnLong => (ReturnType::Long, VerificationValue::Long),
                    Op::ReturnDouble => (ReturnType::Double, VerificationValue::Double),
                    _ => (ReturnType::Int, VerificationValue::Int),
                };
                if self.return_type != return_type || out.stack.is_empty() {
                    return Err(error(instruction.pc, PrepareErrorKind::InvalidReturnStack));
                }
                if out.stack.pop() != Some(expected) {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                out.stack.clear();
                Vec::new()
            }
            Op::ReturnReference => {
                if !matches!(self.return_type, ReturnType::Reference(_)) || out.stack.is_empty() {
                    return Err(error(instruction.pc, PrepareErrorKind::InvalidReturnStack));
                }
                let ReturnType::Reference(class) = self.return_type else {
                    unreachable!();
                };
                let value = out
                    .stack
                    .pop()
                    .ok_or(prepare_invariant(instruction.pc, "non-empty return stack"))?;
                if !assignable_to(value, ValueType::Reference(class), environment) {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                out.stack.clear();
                Vec::new()
            }
            Op::ReturnVoid => {
                if self.return_type != ReturnType::Void {
                    return Err(error(instruction.pc, PrepareErrorKind::InvalidReturnStack));
                }
                if self.constructor && !out.constructor_super_initialized {
                    return Err(error(instruction.pc, PrepareErrorKind::InvalidConstructor));
                }
                out.stack.clear();
                Vec::new()
            }
            Op::Throw => {
                let thrown = pop_type(&mut out.stack, instruction.pc)?;
                if !matches!(thrown, VerificationValue::Null)
                    && !matches!(
                        thrown,
                        VerificationValue::Reference(class)
                            if environment.is_throwable(class)
                    )
                {
                    return Err(error(instruction.pc, PrepareErrorKind::TypeMismatch));
                }
                Vec::new()
            }
            Op::LinkageError(_) | Op::DeferredTrap(_) => Vec::new(),
            Op::Invoke(_)
            | Op::InvokeSpecial(_)
            | Op::InvokeVirtual(_)
            | Op::InvokeInterface { .. } => {
                return Err(error(
                    instruction.pc,
                    PrepareErrorKind::InvalidMethodReference,
                ));
            }
            Op::WideConstant(_) | Op::LoadConstant(_) => {
                return Err(error(
                    instruction.pc,
                    PrepareErrorKind::InvalidConstantReference,
                ));
            }
            Op::New(_)
            | Op::NewReferenceArrayConstant(_)
            | Op::NewMultiArrayConstant { .. }
            | Op::CheckCastConstant(_)
            | Op::InstanceOfConstant(_) => {
                return Err(error(
                    instruction.pc,
                    PrepareErrorKind::InvalidClassReference,
                ));
            }
        };
        Ok(successors)
    }

    #[allow(clippy::too_many_arguments)]
    fn propagate_successors_and_handlers(
        &self,
        instruction: &Instruction,
        index: usize,
        out: &FrameShape,
        successors: Vec<usize>,
        states: &mut [Option<FrameShape>],
        pending: &mut VecDeque<usize>,
        in_queue: &mut [bool],
        environment: &ClassEnvironment,
    ) -> Result<(), PrepareError> {
        let instructions = &self.instructions;
        let covered_handlers: Vec<(usize, ClassId)> = self
            .exception_handlers
            .iter()
            .filter(|handler| instruction.pc >= handler.start_pc && instruction.pc < handler.end_pc)
            .map(|handler| {
                (
                    handler.handler_index,
                    handler.catch_class.unwrap_or(ClassId::Throwable),
                )
            })
            .collect();
        // Freeze the handler's instruction-entry locals before successor
        // merges can update this slot through a back edge or self-handler.
        // Per JVMS §4.10.2.4: if an exception-covered constructor call promotes
        // an uninitialized local alias, clear that slot to top (None) on handler
        // entry so handlers that read it are rejected while valid try/catch
        // blocks that never touch the slot succeed.
        let exception_state = if let Some((_, catch_class)) = covered_handlers.first() {
            let mut state = states[index]
                .as_ref()
                .ok_or(prepare_invariant(
                    instruction.pc,
                    "queued handler state is absent",
                ))?
                .clone();
            if matches!(instruction.op, Op::Call(_)) {
                for (slot, after) in state.locals.iter_mut().zip(&out.locals) {
                    if slot.is_some_and(is_uninitialized) && *slot != *after {
                        *slot = None;
                    }
                }
            }
            state.stack.clear();
            state.stack.push(VerificationValue::Reference(*catch_class));
            Some(state)
        } else {
            None
        };
        for successor in successors {
            if successor >= instructions.len() {
                return Err(error(instruction.pc, PrepareErrorKind::MissingReturn));
            }
            merge_successor_state(
                instructions,
                states,
                pending,
                in_queue,
                successor,
                out,
                environment,
            )?;
        }
        for (successor, catch_class) in covered_handlers {
            let mut handler_state = exception_state
                .as_ref()
                .ok_or(prepare_invariant(instruction.pc, "handler entry state"))?
                .clone();
            handler_state.stack[0] = VerificationValue::Reference(catch_class);
            if successor <= index {
                if let Some(target_pc) = instructions.get(successor).map(|inst| inst.pc) {
                    for slot in &mut handler_state.locals {
                        if matches!(
                            *slot,
                            Some(VerificationValue::Uninitialized { site, .. }) if site >= target_pc
                        ) {
                            *slot = None;
                        }
                    }
                }
            }
            check_uninitialized_back_edge(
                &handler_state,
                instructions,
                index,
                successor,
                instruction.pc,
            )?;
            merge_successor_state(
                instructions,
                states,
                pending,
                in_queue,
                successor,
                &handler_state,
                environment,
            )?;
        }
        Ok(())
    }
}
