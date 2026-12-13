// SPDX-License-Identifier: GPL-3.0-only
use crate::execution::vm::prepare_invariant;
use crate::execution::vm::{
    enqueue_bundle_method, error, select_class_implementation, BundleMethodQueue, CallKind,
    CallSiteProgram, ClassId, FieldProgram, Instruction, IntProgram, MethodProgram, Op,
    PrepareError, PrepareErrorKind, ReturnType, ValueType,
};

use super::binding::append_instance_fields;
use super::{
    NAME_DESCRIPTOR, NAME_NAME, PRIORITY_NAME, STATE_DESCRIPTOR, STATE_NAME, TARGET_DESCRIPTOR,
    TARGET_NAME,
};

use super::binding::{ensure_fields, ThreadCall, ThreadConstructor};
use super::{name_slot, priority_slot};

pub fn enqueue_builtin(
    owner: ClassId,
    index: usize,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    let declaration = queue
        .environment
        .class(owner)
        .and_then(|class| class.methods.get(index))
        .cloned()
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    if let Some(id) = declaration.program_method {
        return Ok(id);
    }
    if owner != ClassId::Thread {
        return Err(error(pc, PrepareErrorKind::UnresolvedMethod));
    }
    ensure_fields(queue.environment, queue.fields, pc)?;
    let constructor = ThreadConstructor::resolve(&declaration.name, &declaration.descriptor);
    let call = ThreadCall::resolve(&declaration.name, &declaration.descriptor);
    if matches!(
        call,
        Some(ThreadCall::GetPriority | ThreadCall::SetPriority | ThreadCall::ToString)
    ) && priority_slot(queue.environment, queue.fields).is_none()
    {
        append_instance_fields(
            queue.environment,
            queue.fields,
            &[(PRIORITY_NAME, b"I", ValueType::Int)],
            pc,
        )?;
    }
    if matches!(
        call,
        Some(ThreadCall::GetName | ThreadCall::SetName | ThreadCall::ToString)
    ) && name_slot(queue.environment, queue.fields).is_none()
    {
        append_instance_fields(
            queue.environment,
            queue.fields,
            &[(
                NAME_NAME,
                NAME_DESCRIPTOR,
                ValueType::Reference(ClassId::String),
            )],
            pc,
        )?;
    }
    if constructor.is_none() && call.is_none() && declaration.name != b"run" {
        return Err(error(pc, PrepareErrorKind::UnresolvedMethod));
    }
    let id = queue.methods.len();
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let declaration_slot = queue
        .environment
        .class_mut(owner)
        .and_then(|class| class.methods.get_mut(index))
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    queue.methods.push(None);
    declaration_slot.program_method = Some(id);
    let method = build_method(constructor, call, queue, pc)?;
    queue.methods[id] = Some(method);
    Ok(id)
}

