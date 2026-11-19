// SPDX-License-Identifier: GPL-3.0-only
//! CLDC data input. Stepped wrappers keep stream effects and partial reads in guest state.

use super::*;

const STREAM: ClassId = ClassId::DataInputStream;
const INTERFACE: ClassId = ClassId::DataInput;
const INPUT: ClassId = ClassId::InputStream;
pub(super) const STREAM_NAME: &[u8] = b"java/io/DataInputStream";
const STREAM_DESCRIPTOR: &[u8] = b"Ljava/io/InputStream;";
const IN_CONSTRUCTOR: &[u8] = b"(Ljava/io/InputStream;)V";
const UTF_STATIC: &[u8] = b"(Ljava/io/DataInput;)Ljava/lang/String;";
const DATA_METHODS: &[(&[u8], &[u8])] = &[
    (b"readBoolean", b"()Z"),
    (b"readByte", b"()B"),
    (b"readChar", b"()C"),
    (b"readDouble", b"()D"),
    (b"readFloat", b"()F"),
    (b"readFully", b"([B)V"),
    (b"readFully", b"([BII)V"),
    (b"readInt", b"()I"),
    (b"readLong", b"()J"),
    (b"readShort", b"()S"),
    (b"readUnsignedByte", b"()I"),
    (b"readUnsignedShort", b"()I"),
    (b"readUTF", b"()Ljava/lang/String;"),
    (b"skipBytes", b"(I)I"),
];
const DELEGATES: &[(&[u8], &[u8], u16)] = &[
    (b"read", b"()I", 1),
    (b"read", b"([B)I", 0x0011),
    (b"read", b"([BII)I", 0x0011),
    (b"skip", b"(J)J", 1),
    (b"available", b"()I", 1),
    (b"close", b"()V", 1),
    (b"mark", b"(I)V", 1),
    (b"markSupported", b"()Z", 1),
    (b"reset", b"()V", 1),
];

pub(super) fn is_class(class: ClassId) -> bool {
    matches!(class, INTERFACE | STREAM)
}

pub(super) fn has_layout(environment: &ClassEnvironment) -> bool {
    environment
        .class(STREAM)
        .is_some_and(|class| class.instance_layout.len() == 1)
}

pub(super) fn register(environment: &mut ClassEnvironment) {
    for (id, name, parent) in [
        (INTERFACE, b"java/io/DataInput".as_slice(), None),
        (STREAM, STREAM_NAME, Some(INPUT)),
    ] {
        let interface = id == INTERFACE;
        let mut methods: Vec<_> = DATA_METHODS
            .iter()
            .map(|&(name, descriptor)| {
                declaration(name, descriptor, if interface { 0x0401 } else { 0x0011 })
            })
            .collect();
        if !interface {
            methods.extend(
                DELEGATES
                    .iter()
                    .map(|&(name, descriptor, flags)| declaration(name, descriptor, flags)),
            );
            methods.push(declaration(b"<init>", IN_CONSTRUCTOR, 1));
            methods.push(declaration(b"readUTF", UTF_STATIC, 0x0019));
        }
        environment.by_name.insert(name.to_vec(), id);
        environment.bootstrap.push(ClassInfo {
            id,
            name: name.to_vec(),
            superclass: parent,
            access_flags: if interface { 0x0601 } else { 1 },
            interfaces: if interface {
                Vec::new()
            } else {
                vec![INTERFACE]
            },
            is_interface: interface,
            is_abstract: interface,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods,
        });
    }
}

fn declaration(name: &[u8], descriptor: &[u8], access_flags: u16) -> MethodDeclaration {
    MethodDeclaration {
        name: name.to_vec(),
        descriptor: descriptor.to_vec(),
        access_flags,
        program_method: None,
    }
}

