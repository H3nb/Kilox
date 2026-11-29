// SPDX-License-Identifier: GPL-3.0-only
//! CLDC exception constructors and Throwable message/description methods.

use super::*;
use crate::class_library::integral;

const GET_MESSAGE: &[u8] = b"getMessage";
const TO_STRING: &[u8] = b"toString";
const DESCRIPTION_DESCRIPTOR: &[u8] = b"()Ljava/lang/String;";
const PRINT_STACK_TRACE: &[u8] = b"printStackTrace";
const VOID_DESCRIPTOR: &[u8] = b"()V";
const MESSAGE_CONSTRUCTOR: &[u8] = b"(Ljava/lang/String;)V";
const INT_CONSTRUCTOR: &[u8] = b"(I)V";
const NO_SUCH_ELEMENT: &[u8] = b"java/util/NoSuchElementException";
const EMPTY_STACK: &[u8] = b"java/util/EmptyStackException";

pub(super) fn is_class(class: ClassId) -> bool {
    matches!(
        class,
        ClassId::IoException
            | ClassId::EofException
            | ClassId::UtfDataFormatException
            | ClassId::NoSuchElementException
            | ClassId::EmptyStackException
            | ClassId::SecurityException
            | ClassId::Error
            | ClassId::NoClassDefFoundError
    ) || is_reflection_class(class)
}

pub(super) fn is_reflection_class(class: ClassId) -> bool {
    matches!(
        class,
        ClassId::InstantiationException | ClassId::IllegalAccessException
    )
}

pub(super) fn is_getter(name: &[u8], descriptor: &[u8]) -> bool {
    name == GET_MESSAGE && descriptor == DESCRIPTION_DESCRIPTOR
}

pub(super) fn is_dispatch_method(name: &[u8], descriptor: &[u8]) -> bool {
    (descriptor == DESCRIPTION_DESCRIPTOR && matches!(name, GET_MESSAGE | TO_STRING))
        || (name == PRINT_STACK_TRACE && descriptor == VOID_DESCRIPTOR)
}

pub(super) fn is_generated_method(method: &MethodProgram) -> bool {
    method.owner == ClassId::Throwable && is_dispatch_method(&method.name, &method.descriptor)
}

