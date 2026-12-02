// SPDX-License-Identifier: GPL-3.0-only
//! Class initialization continuations and VM-owned class state.

use super::*;

const INITIALIZER: &[u8] = b"<clinit>";
const DRIVER: &[u8] = b"<kilox-class-init>";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Status {
    Uninitialized,
    Initializing(u64),
    Initialized,
    Erroneous,
}

pub(super) type States = BTreeMap<ClassId, Status>;

pub(super) struct ExceptionRoute {
    pub(super) handler: Option<(usize, usize)>,
    pub(super) wrapper: Option<(usize, usize)>,
}

pub(super) fn uses(program: &IntProgram) -> bool {
    !program.class_environment.initializers.is_empty()
}

pub(super) fn initial_states(program: &IntProgram) -> States {
    program
        .class_environment
        .initializers
        .keys()
        .copied()
        .map(|class| (class, Status::Uninitialized))
        .collect()
}

pub(super) fn driver(method: &MethodProgram) -> bool {
    method.name == DRIVER
}

pub(super) fn initializer_fault_site(method: &MethodProgram, pc: usize) -> bool {
    driver(method)
        && method
            .instructions
            .get(pc)
            .is_some_and(|instruction| matches!(instruction.op, Op::Call(_)))
}

pub(super) fn enqueue(
    class: ClassId,
    queue: &mut BundleMethodQueue<'_, '_>,
) -> Result<(), PrepareError> {
    if !matches!(class, ClassId::User(_)) || queue.environment.initializers.contains_key(&class) {
        return Ok(());
    }
    // Build from the first known ancestor down. An otherwise empty subclass
    // still owns its initialization while its superclass runs.
    let mut chain = Vec::new();
    let mut current = class;
    while matches!(current, ClassId::User(_))
        && !queue.environment.initializers.contains_key(&current)
    {
        let info = queue.environment.class(current).expect("linked user class");
        chain.push((
            current,
            info.methods
                .iter()
                .position(|method| method.name == INITIALIZER),
        ));
        if info.is_interface {
            break;
        }
        current = info.superclass.unwrap_or(ClassId::Object);
    }
    let mut previous = queue
        .environment
        .initializers
        .contains_key(&current)
        .then_some(current);
    for (owner, initializer) in chain.into_iter().rev() {
        let declared_fields = &queue
            .environment
            .class(owner)
            .expect("linked user class")
            .declared_fields;
        let has_string_constants = declared_fields.iter().any(|&id| {
            queue.fields[id].is_static
                && matches!(
                    queue.fields[id].constant_value,
                    Some(FieldConstantValue::StringLiteral(_))
                )
        });
        if initializer.is_none() && previous.is_none() && !has_string_constants {
            continue;
        }
        let mut ops = Vec::new();
        if let Some(parent) = previous {
            ops.push(Op::InitializeClass(parent));
        }
        let has_primitive_constants = declared_fields.iter().any(|&id| {
            queue.fields[id].is_static
                && matches!(
                    queue.fields[id].constant_value,
                    Some(FieldConstantValue::Primitive(_))
                )
        });
        if has_primitive_constants {
            ops.push(Op::InitializeConstants(owner));
        }
        for &field_id in declared_fields {
            if let Some(FieldConstantValue::StringLiteral(literal)) =
                queue.fields[field_id].constant_value
            {
                ops.push(Op::StringLiteral(literal));
                ops.push(Op::PutStatic(field_id));
            }
        }
        if let Some(member) = initializer {
            let target = enqueue_bundle_method(owner, member, queue, 0)?;
            ops.push(Op::Call(target));
        }
        ops.push(Op::ReturnVoid);
        if queue.methods.len() >= u16::MAX as usize {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("initialization method limit"),
            ));
        }
        queue
            .methods
            .try_reserve(1)
            .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
        queue
            .environment
            .initializers
            .insert(owner, queue.methods.len());
        queue.methods.push(Some(MethodProgram {
            instructions: ops
                .iter()
                .enumerate()
                .map(|(pc, &op)| Instruction { pc, op })
                .collect(),
            code_len: ops.len(),
            max_stack: usize::from(has_string_constants),
            max_locals: 0,
            parameters: Vec::new(),
            return_type: ReturnType::Void,
            owner,
            access_flags: 0x0008,
            is_static: true,
            constructor: false,
            name: DRIVER.to_vec(),
            descriptor: b"()V".to_vec(),
            exception_handlers: Vec::new(),
            native_hook: None,
            switches: Vec::new(),
        }));
        previous = Some(owner);
    }
    Ok(())
}

