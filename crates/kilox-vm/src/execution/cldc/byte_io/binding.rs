// SPDX-License-Identifier: GPL-3.0-only
use super::{byte_input, standard_streams};
use crate::execution::vm::{
    bootstrap_super_constructor, enqueue_bundle_method, error, object_methods,
    parse_reference_descriptor_in, rebuild_instance_layouts, reject_protected_guest_call,
    resolve_symbolic_method, select_class_implementation,
    vm_program_references_class as program_references_class, ArrayKind, BundleMethodQueue,
    CallKind, CallSiteProgram, ClassEnvironment, ClassId, ClassInfo, Comparison, FieldProgram,
    Instruction, IntProgram, MethodDeclaration, MethodProgram, Op, PrepareError, PrepareErrorKind,
    ReturnType, ValueType, MIDP_HTTP_INPUT_STREAM,
};

use super::{ensure_closed_field, IoCall};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum IoMethod {
    OutputConstructor,
    WriteArray,
    DefaultWriteRange,
    AbstractWriteByte,
    BaseFlush,
    BaseClose,
    Close,
    WriteByte,
    WriteRange,
}

const METHODS: &[IoMethod] = &[
    IoMethod::OutputConstructor,
    IoMethod::WriteArray,
    IoMethod::DefaultWriteRange,
    IoMethod::AbstractWriteByte,
    IoMethod::BaseFlush,
    IoMethod::BaseClose,
    IoMethod::Close,
    IoMethod::WriteByte,
    IoMethod::WriteRange,
];

impl IoMethod {
    fn owner(self) -> ClassId {
        match self {
            Self::OutputConstructor
            | Self::WriteArray
            | Self::DefaultWriteRange
            | Self::BaseFlush
            | Self::BaseClose
            | Self::AbstractWriteByte => ClassId::OutputStream,
            _ => ClassId::StandardOutputSink,
        }
    }
    fn signature(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::OutputConstructor => (b"<init>", b"()V"),
            Self::WriteArray => (b"write", b"([B)V"),
            Self::DefaultWriteRange | Self::WriteRange => (b"write", b"([BII)V"),
            Self::AbstractWriteByte | Self::WriteByte => (b"write", b"(I)V"),
            Self::BaseFlush => (b"flush", b"()V"),
            Self::BaseClose | Self::Close => (b"close", b"()V"),
        }
    }
    fn constructor(self) -> bool {
        self == Self::OutputConstructor
    }
    fn call(self) -> Option<IoCall> {
        Some(match self {
            Self::WriteByte => IoCall::WriteByte,
            Self::WriteRange => IoCall::WriteRange,
            Self::Close => IoCall::Close,
            _ => return None,
        })
    }
}

pub(in crate::execution) fn is_class(class: ClassId) -> bool {
    matches!(class, ClassId::OutputStream | ClassId::StandardOutputSink)
}

pub(in crate::execution) fn uses(program: &IntProgram) -> bool {
    standard_streams::has_standard(&program.class_environment)
        || program_references_class(program, is_class)
        || program.fields.iter().any(|field| is_class(field.owner))
        || program
            .class_environment
            .users
            .iter()
            .filter(|class| !crate::execution::vm::is_placeholder_name(&class.name))
            .any(|class| {
                program
                    .class_environment
                    .is_class_assignable(class.id, ClassId::OutputStream)
            })
}

pub(in crate::execution) fn register_classes(environment: &mut ClassEnvironment) {
    for (id, name, superclass, abstract_class) in [
        (
            ClassId::OutputStream,
            b"java/io/OutputStream".as_slice(),
            ClassId::Object,
            true,
        ),
        (
            ClassId::StandardOutputSink,
            b"org/kilox/internal/StandardOutputSink".as_slice(),
            ClassId::OutputStream,
            false,
        ),
    ] {
        environment.by_name.insert(name.to_vec(), id);
        environment.bootstrap.push(ClassInfo {
            id,
            name: name.to_vec(),
            access_flags: if abstract_class { 0x0401 } else { 1 },
            superclass: Some(superclass),
            interfaces: Vec::new(),
            is_interface: false,
            is_abstract: abstract_class,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods: Vec::new(),
        });
    }
    for &method in METHODS {
        let (name, descriptor) = method.signature();
        if let Some(class) = environment.class_mut(method.owner()) {
            class.methods.push(MethodDeclaration {
                name: name.to_vec(),
                descriptor: descriptor.to_vec(),
                access_flags: if method == IoMethod::AbstractWriteByte {
                    0x0401
                } else {
                    1
                },
                program_method: None,
            });
        }
    }
}

