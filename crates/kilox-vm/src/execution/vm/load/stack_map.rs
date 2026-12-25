// SPDX-License-Identifier: MPL-2.0
//! Optional legacy StackMap cross-checks for closed-bundle methods.

use super::{
    diagnostics, error, is_array_class, referenced_class_name, ClassEnvironment, ClassFile,
    ClassId, Code, FrameShape, Instruction, MethodProgram, Op, PrepareError, PrepareErrorKind,
    VerificationValue, MAX_EXCEPTION_HANDLERS, MAX_MIDLET_HANDLER_CHECKS,
};

pub(super) fn check_exception_table_budget(
    code: &Code<'_>,
    large_methods: bool,
) -> Result<(), PrepareError> {
    let count = code.exceptions.len();
    if count > usize::from(u16::MAX) || !large_methods && count > MAX_EXCEPTION_HANDLERS {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedExceptionHandler("handler count limit"),
        ));
    }
    if large_methods && count.saturating_mul(code.instructions.len()) > MAX_MIDLET_HANDLER_CHECKS {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedExceptionHandler("handler verification budget exceeded"),
        ));
    }
    Ok(())
}

pub struct Frame {
    pub position: usize,
    locals: Vec<Option<VerificationValue>>,
    stack: Vec<VerificationValue>,
}

pub(super) fn attribute<'a>(
    class: &ClassFile<'a>,
    code: &Code<'a>,
) -> Result<Option<&'a [u8]>, PrepareError> {
    let mut map = None;
    for attribute in &code.attributes {
        if class.utf8_bytes(attribute.name_index) != Some(b"StackMap") {
            // JVMS 2nd ed. §4.7. A bounded attribute that we do not use is
            // opaque, including later StackMapTable metadata.
            continue;
        }
        if map.replace(attribute.info).is_some() {
            return Err(invalid(0));
        }
    }
    Ok(map)
}

pub fn decode(
    info: &[u8],
    method: &MethodProgram,
    class: &ClassFile<'_>,
    environment: &ClassEnvironment,
    allow_unresolved: bool,
) -> Result<Vec<Frame>, PrepareError> {
    let mut reader = Reader {
        info,
        method,
        class,
        environment,
        allow_unresolved,
    };
    let count = usize::from(reader.word(0)?);
    if count > method.instructions.len() || count > reader.info.len() / 6 {
        return Err(invalid(0));
    }
    let mut frames = Vec::new();
    frames
        .try_reserve_exact(count)
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    let mut previous_pc = None;
    for _ in 0..count {
        let pc = usize::from(reader.word(0)?);
        if previous_pc.is_some_and(|previous| pc <= previous) {
            return Err(invalid(pc));
        }
        previous_pc = Some(pc);
        let position = method
            .instructions
            .binary_search_by_key(&pc, |instruction| instruction.pc)
            .map_err(|_| invalid(pc))?;
        let local_types = reader.types(pc, method.max_locals)?;
        let mut locals = Vec::with_capacity(method.max_locals);
        for value in local_types {
            locals.push(value);
            if value.is_some_and(|value| value.is_wide()) {
                locals.push(Some(VerificationValue::WideTail));
            }
        }
        locals.resize(method.max_locals, None);
        let stack = reader
            .types(pc, method.max_stack)?
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| invalid(pc))?;
        frames.push(Frame {
            position,
            locals,
            stack,
        });
    }
    if !reader.info.is_empty() {
        return Err(invalid(previous_pc.unwrap_or(0)));
    }
    Ok(frames)
}

pub(super) fn check_verified_frames(
    method: &MethodProgram,
    states: &[Option<FrameShape>],
    declared: &[Frame],
    environment: &ClassEnvironment,
    allow_unreachable: bool,
) -> Result<(), PrepareError> {
    if !allow_unreachable {
        require_all_reachable(method, states)?;
    }
    let mut liveness: Option<Vec<[u64; 8]>> = None;
    for declared_frame in declared {
        let Some(inferred) = states.get(declared_frame.position).and_then(Option::as_ref) else {
            if allow_unreachable {
                // JVMS §4.10.2: unreachable instructions and their dead stack-map
                // frames are never executed and are skipped in MIDlet mode.
                continue;
            }
            return Err(error(
                method.code_len,
                PrepareErrorKind::UnreachableInstruction,
            ));
        };
        check_frame(method, declared_frame, inferred, environment, &mut liveness)?;
    }
    Ok(())
}

