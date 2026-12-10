// SPDX-License-Identifier: GPL-3.0-only
use super::super::*;

use super::{
    ensure_message_field, is_class, is_getter, DESCRIPTION_DESCRIPTOR, GET_MESSAGE,
    INT_CONSTRUCTOR, MESSAGE_CONSTRUCTOR, PRINT_STACK_TRACE, TO_STRING, VOID_DESCRIPTOR,
};

pub fn enqueue(
    owner: ClassId,
    member_index: usize,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    let declaration = queue
        .environment
        .class(owner)
        .and_then(|class| class.methods.get(member_index))
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    if let Some(id) = declaration.program_method {
        return Ok(id);
    }
    let method = if owner == ClassId::Throwable {
        if is_getter(&declaration.name, &declaration.descriptor) {
            let field = ensure_message_field(queue, pc)?;
            getter(field)
        } else if declaration.name == TO_STRING && declaration.descriptor == DESCRIPTION_DESCRIPTOR
        {
            class_reflection::ensure_field(queue.environment, queue.fields, pc)?;
            let call_site = message_call_site(queue, pc)?;
            to_string(call_site)
        } else if declaration.name == PRINT_STACK_TRACE && declaration.descriptor == VOID_DESCRIPTOR
        {
            let to_string = byte_io::virtual_site(
                queue,
                ClassId::Throwable,
                TO_STRING,
                DESCRIPTION_DESCRIPTOR,
                pc,
            )?;
            let stream = queue
                .environment
                .id_for_name(standard_streams::STREAM_NAME)
                .ok_or_else(|| error(pc, PrepareErrorKind::InvalidClassReference))?;
            let println =
                byte_io::virtual_site(queue, stream, b"println", b"(Ljava/lang/String;)V", pc)?;
            let error_field =
                standard_streams::standard_error_field(queue.environment, queue.fields)
                    .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedField))?;
            print_stack_trace(error_field, to_string, println)
        } else {
            return Err(error(pc, PrepareErrorKind::UnresolvedMethod));
        }
    } else {
        let with_message = declaration.descriptor == MESSAGE_CONSTRUCTOR;
        let parent =
            superclass(owner).ok_or(prepare_invariant(0, "checked exception superclass"))?;
        let superclass_constructor = if is_class(parent) {
            enqueue(parent, 0, queue, pc)?
        } else {
            queue
                .environment
                .declared_method(parent, b"<init>", b"()V")
                .and_then(|method| method.program_method)
                .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?
        };
        let mut method = bootstrap_super_constructor(owner, superclass_constructor);
        if with_message {
            let field = ensure_message_field(queue, pc)?;
            method.instructions.pop();
            method.instructions.extend([
                Instruction {
                    pc: 4,
                    op: Op::LoadReference(0),
                },
                Instruction {
                    pc: 5,
                    op: Op::LoadReference(1),
                },
                Instruction {
                    pc: 6,
                    op: Op::PutField(field, ClassId::Throwable),
                },
                Instruction {
                    pc: 9,
                    op: Op::ReturnVoid,
                },
            ]);
            method.code_len = 10;
            method.max_stack = 2;
            method.max_locals = 2;
            method
                .parameters
                .push(ValueType::Reference(ClassId::String));
            method.descriptor = MESSAGE_CONSTRUCTOR.to_vec();
        }
        method
    };
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let id = queue.methods.len();
    queue.methods.push(Some(method));
    queue
        .environment
        .class_mut(owner)
        .ok_or(prepare_invariant(0, "checked exception method owner"))?
        .methods[member_index]
        .program_method = Some(id);
    Ok(id)
}