pub(super) fn operation_class(program: &IntProgram, op: Op) -> Option<ClassId> {
    match op {
        Op::InitializeClass(owner) | Op::AllocateObject(owner) => Some(owner),
        Op::GetStatic(field) | Op::PutStatic(field) => Some(program.fields.get(field)?.owner),
        Op::Call(target) => {
            let target = program.methods.get(target)?;
            (target.is_static && target.name != INITIALIZER).then_some(target.owner)
        }
        _ => None,
    }
}

pub(super) fn entry_class(program: &IntProgram, frame: &IntFrame) -> Option<ClassId> {
    let method = program.methods.get(frame.method)?;
    if frame.call_site_pc.is_none()
        && frame.position == 0
        && (method.is_static || method.constructor)
        && program
            .class_environment
            .initializers
            .contains_key(&method.owner)
    {
        return Some(method.owner);
    }
    None
}

pub(super) fn trigger_at(
    program: &IntProgram,
    method: &MethodProgram,
    pc: usize,
    class: ClassId,
    root: bool,
) -> bool {
    let entry =
        root && pc == 0 && (method.is_static || method.constructor) && method.owner == class;
    entry
        || method
            .instructions
            .binary_search_by_key(&pc, |instruction| instruction.pc)
            .ok()
            .is_some_and(|index| {
                let op = method.instructions[index].op;
                operation_class(program, op) == Some(class)
                    || op == Op::ClassCall(ClassCall::ForName)
            })
}

pub(super) fn will_throw_error(machine: &IntMachine, frame: &IntFrame, op: Op) -> bool {
    entry_class(&machine.program, frame)
        .into_iter()
        .chain(operation_class(&machine.program, op))
        .any(|class| machine.class_initialization.get(&class) == Some(&Status::Erroneous))
}

pub(super) fn validate_static_fields(
    program: &IntProgram,
    states: &States,
    fields: &[Value],
) -> Result<(), CheckpointError> {
    for field in program.fields.iter().filter(|field| field.is_static) {
        if states.get(&field.owner) == Some(&Status::Uninitialized)
            && fields.get(field.slot) != Some(&default_value(field.value_type))
        {
            return Err(CheckpointError::InvalidFrame);
        }
    }
    Ok(())
}

pub(super) fn checkpoint_edge(
    program: &IntProgram,
    caller: &IntFrame,
    child: &IntFrame,
    objects: &[ObjectRecord],
) -> bool {
    let method = &program.methods[caller.method];
    let target = &program.methods[child.method];
    let instruction = &method.instructions[caller.position];
    program.class_environment.initializers.get(&target.owner) == Some(&child.method)
        && child.call_site_pc == Some(instruction.pc)
        && (entry_class(program, caller) == Some(target.owner)
            || operation_class(program, instruction.op) == Some(target.owner)
            || instruction.op == Op::ClassCall(ClassCall::ForName)
                && class_reflection::for_name_argument(&program.class_environment, caller, objects)
                    == Some(target.owner))
}

pub(super) fn fail_frames(program: &IntProgram, states: &mut States, frames: &[IntFrame]) {
    for frame in frames {
        let method = &program.methods[frame.method];
        if driver(method) {
            *states.get_mut(&method.owner).expect("active initializer") = Status::Erroneous;
        }
    }
}

#[cfg(feature = "legacy-checkpoint")]
pub(super) fn encode(
    writer: &mut CheckpointWriter,
    states: &States,
) -> Result<(), CheckpointError> {
    // The bundle identity fixes the order and number of tracked classes.
    for status in states.values() {
        match status {
            Status::Uninitialized => writer.u8(0)?,
            Status::Initializing(owner) => {
                writer.u8(1)?;
                writer.u64(*owner)?;
            }
            Status::Initialized => writer.u8(2)?,
            Status::Erroneous => writer.u8(3)?,
        }
    }
    Ok(())
}

#[cfg(feature = "legacy-checkpoint")]
pub(super) fn decode(
    reader: &mut CheckpointReader<'_>,
    program: &IntProgram,
) -> Result<States, CheckpointError> {
    program
        .class_environment
        .initializers
        .keys()
        .map(|&class| {
            let status = match reader.u8()? {
                0 => Status::Uninitialized,
                1 => Status::Initializing(reader.u64()?),
                2 => Status::Initialized,
                3 => Status::Erroneous,
                _ => return Err(CheckpointError::InvalidEncoding),
            };
            Ok((class, status))
        })
        .collect()
}

