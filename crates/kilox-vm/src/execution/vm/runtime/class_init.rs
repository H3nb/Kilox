// SPDX-License-Identifier: GPL-3.0-only
//! Class initialization continuations and VM-owned class state.

use super::*;

const INITIALIZER: &[u8] = b"<clinit>";
const DRIVER: &[u8] = b"<kilox-class-init>";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Uninitialized,
    Initializing(u64),
    Initialized,
    Erroneous,
}

pub type States = BTreeMap<ClassId, Status>;

pub struct ExceptionRoute {
    pub handler: Option<(usize, usize)>,
    pub wrapper: Option<(usize, usize)>,
}

pub fn initial_states(program: &IntProgram) -> States {
    program
        .class_environment
        .initializers
        .keys()
        .copied()
        .map(|class| (class, Status::Uninitialized))
        .collect()
}

pub fn driver(method: &MethodProgram) -> bool {
    method.name == DRIVER
}

pub fn initializer_fault_site(method: &MethodProgram, pc: usize) -> bool {
    driver(method)
        && method
            .instructions
            .get(pc)
            .is_some_and(|instruction| matches!(instruction.op, Op::Call(_)))
}

pub fn enqueue(class: ClassId, queue: &mut BundleMethodQueue<'_, '_>) -> Result<(), PrepareError> {
    if !queue.environment.is_bundle_class(class)
        || queue.environment.initializers.contains_key(&class)
    {
        return Ok(());
    }
    // Build from the first known ancestor down. An otherwise empty subclass
    // still owns its initialization while its superclass runs.
    let mut chain = Vec::new();
    let mut current = class;
    while queue.environment.is_bundle_class(current)
        && !queue.environment.initializers.contains_key(&current)
    {
        let info = queue
            .environment
            .class(current)
            .ok_or(prepare_invariant(0, "linked user class"))?;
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
            .ok_or(prepare_invariant(0, "linked user class"))?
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

pub fn operation_class(program: &IntProgram, op: Op) -> Option<ClassId> {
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

pub fn entry_class(program: &IntProgram, frame: &IntFrame) -> Option<ClassId> {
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

pub fn erroneous_class(machine: &IntMachine, frame: &IntFrame, op: Op) -> Option<ClassId> {
    entry_class(&machine.program, frame)
        .into_iter()
        .chain(operation_class(&machine.program, op))
        .find(|class| machine.class_initialization.get(class) == Some(&Status::Erroneous))
}

pub fn will_throw_error(machine: &IntMachine, frame: &IntFrame, op: Op) -> bool {
    erroneous_class(machine, frame, op).is_some()
}

pub fn fail_frames(
    program: &IntProgram,
    states: &mut States,
    frames: &[IntFrame],
) -> Result<(), ExecutionError> {
    for frame in frames {
        let method = &program.methods[frame.method];
        if driver(method) {
            *states
                .get_mut(&method.owner)
                .ok_or(ExecutionError::InternalInvariant(
                    "active initializer has no state",
                ))? = Status::Erroneous;
        }
    }
    Ok(())
}

impl IntMachine {
    pub fn request_class_initialization(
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
                let name = self
                    .program
                    .class_environment
                    .class(class)
                    .map(|info| String::from_utf8_lossy(&info.name).into_owned());
                Some(self.throw_implicit_exception_with_message(
                    ClassId::NoClassDefFoundError,
                    name.as_deref(),
                    pc,
                    owns_monitor,
                ))
            }
            Status::Uninitialized => {
                if self.frames.len().saturating_add(reserved_frames) >= MAX_FRAMES {
                    self.outcome = MachineOutcome::Failed(ExecutionError::CallDepthExceeded);
                    return Some(Step::Failed(ExecutionError::CallDepthExceeded));
                }
                let method = self.program.class_environment.initializers[&class];
                if let Err(reason) = push_explicit_frame_into(
                    &mut self.frames,
                    &mut self.thread_stack,
                    method,
                    &self.program.methods[method],
                    None,
                    &[],
                    Some(pc),
                ) {
                    self.outcome = MachineOutcome::Failed(reason);
                    return Some(Step::Failed(reason));
                }
                let Some(status) = self.class_initialization.get_mut(&class) else {
                    return Some(self.fail_step(ExecutionError::InternalInvariant(
                        "prepared initializer has no state",
                    )));
                };
                *status = Status::Initializing(thread);
                Some(Step::Advanced { next_pc: self.pc() })
            }
        }
    }

    pub fn finish_class_initialization(&mut self, frame: &IntFrame) -> Result<(), ExecutionError> {
        let method = &self.program.methods[frame.method];
        if driver(method) {
            *self.class_initialization.get_mut(&method.owner).ok_or(
                ExecutionError::InternalInvariant("active initializer has no state"),
            )? = Status::Initialized;
            self.refresh_class_init_flags();
        }
        Ok(())
    }
}

impl SchedulerMachine {
    pub fn wake_class_initialization_waiters(&mut self) {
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