pub fn ensure_bootstrap_throwable_constructor(
    queue: &mut BundleMethodQueue<'_, '_>,
    owner: ClassId,
    descriptor: &[u8],
    pc: usize,
) -> Result<usize, PrepareError> {
    let int_constructor = matches!(
        owner,
        ClassId::ArrayIndexOutOfBoundsException | ClassId::StringIndexOutOfBoundsException
    ) && descriptor == INT_CONSTRUCTOR;
    if queue.environment.is_bundle_class(owner)
        || !queue.environment.is_throwable(owner)
        || (descriptor != VOID_DESCRIPTOR && descriptor != MESSAGE_CONSTRUCTOR && !int_constructor)
    {
        return Err(error(pc, PrepareErrorKind::UnresolvedMethod));
    }

    let existing = queue.environment.class(owner).and_then(|class| {
        class
            .methods
            .iter()
            .position(|method| method.name == b"<init>" && method.descriptor == descriptor)
    });
    if let Some(index) = existing {
        if let Some(id) = queue
            .environment
            .class(owner)
            .and_then(|class| class.methods[index].program_method)
        {
            return Ok(id);
        }
        if is_class(owner) {
            return enqueue(owner, index, queue, pc);
        }
    }

    let parent = queue
        .environment
        .class(owner)
        .and_then(|class| class.superclass)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidClassReference))?;
    let parent_init = if let Some(id) = queue
        .environment
        .declared_method(parent, b"<init>", VOID_DESCRIPTOR)
        .and_then(|method| method.program_method)
    {
        id
    } else if is_class(parent) {
        enqueue(parent, 0, queue, pc)?
    } else {
        ensure_bootstrap_throwable_constructor(queue, parent, VOID_DESCRIPTOR, pc)?
    };

    let mut method = bootstrap_super_constructor(owner, parent_init);
    if descriptor == MESSAGE_CONSTRUCTOR {
        let field = ensure_message_field(queue, pc)?;
        method.instructions.pop();
        method.instructions.extend([
            Instruction {
                pc: 4,
                op: Op::LoadReference(0),
            },
            Instruction {
                pc: 5,
                op: Op::LoadReference(1),
            },
            Instruction {
                pc: 6,
                op: Op::PutField(field, ClassId::Throwable),
            },
            Instruction {
                pc: 9,
                op: Op::ReturnVoid,
            },
        ]);
        method.code_len = 10;
        method.max_stack = 2;
        method.max_locals = 2;
        method
            .parameters
            .push(ValueType::Reference(ClassId::String));
        method.descriptor = MESSAGE_CONSTRUCTOR.to_vec();
    } else if int_constructor {
        let field = ensure_message_field(queue, pc)?;
        method.instructions.pop();
        method.instructions.extend([
            Instruction {
                pc: 4,
                op: Op::LoadReference(0),
            },
            Instruction {
                pc: 5,
                op: Op::LoadInt(1),
            },
            Instruction {
                pc: 6,
                op: Op::StringCall(StringCall::IntValue),
            },
            Instruction {
                pc: 9,
                op: Op::PutField(field, ClassId::Throwable),
            },
            Instruction {
                pc: 12,
                op: Op::ReturnVoid,
            },
        ]);
        method.code_len = 13;
        method.max_stack = 2;
        method.max_locals = 2;
        method.parameters.push(ValueType::Int);
        method.descriptor = INT_CONSTRUCTOR.to_vec();
    }

    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    if existing.is_none() {
        queue
            .environment
            .class_mut(owner)
            .ok_or_else(|| error(pc, PrepareErrorKind::InvalidClassReference))?
            .methods
            .try_reserve(1)
            .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    }
    let id = queue.methods.len();
    queue.methods.push(Some(method));
    let class = queue
        .environment
        .class_mut(owner)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidClassReference))?;
    if let Some(index) = existing {
        class.methods[index].program_method = Some(id);
    } else {
        class.methods.push(MethodDeclaration {
            name: b"<init>".to_vec(),
            descriptor: descriptor.to_vec(),
            access_flags: 0x0001,
            program_method: Some(id),
        });
    }
    Ok(id)
}

