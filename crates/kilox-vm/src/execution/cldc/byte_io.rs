// SPDX-License-Identifier: GPL-3.0-only
//! OutputStream defaults and the bounded host diagnostics sink.

use super::{byte_input, standard_streams};
use crate::class_library::byte_array_output::{self as buffer, BufferError, BufferWrite};
use crate::execution::vm::{
    bootstrap_super_constructor, enqueue_bundle_method, error, gc, heap_object, heap_object_mut,
    object_methods, parse_reference_descriptor_in, rebuild_instance_layouts,
    reject_protected_guest_call, resolve_symbolic_method, select_class_implementation,
    vm_program_references_class as program_references_class, ArrayKind, BundleMethodQueue,
    CallKind, CallSiteProgram, ClassEnvironment, ClassId, ClassInfo, Comparison, ExecutionError,
    FieldProgram, Instruction, IntFrame, IntMachine, IntProgram, MachineOutcome, MethodDeclaration,
    MethodProgram, ObjectBody, ObjectId, ObjectRecord, Op, PrepareError, PrepareErrorKind,
    ReturnType, Step, Value, ValueType,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IoMethod {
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
        || program.class_environment.users.iter().any(|class| {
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

fn method_kind(method: &MethodProgram) -> Option<IoMethod> {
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
        .chain(queue.environment.bootstrap.iter().filter(|class| {
            object_method
                || stream == ClassId::Throwable && queue.environment.is_throwable(class.id)
                || class.id == ClassId::StandardOutputSink && !class.declared_fields.is_empty()
                || class.id == ClassId::PackageInputStream
                || class.id == ClassId::HttpInputStream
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum IoCall {
    Input(byte_input::Call),
    PackageInput(byte_input::Call),
    WriteByte,
    WriteRange,
    Close,
    CheckRange,
}
impl IoCall {
    pub(in crate::execution) fn owner(self) -> ClassId {
        if let Self::Input(call) = self {
            return call.owner();
        }
        if matches!(self, Self::PackageInput(_)) {
            return ClassId::PackageInputStream;
        }
        if self == Self::CheckRange {
            ClassId::OutputStream
        } else {
            ClassId::StandardOutputSink
        }
    }
    pub(in crate::execution) fn parameters(self) -> &'static [ValueType] {
        match self {
            Self::Input(call) | Self::PackageInput(call) => call.parameters(),
            Self::WriteByte => &[ValueType::Int],
            Self::WriteRange | Self::CheckRange => &[
                ValueType::Reference(ClassId::ByteArray),
                ValueType::Int,
                ValueType::Int,
            ],
            _ => &[],
        }
    }
    pub(in crate::execution) fn result(self) -> Option<ValueType> {
        match self {
            Self::Input(call) | Self::PackageInput(call) => call.result(),
            _ => None,
        }
    }
}

pub(super) enum IoFault {
    Guest(ClassId),
    Host(ExecutionError),
}
impl From<ExecutionError> for IoFault {
    fn from(error: ExecutionError) -> Self {
        Self::Host(error)
    }
}
impl From<BufferError> for IoFault {
    fn from(error: BufferError) -> Self {
        match error {
            BufferError::InvalidInitialCapacity => Self::Guest(ClassId::IllegalArgumentException),
            BufferError::IndexOutOfBounds => Self::Guest(ClassId::IndexOutOfBoundsException),
            BufferError::AllocationFailed => Self::Host(ExecutionError::AllocationFailed),
            BufferError::LimitExceeded => Self::Host(ExecutionError::ArrayLimitExceeded),
            BufferError::InvalidCount => Self::Host(ExecutionError::UnsupportedClassOperation),
        }
    }
}

fn stream_slots(program: &IntProgram) -> Result<(usize, usize), ExecutionError> {
    let fields = &program.fields;
    let slot = |name: &[u8]| {
        fields
            .iter()
            .find(|field| field.owner == ClassId::StandardOutputSink && field.name == name)
            .map(|field| field.slot)
            .ok_or(ExecutionError::InvalidHeapState)
    };
    Ok((slot(b"buf")?, slot(b"count")?))
}

fn closed_slot(environment: &ClassEnvironment) -> Option<usize> {
    let layout = &environment
        .class(ClassId::StandardOutputSink)?
        .instance_layout;
    (layout.len() == 3).then_some(2)
}

fn ensure_closed_field(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
    pc: usize,
) -> Result<(), PrepareError> {
    if closed_slot(environment).is_some() {
        return Ok(());
    }
    if fields.len() >= environment.bundle_limits().fields {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    fields
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let field = fields.len();
    fields.push(FieldProgram {
        owner: ClassId::StandardOutputSink,
        name: b"closed".to_vec(),
        descriptor: b"Z".to_vec(),
        value_type: ValueType::Int,
        constant_value: None,
        access_flags: 0x0002,
        is_static: false,
        slot: 2,
    });
    // This VM-owned bit is present only in programs that link byte-array close.
    let class = environment
        .class_mut(ClassId::StandardOutputSink)
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    class.instance_layout.push(field);
    class.instance_field_count += 1;
    rebuild_instance_layouts(environment, fields)
}

impl IntMachine {
    pub(super) fn stream_fields(&self, id: ObjectId) -> Result<(Value, i32), IoFault> {
        let (buf, count) = stream_slots(&self.program)?;
        let object = heap_object(&self.objects, id).ok_or(ExecutionError::InvalidHeapState)?;
        if !self
            .program
            .class_environment
            .is_class_assignable(object.class, ClassId::StandardOutputSink)
        {
            return Err(ExecutionError::UnsupportedClassOperation.into());
        }
        let fields = object
            .instance_fields()
            .ok_or(ExecutionError::InvalidHeapState)?;
        let Value::Int(count) = fields[count] else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        Ok((fields[buf], count))
    }

    pub(super) fn commit_stream(
        &mut self,
        receiver: ObjectId,
        buffer: Option<ObjectId>,
        count: i32,
    ) -> Result<(), ExecutionError> {
        let (buf_slot, count_slot) = stream_slots(&self.program)?;
        let fields = heap_object_mut(&mut self.objects, receiver)
            .and_then(ObjectRecord::instance_fields_mut)
            .ok_or(ExecutionError::InvalidHeapState)?;
        if let Some(buffer) = buffer {
            fields[buf_slot] = Value::Object(buffer);
        }
        fields[count_slot] = Value::Int(count);
        Ok(())
    }

    pub(super) fn byte_array_reference(&self, value: Value) -> Result<ObjectId, IoFault> {
        match value {
            Value::Null => Err(IoFault::Guest(ClassId::NullPointerException)),
            Value::Object(id) if self.byte_array(id).is_some() => Ok(id),
            _ => Err(ExecutionError::InvalidHeapState.into()),
        }
    }

    pub(super) fn byte_array_range(
        &self,
        array: Value,
        offset: i32,
        length: i32,
    ) -> Result<(ObjectId, i32, i32), IoFault> {
        let id = self.byte_array_reference(array)?;
        let size = self
            .byte_array(id)
            .ok_or(ExecutionError::InvalidHeapState)?
            .len();
        if offset < 0
            || length < 0
            || offset as usize > size
            || length as usize > size - offset as usize
        {
            return Err(IoFault::Guest(ClassId::IndexOutOfBoundsException));
        }
        Ok((id, offset, length))
    }

    pub(super) fn call_byte_io(
        &mut self,
        call: IoCall,
        args: &[Value],
    ) -> Result<Option<Value>, IoFault> {
        if let IoCall::Input(call) = call {
            return self.call_byte_input(call, args);
        }
        if let IoCall::PackageInput(call) = call {
            return self.call_package_input(call, args);
        }
        let receiver = match args[0] {
            Value::Object(id) => id,
            Value::Null => return Err(IoFault::Guest(ClassId::NullPointerException)),
            _ => return Err(ExecutionError::InvalidHeapState.into()),
        };
        // Source validation precedes storage inspection. No destination mutation
        // occurs until all ranges, budgets, identities and field slots are ready.
        let range = if matches!(call, IoCall::WriteRange | IoCall::CheckRange) {
            Some(self.byte_array_range(args[1], integer(args[2]), integer(args[3]))?)
        } else {
            None
        };
        if call == IoCall::CheckRange {
            return Ok(None);
        }
        let (storage, count) = self.stream_fields(receiver)?;
        if let Some(slot) = closed_slot(&self.program.class_environment) {
            let fields = heap_object_mut(&mut self.objects, receiver)
                .and_then(ObjectRecord::instance_fields_mut)
                .ok_or(ExecutionError::InvalidHeapState)?;
            let closed = fields
                .get_mut(slot)
                .ok_or(ExecutionError::InvalidHeapState)?;
            if call == IoCall::Close {
                *closed = Value::Int(1);
                return Ok(None);
            }
            if matches!(call, IoCall::WriteByte | IoCall::WriteRange) && *closed == Value::Int(1) {
                return Err(IoFault::Guest(ClassId::IoException));
            }
        } else if call == IoCall::Close {
            return Err(ExecutionError::InvalidHeapState.into());
        }
        let Value::Object(buffer_id) = storage else {
            return Err(ExecutionError::InvalidHeapState.into());
        };
        let current_buffer = self
            .byte_array(buffer_id)
            .ok_or(ExecutionError::InvalidHeapState)?;
        buffer::size(current_buffer, count)?;
        let additional = range.map_or(1, |(_, _, length)| length as usize);
        let old_length = current_buffer.len();
        let mut effective_count = count;
        {
            let cap = standard_streams::MAX_STANDARD_SINK_BYTES;
            if (count as usize).saturating_add(additional) > cap {
                effective_count = 0;
            }
            match buffer::required_buffer_length(old_length, effective_count, additional) {
                Ok(required)
                    if required <= cap
                        && (required == old_length
                            || self
                                .array_allocation_budget(ArrayKind::Byte, required)
                                .is_ok()) => {}
                Ok(_) | Err(BufferError::LimitExceeded) => {
                    self.wrap_standard_sink_write(receiver, buffer_id, old_length, range, args[1])?;
                    return Ok(None);
                }
                Err(other) => return Err(other.into()),
            }
        }
        let destination = self
            .objects
            .iter()
            .position(|object| object.id == buffer_id)
            .ok_or(ExecutionError::InvalidHeapState)?;
        let write = if let Some((source, offset, length)) = range {
            if source == buffer_id {
                let ObjectBody::ByteArray(values) = &mut self.objects[destination].body else {
                    unreachable!()
                };
                buffer::write_buffer_range(values, effective_count, offset, length)?
            } else {
                let source = self
                    .objects
                    .iter()
                    .position(|object| object.id == source)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let (before, after) = self.objects.split_at_mut(destination.max(source));
                let (destination, source) = if destination < source {
                    (&mut before[destination], &after[0])
                } else {
                    (&mut after[0], &before[source])
                };
                let (ObjectBody::ByteArray(destination), ObjectBody::ByteArray(source)) =
                    (&mut destination.body, &source.body)
                else {
                    unreachable!()
                };
                buffer::write_bytes(destination, effective_count, source, offset, length)?
            }
        } else {
            let ObjectBody::ByteArray(values) = &mut self.objects[destination].body else {
                unreachable!()
            };
            buffer::write_byte(values, effective_count, integer(args[1]))?
        };
        match write {
            BufferWrite::InPlace { count } => self.commit_stream(receiver, None, count)?,
            BufferWrite::Replacement { buffer, count } => {
                let id = self.install_byte_array(buffer)?;
                self.commit_stream(receiver, Some(id), count)?;
            }
        }
        Ok(None)
    }

    fn wrap_standard_sink_write(
        &mut self,
        receiver: ObjectId,
        buffer_id: ObjectId,
        old_length: usize,
        range: Option<(ObjectId, i32, i32)>,
        byte_arg: Value,
    ) -> Result<(), ExecutionError> {
        let tail = range
            .map_or(1, |(_, _, length)| length as usize)
            .min(old_length);
        let destination = self
            .objects
            .iter()
            .position(|object| object.id == buffer_id)
            .ok_or(ExecutionError::InvalidHeapState)?;
        if let Some((source, offset, length)) = range {
            let src_start = offset as usize + length as usize - tail;
            if source == buffer_id {
                let ObjectBody::ByteArray(values) = &mut self.objects[destination].body else {
                    unreachable!()
                };
                values.copy_within(src_start..src_start + tail, 0);
            } else {
                let source_pos = self
                    .objects
                    .iter()
                    .position(|object| object.id == source)
                    .ok_or(ExecutionError::InvalidHeapState)?;
                let (before, after) = self.objects.split_at_mut(destination.max(source_pos));
                let (dst_obj, src_obj) = if destination < source_pos {
                    (&mut before[destination], &after[0])
                } else {
                    (&mut after[0], &before[source_pos])
                };
                let (ObjectBody::ByteArray(dst), ObjectBody::ByteArray(src)) =
                    (&mut dst_obj.body, &src_obj.body)
                else {
                    unreachable!()
                };
                dst[..tail].copy_from_slice(&src[src_start..src_start + tail]);
            }
        } else if tail > 0 {
            let ObjectBody::ByteArray(values) = &mut self.objects[destination].body else {
                unreachable!()
            };
            values[0] = integer(byte_arg) as i8;
        }
        self.commit_stream(receiver, None, tail as i32)
    }

    pub(in crate::execution) fn step_byte_io(
        &mut self,
        current: usize,
        call: IoCall,
        pc: usize,
        owns_monitor: bool,
    ) -> Step {
        let count = call.parameters().len() + 1;
        let start = self.frames[current].stack.len() - count;
        let mut args = [Value::Null; 4];
        args[..count].copy_from_slice(&self.frames[current].stack[start..]);
        match self.call_byte_io(call, &args[..count]) {
            Ok(value) => {
                let frame = &mut self.frames[current];
                frame.stack.truncate(start);
                if let Some(value) = value {
                    frame.stack.push(value);
                }
                frame.position += 1;
                Step::Advanced { next_pc: self.pc() }
            }
            Err(IoFault::Guest(class)) => self.throw_implicit_exception(class, pc, owns_monitor),
            Err(IoFault::Host(reason)) => {
                self.outcome = MachineOutcome::Failed(reason);
                Step::Failed(reason)
            }
        }
    }
}

pub(in crate::execution) fn allocation_need(
    program: &IntProgram,
    frame: &IntFrame,
    objects: &[ObjectRecord],
) -> gc::AllocationNeed {
    let operation = program.methods[frame.method].instructions[frame.position].op;
    let call = match operation {
        Op::ByteIo(call) => call,
        Op::CallInstance(site) => {
            let site = &program.call_sites[site];
            let start = frame.stack.len().saturating_sub(site.parameters.len() + 1);
            let Some(Value::Object(id)) = frame.stack.get(start) else {
                return gc::AllocationNeed::Object;
            };
            let Some(object) = heap_object(objects, *id) else {
                return gc::AllocationNeed::Object;
            };
            let Some(target) = site.target_for(object.class) else {
                return gc::AllocationNeed::Object;
            };
            let Some(call) = program.methods.get(target).and_then(native_call) else {
                return gc::AllocationNeed::Object;
            };
            call
        }
        _ => return gc::AllocationNeed::Object,
    };
    if matches!(call, IoCall::Input(_) | IoCall::PackageInput(_)) {
        return gc::AllocationNeed::Object;
    }
    let start = frame
        .stack
        .len()
        .saturating_sub(call.parameters().len() + 1);
    let Some(Value::Object(id)) = frame.stack.get(start) else {
        return gc::AllocationNeed::Object;
    };
    let Some(fields) = heap_object(objects, *id).and_then(ObjectRecord::instance_fields) else {
        return gc::AllocationNeed::Object;
    };
    let Ok((buf_slot, count_slot)) = stream_slots(program) else {
        return gc::AllocationNeed::Object;
    };
    let (Some(Value::Object(buf)), Some(Value::Int(count))) =
        (fields.get(buf_slot), fields.get(count_slot))
    else {
        return gc::AllocationNeed::Object;
    };
    let Some(object) = heap_object(objects, *buf) else {
        return gc::AllocationNeed::Object;
    };
    let Some(size) = object.array_len() else {
        return gc::AllocationNeed::Object;
    };
    if *count < 0 || *count as usize > size {
        return gc::AllocationNeed::Object;
    }
    let needed = match call {
        IoCall::WriteByte => buffer::required_buffer_length(size, *count, 1)
            .ok()
            .filter(|n| *n != size)
            .unwrap_or(0),
        IoCall::WriteRange => frame
            .stack
            .get(start + 3)
            .copied()
            .map(integer)
            .filter(|n| *n >= 0)
            .and_then(|n| buffer::required_buffer_length(size, *count, n as usize).ok())
            .filter(|n| *n != size)
            .unwrap_or(0),
        _ => return gc::AllocationNeed::Object,
    };
    gc::AllocationNeed::Array(needed)
}

pub(in crate::execution) fn integer(value: Value) -> i32 {
    let Value::Int(value) = value else {
        unreachable!("validated integer argument")
    };
    value
}

#[cfg(test)]
mod tests;