pub(in crate::execution) fn ensure_fields(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
    pc: usize,
) -> Result<(), PrepareError> {
    if !environment
        .class(ClassId::StandardOutputSink)
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?
        .declared_fields
        .is_empty()
    {
        return Ok(());
    }
    let specifications: &[(&[u8], &[u8], ValueType)] = &[
        (b"buf", b"[B", ValueType::Reference(ClassId::ByteArray)),
        (b"count", b"I", ValueType::Int),
    ];
    if fields.len()
        > environment
            .bundle_limits()
            .fields
            .saturating_sub(specifications.len())
    {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    fields
        .try_reserve(specifications.len())
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let mut ids = Vec::new();
    for (slot, &(name, descriptor, value_type)) in specifications.iter().enumerate() {
        ids.push(fields.len());
        fields.push(FieldProgram {
            owner: ClassId::StandardOutputSink,
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            value_type,
            constant_value: None,
            access_flags: 4,
            is_static: false,
            slot,
        });
    }
    let class = environment
        .class_mut(ClassId::StandardOutputSink)
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    class.declared_fields = ids.clone();
    class.instance_layout = ids;
    class.instance_field_count = specifications.len();
    rebuild_instance_layouts(environment, fields)
}

pub(super) fn method_kind(method: &MethodProgram) -> Option<IoMethod> {
    METHODS.iter().copied().find(|kind| {
        let (name, descriptor) = kind.signature();
        kind.owner() == method.owner
            && name == method.name
            && descriptor == method.descriptor
            && kind.constructor() == method.constructor
            && !method.is_static
    })
}
pub(in crate::execution) fn native_call(method: &MethodProgram) -> Option<IoCall> {
    method_kind(method)
        .and_then(IoMethod::call)
        .or_else(|| byte_input::native_call(method))
}

pub(in crate::execution) fn enqueue_builtin(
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
    let kind = METHODS
        .iter()
        .copied()
        .find(|method| {
            method.owner() == owner
                && method.signature()
                    == (
                        declaration.name.as_slice(),
                        declaration.descriptor.as_slice(),
                    )
        })
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    if kind == IoMethod::AbstractWriteByte {
        return Err(error(pc, PrepareErrorKind::UnresolvedMethod));
    }
    if kind.owner() == ClassId::StandardOutputSink {
        ensure_fields(queue.environment, queue.fields, pc)?;
        if kind == IoMethod::Close {
            ensure_closed_field(queue.environment, queue.fields, pc)?;
        }
    }
    let id = queue.methods.len();
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    queue.methods.push(None);
    queue
        .environment
        .class_mut(owner)
        .and_then(|class| class.methods.get_mut(index))
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?
        .program_method = Some(id);
    let method = build_method(kind, queue, pc)?;
    queue.methods[id] = Some(method);
    Ok(id)
}

pub(in crate::execution) fn virtual_site(
    queue: &mut BundleMethodQueue<'_, '_>,
    stream: ClassId,
    name: &[u8],
    descriptor: &[u8],
    pc: usize,
) -> Result<usize, PrepareError> {
    let (parameters, return_type) = parse_reference_descriptor_in(descriptor, queue.environment)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidMethodReference))?;
    let object_method = stream == ClassId::Object && object_methods::supports(name, descriptor);
    let receivers: Vec<_> = queue
        .environment
        .users
        .iter()
        .filter(|class| !crate::execution::vm::is_placeholder_name(&class.name))
        .chain(queue.environment.bootstrap.iter().filter(|class| {
            object_method
                || stream == ClassId::Throwable && queue.environment.is_throwable(class.id)
                || class.id == ClassId::StandardOutputSink && !class.declared_fields.is_empty()
                || class.id == ClassId::PackageInputStream
                || class.id == MIDP_HTTP_INPUT_STREAM
        }))
        .chain(
            queue
                .environment
                .typed_arrays
                .iter()
                .filter_map(|(info, _)| object_method.then_some(info)),
        )
        .map(|class| class.id)
        .collect();
    let mut targets = Vec::new();
    let mut concrete_receiver = false;
    for receiver in receivers {
        let info = queue
            .environment
            .class(receiver)
            .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
        if info.is_abstract
            || info.is_interface
            || !queue.environment.is_assignable(receiver, stream)
        {
            continue;
        }
        concrete_receiver = true;
        let Some((owner, index)) =
            select_class_implementation(queue.environment, receiver, name, descriptor)
        else {
            continue;
        };
        if owner == ClassId::Object
            && object_methods::missing_description_override(
                queue.environment,
                receiver,
                name,
                descriptor,
            )
        {
            continue;
        }
        let declaration = queue
            .environment
            .class(owner)
            .and_then(|class| class.methods.get(index))
            .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
        if declaration.access_flags & 0x0400 != 0 {
            continue;
        }
        reject_protected_guest_call(declaration.access_flags, pc)?;
        if declaration.access_flags & 1 == 0 {
            return Err(error(pc, PrepareErrorKind::InvalidMethodReference));
        }
        let target = enqueue_bundle_method(owner, index, queue, pc)?;
        targets.push((receiver, target));
    }
    // A declared call still links when the bundle has no concrete receiver.
    if targets.is_empty()
        && (concrete_receiver
            || resolve_symbolic_method(queue.environment, stream, name, descriptor).is_none())
    {
        return Err(error(pc, PrepareErrorKind::UnresolvedMethod));
    }
    let id = queue.call_sites.len();
    queue.call_sites.push(CallSiteProgram {
        owner: stream,
        kind: if queue
            .environment
            .class(stream)
            .is_some_and(|class| class.is_interface)
        {
            CallKind::Interface
        } else {
            CallKind::Virtual
        },
        name: name.to_vec(),
        descriptor: descriptor.to_vec(),
        parameters,
        return_type,
        targets,
    });
    Ok(id)
}