pub(super) fn validate<'a>(
    program: &IntProgram,
    states: &States,
    contexts: impl IntoIterator<Item = (u64, &'a [IntFrame], Option<SchedulerBlock>)>,
) -> Result<(), CheckpointError> {
    if !states
        .keys()
        .eq(program.class_environment.initializers.keys())
    {
        return Err(CheckpointError::InvalidFrame);
    }
    let mut active = std::collections::BTreeSet::new();
    for (thread, frames, blocked) in contexts {
        for frame in frames {
            let method = program
                .methods
                .get(frame.method)
                .ok_or(CheckpointError::InvalidFrame)?;
            if driver(method)
                && (states.get(&method.owner) != Some(&Status::Initializing(thread))
                    || !active.insert(method.owner))
            {
                return Err(CheckpointError::InvalidFrame);
            }
        }
        if let Some(SchedulerBlock::ClassInitialization(index)) = blocked {
            let class = ClassId::User(index);
            let frame = frames.last().ok_or(CheckpointError::InvalidFrame)?;
            let method = &program.methods[frame.method];
            let op = method
                .instructions
                .get(frame.position)
                .ok_or(CheckpointError::InvalidFrame)?
                .op;
            if !matches!(states.get(&class), Some(Status::Initializing(owner)) if *owner != thread)
                || (entry_class(program, frame) != Some(class)
                    && operation_class(program, op) != Some(class))
            {
                return Err(CheckpointError::InvalidFrame);
            }
        }
    }
    if states
        .iter()
        .any(|(class, status)| matches!(status, Status::Initializing(_)) && !active.contains(class))
    {
        return Err(CheckpointError::InvalidFrame);
    }
    Ok(())
}

impl IntMachine {
    pub(super) fn request_class_initialization(
        &mut self,
        class: ClassId,
        thread: u64,
        pc: usize,
        owns_monitor: bool,
        reserved_frames: usize,
    ) -> Option<Step> {
        match self.class_initialization[&class] {
            Status::Initialized => None,
            Status::Initializing(owner) if owner == thread => None,
            Status::Initializing(_) => {
                let ClassId::User(index) = class else {
                    unreachable!("guest initializer");
                };
                Some(Step::ClassInitializationBlocked(index))
            }
            Status::Erroneous => {
                Some(self.throw_implicit_exception(ClassId::NoClassDefFoundError, pc, owns_monitor))
            }
            Status::Uninitialized => {
                if self.frames.len().saturating_add(reserved_frames) >= MAX_FRAMES {
                    self.outcome = MachineOutcome::Failed(ExecutionError::CallDepthExceeded);
                    return Some(Step::Failed(ExecutionError::CallDepthExceeded));
                }
                if self.frames.try_reserve(1).is_err() {
                    self.outcome = MachineOutcome::Failed(ExecutionError::AllocationFailed);
                    return Some(Step::Failed(ExecutionError::AllocationFailed));
                }
                let method = self.program.class_environment.initializers[&class];
                self.frames.push(IntFrame::new(
                    method,
                    &self.program.methods[method],
                    None,
                    &[],
                    Some(pc),
                ));
                *self
                    .class_initialization
                    .get_mut(&class)
                    .expect("prepared initializer") = Status::Initializing(thread);
                Some(Step::Advanced { next_pc: self.pc() })
            }
        }
    }

    pub(super) fn finish_class_initialization(&mut self, frame: &IntFrame) {
        let method = &self.program.methods[frame.method];
        if driver(method) {
            *self
                .class_initialization
                .get_mut(&method.owner)
                .expect("active initializer") = Status::Initialized;
            self.refresh_class_init_flags();
        }
    }
}

impl SchedulerMachine {
    pub(super) fn wake_class_initialization_waiters(&mut self) {
        if !self.has_class_init_waiters {
            return;
        }
        let mut any_remaining = false;
        for context in &mut self.contexts {
            if let Some(SchedulerBlock::ClassInitialization(index)) = context.blocked {
                if !matches!(
                    self.engine.class_initialization[&ClassId::User(index)],
                    Status::Initializing(_)
                ) {
                    context.blocked = None;
                    self.ready.push_back(context.id);
                } else {
                    any_remaining = true;
                }
            }
        }
        self.has_class_init_waiters = any_remaining;
        if self.selected.is_none() && !self.ready.is_empty() {
            self.select_next();
        }
    }
}
