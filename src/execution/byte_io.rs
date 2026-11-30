// SPDX-License-Identifier: GPL-3.0-only
//! Memory-only CLDC 1.1 output streams. Instance fields own all guest state.

use super::*;
use crate::class_library::byte_array_output::{self as buffer, BufferError, BufferWrite};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum IoMethod {
    OutputConstructor,
    Constructor,
    SizedConstructor,
    WriteArray,
    DefaultWriteRange,
    AbstractWriteByte,
    BaseFlush,
    BaseClose,
    Close,
    WriteByte,
    WriteRange,
    Size,
    Reset,
    Copy,
    Text,
}

const METHODS: &[IoMethod] = &[
    IoMethod::OutputConstructor,
    IoMethod::Constructor,
    IoMethod::SizedConstructor,
    IoMethod::WriteArray,
    IoMethod::DefaultWriteRange,
    IoMethod::AbstractWriteByte,
    IoMethod::BaseFlush,
    IoMethod::BaseClose,
    IoMethod::Close,
    IoMethod::WriteByte,
    IoMethod::WriteRange,
    IoMethod::Size,
    IoMethod::Reset,
    IoMethod::Copy,
    IoMethod::Text,
];
pub(super) const METHOD_ALLOWANCE: usize = METHODS.len() - 1;

impl IoMethod {
    fn owner(self) -> ClassId {
        match self {
            Self::OutputConstructor
            | Self::WriteArray
            | Self::DefaultWriteRange
            | Self::BaseFlush
            | Self::BaseClose
            | Self::AbstractWriteByte => ClassId::OutputStream,
            _ => ClassId::ByteArrayOutputStream,
        }
    }
    fn signature(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::OutputConstructor | Self::Constructor => (b"<init>", b"()V"),
            Self::SizedConstructor => (b"<init>", b"(I)V"),
            Self::WriteArray => (b"write", b"([B)V"),
            Self::DefaultWriteRange | Self::WriteRange => (b"write", b"([BII)V"),
            Self::AbstractWriteByte | Self::WriteByte => (b"write", b"(I)V"),
            Self::BaseFlush => (b"flush", b"()V"),
            Self::BaseClose | Self::Close => (b"close", b"()V"),
            Self::Size => (b"size", b"()I"),
            Self::Reset => (b"reset", b"()V"),
            Self::Copy => (b"toByteArray", b"()[B"),
            Self::Text => (b"toString", b"()Ljava/lang/String;"),
        }
    }
    fn constructor(self) -> bool {
        matches!(
            self,
            Self::OutputConstructor | Self::Constructor | Self::SizedConstructor
        )
    }
    fn call(self) -> Option<IoCall> {
        Some(match self {
            Self::WriteByte => IoCall::WriteByte,
            Self::WriteRange => IoCall::WriteRange,
            Self::Close => IoCall::Close,
            Self::Size => IoCall::Size,
            Self::Reset => IoCall::Reset,
            Self::Copy => IoCall::Copy,
            _ => return None,
        })
    }
    pub(super) fn can_throw(self, class: ClassId) -> bool {
        self == Self::SizedConstructor && class == ClassId::IllegalArgumentException
    }
}

pub(super) fn is_class(class: ClassId) -> bool {
    matches!(
        class,
        ClassId::OutputStream | ClassId::ByteArrayOutputStream
    )
}

pub(super) fn uses(program: &IntProgram) -> bool {
    print_stream::has_standard(&program.class_environment)
        || program_references_class(program, is_class)
        || program.fields.iter().any(|field| is_class(field.owner))
        || program.class_environment.users.iter().any(|class| {
            program
                .class_environment
                .is_class_assignable(class.id, ClassId::OutputStream)
        })
}

