// SPDX-License-Identifier: GPL-3.0-only
//! CLDC InputStreamReader using Kilox's ISO-8859-1 default byte mapping.

use super::*;

const CLASS: ClassId = ClassId::InputStreamReader;
const NAME: &[u8] = b"java/io/InputStreamReader";
const INPUT: ClassId = ClassId::InputStream;
const READER: ClassId = ClassId::Reader;
const INPUT_DESCRIPTOR: &[u8] = b"Ljava/io/InputStream;";
const CONSTRUCTOR_DESCRIPTOR: &[u8] = b"(Ljava/io/InputStream;)V";
const RANGE: &[u8] = b"([CII)I";
const PUBLIC: u16 = 0x0001;
const PRIVATE: u16 = 0x0002;

const FIELDS: &[(&[u8], &[u8], ValueType)] = &[
    (b"in", INPUT_DESCRIPTOR, ValueType::Reference(INPUT)),
    (b"closed", b"Z", ValueType::Int),
];

pub(super) fn is_class(class: ClassId) -> bool {
    class == CLASS
}

pub(super) fn referenced(classes: &[ClassFile<'_>]) -> bool {
    form::references(classes, &[NAME])
}

pub(super) fn has_layout(environment: &ClassEnvironment) -> bool {
    environment
        .class(CLASS)
        .is_some_and(|class| class.declared_fields.len() == FIELDS.len())
}

pub(super) fn uses(program: &IntProgram) -> bool {
    has_layout(&program.class_environment)
}

pub(super) fn register(environment: &mut ClassEnvironment) {
    environment.by_name.insert(NAME.to_vec(), CLASS);
    environment.bootstrap.push(ClassInfo {
        id: CLASS,
        name: NAME.to_vec(),
        access_flags: PUBLIC,
        superclass: Some(READER),
        interfaces: Vec::new(),
        is_interface: false,
        is_abstract: false,
        instance_field_count: 0,
        instance_layout: Vec::new(),
        declared_fields: Vec::new(),
        methods: [
            (b"<init>".as_slice(), CONSTRUCTOR_DESCRIPTOR, PUBLIC),
            (b"read", b"()I", PUBLIC),
            (b"read", RANGE, PUBLIC),
            (b"ready", b"()Z", PUBLIC),
            (b"close", b"()V", PUBLIC),
        ]
        .into_iter()
        .map(|(name, descriptor, access_flags)| MethodDeclaration {
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            access_flags,
            program_method: None,
        })
        .collect(),
    });
}

pub(super) fn install_fields(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
    referenced: bool,
) -> Result<(), PrepareError> {
    if !referenced || has_layout(environment) {
        return Ok(());
    }
    let inherited = environment
        .class(READER)
        .ok_or_else(|| error(0, PrepareErrorKind::InvalidClassReference))?
        .instance_layout
        .clone();
    if fields.len() + FIELDS.len() > environment.bundle_limits().fields {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    fields
        .try_reserve(FIELDS.len())
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    let start = fields.len();
    let mut layout = inherited;
    for (offset, &(name, descriptor, value_type)) in FIELDS.iter().enumerate() {
        let slot = layout.len();
        let id = start + offset;
        fields.push(FieldProgram {
            owner: CLASS,
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            value_type,
            constant_value: None,
            access_flags: PRIVATE,
            is_static: false,
            slot,
        });
        layout.push(id);
    }
    let class = environment
        .class_mut(CLASS)
        .expect("InputStreamReader class");
    class.declared_fields = (start..fields.len()).collect();
    class.instance_field_count = layout.len();
    class.instance_layout = layout;
    Ok(())
}

pub(super) fn generated(method: &MethodProgram) -> bool {
    method.owner == CLASS
}

pub(super) fn resumable_frame(method: &MethodProgram) -> bool {
    generated(method) && !method.constructor
}

pub(super) fn monitor_lock_local(method: &MethodProgram, position: usize) -> Option<usize> {
    if !generated(method) || method.constructor {
        return None;
    }
    let enter = method
        .instructions
        .iter()
        .position(|instruction| instruction.op == Op::MonitorEnter)?;
    let normal_exit = method
        .instructions
        .iter()
        .enumerate()
        .skip(enter + 1)
        .find_map(|(index, instruction)| (instruction.op == Op::MonitorExit).then_some(index))?;
    let handler = method
        .exception_handlers
        .iter()
        .find(|handler| handler.catch_class.is_none())?;
    let handler_exit = method
        .instructions
        .iter()
        .enumerate()
        .skip(handler.handler_index)
        .find_map(|(index, instruction)| (instruction.op == Op::MonitorExit).then_some(index))?;
    if (enter + 1..=normal_exit).contains(&position)
        || (handler.handler_index..=handler_exit).contains(&position)
    {
        return Some(if method.descriptor == RANGE { 7 } else { 1 });
    }
    method
        .instructions
        .iter()
        .skip(enter + 1)
        .take(normal_exit.saturating_sub(enter + 1))
        .find_map(|instruction| {
            let target = match instruction.op {
                Op::ZeroBranch(_, target) | Op::CompareBranch(_, target) | Op::Goto(target)
                    if target > normal_exit =>
                {
                    target
                }
                _ => return None,
            };
            let exit = method
                .instructions
                .iter()
                .enumerate()
                .skip(target)
                .find_map(|(index, instruction)| {
                    (instruction.op == Op::MonitorExit).then_some(index)
                })?;
            (target..=exit)
                .contains(&position)
                .then_some(if method.descriptor == RANGE { 7 } else { 1 })
        })
}

pub(super) fn enqueue(
    index: usize,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    let declaration = queue
        .environment
        .class(CLASS)
        .and_then(|class| class.methods.get(index))
        .cloned()
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    if let Some(id) = declaration.program_method {
        return Ok(id);
    }
    if declaration.name != b"<init>" && !has_layout(queue.environment) {
        return Err(error(pc, PrepareErrorKind::InvalidFieldReference));
    }
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let id = queue.methods.len();
    queue.methods.push(None);
    queue
        .environment
        .class_mut(CLASS)
        .expect("InputStreamReader class")
        .methods[index]
        .program_method = Some(id);
    queue.methods[id] = Some(build(declaration, queue, pc)?);
    Ok(id)
}

fn field_id(queue: &BundleMethodQueue<'_, '_>, name: &[u8]) -> Result<usize, PrepareError> {
    queue
        .environment
        .class(CLASS)
        .and_then(|class| {
            class
                .declared_fields
                .iter()
                .copied()
                .find(|&id| queue.fields[id].name == name)
        })
        .ok_or_else(|| error(0, PrepareErrorKind::InvalidFieldReference))
}

fn lock_field(queue: &BundleMethodQueue<'_, '_>) -> Result<usize, PrepareError> {
    queue
        .environment
        .class(READER)
        .and_then(|class| class.declared_fields.first().copied())
        .ok_or_else(|| error(0, PrepareErrorKind::InvalidFieldReference))
}

fn build(
    declaration: MethodDeclaration,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<MethodProgram, PrepareError> {
    let (parameters, return_type) =
        parse_reference_descriptor_in(&declaration.descriptor, queue.environment)
            .ok_or_else(|| error(pc, PrepareErrorKind::InvalidMethodReference))?;
    let constructor = declaration.name == b"<init>";
    let input_field = field_id(queue, b"in")?;
    let closed_field = field_id(queue, b"closed")?;
    let lock_field = lock_field(queue)?;
    let (ops, exception_handlers, max_stack, max_locals) = if constructor {
        let parent = queue
            .environment
            .class(READER)
            .and_then(|class| {
                class.methods.iter().position(|method| {
                    method.name == b"<init>" && method.descriptor == b"(Ljava/lang/Object;)V"
                })
            })
            .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
        let parent = enqueue_bundle_method(READER, parent, queue, pc)?;
        (
            vec![
                Op::LoadReference(1),
                Op::NullBranch(false, 4),
                Op::PushNull,
                Op::Throw,
                Op::LoadReference(0),
                Op::LoadReference(1),
                Op::Call(parent),
                Op::LoadReference(0),
                Op::LoadReference(1),
                Op::PutField(input_field, CLASS),
                Op::LoadReference(0),
                Op::Push(0),
                Op::PutField(closed_field, CLASS),
                Op::ReturnVoid,
            ],
            Vec::new(),
            2,
            2,
        )
    } else {
        match (
            declaration.name.as_slice(),
            declaration.descriptor.as_slice(),
        ) {
            (b"read", b"()I") => {
                let read = byte_io::virtual_site(queue, INPUT, b"read", b"()I", pc)?;
                let io_exception = checked_exception::enqueue(ClassId::IoException, 0, queue, pc)?;
                let mut ops = vec![
                    Op::LoadReference(0),
                    Op::GetField(lock_field, READER),
                    Op::StoreReference(1),
                    Op::LoadReference(1),
                    Op::MonitorEnter,
                    Op::LoadReference(0),
                    Op::GetField(closed_field, CLASS),
                ];
                let closed_branch = ops.len();
                ops.push(Op::ZeroBranch(Comparison::NotEqual, 0));
                ops.extend([Op::LoadReference(0), Op::GetField(input_field, CLASS)]);
                let call = ops.len();
                ops.extend([
                    Op::CallInstance(read),
                    Op::StoreInt(2),
                    Op::LoadReference(1),
                    Op::MonitorExit,
                    Op::LoadInt(2),
                    Op::ReturnInt,
                ]);
                let closed = ops.len();
                ops.extend([
                    Op::LoadReference(1),
                    Op::MonitorExit,
                    Op::AllocateObject(ClassId::IoException),
                    Op::Duplicate,
                    Op::Call(io_exception),
                    Op::Throw,
                ]);
                let handler = ops.len();
                ops.extend([
                    Op::StoreReference(3),
                    Op::LoadReference(1),
                    Op::MonitorExit,
                    Op::LoadReference(3),
                    Op::Throw,
                ]);
                if let Op::ZeroBranch(_, target) = &mut ops[closed_branch] {
                    *target = closed;
                }
                (
                    ops,
                    vec![ExceptionHandlerProgram {
                        start_pc: call,
                        end_pc: call + 1,
                        handler_index: handler,
                        catch_class: None,
                    }],
                    3,
                    4,
                )
            }
            (b"read", RANGE) => build_range_read(queue, pc, input_field, closed_field, lock_field)?,
            (b"ready", b"()Z") => build_ready(queue, pc, input_field, closed_field, lock_field)?,
            (b"close", b"()V") => {
                let close = byte_io::virtual_site(queue, INPUT, b"close", b"()V", pc)?;
                let mut ops = vec![
                    Op::LoadReference(0),
                    Op::GetField(lock_field, READER),
                    Op::StoreReference(1),
                    Op::LoadReference(1),
                    Op::MonitorEnter,
                    Op::LoadReference(0),
                    Op::GetField(closed_field, CLASS),
                ];
                let closed_branch = ops.len();
                ops.push(Op::ZeroBranch(Comparison::NotEqual, 0));
                ops.extend([
                    Op::LoadReference(0),
                    Op::Push(1),
                    Op::PutField(closed_field, CLASS),
                    Op::LoadReference(0),
                    Op::GetField(input_field, CLASS),
                ]);
                let call = ops.len();
                ops.extend([
                    Op::CallInstance(close),
                    Op::LoadReference(1),
                    Op::MonitorExit,
                    Op::ReturnVoid,
                ]);
                let already_closed = ops.len();
                ops.extend([Op::LoadReference(1), Op::MonitorExit, Op::ReturnVoid]);
                let handler = ops.len();
                ops.extend([
                    Op::StoreReference(2),
                    Op::LoadReference(1),
                    Op::MonitorExit,
                    Op::LoadReference(2),
                    Op::Throw,
                ]);
                if let Op::ZeroBranch(_, target) = &mut ops[closed_branch] {
                    *target = already_closed;
                }
                (
                    ops,
                    vec![ExceptionHandlerProgram {
                        start_pc: call,
                        end_pc: call + 1,
                        handler_index: handler,
                        catch_class: None,
                    }],
                    2,
                    3,
                )
            }
            _ => return Err(error(pc, PrepareErrorKind::UnresolvedMethod)),
        }
    };
    Ok(MethodProgram {
        code_len: ops.len(),
        instructions: ops
            .into_iter()
            .enumerate()
            .map(|(pc, op)| Instruction { pc, op })
            .collect(),
        max_stack,
        max_locals,
        parameters,
        return_type,
        owner: CLASS,
        access_flags: declaration.access_flags,
        is_static: false,
        constructor,
        name: declaration.name,
        descriptor: declaration.descriptor,
        exception_handlers,
        native_hook: None,
        switches: Vec::new(),
    })
}

fn build_range_read(
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
    input_field: usize,
    closed_field: usize,
    lock_field: usize,
) -> Result<(Vec<Op>, Vec<ExceptionHandlerProgram>, usize, usize), PrepareError> {
    let read = byte_io::virtual_site(queue, INPUT, b"read", b"()I", pc)?;
    let io_exception = checked_exception::enqueue(ClassId::IoException, 0, queue, pc)?;
    let bounds_exception = ensure_bounds_exception_constructor(queue, pc)?;
    let mut ops = vec![
        Op::LoadReference(1),
        Op::ArrayLength,
        Op::StoreInt(4),
        Op::LoadInt(2),
        Op::Push(0),
    ];
    let mut invalid = vec![ops.len()];
    ops.push(Op::CompareBranch(Comparison::Less, 0));
    ops.extend([Op::LoadInt(3), Op::Push(0)]);
    invalid.push(ops.len());
    ops.push(Op::CompareBranch(Comparison::Less, 0));
    ops.extend([Op::LoadInt(3), Op::LoadInt(4)]);
    invalid.push(ops.len());
    ops.push(Op::CompareBranch(Comparison::Greater, 0));
    ops.extend([Op::LoadInt(2), Op::LoadInt(4), Op::LoadInt(3), Op::Subtract]);
    invalid.push(ops.len());
    ops.push(Op::CompareBranch(Comparison::Greater, 0));
    ops.extend([
        Op::LoadReference(0),
        Op::GetField(lock_field, READER),
        Op::StoreReference(7),
        Op::LoadReference(7),
        Op::MonitorEnter,
        Op::LoadReference(0),
        Op::GetField(closed_field, CLASS),
    ]);
    let closed_branch = ops.len();
    ops.push(Op::ZeroBranch(Comparison::NotEqual, 0));
    ops.extend([Op::Push(0), Op::StoreInt(5)]);
    let empty_branch = ops.len();
    ops.push(Op::LoadInt(3));
    ops.push(Op::ZeroBranch(Comparison::Equal, 0));
    let loop_start = ops.len();
    ops.extend([Op::LoadInt(5), Op::LoadInt(3)]);
    let full_branch = ops.len();
    ops.push(Op::CompareBranch(Comparison::GreaterOrEqual, 0));
    ops.extend([Op::LoadReference(0), Op::GetField(input_field, CLASS)]);
    let call = ops.len();
    ops.extend([
        Op::CallInstance(read),
        Op::StoreInt(6),
        Op::LoadInt(6),
        Op::Push(-1),
    ]);
    let eof_branch = ops.len();
    ops.push(Op::CompareBranch(Comparison::Equal, 0));
    ops.extend([
        Op::LoadReference(1),
        Op::LoadInt(2),
        Op::LoadInt(5),
        Op::Add,
        Op::LoadInt(6),
        Op::ArrayStore(ArrayKind::Char),
        Op::Increment(5, 1),
        Op::Goto(loop_start),
    ]);
    let eof = ops.len();
    ops.extend([Op::LoadInt(5)]);
    let no_char_branch = ops.len();
    ops.push(Op::ZeroBranch(Comparison::Equal, 0));
    ops.extend([Op::LoadInt(5), Op::StoreInt(6)]);
    let eof_partial_jump = ops.len();
    ops.push(Op::Goto(0));
    let eof_empty = ops.len();
    ops.extend([Op::Push(-1), Op::StoreInt(6)]);
    let eof_empty_jump = ops.len();
    ops.push(Op::Goto(0));
    let full = ops.len();
    ops.extend([Op::LoadInt(5), Op::StoreInt(6)]);
    let full_jump = ops.len();
    ops.push(Op::Goto(0));
    let empty = ops.len();
    ops.extend([Op::Push(0), Op::StoreInt(6)]);
    let empty_jump = ops.len();
    ops.push(Op::Goto(0));
    let finish = ops.len();
    ops.extend([
        Op::LoadReference(7),
        Op::MonitorExit,
        Op::LoadInt(6),
        Op::ReturnInt,
    ]);
    let closed = ops.len();
    ops.extend([
        Op::LoadReference(7),
        Op::MonitorExit,
        Op::AllocateObject(ClassId::IoException),
        Op::Duplicate,
        Op::Call(io_exception),
        Op::Throw,
    ]);
    let handler = ops.len();
    ops.extend([
        Op::StoreReference(8),
        Op::LoadReference(8),
        Op::InstanceOf(ClassId::IoException),
    ]);
    let rethrow_type_branch = ops.len();
    ops.push(Op::ZeroBranch(Comparison::Equal, 0));
    ops.extend([Op::LoadInt(5)]);
    let rethrow_empty_branch = ops.len();
    ops.push(Op::ZeroBranch(Comparison::Equal, 0));
    ops.extend([Op::LoadInt(5), Op::StoreInt(6)]);
    let partial_jump = ops.len();
    ops.push(Op::Goto(0));
    let rethrow = ops.len();
    ops.extend([
        Op::LoadReference(7),
        Op::MonitorExit,
        Op::LoadReference(8),
        Op::Throw,
    ]);
    let bounds = ops.len();
    ops.extend([
        Op::AllocateObject(ClassId::IndexOutOfBoundsException),
        Op::Duplicate,
        Op::Call(bounds_exception),
        Op::Throw,
    ]);

    for branch in invalid {
        if let Op::CompareBranch(_, target) = &mut ops[branch] {
            *target = bounds;
        }
    }
    for (branch, target) in [
        (closed_branch, closed),
        (empty_branch + 1, empty),
        (full_branch, full),
        (eof_branch, eof),
        (no_char_branch, eof_empty),
        (rethrow_type_branch, rethrow),
        (rethrow_empty_branch, rethrow),
    ] {
        match &mut ops[branch] {
            Op::ZeroBranch(_, destination) | Op::CompareBranch(_, destination) => {
                *destination = target;
            }
            _ => unreachable!("expected InputStreamReader control-flow branch"),
        }
    }
    for branch in [
        eof_partial_jump,
        eof_empty_jump,
        full_jump,
        empty_jump,
        partial_jump,
    ] {
        let Op::Goto(target) = &mut ops[branch] else {
            unreachable!("expected InputStreamReader continuation branch");
        };
        *target = finish;
    }

    Ok((
        ops,
        vec![ExceptionHandlerProgram {
            start_pc: call,
            end_pc: call + 1,
            handler_index: handler,
            catch_class: None,
        }],
        5,
        9,
    ))
}

fn build_ready(
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
    input_field: usize,
    closed_field: usize,
    lock_field: usize,
) -> Result<(Vec<Op>, Vec<ExceptionHandlerProgram>, usize, usize), PrepareError> {
    let available = byte_io::virtual_site(queue, INPUT, b"available", b"()I", pc)?;
    let io_exception = checked_exception::enqueue(ClassId::IoException, 0, queue, pc)?;
    let mut ops = vec![
        Op::LoadReference(0),
        Op::GetField(lock_field, READER),
        Op::StoreReference(1),
        Op::LoadReference(1),
        Op::MonitorEnter,
        Op::LoadReference(0),
        Op::GetField(closed_field, CLASS),
    ];
    let closed_branch = ops.len();
    ops.push(Op::ZeroBranch(Comparison::NotEqual, 0));
    ops.extend([Op::LoadReference(0), Op::GetField(input_field, CLASS)]);
    let call = ops.len();
    ops.extend([Op::CallInstance(available), Op::Push(0)]);
    let available_branch = ops.len();
    ops.push(Op::CompareBranch(Comparison::Greater, 0));
    ops.extend([Op::Push(0)]);
    let false_jump = ops.len();
    ops.push(Op::Goto(0));
    let is_ready = ops.len();
    ops.extend([Op::Push(1)]);
    let true_jump = ops.len();
    ops.push(Op::Goto(0));
    let store = ops.len();
    ops.extend([
        Op::StoreInt(2),
        Op::LoadReference(1),
        Op::MonitorExit,
        Op::LoadInt(2),
        Op::ReturnInt,
    ]);
    let closed = ops.len();
    ops.extend([
        Op::LoadReference(1),
        Op::MonitorExit,
        Op::AllocateObject(ClassId::IoException),
        Op::Duplicate,
        Op::Call(io_exception),
        Op::Throw,
    ]);
    let handler = ops.len();
    ops.extend([
        Op::StoreReference(3),
        Op::LoadReference(1),
        Op::MonitorExit,
        Op::LoadReference(3),
        Op::Throw,
    ]);
    if let Op::ZeroBranch(_, target) = &mut ops[closed_branch] {
        *target = closed;
    }
    if let Op::CompareBranch(_, target) = &mut ops[available_branch] {
        *target = is_ready;
    }
    if let Op::Goto(target) = &mut ops[false_jump] {
        *target = store;
    }
    if let Op::Goto(target) = &mut ops[true_jump] {
        *target = store;
    }
    Ok((
        ops,
        vec![ExceptionHandlerProgram {
            start_pc: call,
            end_pc: call + 1,
            handler_index: handler,
            catch_class: None,
        }],
        2,
        4,
    ))
}

fn ensure_bounds_exception_constructor(
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    if let Some(id) = queue
        .environment
        .declared_method(ClassId::IndexOutOfBoundsException, b"<init>", b"()V")
        .and_then(|method| method.program_method)
    {
        return Ok(id);
    }
    let parent = queue
        .environment
        .declared_method(ClassId::RuntimeException, b"<init>", b"()V")
        .and_then(|method| method.program_method)
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    let id = queue.methods.len();
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let class = queue
        .environment
        .class_mut(ClassId::IndexOutOfBoundsException)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidClassReference))?;
    class
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    queue.methods.push(Some(bootstrap_super_constructor(
        ClassId::IndexOutOfBoundsException,
        parent,
    )));
    class.methods.push(MethodDeclaration {
        name: b"<init>".to_vec(),
        descriptor: b"()V".to_vec(),
        access_flags: PUBLIC,
        program_method: Some(id),
    });
    Ok(id)
}