#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn collect_reachable_positions(
    method: &MethodProgram,
    states: &[Option<FrameShape>],
    requested_positions: &[usize],
) -> Result<Vec<FrameShape>, PrepareError> {
    require_all_reachable(method, states)?;
    let mut requested = Vec::new();
    requested
        .try_reserve_exact(requested_positions.len())
        .map_err(|_| error(method.code_len, PrepareErrorKind::AllocationFailed))?;
    for &position in requested_positions {
        let state = states
            .get(position)
            .and_then(Option::as_ref)
            .ok_or_else(|| error(method.code_len, PrepareErrorKind::UnreachableInstruction))?;
        requested.push(state.clone());
    }
    Ok(requested)
}

fn require_all_reachable(
    method: &MethodProgram,
    states: &[Option<FrameShape>],
) -> Result<(), PrepareError> {
    for (index, state) in states.iter().enumerate() {
        if state.is_none() {
            let kind = if index > 0 && is_return(method.instructions[index - 1].op) {
                PrepareErrorKind::InstructionsAfterReturn
            } else {
                PrepareErrorKind::UnreachableInstruction
            };
            return Err(error(method.instructions[index].pc, kind));
        }
    }
    Ok(())
}

fn check_frame(
    method: &MethodProgram,
    declared: &Frame,
    inferred: &FrameShape,
    environment: &ClassEnvironment,
    liveness: &mut Option<Vec<[u64; 8]>>,
) -> Result<(), PrepareError> {
    let locals_match = inferred
        .locals
        .iter()
        .zip(&declared.locals)
        .enumerate()
        .all(|(slot, (&actual, &expected))| match (actual, expected) {
            (Some(actual), Some(expected)) => matches_type(actual, expected, environment),
            (Some(_), None) => {
                if slot < 512 {
                    let table = liveness.get_or_insert_with(|| compute_live_locals(method));
                    !bit_is_set(&table[declared.position], slot)
                } else {
                    !is_local_live_from(method, declared.position, slot)
                }
            }
            (None, None) => true,
            (None, Some(_)) => false,
        });
    let stack_matches = inferred.stack.len() == declared.stack.len()
        && inferred
            .stack
            .iter()
            .zip(&declared.stack)
            .all(|(&actual, &expected)| matches_type(actual, expected, environment));
    if !locals_match || !stack_matches {
        return Err(error(
            method.instructions[declared.position].pc,
            PrepareErrorKind::StackMapTypeMismatch,
        ));
    }
    Ok(())
}

#[inline]
fn set_bit(bits: &mut [u64; 8], slot: usize) {
    if slot < 512 {
        bits[slot >> 6] |= 1u64 << (slot & 63);
    }
}

#[inline]
fn bit_is_set(bits: &[u64; 8], slot: usize) -> bool {
    slot < 512 && (bits[slot >> 6] & (1u64 << (slot & 63))) != 0
}