fn message_call_site(
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    if let Some((index, _)) = queue.call_sites.iter().enumerate().find(|(_, site)| {
        site.owner == ClassId::Throwable
            && site.kind == CallKind::Virtual
            && site.name == GET_MESSAGE
            && site.descriptor == DESCRIPTION_DESCRIPTOR
    }) {
        return Ok(index);
    }

    byte_io::virtual_site(
        queue,
        ClassId::Throwable,
        GET_MESSAGE,
        DESCRIPTION_DESCRIPTOR,
        pc,
    )
}

pub(super) fn getter(field: usize) -> MethodProgram {
    MethodProgram {
        instructions: vec![
            Instruction {
                pc: 0,
                op: Op::LoadReference(0),
            },
            Instruction {
                pc: 1,
                op: Op::GetField(field, ClassId::Throwable),
            },
            Instruction {
                pc: 4,
                op: Op::ReturnReference,
            },
        ],
        code_len: 5,
        max_stack: 1,
        max_locals: 1,
        parameters: Vec::new(),
        return_type: ReturnType::Reference(ClassId::String),
        owner: ClassId::Throwable,
        access_flags: 0x0001,
        is_static: false,
        constructor: false,
        name: GET_MESSAGE.to_vec(),
        descriptor: DESCRIPTION_DESCRIPTOR.to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    }
}

pub(super) fn to_string(message_call_site: usize) -> MethodProgram {
    let instructions = [
        Op::LoadReference(0),
        Op::ClassCall(ClassCall::GetClass(ClassId::Throwable)),
        Op::ClassCall(ClassCall::GetName),
        Op::StoreReference(1),
        Op::LoadReference(0),
        Op::CallInstance(message_call_site),
        Op::StoreReference(2),
        Op::LoadReference(2),
        Op::NullBranch(true, 19),
        Op::LoadReference(1),
        Op::Push(i32::from(b':')),
        Op::StringCall(strings::StringCall::CharValue),
        Op::StringCall(strings::StringCall::Concat),
        Op::Push(i32::from(b' ')),
        Op::StringCall(strings::StringCall::CharValue),
        Op::StringCall(strings::StringCall::Concat),
        Op::LoadReference(2),
        Op::StringCall(strings::StringCall::Concat),
        Op::ReturnReference,
        Op::LoadReference(1),
        Op::ReturnReference,
    ]
    .into_iter()
    .enumerate()
    .map(|(pc, op)| Instruction { pc, op })
    .collect();
    MethodProgram {
        instructions,
        code_len: 21,
        max_stack: 3,
        max_locals: 3,
        parameters: Vec::new(),
        return_type: ReturnType::Reference(ClassId::String),
        owner: ClassId::Throwable,
        access_flags: 0x0001,
        is_static: false,
        constructor: false,
        name: TO_STRING.to_vec(),
        descriptor: DESCRIPTION_DESCRIPTOR.to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    }
}

pub(super) fn print_stack_trace(
    error_field: usize,
    to_string: usize,
    println: usize,
) -> MethodProgram {
    let ops = [
        Op::GetStatic(error_field),
        Op::LoadReference(0),
        Op::CallInstance(to_string),
        Op::CallInstance(println),
        Op::LoadReference(0),
        Op::ThrowableTraceLength,
        Op::StoreInt(1),
        Op::LoadInt(1),
        Op::ZeroBranch(Comparison::Equal, 16),
        Op::Increment(1, -1),
        Op::GetStatic(error_field),
        Op::LoadReference(0),
        Op::LoadInt(1),
        Op::ThrowableTraceFrame,
        Op::CallInstance(println),
        Op::Goto(7),
        Op::ReturnVoid,
    ];
    MethodProgram {
        instructions: ops
            .into_iter()
            .enumerate()
            .map(|(pc, op)| Instruction { pc, op })
            .collect(),
        code_len: 17,
        max_stack: 3,
        max_locals: 2,
        parameters: Vec::new(),
        return_type: ReturnType::Void,
        owner: ClassId::Throwable,
        access_flags: 0x0001,
        is_static: false,
        constructor: false,
        name: PRINT_STACK_TRACE.to_vec(),
        descriptor: VOID_DESCRIPTOR.to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    }
}