pub(super) fn register(environment: &mut ClassEnvironment, classes: &[ClassFile<'_>]) {
    let no_such_element = (environment.class(ClassId::Vector).is_some()
        || form::references(classes, &[NO_SUCH_ELEMENT]))
    .then_some((
        ClassId::NoSuchElementException,
        NO_SUCH_ELEMENT,
        ClassId::RuntimeException,
    ));
    let empty_stack = (environment.class(ClassId::Stack).is_some()
        || form::references(classes, &[EMPTY_STACK]))
    .then_some((
        ClassId::EmptyStackException,
        EMPTY_STACK,
        ClassId::RuntimeException,
    ));
    let security = (environment.class(ClassId::SecurityException).is_none()
        && (form::references(classes, &[b"java/lang/SecurityException"])
            || system::exit_referenced(classes)))
    .then_some((
        ClassId::SecurityException,
        b"java/lang/SecurityException".as_slice(),
        ClassId::RuntimeException,
    ));
    for (id, name, parent) in [
        (
            ClassId::IoException,
            b"java/io/IOException".as_slice(),
            ClassId::Exception,
        ),
        (
            ClassId::EofException,
            b"java/io/EOFException".as_slice(),
            ClassId::IoException,
        ),
        (
            ClassId::UtfDataFormatException,
            b"java/io/UTFDataFormatException".as_slice(),
            ClassId::IoException,
        ),
        (
            ClassId::InstantiationException,
            b"java/lang/InstantiationException".as_slice(),
            ClassId::Exception,
        ),
        (
            ClassId::IllegalAccessException,
            b"java/lang/IllegalAccessException".as_slice(),
            ClassId::Exception,
        ),
    ]
    .into_iter()
    .chain(no_such_element)
    .chain(empty_stack)
    .chain(security)
    {
        environment.by_name.insert(name.to_vec(), id);
        environment.bootstrap.push(ClassInfo {
            id,
            name: name.to_vec(),
            access_flags: 0x0001,
            superclass: Some(parent),
            interfaces: Vec::new(),
            is_interface: false,
            is_abstract: false,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods: constructors(id).collect(),
        });
    }
    for id in [ClassId::Error, ClassId::NoClassDefFoundError] {
        environment
            .class_mut(id)
            .expect("bootstrap error")
            .methods
            .extend(constructors(id));
    }
    if let Some(sec) = environment.class_mut(ClassId::SecurityException) {
        if sec.methods.is_empty() {
            sec.methods.extend(constructors(ClassId::SecurityException));
        }
    }
    environment
        .class_mut(ClassId::Throwable)
        .expect("Throwable bootstrap class")
        .methods
        .extend([
            MethodDeclaration {
                name: GET_MESSAGE.to_vec(),
                descriptor: DESCRIPTION_DESCRIPTOR.to_vec(),
                access_flags: 0x0001,
                program_method: None,
            },
            MethodDeclaration {
                name: TO_STRING.to_vec(),
                descriptor: DESCRIPTION_DESCRIPTOR.to_vec(),
                access_flags: 0x0001,
                program_method: None,
            },
            MethodDeclaration {
                name: PRINT_STACK_TRACE.to_vec(),
                descriptor: VOID_DESCRIPTOR.to_vec(),
                access_flags: 0x0001,
                program_method: None,
            },
        ]);
}

fn constructors(id: ClassId) -> impl Iterator<Item = MethodDeclaration> {
    [VOID_DESCRIPTOR, MESSAGE_CONSTRUCTOR]
        .into_iter()
        .take(if id == ClassId::EmptyStackException {
            1
        } else {
            2
        })
        .map(|descriptor| MethodDeclaration {
            name: b"<init>".to_vec(),
            descriptor: descriptor.to_vec(),
            access_flags: 0x0001,
            program_method: None,
        })
}

fn ensure_message_field(
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    let throwable = queue
        .environment
        .class(ClassId::Throwable)
        .expect("Throwable bootstrap class");
    if let Some(&field) = throwable.instance_layout.first() {
        return Ok(field);
    }
    if queue.fields.len() >= queue.environment.bundle_limits().fields {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    queue
        .fields
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let field = queue.fields.len();
    queue.fields.push(FieldProgram {
        owner: ClassId::Throwable,
        name: b"detailMessage".to_vec(),
        descriptor: b"Ljava/lang/String;".to_vec(),
        value_type: ValueType::Reference(ClassId::String),
        constant_value: None,
        access_flags: 0x0002,
        is_static: false,
        slot: 0,
    });
    let owners = queue
        .environment
        .bootstrap
        .iter()
        .map(|class| class.id)
        .filter(|&id| queue.environment.is_throwable(id))
        .collect::<Vec<_>>();
    // The slot is VM-owned and omitted from symbolic guest field resolution.
    for id in owners {
        let class = queue
            .environment
            .class_mut(id)
            .expect("bootstrap exception");
        debug_assert!(class.instance_layout.is_empty());
        class.instance_layout.push(field);
        class.instance_field_count = 1;
    }
    rebuild_instance_layouts(queue.environment, queue.fields)?;
    Ok(field)
}

pub(super) fn enqueue(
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
            let println = byte_io::virtual_site(
                queue,
                ClassId::PrintStream,
                b"println",
                b"(Ljava/lang/String;)V",
                pc,
            )?;
            let error_field = print_stream::standard_error_field(queue.environment, queue.fields)
                .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedField))?;
            print_stack_trace(error_field, to_string, println)
        } else {
            return Err(error(pc, PrepareErrorKind::UnresolvedMethod));
        }
    } else {
        let with_message = declaration.descriptor == MESSAGE_CONSTRUCTOR;
        let parent = superclass(owner).expect("checked exception superclass");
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
        .expect("checked exception method owner")
        .methods[member_index]
        .program_method = Some(id);
    Ok(id)
}