fn build_method(
    constructor: Option<ThreadConstructor>,
    call: Option<ThreadCall>,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<MethodProgram, PrepareError> {
    if let Some(constructor) = constructor {
        let parent = queue
            .environment
            .class(ClassId::Object)
            .and_then(|class| {
                class
                    .methods
                    .iter()
                    .position(|method| method.name == b"<init>" && method.descriptor == b"()V")
            })
            .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
        let parent = queue
            .environment
            .class(ClassId::Object)
            .and_then(|class| class.methods.get(parent))
            .and_then(|method| method.program_method)
            .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
        let (name, descriptor) = constructor.signature();
        let instructions = vec![
            Instruction {
                pc: 0,
                op: Op::LoadReference(0),
            },
            Instruction {
                pc: 1,
                op: Op::Call(parent),
            },
            Instruction {
                pc: 4,
                op: Op::ThreadInit(constructor),
            },
            Instruction {
                pc: 5,
                op: Op::ReturnVoid,
            },
        ];
        Ok(MethodProgram {
            instructions,
            code_len: 6,
            max_stack: 2,
            max_locals: match constructor {
                ThreadConstructor::Default => 1,
                ThreadConstructor::Runnable | ThreadConstructor::Named => 2,
                ThreadConstructor::RunnableNamed => 3,
            },
            parameters: match constructor {
                ThreadConstructor::Default => Vec::new(),
                ThreadConstructor::Runnable => vec![ValueType::Reference(ClassId::Runnable)],
                ThreadConstructor::Named => vec![ValueType::Reference(ClassId::String)],
                ThreadConstructor::RunnableNamed => vec![
                    ValueType::Reference(ClassId::Runnable),
                    ValueType::Reference(ClassId::String),
                ],
            },
            return_type: ReturnType::Void,
            owner: ClassId::Thread,
            access_flags: 1,
            is_static: false,
            constructor: true,
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            exception_handlers: Vec::new(),
            native_hook: None,
            switches: Vec::new(),
        })
    } else if let Some(call) = call {
        let (name, descriptor) = call.signature();
        let mut operations = Vec::new();
        if !call.is_static() {
            operations.push(Op::LoadReference(0));
            if call == ThreadCall::SetPriority {
                operations.push(Op::LoadInt(1));
            } else if call == ThreadCall::SetName {
                operations.push(Op::LoadReference(1));
            } else if call == ThreadCall::JoinTimeout {
                operations.push(Op::LoadLong(1));
            }
        } else if call == ThreadCall::Sleep {
            operations.push(Op::LoadLong(0));
        }
        operations.push(Op::JavaThread(call));
        operations.push(match call.result() {
            Some(ValueType::Reference(_)) => Op::ReturnReference,
            Some(ValueType::Int) => Op::ReturnInt,
            Some(_) => return Err(error(pc, PrepareErrorKind::UnresolvedMethod)),
            None => Op::ReturnVoid,
        });
        Ok(MethodProgram {
            code_len: operations.len(),
            instructions: operations
                .into_iter()
                .enumerate()
                .map(|(pc, op)| Instruction { pc, op })
                .collect(),
            max_stack: match call {
                ThreadCall::JoinTimeout => 3,
                ThreadCall::Sleep | ThreadCall::SetPriority | ThreadCall::SetName => 2,
                _ => 1,
            },
            max_locals: call
                .parameters()
                .iter()
                .map(|parameter| parameter.local_slots())
                .sum::<usize>()
                + usize::from(!call.is_static()),
            parameters: call.parameters().to_vec(),
            return_type: call
                .result()
                .map_or(ReturnType::Void, |result| match result {
                    ValueType::Int => ReturnType::Int,
                    ValueType::Long => ReturnType::Long,
                    ValueType::Float => ReturnType::Float,
                    ValueType::Double => ReturnType::Double,
                    ValueType::Reference(class) => ReturnType::Reference(class),
                }),
            owner: ClassId::Thread,
            access_flags: match call {
                ThreadCall::IsAlive
                | ThreadCall::GetPriority
                | ThreadCall::SetPriority
                | ThreadCall::Join
                | ThreadCall::JoinTimeout => 0x0011,
                ThreadCall::CurrentThread
                | ThreadCall::Yield
                | ThreadCall::Sleep
                | ThreadCall::ActiveCount => 0x0009,
                ThreadCall::Start
                | ThreadCall::Interrupt
                | ThreadCall::GetName
                | ThreadCall::SetName
                | ThreadCall::ToString => 0x0001,
            },
            is_static: call.is_static(),
            constructor: false,
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            exception_handlers: Vec::new(),
            native_hook: None,
            switches: Vec::new(),
        })
    } else {
        build_run_method(queue, pc)
    }
}

fn build_run_method(
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<MethodProgram, PrepareError> {
    let site = runnable_site(queue, pc)?;
    let target = queue
        .environment
        .class(ClassId::Thread)
        .ok_or(prepare_invariant(0, "Thread bootstrap class"))?
        .declared_fields
        .iter()
        .find(|field_id| {
            let field = &queue.fields[**field_id];
            field.name == TARGET_NAME && field.descriptor == TARGET_DESCRIPTOR
        })
        .copied()
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedField))?;
    Ok(MethodProgram {
        instructions: vec![
            Instruction {
                pc: 0,
                op: Op::LoadReference(0),
            },
            Instruction {
                pc: 1,
                op: Op::GetField(target, ClassId::Thread),
            },
            Instruction {
                pc: 2,
                op: Op::Duplicate,
            },
            Instruction {
                pc: 3,
                op: Op::NullBranch(true, 6),
            },
            Instruction {
                pc: 4,
                op: Op::CallInstance(site),
            },
            Instruction {
                pc: 5,
                op: Op::ReturnVoid,
            },
            Instruction { pc: 6, op: Op::Pop },
            Instruction {
                pc: 7,
                op: Op::ReturnVoid,
            },
        ],
        code_len: 8,
        max_stack: 2,
        max_locals: 1,
        parameters: Vec::new(),
        return_type: ReturnType::Void,
        owner: ClassId::Thread,
        access_flags: 1,
        is_static: false,
        constructor: false,
        name: b"run".to_vec(),
        descriptor: b"()V".to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    })
}