fn build_method(
    kind: IoMethod,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<MethodProgram, PrepareError> {
    let (name, descriptor) = kind.signature();
    if kind.constructor() {
        return Ok(bootstrap_super_constructor(ClassId::OutputStream, 1));
    }
    let (parameters, return_type) = parse_reference_descriptor_in(descriptor, queue.environment)
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    let ops = match kind {
        IoMethod::BaseFlush | IoMethod::BaseClose => vec![Op::ReturnVoid],
        IoMethod::WriteArray => {
            let site = virtual_site(queue, ClassId::OutputStream, b"write", b"([BII)V", pc)?;
            vec![
                Op::LoadReference(0),
                Op::LoadReference(1),
                Op::Push(0),
                Op::LoadReference(1),
                Op::ArrayLength,
                Op::CallInstance(site),
                Op::ReturnVoid,
            ]
        }
        IoMethod::DefaultWriteRange => {
            let site = virtual_site(queue, ClassId::OutputStream, b"write", b"(I)V", pc)?;
            vec![
                Op::LoadReference(0),
                Op::LoadReference(1),
                Op::LoadInt(2),
                Op::LoadInt(3),
                Op::ByteIo(IoCall::CheckRange),
                Op::LoadInt(2),
                Op::StoreInt(4),
                Op::LoadInt(3),
                Op::StoreInt(5),
                Op::LoadInt(5),
                Op::ZeroBranch(Comparison::Equal, 19),
                Op::LoadReference(0),
                Op::LoadReference(1),
                Op::LoadInt(4),
                Op::ArrayLoad(ArrayKind::Byte),
                Op::CallInstance(site),
                Op::Increment(4, 1),
                Op::Increment(5, -1),
                Op::Goto(9),
                Op::ReturnVoid,
            ]
        }
        _ => {
            let mut ops = vec![Op::LoadReference(0)];
            for (local, parameter) in parameters.iter().enumerate() {
                ops.push(match parameter {
                    ValueType::Int => Op::LoadInt(local + 1),
                    ValueType::Reference(_) => Op::LoadReference(local + 1),
                    _ => unreachable!(),
                });
            }
            let call = kind
                .call()
                .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
            ops.push(Op::ByteIo(call));
            ops.push(match return_type {
                ReturnType::Int => Op::ReturnInt,
                ReturnType::Reference(_) => Op::ReturnReference,
                _ => Op::ReturnVoid,
            });
            ops
        }
    };
    let length = ops.len();
    Ok(MethodProgram {
        instructions: ops
            .into_iter()
            .enumerate()
            .map(|(pc, op)| Instruction { pc, op })
            .collect(),
        code_len: length,
        max_stack: 4,
        max_locals: if kind == IoMethod::DefaultWriteRange {
            6
        } else {
            1 + parameters.len()
        },
        parameters,
        return_type,
        owner: kind.owner(),
        access_flags: 1,
        is_static: false,
        constructor: false,
        name: name.to_vec(),
        descriptor: descriptor.to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    })
}