pub(super) fn ensure_bootstrap_throwable_constructor(
    queue: &mut BundleMethodQueue<'_, '_>,
    owner: ClassId,
    descriptor: &[u8],
    pc: usize,
) -> Result<usize, PrepareError> {
    let int_constructor = matches!(
        owner,
        ClassId::ArrayIndexOutOfBoundsException | ClassId::StringIndexOutOfBoundsException
    ) && descriptor == INT_CONSTRUCTOR;
    if matches!(owner, ClassId::User(_))
        || !queue.environment.is_throwable(owner)
        || (descriptor != VOID_DESCRIPTOR && descriptor != MESSAGE_CONSTRUCTOR && !int_constructor)
        || (owner == ClassId::EmptyStackException && descriptor == MESSAGE_CONSTRUCTOR)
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

fn getter(field: usize) -> MethodProgram {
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

fn to_string(message_call_site: usize) -> MethodProgram {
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

fn print_stack_trace(error_field: usize, to_string: usize, println: usize) -> MethodProgram {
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

fn trace_frame_parts<'a>(
    program: &'a IntProgram,
    objects: &[ObjectRecord],
    id: ObjectId,
    index: usize,
) -> Result<(&'a [u8], &'a [u8], usize), ExecutionError> {
    let object = heap_object(objects, id).ok_or(ExecutionError::InvalidHeapState)?;
    if !program.class_environment.is_throwable(object.class) {
        return Err(ExecutionError::InvalidHeapState);
    }
    let frame = object
        .throwable_trace
        .as_deref()
        .and_then(|trace| trace.get(index))
        .ok_or(ExecutionError::InvalidHeapState)?;
    let method = program
        .methods
        .get(frame.method_id)
        .ok_or(ExecutionError::InvalidHeapState)?;
    let class_name = program
        .class_environment
        .class_name(method.owner)
        .ok_or(ExecutionError::InvalidHeapState)?;
    Ok((class_name, &method.name, frame.pc))
}

fn trace_frame_length(
    class_name: &[u8],
    method_name: &[u8],
    pc_value: usize,
) -> Result<usize, ExecutionError> {
    let mut decimal = [0u16; 65];
    let pc_value = i64::try_from(pc_value).map_err(|_| ExecutionError::InvalidHeapState)?;
    let pc = integral::decimal_units(&mut decimal, pc_value);
    // Parsed classfile names and bootstrap names are valid modified UTF-8.
    // Every leading byte encodes one UTF-16 unit, including a lone surrogate.
    let name_units = class_name
        .iter()
        .chain(method_name)
        .filter(|&&byte| byte & 0xc0 != 0x80)
        .count();
    let length = 10usize
        .checked_add(name_units)
        .and_then(|length| length.checked_add(pc.len()))
        .filter(|length| {
            length
                .checked_mul(2)
                .is_some_and(|bytes| bytes <= strings::MAX_STRING_BYTES)
        })
        .ok_or(ExecutionError::ArrayLimitExceeded)?;
    Ok(length)
}

fn trace_frame_text(
    program: &IntProgram,
    objects: &[ObjectRecord],
    id: ObjectId,
    index: usize,
) -> Result<JavaString, ExecutionError> {
    let (class_name_bytes, method_name_bytes, pc_value) =
        trace_frame_parts(program, objects, id, index)?;
    let length = trace_frame_length(class_name_bytes, method_name_bytes, pc_value)?;
    let class_name = JavaString::from_modified_utf8(class_name_bytes)
        .map_err(|_| ExecutionError::InvalidHeapState)?;
    let method_name = JavaString::from_modified_utf8(method_name_bytes)
        .map_err(|_| ExecutionError::InvalidHeapState)?;
    let mut decimal = [0u16; 65];
    let pc = integral::decimal_units(
        &mut decimal,
        i64::try_from(pc_value).map_err(|_| ExecutionError::InvalidHeapState)?,
    );
    let mut units = Vec::new();
    units
        .try_reserve_exact(length)
        .map_err(|_| ExecutionError::AllocationFailed)?;
    units.extend([b'\t' as u16, b'a' as u16, b't' as u16, b' ' as u16]);
    units.extend(class_name.as_units().iter().map(|&unit| {
        if unit == b'/' as u16 {
            b'.' as u16
        } else {
            unit
        }
    }));
    units.push(b'.' as u16);
    units.extend_from_slice(method_name.as_units());
    units.extend([b'(' as u16, b'p' as u16, b'c' as u16, b' ' as u16]);
    units.extend_from_slice(pc);
    units.push(b')' as u16);
    JavaString::from_owned_units(units).map_err(|_| ExecutionError::InvalidHeapState)
}

pub(super) fn trace_frame_allocation_need(
    machine: &IntMachine,
    frame: &IntFrame,
) -> Option<gc::AllocationNeed> {
    let start = frame.stack.len().checked_sub(2)?;
    let Value::Object(id) = frame.stack[start] else {
        return Some(gc::AllocationNeed::Object);
    };
    let Value::Int(index) = frame.stack[start + 1] else {
        return Some(gc::AllocationNeed::Object);
    };
    let (class_name, method_name, pc) = trace_frame_parts(
        &machine.program,
        &machine.objects,
        id,
        usize::try_from(index).ok()?,
    )
    .ok()?;
    let length = trace_frame_length(class_name, method_name, pc).ok()?;
    Some(gc::AllocationNeed::String(length * 2))
}

pub(super) fn step_trace(machine: &mut IntMachine, current: usize, op: Op) -> Step {
    match op {
        Op::ThrowableTraceLength => {
            let Some(Value::Object(id)) = machine.frames[current].stack.last().copied() else {
                machine.outcome = MachineOutcome::Failed(ExecutionError::InvalidHeapState);
                return Step::Failed(ExecutionError::InvalidHeapState);
            };
            let trace_length = heap_object(&machine.objects, id)
                .filter(|object| machine.program.class_environment.is_throwable(object.class))
                .and_then(|object| object.throwable_trace.as_deref())
                .map(<[ThrowableTraceFrame]>::len)
                .filter(|&length| length <= MAX_FRAMES)
                .and_then(|length| i32::try_from(length).ok());
            let Some(trace_length) = trace_length else {
                machine.outcome = MachineOutcome::Failed(ExecutionError::InvalidHeapState);
                return Step::Failed(ExecutionError::InvalidHeapState);
            };
            let frame = &mut machine.frames[current];
            frame.stack.pop();
            frame.stack.push(Value::Int(trace_length));
            frame.position += 1;
            Step::Advanced {
                next_pc: machine.pc(),
            }
        }
        Op::ThrowableTraceFrame => {
            let Some(start) = machine.frames[current].stack.len().checked_sub(2) else {
                machine.outcome = MachineOutcome::Failed(ExecutionError::InvalidHeapState);
                return Step::Failed(ExecutionError::InvalidHeapState);
            };
            let receiver = machine.frames[current].stack[start];
            let index = machine.frames[current].stack[start + 1];
            let (Value::Object(id), Value::Int(index)) = (receiver, index) else {
                machine.outcome = MachineOutcome::Failed(ExecutionError::InvalidHeapState);
                return Step::Failed(ExecutionError::InvalidHeapState);
            };
            let text = match usize::try_from(index)
                .ok()
                .ok_or(ExecutionError::InvalidHeapState)
                .and_then(|index| trace_frame_text(&machine.program, &machine.objects, id, index))
            {
                Ok(text) => text,
                Err(reason) => {
                    machine.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
            };
            let value = match machine.allocate_string(text, false) {
                Ok(id) => Value::Object(id),
                Err(StringFault::Host(reason)) => {
                    machine.outcome = MachineOutcome::Failed(reason);
                    return Step::Failed(reason);
                }
                Err(StringFault::Guest(class)) => {
                    return machine.throw_implicit_exception(class, machine.pc(), false)
                }
            };
            let frame = &mut machine.frames[current];
            frame.stack.truncate(start);
            frame.stack.push(value);
            frame.position += 1;
            Step::Advanced {
                next_pc: machine.pc(),
            }
        }
        _ => unreachable!("Throwable trace operation"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trace_sizing_counts_modified_utf8_utf16_units() {
        assert_eq!(
            trace_frame_length(b"p/\xe2\x82\xac\xed\xa0\xbd\xed\xb8\x80", b"method", 123),
            Ok(24)
        );
    }
}