fn runnable_site(queue: &mut BundleMethodQueue<'_, '_>, pc: usize) -> Result<usize, PrepareError> {
    let receivers = queue
        .environment
        .users
        .iter()
        .filter(|class| {
            !class.is_abstract
                && !class.is_interface
                && queue.environment.is_assignable(class.id, ClassId::Runnable)
        })
        .map(|class| class.id)
        .chain(std::iter::once(ClassId::Thread))
        .collect::<Vec<_>>();
    let mut targets = Vec::new();
    for receiver in receivers {
        let Some((owner, index)) =
            select_class_implementation(queue.environment, receiver, b"run", b"()V")
        else {
            continue;
        };
        let declaration = queue
            .environment
            .class(owner)
            .and_then(|class| class.methods.get(index))
            .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
        if declaration.access_flags & 0x0400 != 0 {
            continue;
        }
        if declaration.access_flags & 0x0001 == 0 {
            return Err(error(pc, PrepareErrorKind::InvalidMethodAccessFlags));
        }
        let target = enqueue_bundle_method(owner, index, queue, pc)?;
        targets.push((receiver, target));
    }
    if targets.is_empty() {
        return Err(error(pc, PrepareErrorKind::UnresolvedMethod));
    }
    let site_id = queue.call_sites.len();
    queue.call_sites.push(CallSiteProgram {
        owner: ClassId::Runnable,
        kind: CallKind::Interface,
        name: b"run".to_vec(),
        descriptor: b"()V".to_vec(),
        parameters: Vec::new(),
        return_type: ReturnType::Void,
        targets,
        monomorphic_target: None,
    });
    Ok(site_id)
}

pub fn prepare_run_methods(
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<(), PrepareError> {
    let receivers = queue
        .environment
        .users
        .iter()
        .filter(|class| {
            !class.is_abstract
                && !class.is_interface
                && queue
                    .environment
                    .is_class_assignable(class.id, ClassId::Thread)
        })
        .map(|class| class.id)
        .chain(std::iter::once(ClassId::Thread))
        .collect::<Vec<_>>();
    for receiver in receivers {
        let (owner, index) =
            select_class_implementation(queue.environment, receiver, b"run", b"()V")
                .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
        enqueue_bundle_method(owner, index, queue, pc)?;
    }
    Ok(())
}

pub(super) fn thread_state_field(program: &IntProgram) -> Option<&FieldProgram> {
    program.fields.iter().find(|field| {
        field.owner == ClassId::Thread
            && field.name == STATE_NAME
            && field.descriptor == STATE_DESCRIPTOR
            && !field.is_static
    })
}

pub(super) fn thread_target_field(program: &IntProgram) -> Option<&FieldProgram> {
    program.fields.iter().find(|field| {
        field.owner == ClassId::Thread
            && field.name == TARGET_NAME
            && field.descriptor == TARGET_DESCRIPTOR
            && !field.is_static
    })
}