pub(super) fn ensure_field(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
    pc: usize,
) -> Result<usize, PrepareError> {
    let class = environment
        .class_mut(STREAM)
        .expect("data input stream class");
    if let Some(&id) = class.declared_fields.first() {
        return Ok(id);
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
    let id = fields.len();
    fields.push(FieldProgram {
        owner: STREAM,
        name: b"in".to_vec(),
        descriptor: STREAM_DESCRIPTOR.to_vec(),
        value_type: ValueType::Reference(INPUT),
        constant_value: None,
        access_flags: 4,
        is_static: false,
        slot: 0,
    });
    let class = environment
        .class_mut(STREAM)
        .expect("data input stream class");
    class.declared_fields.push(id);
    class.instance_layout.push(id);
    class.instance_field_count = 1;
    rebuild_instance_layouts(environment, fields)?;
    Ok(id)
}

pub(super) fn enqueue(
    index: usize,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    let declaration = queue
        .environment
        .class(STREAM)
        .and_then(|class| class.methods.get(index))
        .cloned()
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    if let Some(id) = declaration.program_method {
        return Ok(id);
    }
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let id = queue.methods.len();
    queue.methods.push(None);
    queue.environment.class_mut(STREAM).unwrap().methods[index].program_method = Some(id);
    queue.methods[id] = Some(build(&declaration, queue, pc)?);
    Ok(id)
}

fn target(
    queue: &mut BundleMethodQueue<'_, '_>,
    owner: ClassId,
    name: &[u8],
    descriptor: &[u8],
    pc: usize,
) -> Result<usize, PrepareError> {
    let index = queue
        .environment
        .class(owner)
        .and_then(|class| {
            class
                .methods
                .iter()
                .position(|method| method.name == name && method.descriptor == descriptor)
        })
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    enqueue_bundle_method(owner, index, queue, pc)
}

fn build(
    declaration: &MethodDeclaration,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<MethodProgram, PrepareError> {
    let (name, descriptor) = (
        declaration.name.as_slice(),
        declaration.descriptor.as_slice(),
    );
    let is_static = declaration.access_flags & 8 != 0;
    let (parameters, return_type) =
        parse_reference_descriptor_in(descriptor, queue.environment).unwrap();
    let mut locals = parameter_local_slots(&parameters, !is_static);
    let mut handlers = Vec::new();
    let field = if is_static {
        None
    } else {
        Some(ensure_field(queue.environment, queue.fields, pc)?)
    };
    let load_underlying = || {
        [
            Op::LoadReference(0),
            Op::GetField(field.expect("data input field"), STREAM),
        ]
    };
    let ops = if name == b"<init>" {
        let parent = target(queue, INPUT, b"<init>", b"()V", pc)?;
        vec![
            Op::LoadReference(0),
            Op::Call(parent),
            Op::LoadReference(0),
            Op::LoadReference(1),
            Op::PutField(field.unwrap(), STREAM),
            Op::ReturnVoid,
        ]
    } else if DELEGATES
        .iter()
        .any(|&(member, desc, _)| (member, desc) == (name, descriptor))
    {
        let mut ops = load_underlying().to_vec();
        for (index, kind) in parameters.iter().enumerate() {
            let local = index + 1;
            ops.push(match kind {
                ValueType::Reference(_) => Op::LoadReference(local),
                ValueType::Int => Op::LoadInt(local),
                ValueType::Long => Op::LoadLong(local),
                _ => unreachable!("stream delegate parameter"),
            });
        }
        ops.extend([
            Op::CallInstance(byte_io::virtual_site(queue, INPUT, name, descriptor, pc)?),
            return_op(return_type),
        ]);
        ops
    } else {
        match (name, descriptor) {
            (b"readUnsignedByte", _) => {
                let mut ops = load_underlying().to_vec();
                ops.extend([
                    Op::CallInstance(byte_io::virtual_site(queue, INPUT, b"read", b"()I", pc)?),
                    Op::Duplicate,
                    Op::ZeroBranch(Comparison::GreaterOrEqual, 10),
                    Op::Pop,
                ]);
                ops.extend(eof(queue, pc)?);
                ops.push(Op::ReturnInt);
                ops
            }
            (b"readBoolean", _) => {
                let site = byte_io::virtual_site(queue, STREAM, b"readUnsignedByte", b"()I", pc)?;
                vec![
                    Op::LoadReference(0),
                    Op::CallInstance(site),
                    Op::ZeroBranch(Comparison::Equal, 5),
                    Op::Push(1),
                    Op::ReturnInt,
                    Op::Push(0),
                    Op::ReturnInt,
                ]
            }
            (
                b"readByte" | b"readChar" | b"readShort" | b"readUnsignedShort" | b"readInt"
                | b"readLong",
                _,
            ) => {
                let site = byte_io::virtual_site(queue, STREAM, b"readUnsignedByte", b"()I", pc)?;
                let width = match name {
                    b"readByte" => 1,
                    b"readInt" => 4,
                    b"readLong" => 8,
                    _ => 2,
                };
                let narrow = match descriptor {
                    b"()B" => Some(Op::IntToByte),
                    b"()C" => Some(Op::IntToChar),
                    b"()S" => Some(Op::IntToShort),
                    _ => None,
                };
                assemble_big_endian(site, width, narrow)
            }
            (b"readFloat" | b"readDouble", _) => {
                let (method, desc, decode) = if name == b"readFloat" {
                    (b"readInt".as_slice(), b"()I".as_slice(), Decode::Float)
                } else {
                    (b"readLong".as_slice(), b"()J".as_slice(), Decode::Double)
                };
                vec![
                    Op::LoadReference(0),
                    Op::CallInstance(byte_io::virtual_site(queue, STREAM, method, desc, pc)?),
                    Op::DataInputDecode(decode),
                    return_op(return_type),
                ]
            }
            (b"readFully", b"([B)V") => vec![
                Op::LoadReference(0),
                Op::LoadReference(1),
                Op::Push(0),
                Op::LoadReference(1),
                Op::ArrayLength,
                Op::CallInstance(byte_io::virtual_site(
                    queue,
                    STREAM,
                    b"readFully",
                    b"([BII)V",
                    pc,
                )?),
                Op::ReturnVoid,
            ],
            (b"readFully", b"([BII)V") => {
                locals = 5;
                read_fully(queue, field.unwrap(), pc)?
            }
            (b"skipBytes", _) => {
                locals = 6;
                let (ops, handler) = skip_bytes(queue, field.unwrap(), pc)?;
                handlers.push(handler);
                ops
            }
            (b"readUTF", UTF_STATIC) => {
                locals = 2;
                let length =
                    byte_io::virtual_site(queue, INTERFACE, b"readUnsignedShort", b"()I", pc)?;
                let read = byte_io::virtual_site(queue, INTERFACE, b"readFully", b"([B)V", pc)?;
                vec![
                    Op::LoadReference(0),
                    Op::CallInstance(length),
                    Op::Push(0xffff),
                    Op::And,
                    Op::NewArray(ArrayKind::Byte),
                    Op::StoreReference(1),
                    Op::LoadReference(0),
                    Op::LoadReference(1),
                    Op::CallInstance(read),
                    Op::LoadReference(1),
                    Op::DataInputDecode(Decode::ModifiedUtf),
                    Op::ReturnReference,
                ]
            }
            (b"readUTF", _) => {
                let static_method = target(queue, STREAM, b"readUTF", UTF_STATIC, pc)?;
                vec![
                    Op::LoadReference(0),
                    Op::Call(static_method),
                    Op::ReturnReference,
                ]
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
        max_stack: 4,
        max_locals: locals,
        parameters,
        return_type,
        owner: STREAM,
        access_flags: declaration.access_flags,
        is_static,
        constructor: name == b"<init>",
        name: name.to_vec(),
        descriptor: descriptor.to_vec(),
        exception_handlers: handlers,
        native_hook: None,
        switches: Vec::new(),
    })
}

fn return_op(kind: ReturnType) -> Op {
    match kind {
        ReturnType::Int => Op::ReturnInt,
        ReturnType::Long => Op::ReturnLong,
        ReturnType::Float => Op::ReturnFloat,
        ReturnType::Double => Op::ReturnDouble,
        ReturnType::Void => Op::ReturnVoid,
        ReturnType::Reference(_) => Op::ReturnReference,
    }
}

fn eof(queue: &mut BundleMethodQueue<'_, '_>, pc: usize) -> Result<[Op; 4], PrepareError> {
    let class = ClassId::EofException;
    Ok([
        Op::AllocateObject(class),
        Op::Duplicate,
        Op::Call(target(queue, class, b"<init>", b"()V", pc)?),
        Op::Throw,
    ])
}

fn assemble_big_endian(site: usize, width: usize, narrow: Option<Op>) -> Vec<Op> {
    let wide = width == 8;
    let mut ops = vec![Op::LoadReference(0), Op::CallInstance(site)];
    if wide {
        ops.push(Op::IntToLong);
    }
    for _ in 1..width {
        ops.extend([
            Op::Push(8),
            if wide {
                Op::ShiftLeftLong
            } else {
                Op::ShiftLeft
            },
            Op::LoadReference(0),
            Op::CallInstance(site),
        ]);
        if wide {
            ops.extend([Op::IntToLong, Op::OrLong]);
        } else {
            ops.push(Op::Or);
        }
    }
    ops.extend(narrow);
    ops.push(if wide { Op::ReturnLong } else { Op::ReturnInt });
    ops
}

fn read_fully(
    queue: &mut BundleMethodQueue<'_, '_>,
    field: usize,
    pc: usize,
) -> Result<Vec<Op>, PrepareError> {
    let bulk = byte_io::virtual_site(queue, INPUT, b"read", b"([BII)I", pc)?;
    let single = byte_io::virtual_site(queue, STREAM, b"readUnsignedByte", b"()I", pc)?;
    const LOOP: usize = 5;
    const UPDATE: usize = 25;
    const DONE: usize = 34;
    const EOF: usize = 35;
    let mut ops = vec![
        Op::LoadReference(0),
        Op::LoadReference(1),
        Op::LoadInt(2),
        Op::LoadInt(3),
        Op::ByteIo(IoCall::Input(byte_input::Call::CheckRange)),
        Op::LoadInt(3),
        Op::ZeroBranch(Comparison::Equal, DONE),
        Op::LoadReference(0),
        Op::GetField(field, STREAM),
        Op::LoadReference(1),
        Op::LoadInt(2),
        Op::LoadInt(3),
        Op::CallInstance(bulk),
        Op::StoreInt(4),
        Op::LoadInt(4),
        Op::ZeroBranch(Comparison::Less, EOF),
        Op::LoadInt(4),
        Op::ZeroBranch(Comparison::NotEqual, UPDATE),
        Op::LoadReference(1),
        Op::LoadInt(2),
        Op::LoadReference(0),
        Op::CallInstance(single),
        Op::ArrayStore(ArrayKind::Byte),
        Op::Push(1),
        Op::StoreInt(4),
        Op::LoadInt(2),
        Op::LoadInt(4),
        Op::Add,
        Op::StoreInt(2),
        Op::LoadInt(3),
        Op::LoadInt(4),
        Op::Subtract,
        Op::StoreInt(3),
        Op::Goto(LOOP),
        Op::ReturnVoid,
    ];
    ops.extend(eof(queue, pc)?);
    Ok(ops)
}

fn skip_bytes(
    queue: &mut BundleMethodQueue<'_, '_>,
    field: usize,
    pc: usize,
) -> Result<(Vec<Op>, ExceptionHandlerProgram), PrepareError> {
    let skip = byte_io::virtual_site(queue, INPUT, b"skip", b"(J)J", pc)?;
    const LOOP: usize = 2;
    const CALL: usize = 12;
    const DONE: usize = 24;
    const CATCH: usize = 26;
    let ops = vec![
        Op::Push(0),
        Op::StoreInt(2),
        Op::LoadInt(1),
        Op::LoadInt(2),
        Op::Subtract,
        Op::StoreInt(3),
        Op::LoadInt(3),
        Op::ZeroBranch(Comparison::LessOrEqual, DONE),
        Op::LoadReference(0),
        Op::GetField(field, STREAM),
        Op::LoadInt(3),
        Op::IntToLong,
        Op::CallInstance(skip),
        Op::StoreLong(4),
        Op::LoadLong(4),
        Op::PushLong(0),
        Op::CompareLong,
        Op::ZeroBranch(Comparison::LessOrEqual, DONE),
        Op::LoadInt(2),
        Op::LoadLong(4),
        Op::LongToInt,
        Op::Add,
        Op::StoreInt(2),
        Op::Goto(LOOP),
        Op::LoadInt(2),
        Op::ReturnInt,
        Op::Pop,
        Op::Goto(DONE),
    ];
    Ok((
        ops,
        ExceptionHandlerProgram {
            start_pc: CALL,
            end_pc: CALL + 1,
            handler_index: CATCH,
            catch_class: Some(ClassId::EofException),
        },
    ))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Decode {
    Float,
    Double,
    ModifiedUtf,
}

impl Decode {
    pub(super) fn types(self) -> (ValueType, ValueType) {
        match self {
            Self::Float => (ValueType::Int, ValueType::Float),
            Self::Double => (ValueType::Long, ValueType::Double),
            Self::ModifiedUtf => (
                ValueType::Reference(ClassId::ByteArray),
                ValueType::Reference(ClassId::String),
            ),
        }
    }
}

impl IntMachine {
    pub(super) fn decode_data_input(
        &mut self,
        kind: Decode,
        input: Value,
    ) -> Result<Value, StringFault> {
        match (kind, input) {
            (Decode::Float, Value::Int(bits)) => Ok(Value::Float(bits as u32)),
            (Decode::Double, Value::Long(bits)) => Ok(Value::Double(bits as u64)),
            (Decode::ModifiedUtf, Value::Null) => {
                Err(StringFault::Guest(ClassId::NullPointerException))
            }
            (Decode::ModifiedUtf, Value::Object(array)) => {
                let bytes = self
                    .byte_array(array)
                    .ok_or(StringFault::Host(ExecutionError::InvalidHeapState))?;
                let value = modified_utf(bytes)?;
                self.allocate_string(value, false).map(Value::Object)
            }
            _ => Err(StringFault::Host(ExecutionError::InvalidHeapState)),
        }
    }
}

fn modified_utf(bytes: &[i8]) -> Result<JavaString, StringFault> {
    let mut units = Vec::new();
    units
        .try_reserve_exact(bytes.len())
        .map_err(|_| StringFault::Host(ExecutionError::AllocationFailed))?;
    let invalid = || StringFault::Guest(ClassId::UtfDataFormatException);
    let mut bytes = bytes.iter().map(|&byte| byte as u8);
    while let Some(first) = bytes.next() {
        let (mut unit, continuation) = match first {
            0x00..=0x7f => (u16::from(first), 0),
            0xc0..=0xdf => (u16::from(first & 0x1f), 1),
            0xe0..=0xef => (u16::from(first & 0x0f), 2),
            _ => return Err(invalid()),
        };
        for _ in 0..continuation {
            let byte = bytes
                .next()
                .filter(|byte| byte & 0xc0 == 0x80)
                .ok_or_else(invalid)?;
            unit = (unit << 6) | u16::from(byte & 0x3f);
        }
        units.push(unit);
    }
    JavaString::from_owned_units(units).map_err(StringFault::from)
}