/// Computes backward dataflow liveness for local slots `0..512` across every
/// instruction in `method` once, replacing per-(frame, slot) CFG traversals.
fn compute_live_locals(method: &MethodProgram) -> Vec<[u64; 8]> {
    let len = method.instructions.len();
    let mut live_in = vec![[0u64; 8]; len];
    let mut changed = true;
    while changed {
        changed = false;
        for pos in (0..len).rev() {
            let instruction = &method.instructions[pos];
            let mut gen = [0u64; 8];
            let mut kill = [0u64; 8];
            match instruction.op {
                Op::LoadInt(local)
                | Op::LoadFloat(local)
                | Op::LoadReference(local)
                | Op::Increment(local, _) => set_bit(&mut gen, local),
                Op::LoadLong(local) | Op::LoadDouble(local) => {
                    set_bit(&mut gen, local);
                    set_bit(&mut gen, local + 1);
                }
                Op::StoreInt(local) | Op::StoreFloat(local) | Op::StoreReference(local) => {
                    set_bit(&mut kill, local);
                }
                Op::StoreLong(local) | Op::StoreDouble(local) => {
                    set_bit(&mut kill, local);
                    set_bit(&mut kill, local + 1);
                }
                _ => {}
            }
            let mut out = [0u64; 8];
            let merge = |target: usize, dst: &mut [u64; 8]| {
                if let Some(bits) = live_in.get(target) {
                    for (d, &s) in dst.iter_mut().zip(bits.iter()) {
                        *d |= s;
                    }
                }
            };
            match instruction.op {
                Op::ReturnInt
                | Op::ReturnLong
                | Op::ReturnFloat
                | Op::ReturnDouble
                | Op::ReturnReference
                | Op::ReturnVoid
                | Op::Throw
                | Op::LinkageError(_)
                | Op::DeferredTrap(_) => {}
                Op::Goto(target) => merge(target, &mut out),
                Op::CompareBranch(_, target)
                | Op::ZeroBranch(_, target)
                | Op::ReferenceCompareBranch(_, target)
                | Op::NullBranch(_, target) => {
                    merge(target, &mut out);
                    merge(pos + 1, &mut out);
                }
                Op::Switch(id) => {
                    for target in method.switches[id].targets() {
                        merge(target, &mut out);
                    }
                }
                _ => merge(pos + 1, &mut out),
            }
            // Any exception transfers control before a local write at `pos` completes.
            let mut exc = [0u64; 8];
            for handler in &method.exception_handlers {
                if instruction.pc >= handler.start_pc && instruction.pc < handler.end_pc {
                    merge(handler.handler_index, &mut exc);
                }
            }
            let mut next = [0u64; 8];
            for w in 0..8 {
                next[w] = gen[w] | exc[w] | (out[w] & !kill[w]);
            }
            if next != live_in[pos] {
                live_in[pos] = next;
                changed = true;
            }
        }
    }
    live_in
}

/// Returns whether `slot` may be read on any reachable path from `start`
/// before being overwritten or returning.
fn is_local_live_from(method: &MethodProgram, start: usize, slot: usize) -> bool {
    let len = method.instructions.len();
    let mut visited = vec![false; len];
    let mut worklist = vec![start];
    while let Some(pos) = worklist.pop() {
        if pos >= len || visited[pos] {
            continue;
        }
        visited[pos] = true;
        let instruction = &method.instructions[pos];
        // Any exception raised at `pos` transfers control before a local write completes.
        for handler in &method.exception_handlers {
            if instruction.pc >= handler.start_pc
                && instruction.pc < handler.end_pc
                && !visited[handler.handler_index]
            {
                worklist.push(handler.handler_index);
            }
        }
        match instruction.op {
            Op::LoadInt(local)
            | Op::LoadFloat(local)
            | Op::LoadReference(local)
            | Op::Increment(local, _)
                if local == slot =>
            {
                return true;
            }
            Op::LoadLong(local) | Op::LoadDouble(local) if local == slot || local + 1 == slot => {
                return true;
            }
            Op::StoreInt(local) | Op::StoreFloat(local) | Op::StoreReference(local)
                if local == slot =>
            {
                continue;
            }
            Op::StoreLong(local) | Op::StoreDouble(local) if local == slot || local + 1 == slot => {
                continue;
            }
            _ => {}
        }
        match instruction.op {
            Op::ReturnInt
            | Op::ReturnLong
            | Op::ReturnFloat
            | Op::ReturnDouble
            | Op::ReturnReference
            | Op::ReturnVoid
            | Op::Throw
            | Op::LinkageError(_)
            | Op::DeferredTrap(_) => {}
            Op::Goto(target) => worklist.push(target),
            Op::CompareBranch(_, target)
            | Op::ZeroBranch(_, target)
            | Op::ReferenceCompareBranch(_, target)
            | Op::NullBranch(_, target) => {
                worklist.push(target);
                worklist.push(pos + 1);
            }
            Op::Switch(id) => {
                worklist.extend(method.switches[id].targets());
            }
            _ => worklist.push(pos + 1),
        }
    }
    false
}

fn matches_type(
    actual: VerificationValue,
    expected: VerificationValue,
    environment: &ClassEnvironment,
) -> bool {
    use VerificationValue::{Null, Reference};

    match (actual, expected) {
        (Null, Reference(_)) => true,
        (Reference(actual), Reference(expected)) => {
            // Legacy CLDC typechecking treats interface targets like Object
            // for class references. These maps never refine inferred state.
            environment.is_assignable(actual, expected)
                || !is_array_class(actual)
                    && environment
                        .class(expected)
                        .is_some_and(|info| info.is_interface)
        }
        _ => actual == expected,
    }
}

