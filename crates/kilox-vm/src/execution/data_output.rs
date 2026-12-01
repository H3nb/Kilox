// SPDX-License-Identifier: GPL-3.0-only
//! CLDC data output. Guest frames preserve the next write across suspension.

use super::*;

const STREAM: ClassId = ClassId::DataOutputStream;
const INTERFACE: ClassId = ClassId::DataOutput;
const OUTPUT: ClassId = ClassId::OutputStream;
pub(super) const STREAM_NAME: &[u8] = b"java/io/DataOutputStream";
const OUT_DESCRIPTOR: &[u8] = b"Ljava/io/OutputStream;";
const CONSTRUCTOR: &[u8] = b"(Ljava/io/OutputStream;)V";

const DATA_METHODS: &[(&[u8], &[u8])] = &[
    (b"writeBoolean", b"(Z)V"),
    (b"writeByte", b"(I)V"),
    (b"writeChar", b"(I)V"),
    (b"writeChars", b"(Ljava/lang/String;)V"),
    (b"writeDouble", b"(D)V"),
    (b"writeFloat", b"(F)V"),
    (b"writeInt", b"(I)V"),
    (b"writeLong", b"(J)V"),
    (b"writeShort", b"(I)V"),
    (b"writeUTF", b"(Ljava/lang/String;)V"),
];

pub(super) fn is_class(class: ClassId) -> bool {
    matches!(class, STREAM | INTERFACE)
}

pub(super) fn has_layout(environment: &ClassEnvironment) -> bool {
    environment
        .class(STREAM)
        .is_some_and(|class| class.instance_layout.len() == 1)
}