pub(super) fn register_classes(environment: &mut ClassEnvironment) {
    for (id, name, superclass, abstract_class) in [
        (
            ClassId::OutputStream,
            b"java/io/OutputStream".as_slice(),
            ClassId::Object,
            true,
        ),
        (
            ClassId::ByteArrayOutputStream,
            b"java/io/ByteArrayOutputStream".as_slice(),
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
        environment
            .class_mut(method.owner())
            .unwrap()
            .methods
            .push(MethodDeclaration {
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

pub(super) fn ensure_fields(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
    pc: usize,
) -> Result<(), PrepareError> {
    if !environment
        .class(ClassId::ByteArrayOutputStream)
        .unwrap()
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
            owner: ClassId::ByteArrayOutputStream,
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
        .class_mut(ClassId::ByteArrayOutputStream)
        .unwrap();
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
pub(super) fn generated(method: &MethodProgram) -> bool {
    method_kind(method).is_some_and(|kind| kind != IoMethod::AbstractWriteByte)
}
pub(super) fn native_call(method: &MethodProgram) -> Option<IoCall> {
    method_kind(method)
        .and_then(IoMethod::call)
        .or_else(|| byte_input::native_call(method))
}

pub(super) fn resumable_frame(method: &MethodProgram) -> bool {
    matches!(
        method_kind(method),
        Some(
            IoMethod::WriteArray
                | IoMethod::DefaultWriteRange
                | IoMethod::BaseFlush
                | IoMethod::BaseClose
                | IoMethod::Text
        )
    )
}

pub(super) fn enqueue_builtin(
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
    if kind.owner() == ClassId::ByteArrayOutputStream {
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
    queue.environment.class_mut(owner).unwrap().methods[index].program_method = Some(id);
    let method = build_method(kind, queue, pc)?;
    queue.methods[id] = Some(method);
    Ok(id)
}

pub(super) fn virtual_site(
    queue: &mut BundleMethodQueue<'_, '_>,
    stream: ClassId,
    name: &[u8],
    descriptor: &[u8],
    pc: usize,
) -> Result<usize, PrepareError> {
    let (parameters, return_type) = parse_reference_descriptor_in(descriptor, queue.environment)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidMethodReference))?;
    let object_method = stream == ClassId::Object && object_methods::supports(name, descriptor);
    // Hashtable generates this call on its own receiver, so it can invoke its
    // protected rehash method and any guest override.
    let hashtable_rehash =
        stream == ClassId::Hashtable && (name, descriptor) == (b"rehash", b"()V");
    let receivers: Vec<_> = queue
        .environment
        .users
        .iter()
        .chain(queue.environment.bootstrap.iter().filter(|class| {
            object_method
                || stream == ClassId::Vector && vector::is_class(class.id)
                || stream == ClassId::Throwable && queue.environment.is_throwable(class.id)
                || hashtable_rehash && class.id == ClassId::Hashtable
                || matches!(
                    class.id,
                    ClassId::ByteArrayInputStream
                        | ClassId::ByteArrayOutputStream
                        | ClassId::DataInputStream
                        | ClassId::DataOutputStream
                        | ClassId::PrintStream
                ) && !class.declared_fields.is_empty()
                || class.id == ClassId::PackageInputStream
                || class.id == ClassId::HttpInputStream
                || class.id == ClassId::InputStreamReader
                    && super::input_stream_reader::has_layout(queue.environment)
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
        let info = queue.environment.class(receiver).unwrap();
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
        let declaration = &queue.environment.class(owner).unwrap().methods[index];
        if declaration.access_flags & 0x0400 != 0 {
            continue;
        }
        if !hashtable_rehash {
            reject_protected_guest_call(declaration.access_flags, pc)?;
        }
        if declaration.access_flags & 1 == 0
            && !(hashtable_rehash && is_protected_method(declaration.access_flags))
        {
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
        kind: if queue.environment.class(stream).unwrap().is_interface {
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
        let parent = if kind == IoMethod::OutputConstructor {
            1
        } else {
            let index = queue
                .environment
                .class(ClassId::OutputStream)
                .unwrap()
                .methods
                .iter()
                .position(|method| method.name == b"<init>")
                .unwrap();
            enqueue_builtin(ClassId::OutputStream, index, queue, pc)?
        };
        let mut method = bootstrap_super_constructor(kind.owner(), parent);
        method.descriptor = descriptor.to_vec();
        if kind == IoMethod::SizedConstructor {
            method.parameters.push(ValueType::Int);
            method.max_locals = 2;
        }
        if kind != IoMethod::OutputConstructor {
            method.instructions.insert(
                2,
                Instruction {
                    pc: 4,
                    op: Op::ByteIoInit(kind),
                },
            );
            method.instructions[3].pc = 5;
            method.code_len = 6;
        }
        return Ok(method);
    }
    let (parameters, return_type) =
        parse_reference_descriptor_in(descriptor, queue.environment).unwrap();
    let ops = match kind {
        IoMethod::BaseFlush | IoMethod::BaseClose => vec![Op::ReturnVoid],
        IoMethod::Text => {
            let fields = &queue
                .environment
                .class(ClassId::ByteArrayOutputStream)
                .expect("registered byte array output stream")
                .declared_fields;
            let (buf, count) = (fields[0], fields[1]);
            let string = strings::constructor_target(b"([BII)V", queue.methods, pc)?;
            vec![
                Op::AllocateObject(ClassId::String),
                Op::Duplicate,
                Op::LoadReference(0),
                Op::GetField(buf, ClassId::ByteArrayOutputStream),
                Op::Push(0),
                Op::LoadReference(0),
                Op::GetField(count, ClassId::ByteArrayOutputStream),
                Op::Call(string),
                Op::ReturnReference,
            ]
        }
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
            ops.push(Op::ByteIo(kind.call().unwrap()));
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
        max_stack: if kind == IoMethod::Text { 5 } else { 4 },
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
pub(super) enum IoCall {
    Input(byte_input::Call),
    PackageInput(byte_input::Call),
    WriteByte,
    WriteRange,
    Close,
    Size,
    Reset,
    Copy,
    CheckRange,
}
impl IoCall {
    pub(super) fn owner(self) -> ClassId {
        if let Self::Input(call) = self {
            return call.owner();
        }
        if matches!(self, Self::PackageInput(_)) {
            return ClassId::PackageInputStream;
        }
        if self == Self::CheckRange {
            ClassId::OutputStream
        } else {
            ClassId::ByteArrayOutputStream
        }
    }
    pub(super) fn parameters(self) -> &'static [ValueType] {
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
    pub(super) fn result(self) -> Option<ValueType> {
        match self {
            Self::Input(call) | Self::PackageInput(call) => call.result(),
            Self::Size => Some(ValueType::Int),
            Self::Copy => Some(ValueType::Reference(ClassId::ByteArray)),
            _ => None,
        }
    }
    pub(super) fn can_throw(self, class: ClassId) -> bool {
        if let Self::Input(call) | Self::PackageInput(call) = self {
            return call.can_throw(class);
        }
        class == ClassId::NullPointerException
            || class == ClassId::IndexOutOfBoundsException
                && matches!(self, Self::WriteRange | Self::CheckRange)
            || class == ClassId::IoException && matches!(self, Self::WriteByte | Self::WriteRange)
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
            .find(|field| field.owner == ClassId::ByteArrayOutputStream && field.name == name)
            .map(|field| field.slot)
            .ok_or(ExecutionError::InvalidHeapState)
    };
    Ok((slot(b"buf")?, slot(b"count")?))
}

fn closed_slot(environment: &ClassEnvironment) -> Option<usize> {
    let layout = &environment
        .class(ClassId::ByteArrayOutputStream)?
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
        owner: ClassId::ByteArrayOutputStream,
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
        .class_mut(ClassId::ByteArrayOutputStream)
        .unwrap();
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
            .is_class_assignable(object.class, ClassId::ByteArrayOutputStream)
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
    ) {
        let (buf_slot, count_slot) = stream_slots(&self.program).expect("validated stream fields");
        let ObjectBody::Instance(fields) = &mut heap_object_mut(&mut self.objects, receiver)
            .expect("validated receiver")
            .body
        else {
            unreachable!()
        };
        if let Some(buffer) = buffer {
            fields[buf_slot] = Value::Object(buffer);
        }
        fields[count_slot] = Value::Int(count);
    }

    pub(super) fn initialize_byte_io(
        &mut self,
        current: usize,
        constructor: IoMethod,
    ) -> Result<(), IoFault> {
        let frame = &self.frames[current];
        let receiver = frame
            .invocation_receiver
            .ok_or(ExecutionError::InvalidConstructorState)?;
        self.stream_fields(receiver)?;
        let capacity = if constructor == IoMethod::SizedConstructor {
            integer(frame.locals[1].expect("capacity argument"))
        } else {
            buffer::DEFAULT_BUFFER_CAPACITY
        };
        if capacity < 0 {
            return Err(IoFault::Guest(ClassId::IllegalArgumentException));
        }
        self.array_allocation_budget(ArrayKind::Byte, capacity as usize)?;
        let values = buffer::new_buffer(capacity)?;
        let id = self.install_byte_array(values)?;
        self.commit_stream(receiver, Some(id), 0);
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
        let size = self.byte_array(id).expect("checked byte array").len();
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
        match call {
            IoCall::Size => return Ok(Some(Value::Int(count))),
            IoCall::Reset => {
                self.commit_stream(receiver, None, 0);
                return Ok(None);
            }
            _ => {}
        }
        // Protected fields are mutable guest state. Typed but inconsistent
        // storage is checkpointable; native copy/write currently fails explicitly.
        let Value::Object(buffer_id) = storage else {
            return Err(ExecutionError::UnsupportedClassOperation.into());
        };
        let current_buffer = self
            .byte_array(buffer_id)
            .ok_or(ExecutionError::InvalidHeapState)?;
        buffer::size(current_buffer, count)?;
        if call == IoCall::Copy {
            self.array_allocation_budget(ArrayKind::Byte, count as usize)?;
            let values = buffer::to_byte_array(self.byte_array(buffer_id).unwrap(), count)?;
            let copy = self.install_byte_array(values)?;
            return Ok(Some(Value::Object(copy)));
        }
        let additional = range.map_or(1, |(_, _, length)| length as usize);
        let old_length = current_buffer.len();
        let is_standard_sink = matches!(call, IoCall::WriteByte | IoCall::WriteRange)
            && print_stream::is_standard_sink(self, receiver);
        let mut effective_count = count;
        if is_standard_sink {
            let cap = print_stream::MAX_STANDARD_SINK_BYTES;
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
                    self.wrap_standard_sink_write(receiver, buffer_id, old_length, range, args[1]);
                    return Ok(None);
                }
                Err(other) => return Err(other.into()),
            }
        } else {
            let required = buffer::required_buffer_length(old_length, count, additional)?;
            if required != old_length {
                self.array_allocation_budget(ArrayKind::Byte, required)?;
            }
        }
        let destination = self
            .objects
            .iter()
            .position(|object| object.id == buffer_id)
            .unwrap();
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
                    .unwrap();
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
            BufferWrite::InPlace { count } => self.commit_stream(receiver, None, count),
            BufferWrite::Replacement { buffer, count } => {
                let id = self.install_byte_array(buffer)?;
                self.commit_stream(receiver, Some(id), count);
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
    ) {
        let tail = range
            .map_or(1, |(_, _, length)| length as usize)
            .min(old_length);
        let destination = self
            .objects
            .iter()
            .position(|object| object.id == buffer_id)
            .unwrap();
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
                    .unwrap();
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
        self.commit_stream(receiver, None, tail as i32);
    }

    pub(super) fn step_byte_io(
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

pub(super) fn allocation_need(
    program: &IntProgram,
    frame: &IntFrame,
    objects: &[ObjectRecord],
) -> gc::AllocationNeed {
    let operation = program.methods[frame.method].instructions[frame.position].op;
    if let Op::ByteIoInit(kind) = operation {
        let size = if kind == IoMethod::SizedConstructor {
            frame
                .locals
                .get(1)
                .copied()
                .flatten()
                .map(integer)
                .unwrap_or(0)
                .max(0) as usize
        } else {
            buffer::DEFAULT_BUFFER_CAPACITY as usize
        };
        return gc::AllocationNeed::Array(size);
    }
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
        IoCall::Copy => *count as usize,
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

pub(super) fn integer(value: Value) -> i32 {
    let Value::Int(value) = value else {
        unreachable!("validated integer argument")
    };
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_bytes() -> Vec<Vec<u8>> {
        let archive = PackageArchive::open(include_bytes!(
            "../../tests/fixtures/byte-array-output-45_3.jar"
        ))
        .unwrap();
        [
            "ByteArrayOutputProof.class",
            "ExposedByteArrayOutput.class",
            "CountingOutput.class",
            "BulkCountingOutput.class",
        ]
        .into_iter()
        .map(|name| archive.read(name).unwrap().unwrap().into_owned())
        .collect()
    }

    fn add_constant<'a>(class: &mut ClassFile<'a>, constant: Constant<'a>) -> u16 {
        let index = class.constant_pool.len() as u16;
        class.constant_pool.push(constant);
        index
    }

    #[derive(Clone, Copy)]
    enum WriteOverload {
        Byte,
        Array,
        Range,
    }

    fn output_stream_program(
        field_count: usize,
        allocate_baos: bool,
        overload: WriteOverload,
    ) -> IntProgram {
        let fixtures = fixture_bytes();
        let mut class = parse_class(&fixtures[2]).unwrap();
        assert!(field_count >= class.fields.len());

        let padding: Vec<_> = (0..field_count - class.fields.len())
            .map(|index| format!("padding{index}").into_bytes())
            .collect();
        let int_type = add_constant(&mut class, Constant::Utf8(b"I"));
        for name in &padding {
            let name_index = add_constant(&mut class, Constant::Utf8(name));
            class.fields.push(Member {
                access_flags: 2,
                name_index,
                descriptor_index: int_type,
                attributes: Vec::new(),
                code: None,
            });
        }

        let owner = class.this_class;
        let constructor_name = add_constant(&mut class, Constant::Utf8(b"<init>"));
        let constructor_descriptor = add_constant(&mut class, Constant::Utf8(b"(I)V"));
        let constructor_signature = add_constant(
            &mut class,
            Constant::NameAndType {
                name_index: constructor_name,
                descriptor_index: constructor_descriptor,
            },
        );
        let constructor = add_constant(
            &mut class,
            Constant::Methodref {
                class_index: owner,
                name_and_type_index: constructor_signature,
            },
        );

        let stream_name = add_constant(&mut class, Constant::Utf8(b"java/io/OutputStream"));
        let stream = add_constant(
            &mut class,
            Constant::Class {
                name_index: stream_name,
            },
        );
        let write_name = add_constant(&mut class, Constant::Utf8(b"write"));
        let descriptor: &[u8] = match overload {
            WriteOverload::Byte => b"(I)V",
            WriteOverload::Array => b"([B)V",
            WriteOverload::Range => b"([BII)V",
        };
        let write_descriptor = add_constant(&mut class, Constant::Utf8(descriptor));
        let write_signature = add_constant(
            &mut class,
            Constant::NameAndType {
                name_index: write_name,
                descriptor_index: write_descriptor,
            },
        );
        let write = add_constant(
            &mut class,
            Constant::Methodref {
                class_index: stream,
                name_and_type_index: write_signature,
            },
        );

        let baos_name = add_constant(&mut class, Constant::Utf8(b"java/io/ByteArrayOutputStream"));
        let baos = add_constant(
            &mut class,
            Constant::Class {
                name_index: baos_name,
            },
        );
        let baos_init = add_constant(&mut class, Constant::Utf8(b"<init>"));
        let baos_init_descriptor = add_constant(&mut class, Constant::Utf8(b"()V"));
        let baos_init_signature = add_constant(
            &mut class,
            Constant::NameAndType {
                name_index: baos_init,
                descriptor_index: baos_init_descriptor,
            },
        );
        let baos_constructor = add_constant(
            &mut class,
            Constant::Methodref {
                class_index: baos,
                name_and_type_index: baos_init_signature,
            },
        );
        let byte_write_name = add_constant(&mut class, Constant::Utf8(b"write"));
        let byte_write_descriptor = add_constant(&mut class, Constant::Utf8(b"(I)V"));
        let byte_write_signature = add_constant(
            &mut class,
            Constant::NameAndType {
                name_index: byte_write_name,
                descriptor_index: byte_write_descriptor,
            },
        );
        let byte_write = add_constant(
            &mut class,
            Constant::Methodref {
                class_index: stream,
                name_and_type_index: byte_write_signature,
            },
        );

        let [owner_hi, owner_lo] = owner.to_be_bytes();
        let [init_hi, init_lo] = constructor.to_be_bytes();
        let [write_hi, write_lo] = write.to_be_bytes();
        let mut instructions = if allocate_baos {
            let [baos_hi, baos_lo] = baos.to_be_bytes();
            let [ctor_hi, ctor_lo] = baos_constructor.to_be_bytes();
            let [write_hi, write_lo] = byte_write.to_be_bytes();
            vec![
                0xbb, baos_hi, baos_lo, 0x59, 0xb7, ctor_hi, ctor_lo, 0x4b, 0x2a, 0x10, 42, 0xb6,
                write_hi, write_lo, 0x10, 42, 0xac,
            ]
        } else {
            let mut instructions = vec![
                0xbb, owner_hi, owner_lo, 0x59, 0x02, 0xb7, init_hi, init_lo, 0x4b, 0x2a,
            ];
            match overload {
                WriteOverload::Byte => instructions.extend([0x10, 42]),
                WriteOverload::Array => instructions.extend([0x04, 0xbc, 0x08]),
                WriteOverload::Range => instructions.extend([0x04, 0xbc, 0x08, 0x03, 0x04]),
            }
            instructions.extend([0xb6, write_hi, write_lo, 0x10, 42, 0xac]);
            instructions
        };
        let name_index = add_constant(&mut class, Constant::Utf8(b"probe"));
        let descriptor_index = add_constant(&mut class, Constant::Utf8(b"()I"));
        class.methods.push(Member {
            access_flags: 9,
            name_index,
            descriptor_index,
            attributes: Vec::new(),
            code: Some(Code {
                max_stack: 4,
                max_locals: 1,
                instructions: &mut instructions,
                exceptions: Vec::new(),
                attributes: Vec::new(),
            }),
        });

        prepare_bundle_program(
            &[class],
            &[(b"CountingOutput".as_slice(), b"probe", b"()I")],
            &[],
            BundleMode::Singleton,
        )
        .unwrap()
    }

    #[test]
    fn output_stream_only_usage_does_not_reserve_baos_fields() {
        for overload in [
            WriteOverload::Byte,
            WriteOverload::Array,
            WriteOverload::Range,
        ] {
            let program = output_stream_program(MAX_FIELDS - 1, false, overload);
            assert_eq!(program.fields.len(), MAX_FIELDS - 1);
            assert!(program
                .class_environment
                .class(ClassId::ByteArrayOutputStream)
                .unwrap()
                .instance_layout
                .is_empty());

            let mut machine = IntMachine::new(program);
            assert_eq!(
                machine.run(10_000),
                Some(42),
                "failure: {:?}",
                machine.failure()
            );
        }
    }

    #[test]
    fn direct_baos_allocation_keeps_virtual_output_dispatch() {
        let program = output_stream_program(4, true, WriteOverload::Byte);
        assert_eq!(
            program
                .class_environment
                .class(ClassId::ByteArrayOutputStream)
                .unwrap()
                .instance_layout
                .len(),
            2
        );

        let mut machine = IntMachine::new(program);
        assert_eq!(
            machine.run(10_000),
            Some(42),
            "failure: {:?}",
            machine.failure()
        );
    }

    #[test]
    fn checkpoint_rejects_byte_output_instance_without_intrinsic_layout() {
        let program = output_stream_program(4, false, WriteOverload::Array);
        assert!(uses(&program));
        assert!(program
            .class_environment
            .class(ClassId::ByteArrayOutputStream)
            .unwrap()
            .instance_layout
            .is_empty());

        let forged = ObjectRecord {
            id: ObjectId(1),
            class: ClassId::ByteArrayOutputStream,
            construction_complete: true,
            throwable_trace: None,
            body: ObjectBody::Instance(Vec::new()),
        };
        assert_eq!(
            validate_object_graph(&program, &[], &[forged], MidletHeapLimits::default()),
            Err(CheckpointError::InvalidObjectGraph)
        );
    }

    fn add_probe<'a>(
        class: &mut ClassFile<'a>,
        symbolic_owner: &'a [u8],
        receiver_type: &'a [u8],
        instructions: &'a mut [u8],
    ) {
        let owner = add_constant(class, Constant::Utf8(symbolic_owner));
        let owner = add_constant(class, Constant::Class { name_index: owner });
        let field = add_constant(class, Constant::Utf8(b"count"));
        let int = add_constant(class, Constant::Utf8(b"I"));
        let signature = add_constant(
            class,
            Constant::NameAndType {
                name_index: field,
                descriptor_index: int,
            },
        );
        let field = add_constant(
            class,
            Constant::Fieldref {
                class_index: owner,
                name_and_type_index: signature,
            },
        );
        instructions[5..7].copy_from_slice(&field.to_be_bytes());
        let receiver = add_constant(class, Constant::Utf8(receiver_type));
        let receiver = add_constant(
            class,
            Constant::Class {
                name_index: receiver,
            },
        );
        instructions[2..4].copy_from_slice(&receiver.to_be_bytes());
        let name_index = add_constant(class, Constant::Utf8(b"probe"));
        let descriptor_index = add_constant(class, Constant::Utf8(b"()I"));
        class.methods.push(Member {
            access_flags: 9,
            name_index,
            descriptor_index,
            attributes: Vec::new(),
            code: Some(Code {
                max_stack: 1,
                max_locals: 0,
                instructions,
                exceptions: Vec::new(),
                attributes: Vec::new(),
            }),
        });
    }

    #[test]
    fn protected_field_access_checks_declaring_class_and_receiver() {
        let bytes = fixture_bytes();
        for (caller, symbolic, receiver, expected) in [
            (
                0,
                b"ExposedByteArrayOutput".as_slice(),
                b"ExposedByteArrayOutput".as_slice(),
                Some(PrepareErrorKind::InvalidFieldReference),
            ),
            (
                1,
                b"java/io/ByteArrayOutputStream".as_slice(),
                b"java/io/ByteArrayOutputStream".as_slice(),
                Some(PrepareErrorKind::TypeMismatch),
            ),
            (
                1,
                b"java/io/ByteArrayOutputStream".as_slice(),
                b"ExposedByteArrayOutput".as_slice(),
                None,
            ),
        ] {
            let mut code = [0x01, 0xc0, 0, 0, 0xb4, 0, 0, 0xac];
            let mut classes: Vec<_> = bytes
                .iter()
                .map(|bytes| parse_class(bytes).unwrap())
                .collect();
            add_probe(&mut classes[caller], symbolic, receiver, &mut code);
            let name = classes[caller].class_name_bytes().unwrap();
            let prepared = prepare_bundle_program(
                &classes,
                &[(name, b"probe", b"()I")],
                &[],
                BundleMode::Singleton,
            );
            match expected {
                Some(kind) => assert_eq!(prepared.unwrap_err().kind, kind),
                None => assert!(prepared.is_ok(), "{prepared:?}"),
            }
        }
    }

    #[test]
    fn application_java_io_name_does_not_acquire_bootstrap_package_privilege() {
        let bytes = fixture_bytes();
        let mut code = [0x01, 0xc0, 0, 0, 0xb4, 0, 0, 0xac];
        let mut classes: Vec<_> = bytes
            .iter()
            .map(|bytes| parse_class(bytes).unwrap())
            .collect();
        let Constant::Class { name_index } =
            classes[0].constant_pool[usize::from(classes[0].this_class)]
        else {
            unreachable!()
        };
        classes[0].constant_pool[usize::from(name_index)] = Constant::Utf8(b"java/io/Intruder");
        add_probe(
            &mut classes[0],
            b"ExposedByteArrayOutput",
            b"ExposedByteArrayOutput",
            &mut code,
        );
        assert_eq!(
            prepare_bundle_program(
                &classes,
                &[(b"java/io/Intruder", b"probe", b"()I")],
                &[],
                BundleMode::Singleton
            )
            .unwrap_err()
            .kind,
            PrepareErrorKind::InvalidFieldReference
        );
    }

    #[test]
    fn native_growth_object_exhaustion_keeps_old_bytes_fields_and_identity() {
        let program = IntProgram::prepare_class_bundle_from_jar(
            include_bytes!("../../tests/fixtures/byte-array-output-45_3.jar"),
            b"ByteArrayOutputProof",
            b"aliasesAndCopies",
            b"()I",
        )
        .unwrap();
        let mut vm = IntMachine::new(program);
        let receiver = vm.allocate_object(ClassId::ByteArrayOutputStream).unwrap();
        let buffer = vm.install_byte_array(vec![7]).unwrap();
        vm.commit_stream(receiver, Some(buffer), 1);
        while vm.objects.len() < MAX_OBJECTS {
            vm.allocate_array(ClassId::ByteArray, 0).unwrap();
        }
        let before = vm.objects.clone();
        let next_id = vm.next_object_id;
        assert!(matches!(
            vm.call_byte_io(
                IoCall::WriteByte,
                &[Value::Object(receiver), Value::Int(511)]
            ),
            Err(IoFault::Host(ExecutionError::ObjectLimitExceeded))
        ));
        assert_eq!(vm.objects, before);
        assert_eq!(vm.next_object_id, next_id);
    }

    #[test]
    fn platform_fields_share_the_existing_total_field_budget() {
        let bytes = fixture_bytes();
        let names: Vec<_> = (0..MAX_FIELDS)
            .map(|index| format!("padding{index}").into_bytes())
            .collect();
        let mut classes: Vec<_> = bytes
            .iter()
            .map(|bytes| parse_class(bytes).unwrap())
            .collect();
        let initial = classes
            .iter()
            .map(|class| class.fields.len())
            .sum::<usize>();
        let int = add_constant(&mut classes[0], Constant::Utf8(b"I"));
        for name in names.iter().take(MAX_FIELDS - 2 - initial) {
            let name_index = add_constant(&mut classes[0], Constant::Utf8(name));
            classes[0].fields.push(Member {
                access_flags: 2,
                name_index,
                descriptor_index: int,
                attributes: Vec::new(),
                code: None,
            });
        }
        let roots = [(
            b"ByteArrayOutputProof".as_slice(),
            b"checkpointGate".as_slice(),
            b"()I".as_slice(),
        )];
        let program = prepare_bundle_program(&classes, &roots, &[], BundleMode::Singleton).unwrap();
        assert_eq!(program.fields.len(), MAX_FIELDS);
        let name_index = add_constant(&mut classes[0], Constant::Utf8(b"oneTooMany"));
        classes[0].fields.push(Member {
            access_flags: 2,
            name_index,
            descriptor_index: int,
            attributes: Vec::new(),
            code: None,
        });
        assert_eq!(
            prepare_bundle_program(&classes, &roots, &[], BundleMode::Singleton)
                .unwrap_err()
                .kind,
            PrepareErrorKind::UnsupportedMethod("field count limit")
        );
    }

    #[test]
    fn standard_sink_wraps_beyond_cap_without_array_limit_error() {
        let classes = [
            include_bytes!("../../tests/fixtures/compiled/PrintStreamMidlet.class").as_slice(),
            include_bytes!("../../tests/fixtures/compiled/PrintProbeSink.class").as_slice(),
            include_bytes!("../../tests/fixtures/compiled/FlaggedPrintStream.class").as_slice(),
        ]
        .into_iter()
        .map(|bytes| parse_class(bytes).unwrap())
        .collect::<Vec<_>>();
        let program = prepare_bundle_program(
            &classes,
            &[(b"printprobe/PrintStreamMidlet", b"<init>", b"()V")],
            &[],
            BundleMode::MidletSession,
        )
        .unwrap();
        let mut machine = SchedulerMachine::new(program).unwrap();
        let Value::Object(stream_id) = machine
            .engine
            .static_field_for_class(b"java/lang/System", b"out", b"Ljava/io/PrintStream;")
            .unwrap()
        else {
            unreachable!("standard out PrintStream");
        };
        let Value::Object(sink_id) = heap_object(&machine.engine.objects, stream_id)
            .unwrap()
            .instance_fields()
            .unwrap()[0]
        else {
            unreachable!("standard out ByteArrayOutputStream");
        };
        let chunk = vec![b'x' as i8; 4096];
        let chunk_id = machine.engine.install_byte_array(chunk).unwrap();
        for _ in 0..32 {
            assert!(machine
                .engine
                .call_byte_io(
                    IoCall::WriteRange,
                    &[
                        Value::Object(sink_id),
                        Value::Object(chunk_id),
                        Value::Int(0),
                        Value::Int(4096),
                    ],
                )
                .is_ok());
        }
        assert!(machine.standard_output().unwrap().len() <= print_stream::MAX_STANDARD_SINK_BYTES);
    }
}