struct Reader<'a, 'method, 'class> {
    info: &'a [u8],
    method: &'method MethodProgram,
    class: &'method ClassFile<'class>,
    environment: &'method ClassEnvironment,
    allow_unresolved: bool,
}

impl Reader<'_, '_, '_> {
    fn word(&mut self, pc: usize) -> Result<u16, PrepareError> {
        let (bytes, rest) = self
            .info
            .split_first_chunk::<2>()
            .ok_or_else(|| invalid(pc))?;
        self.info = rest;
        Ok(u16::from_be_bytes(*bytes))
    }

    fn types(
        &mut self,
        pc: usize,
        max_words: usize,
    ) -> Result<Vec<Option<VerificationValue>>, PrepareError> {
        let count = usize::from(self.word(pc)?);
        if count > max_words || count > self.info.len() {
            return Err(invalid(pc));
        }
        let mut types = Vec::with_capacity(count);
        let mut words = count;
        for _ in 0..count {
            let value = self.value(pc)?;
            if value.is_some_and(|value| value.is_wide()) {
                words += 1;
                if words > max_words {
                    return Err(invalid(pc));
                }
            }
            types.push(value);
        }
        Ok(types)
    }

    fn value(&mut self, pc: usize) -> Result<Option<VerificationValue>, PrepareError> {
        let (&tag, rest) = self.info.split_first().ok_or_else(|| invalid(pc))?;
        self.info = rest;
        let value = match tag {
            0 => return Ok(None),
            1 => VerificationValue::Int,
            2 => VerificationValue::Float,
            3 => VerificationValue::Double,
            4 => VerificationValue::Long,
            5 => VerificationValue::Null,
            6 if self.method.constructor => VerificationValue::UninitializedThis(self.method.owner),
            7 => {
                let index = self.word(pc)?;
                let name = referenced_class_name(self.class, index, pc).map_err(|_| invalid(pc))?;
                let class = match self.environment.id_for_name(name) {
                    Some(class) => class,
                    None if self.allow_unresolved => ClassId::Object,
                    None => {
                        return Err(error(
                            pc,
                            PrepareErrorKind::UnsupportedMethod(
                                "stack map type outside closed bundle",
                            ),
                        ));
                    }
                };
                VerificationValue::Reference(class)
            }
            8 => {
                let site = usize::from(self.word(pc)?);
                let position = self
                    .method
                    .instructions
                    .binary_search_by_key(&site, |instruction| instruction.pc)
                    .map_err(|_| invalid(pc))?;
                let class = match self.method.instructions[position].op {
                    Op::AllocateObject(class) => class,
                    Op::LinkageError(_) | Op::DeferredTrap(_) if self.allow_unresolved => {
                        ClassId::Object
                    }
                    _ => return Err(invalid(pc)),
                };
                VerificationValue::Uninitialized { site, class }
            }
            _ => return Err(invalid(pc)),
        };
        Ok(Some(value))
    }
}

fn invalid(pc: usize) -> PrepareError {
    error(pc, PrepareErrorKind::InvalidStackMap)
}

pub(super) fn check_uninitialized_back_edge(
    shape: &FrameShape,
    instructions: &[Instruction],
    index: usize,
    target: usize,
    pc: usize,
) -> Result<(), PrepareError> {
    if target <= index {
        let target_pc = instructions
            .get(target)
            .map_or(usize::MAX, |instruction| instruction.pc);
        let loops_over_new = |value| {
            matches!(
                value,
                VerificationValue::Uninitialized { site, .. } if site >= target_pc
            )
        };
        if shape.stack.iter().copied().any(loops_over_new)
            || shape.locals.iter().flatten().copied().any(loops_over_new)
        {
            diagnostics::record_prepare_detail(format!(
                "uninitialized back-edge to pc={target_pc} (stack={:?}, locals={:?})",
                shape.stack, shape.locals
            ));
            return Err(error(pc, PrepareErrorKind::InvalidConstructor));
        }
    }
    Ok(())
}

pub(super) fn is_return(op: Op) -> bool {
    matches!(
        op,
        Op::ReturnInt
            | Op::ReturnLong
            | Op::ReturnFloat
            | Op::ReturnDouble
            | Op::ReturnReference
            | Op::ReturnVoid
    )
}

#[cfg(test)]
#[path = "stack_map/tests.rs"]
mod tests;