pub(super) fn register(environment: &mut ClassEnvironment) {
    for (id, name, parent) in [
        (INTERFACE, b"java/io/DataOutput".as_slice(), None),
        (STREAM, STREAM_NAME, Some(OUTPUT)),
    ] {
        let interface = id == INTERFACE;
        let mut methods = Vec::new();
        let mut add = |name: &[u8], descriptor: &[u8], access_flags| {
            methods.push(MethodDeclaration {
                name: name.to_vec(),
                descriptor: descriptor.to_vec(),
                access_flags,
                program_method: None,
            });
        };
        for &(name, descriptor) in DATA_METHODS {
            add(name, descriptor, if interface { 0x0401 } else { 0x0011 });
        }
        let regular = if interface { 0x0401 } else { 1 };
        add(b"write", b"(I)V", regular);
        add(b"write", b"([BII)V", regular);
        if interface {
            add(b"write", b"([B)V", regular);
        } else {
            add(b"<init>", CONSTRUCTOR, 1);
            add(b"flush", b"()V", 1);
            add(b"close", b"()V", 1);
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

pub(super) fn ensure_field(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
    pc: usize,
) -> Result<usize, PrepareError> {
    if let Some(&field) = environment.class(STREAM).unwrap().declared_fields.first() {
        return Ok(field);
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
        name: b"out".to_vec(),
        descriptor: OUT_DESCRIPTOR.to_vec(),
        value_type: ValueType::Reference(OUTPUT),
        constant_value: None,
        access_flags: 4,
        is_static: false,
        slot: 0,
    });
    let class = environment.class_mut(STREAM).unwrap();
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

fn build(
    declaration: &MethodDeclaration,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<MethodProgram, PrepareError> {
    let (name, descriptor) = (
        declaration.name.as_slice(),
        declaration.descriptor.as_slice(),
    );
    let (parameters, return_type) =
        parse_reference_descriptor_in(descriptor, queue.environment).unwrap();
    let mut locals = parameter_local_slots(&parameters, true);
    let field = ensure_field(queue.environment, queue.fields, pc)?;
    let load_out = [Op::LoadReference(0), Op::GetField(field, STREAM)];
    let mut ops = match (name, descriptor) {
        (b"<init>", _) => {
            let index = queue
                .environment
                .class(OUTPUT)
                .unwrap()
                .methods
                .iter()
                .position(|method| method.name == b"<init>" && method.descriptor == b"()V")
                .expect("OutputStream constructor");
            let parent = enqueue_bundle_method(OUTPUT, index, queue, pc)?;
            vec![
                Op::LoadReference(0),
                Op::Call(parent),
                Op::LoadReference(0),
                Op::LoadReference(1),
                Op::PutField(field, STREAM),
            ]
        }
        (b"flush", _) => {
            let flush = byte_io::virtual_site(queue, OUTPUT, b"flush", b"()V", pc)?;
            let mut ops = load_out.to_vec();
            ops.push(Op::CallInstance(flush));
            ops
        }
        (b"close", _) => {
            let flush = byte_io::virtual_site(queue, STREAM, b"flush", b"()V", pc)?;
            let close = byte_io::virtual_site(queue, OUTPUT, b"close", b"()V", pc)?;
            vec![
                Op::LoadReference(0),
                Op::CallInstance(flush),
                load_out[0],
                load_out[1],
                Op::CallInstance(close),
            ]
        }
        (b"write", _) => {
            let site = byte_io::virtual_site(queue, OUTPUT, name, descriptor, pc)?;
            let mut ops = load_out.to_vec();
            if descriptor == b"([BII)V" {
                ops.extend([Op::LoadReference(1), Op::LoadInt(2), Op::LoadInt(3)]);
            } else {
                ops.push(Op::LoadInt(1));
            }
            ops.push(Op::CallInstance(site));
            ops
        }
        (b"writeBoolean", _) => {
            let site = byte_io::virtual_site(queue, OUTPUT, b"write", b"(I)V", pc)?;
            vec![
                load_out[0],
                load_out[1],
                Op::LoadInt(1),
                Op::ZeroBranch(Comparison::Equal, 6),
                Op::Push(1),
                Op::Goto(7),
                Op::Push(0),
                Op::CallInstance(site),
            ]
        }
        (b"writeByte" | b"writeChar" | b"writeShort" | b"writeInt" | b"writeLong", _) => {
            let site = byte_io::virtual_site(queue, OUTPUT, b"write", b"(I)V", pc)?;
            let width = match name {
                b"writeByte" => 1,
                b"writeChar" | b"writeShort" => 2,
                b"writeInt" => 4,
                _ => 8,
            };
            write_big_endian(load_out, site, width)
        }
        (b"writeFloat" | b"writeDouble", _) => {
            let (load, encode, target, desc) = if name == b"writeFloat" {
                (
                    Op::LoadFloat(1),
                    Encode::FloatBits,
                    b"writeInt".as_slice(),
                    b"(I)V".as_slice(),
                )
            } else {
                (
                    Op::LoadDouble(1),
                    Encode::DoubleBits,
                    b"writeLong".as_slice(),
                    b"(J)V".as_slice(),
                )
            };
            let site = byte_io::virtual_site(queue, STREAM, target, desc, pc)?;
            vec![
                Op::LoadReference(0),
                load,
                Op::DataOutputEncode(encode),
                Op::CallInstance(site),
            ]
        }
        (b"writeChars", _) => {
            locals = 4;
            let site = byte_io::virtual_site(queue, STREAM, b"writeChar", b"(I)V", pc)?;
            write_chars(site)
        }
        (b"writeUTF", _) => {
            let site = byte_io::virtual_site(queue, OUTPUT, b"write", b"([B)V", pc)?;
            vec![
                load_out[0],
                load_out[1],
                Op::LoadReference(1),
                Op::DataOutputEncode(Encode::ModifiedUtf),
                Op::CallInstance(site),
            ]
        }
        _ => return Err(error(pc, PrepareErrorKind::UnresolvedMethod)),
    };
    ops.push(Op::ReturnVoid);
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
        is_static: false,
        constructor: name == b"<init>",
        name: name.to_vec(),
        descriptor: descriptor.to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    })
}

fn write_big_endian(load_out: [Op; 2], site: usize, width: usize) -> Vec<Op> {
    let wide = width == 8;
    let mut ops = Vec::new();
    for byte in (0..width).rev() {
        ops.extend(load_out);
        if wide {
            ops.extend([
                Op::LoadLong(1),
                Op::Push(byte as i32 * 8),
                Op::UnsignedShiftRightLong,
                Op::LongToInt,
            ]);
        } else {
            ops.extend([
                Op::LoadInt(1),
                Op::Push(byte as i32 * 8),
                Op::UnsignedShiftRight,
            ]);
        }
        ops.extend([Op::Push(0xff), Op::And, Op::CallInstance(site)]);
    }
    ops
}

fn write_chars(site: usize) -> Vec<Op> {
    const LOOP: usize = 5;
    const DONE: usize = 15;
    vec![
        Op::LoadReference(1),
        Op::StringCall(StringCall::Length),
        Op::StoreInt(2),
        Op::Push(0),
        Op::StoreInt(3),
        Op::LoadInt(3),
        Op::LoadInt(2),
        Op::CompareBranch(Comparison::Equal, DONE),
        Op::LoadReference(0),
        Op::LoadReference(1),
        Op::LoadInt(3),
        Op::StringCall(StringCall::CharAt),
        Op::CallInstance(site),
        Op::Increment(3, 1),
        Op::Goto(LOOP),
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Encode {
    FloatBits,
    DoubleBits,
    ModifiedUtf,
}

impl Encode {
    pub(super) fn types(self) -> (ValueType, ValueType) {
        match self {
            Self::FloatBits => (ValueType::Float, ValueType::Int),
            Self::DoubleBits => (ValueType::Double, ValueType::Long),
            Self::ModifiedUtf => (
                ValueType::Reference(ClassId::String),
                ValueType::Reference(ClassId::ByteArray),
            ),
        }
    }
}

fn utf_len(units: &[u16]) -> Option<u16> {
    let mut total = 0u16;
    for &unit in units {
        let width = match unit {
            1..=0x7f => 1,
            0..=0x7ff => 2,
            _ => 3,
        };
        total = total.checked_add(width)?;
    }
    Some(total)
}

pub(super) fn allocation_need(machine: &IntMachine, frame: &IntFrame) -> gc::AllocationNeed {
    frame
        .stack
        .last()
        .and_then(|value| machine.string_value(*value).ok())
        .and_then(|string| utf_len(string.as_units()))
        .map_or(gc::AllocationNeed::Object, |size| {
            gc::AllocationNeed::Array(usize::from(size) + 2)
        })
}

impl IntMachine {
    pub(super) fn encode_data_output(
        &mut self,
        kind: Encode,
        input: Value,
    ) -> Result<Value, StringFault> {
        match (kind, input) {
            (Encode::FloatBits, Value::Float(bits)) => {
                let canonical = if f32::from_bits(bits).is_nan() {
                    0x7fc0_0000
                } else {
                    bits
                };
                Ok(Value::Int(canonical as i32))
            }
            (Encode::DoubleBits, Value::Double(bits)) => {
                let canonical = if f64::from_bits(bits).is_nan() {
                    0x7ff8_0000_0000_0000
                } else {
                    bits
                };
                Ok(Value::Long(canonical as i64))
            }
            (Encode::ModifiedUtf, value) => {
                let units = self.string_value(value)?.as_units();
                let length =
                    utf_len(units).ok_or(StringFault::Guest(ClassId::UtfDataFormatException))?;
                let size = usize::from(length) + 2;
                self.array_allocation_budget(ArrayKind::Byte, size)
                    .map_err(StringFault::Host)?;
                let mut bytes = Vec::new();
                bytes
                    .try_reserve_exact(size)
                    .map_err(|_| StringFault::Host(ExecutionError::AllocationFailed))?;
                bytes.extend(length.to_be_bytes().map(|byte| byte as i8));
                for &unit in self.string_value(value)?.as_units() {
                    match unit {
                        1..=0x7f => bytes.push(unit as i8),
                        0..=0x7ff => {
                            bytes.extend([(0xc0 | unit >> 6) as i8, (0x80 | (unit & 0x3f)) as i8])
                        }
                        _ => bytes.extend([
                            (0xe0 | unit >> 12) as i8,
                            (0x80 | ((unit >> 6) & 0x3f)) as i8,
                            (0x80 | (unit & 0x3f)) as i8,
                        ]),
                    }
                }
                self.install_byte_array(bytes)
                    .map(Value::Object)
                    .map_err(StringFault::Host)
            }
            _ => Err(StringFault::Host(ExecutionError::InvalidHeapState)),
        }
    }
}
