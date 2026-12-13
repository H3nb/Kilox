// SPDX-License-Identifier: GPL-3.0-only
//! CLDC 1.1 Byte, Integer and Long bindings backed by ordinary immutable instance fields.

use super::strings::StringFault;
use crate::class_library::integral;
use crate::classfile::{ClassFile, Constant};
use crate::execution::vm::prepare_invariant;
use crate::execution::vm::{
    bootstrap_super_constructor, decode_int_field, decode_long_field, encode_field_value, error,
    heap_object, BundleMethodQueue, ClassEnvironment, ClassId, ClassInfo, ExecutionError,
    FieldConstantValue, FieldProgram, Instruction, IntMachine, MethodDeclaration, ObjectBody,
    ObjectId, ObjectRecord, Op, PrepareError, PrepareErrorKind, Value, ValueType,
};

const ACC_PUBLIC: u16 = 0x0001;
const ACC_PRIVATE: u16 = 0x0002;
const ACC_STATIC: u16 = 0x0008;
const ACC_FINAL: u16 = 0x0010;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Byte,
    Int,
    Long,
}

impl Kind {
    fn name(self) -> &'static [u8] {
        match self {
            Self::Byte => b"java/lang/Byte",
            Self::Int => b"java/lang/Integer",
            Self::Long => b"java/lang/Long",
        }
    }

    pub(super) fn class(self) -> ClassId {
        match self {
            Self::Byte => ClassId::BoxedByte,
            Self::Int => ClassId::BoxedInteger,
            Self::Long => ClassId::BoxedLong,
        }
    }

    fn value_type(self) -> ValueType {
        match self {
            Self::Byte | Self::Int => ValueType::Int,
            Self::Long => ValueType::Long,
        }
    }

    fn constructor(self) -> &'static [u8] {
        match self {
            Self::Byte => b"(B)V",
            Self::Int => b"(I)V",
            Self::Long => b"(J)V",
        }
    }

    fn constants(self) -> [Value; 2] {
        match self {
            Self::Byte => [
                Value::Int(i32::from(i8::MIN)),
                Value::Int(i32::from(i8::MAX)),
            ],
            Self::Int => [Value::Int(i32::MIN), Value::Int(i32::MAX)],
            Self::Long => [Value::Long(i64::MIN), Value::Long(i64::MAX)],
        }
    }

    fn referenced(self, classes: &[ClassFile<'_>]) -> bool {
        let descriptor: &[u8] = match self {
            Self::Byte => b"Ljava/lang/Byte;",
            Self::Int => b"Ljava/lang/Integer;",
            Self::Long => b"Ljava/lang/Long;",
        };
        classes.iter().any(|class| {
            class.constant_pool.iter().any(|entry| {
                matches!(entry, Constant::Utf8(bytes)
                    if *bytes == self.name()
                        || bytes.windows(descriptor.len()).any(|part| part == descriptor))
            })
        })
    }

    pub fn of_class(class: ClassId) -> Option<Self> {
        match class {
            ClassId::BoxedByte => Some(Self::Byte),
            ClassId::BoxedInteger => Some(Self::Int),
            ClassId::BoxedLong => Some(Self::Long),
            _ => None,
        }
    }

    pub fn register_if_used(
        self,
        environment: &mut ClassEnvironment,
        classes: &[ClassFile<'_>],
        required: bool,
    ) {
        if !required && !self.referenced(classes) {
            return;
        }
        let class = self.class();
        environment.by_name.insert(self.name().to_vec(), class);
        environment.bootstrap.push(ClassInfo {
            id: class,
            name: self.name().to_vec(),
            access_flags: ACC_PUBLIC | ACC_FINAL,
            superclass: Some(ClassId::Object),
            interfaces: Vec::new(),
            is_interface: false,
            is_abstract: false,
            profile_backed_fields: false,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            ref_slots: Box::default(),
            declared_fields: Vec::new(),
            methods: vec![MethodDeclaration {
                name: b"<init>".to_vec(),
                descriptor: self.constructor().to_vec(),
                access_flags: ACC_PUBLIC,
                program_method: None,
            }],
        });
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    Instance(Kind, InstanceCall),
    SignedText(Kind, bool),
    Parse(Kind, bool),
    ValueOf(bool),
    UnsignedText(UnsignedRadix),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstanceCall {
    ByteValue,
    ShortValue,
    IntValue,
    LongValue,
    FloatValue,
    DoubleValue,
    Equals,
    HashCode,
    Text,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnsignedRadix {
    Binary,
    Octal,
    Hex,
}

impl Call {
    pub fn resolve(owner: &[u8], name: &[u8], descriptor: &[u8], is_static: bool) -> Option<Self> {
        let kind = match owner {
            b"java/lang/Byte" => Kind::Byte,
            b"java/lang/Integer" => Kind::Int,
            b"java/lang/Long" => Kind::Long,
            _ => return None,
        };
        if !is_static {
            use InstanceCall::*;
            let member = match (name, descriptor) {
                (b"byteValue", b"()B") if matches!(kind, Kind::Byte | Kind::Int) => ByteValue,
                (b"shortValue", b"()S") if kind == Kind::Int => ShortValue,
                (b"intValue", b"()I") if kind == Kind::Int => IntValue,
                (b"longValue", b"()J") if kind != Kind::Byte => LongValue,
                (b"floatValue", b"()F") if kind != Kind::Byte => FloatValue,
                (b"doubleValue", b"()D") if kind != Kind::Byte => DoubleValue,
                (b"equals", b"(Ljava/lang/Object;)Z") => Equals,
                (b"hashCode", b"()I") => HashCode,
                (b"toString", b"()Ljava/lang/String;") => Text,
                _ => return None,
            };
            return Some(Self::Instance(kind, member));
        }
        Some(match (kind, name, descriptor) {
            (Kind::Byte, b"parseByte", b"(Ljava/lang/String;)B") => Self::Parse(kind, false),
            (Kind::Byte, b"parseByte", b"(Ljava/lang/String;I)B") => Self::Parse(kind, true),
            (Kind::Int, b"toString", b"(I)Ljava/lang/String;")
            | (Kind::Long, b"toString", b"(J)Ljava/lang/String;") => Self::SignedText(kind, false),
            (Kind::Int, b"toString", b"(II)Ljava/lang/String;")
            | (Kind::Long, b"toString", b"(JI)Ljava/lang/String;") => Self::SignedText(kind, true),
            (Kind::Int, b"parseInt", b"(Ljava/lang/String;)I")
            | (Kind::Long, b"parseLong", b"(Ljava/lang/String;)J") => Self::Parse(kind, false),
            (Kind::Int, b"parseInt", b"(Ljava/lang/String;I)I")
            | (Kind::Long, b"parseLong", b"(Ljava/lang/String;I)J") => Self::Parse(kind, true),
            (Kind::Int, b"valueOf", b"(Ljava/lang/String;)Ljava/lang/Integer;") => {
                Self::ValueOf(false)
            }
            (Kind::Int, b"valueOf", b"(Ljava/lang/String;I)Ljava/lang/Integer;") => {
                Self::ValueOf(true)
            }
            (Kind::Int, b"toBinaryString", b"(I)Ljava/lang/String;") => {
                Self::UnsignedText(UnsignedRadix::Binary)
            }
            (Kind::Int, b"toOctalString", b"(I)Ljava/lang/String;") => {
                Self::UnsignedText(UnsignedRadix::Octal)
            }
            (Kind::Int, b"toHexString", b"(I)Ljava/lang/String;") => {
                Self::UnsignedText(UnsignedRadix::Hex)
            }
            _ => return None,
        })
    }

    pub fn arguments(self) -> &'static [ValueType] {
        use ValueType::{Int, Long, Reference};
        match self {
            Self::Instance(Kind::Byte, InstanceCall::Equals) => {
                &[Reference(ClassId::BoxedByte), Reference(ClassId::Object)]
            }
            Self::Instance(Kind::Int, InstanceCall::Equals) => {
                &[Reference(ClassId::BoxedInteger), Reference(ClassId::Object)]
            }
            Self::Instance(Kind::Long, InstanceCall::Equals) => {
                &[Reference(ClassId::BoxedLong), Reference(ClassId::Object)]
            }
            Self::Instance(Kind::Byte, _) => &[Reference(ClassId::BoxedByte)],
            Self::Instance(Kind::Int, _) => &[Reference(ClassId::BoxedInteger)],
            Self::Instance(Kind::Long, _) => &[Reference(ClassId::BoxedLong)],
            Self::SignedText(Kind::Byte | Kind::Int, false) | Self::UnsignedText(_) => &[Int],
            Self::SignedText(Kind::Byte | Kind::Int, true) => &[Int, Int],
            Self::SignedText(Kind::Long, false) => &[Long],
            Self::SignedText(Kind::Long, true) => &[Long, Int],
            Self::Parse(_, false) | Self::ValueOf(false) => &[Reference(ClassId::String)],
            Self::Parse(_, true) | Self::ValueOf(true) => &[Reference(ClassId::String), Int],
        }
    }

    pub fn result(self) -> ValueType {
        use InstanceCall::*;
        match self {
            Self::Instance(_, ByteValue | ShortValue | IntValue | Equals | HashCode) => {
                ValueType::Int
            }
            Self::Instance(_, LongValue) => ValueType::Long,
            Self::Instance(_, FloatValue) => ValueType::Float,
            Self::Instance(_, DoubleValue) => ValueType::Double,
            Self::Instance(_, Text) | Self::SignedText(..) | Self::UnsignedText(_) => {
                ValueType::Reference(ClassId::String)
            }
            Self::Parse(kind, _) => kind.value_type(),
            Self::ValueOf(_) => ValueType::Reference(ClassId::BoxedInteger),
        }
    }

    pub fn can_throw(self, class: ClassId) -> bool {
        match self {
            Self::Parse(..) | Self::ValueOf(_) => class == ClassId::NumberFormatException,
            Self::Instance(..) => class == ClassId::NullPointerException,
            Self::SignedText(..) | Self::UnsignedText(_) => false,
        }
    }
}

pub fn install_fields(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
    mut static_slot: usize,
) -> Result<(), PrepareError> {
    // Append Byte after the established Long and Integer field slots.
    for kind in [Kind::Long, Kind::Int, Kind::Byte] {
        let owner = kind.class();
        let limit = environment.bundle_limits().fields;
        let Some(class) = environment.class_mut(owner) else {
            continue;
        };
        if limit.saturating_sub(fields.len()) < 3 {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("field count limit"),
            ));
        }
        fields
            .try_reserve(3)
            .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
        let descriptor: &[u8] = match kind {
            Kind::Byte => b"B",
            Kind::Int => b"I",
            Kind::Long => b"J",
        };
        class.instance_layout.push(fields.len());
        class.instance_field_count = 1;
        fields.push(FieldProgram {
            owner,
            name: b"value".to_vec(),
            descriptor: descriptor.to_vec(),
            value_type: kind.value_type(),
            constant_value: None,
            access_flags: ACC_PRIVATE | ACC_FINAL,
            is_static: false,
            slot: 0,
        });
        for (name, constant) in [b"MIN_VALUE", b"MAX_VALUE"]
            .into_iter()
            .zip(kind.constants())
        {
            class.declared_fields.push(fields.len());
            fields.push(FieldProgram {
                owner,
                name: name.to_vec(),
                descriptor: descriptor.to_vec(),
                value_type: kind.value_type(),
                constant_value: Some(FieldConstantValue::Primitive(constant)),
                access_flags: ACC_PUBLIC | ACC_STATIC | ACC_FINAL,
                is_static: true,
                slot: static_slot,
            });
            static_slot += 1;
        }
    }
    Ok(())
}

pub fn enqueue(
    kind: Kind,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    let owner = kind.class();
    let class = queue
        .environment
        .class(owner)
        .ok_or(prepare_invariant(0, "wrapper registered"))?;
    if let Some(id) = class.methods[0].program_method {
        return Ok(id);
    }
    let field = class.instance_layout[0];
    let object_ctor = queue
        .environment
        .declared_method(ClassId::Object, b"<init>", b"()V")
        .and_then(|method| method.program_method)
        .ok_or(prepare_invariant(0, "Object constructor registered"))?;
    let mut method = bootstrap_super_constructor(owner, object_ctor);
    method.instructions.pop();
    method.instructions.extend([
        Instruction {
            pc: 4,
            op: Op::LoadReference(0),
        },
        Instruction {
            pc: 5,
            op: match kind {
                Kind::Byte => Op::LoadInt(1),
                Kind::Int => Op::LoadInt(1),
                Kind::Long => Op::LoadLong(1),
            },
        },
        Instruction {
            pc: 6,
            op: Op::PutField(field, owner),
        },
        Instruction {
            pc: 9,
            op: Op::ReturnVoid,
        },
    ]);
    method.code_len = 10;
    method.max_locals = 1 + kind.value_type().local_slots();
    method.max_stack = method.max_locals;
    method.parameters.push(kind.value_type());
    method.descriptor = kind.constructor().to_vec();
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let id = queue.methods.len();
    queue.methods.push(Some(method));
    queue
        .environment
        .class_mut(owner)
        .ok_or(prepare_invariant(0, "wrapper registered"))?
        .methods[0]
        .program_method = Some(id);
    Ok(id)
}

fn integral_value(value: Value) -> Option<i64> {
    match value {
        Value::Int(value) => Some(i64::from(value)),
        Value::Long(value) => Some(value),
        _ => None,
    }
}

fn boxed_value(objects: &[ObjectRecord], kind: Kind, value: Value) -> Option<i64> {
    let Value::Object(id) = value else {
        return None;
    };
    let object = heap_object(objects, id)?;
    if object.class != kind.class() || !object.construction_complete {
        return None;
    }
    match (kind, object.instance_fields()?) {
        (Kind::Byte, [raw]) => Some(i64::from(decode_int_field(*raw) as i8)),
        (Kind::Int, [raw]) => Some(i64::from(decode_int_field(*raw))),
        (Kind::Long, [raw]) => Some(decode_long_field(*raw)),
        _ => None,
    }
}

impl IntMachine {
    pub fn allocate_boxed_long(&mut self, value: i64) -> Result<ObjectId, ExecutionError> {
        self.allocate_integral_wrapper(Kind::Long, Value::Long(value))
    }

    fn allocate_integral_wrapper(
        &mut self,
        kind: Kind,
        value: Value,
    ) -> Result<ObjectId, ExecutionError> {
        let id = self.allocate_object(kind.class())?;
        let object = self
            .objects
            .last_mut()
            .ok_or(ExecutionError::InternalInvariant("new integral wrapper"))?;
        let encoded = encode_field_value(kind.value_type(), value)
            .ok_or(ExecutionError::InternalInvariant("integral wrapper value"))?;
        let ObjectBody::Instance(fields) = &mut object.body else {
            unreachable!("integral wrapper instance");
        };
        fields[0] = encoded;
        object.construction_complete = true;
        Ok(id)
    }

    pub fn call_boxed_integral(
        &mut self,
        call: Call,
        args: &[Value],
    ) -> Result<Value, StringFault> {
        let radix = match args.get(1) {
            Some(Value::Int(radix)) => *radix,
            _ => 10,
        };
        match call {
            Call::Parse(kind, _) => self.parse_integral(kind, args[0], radix),
            Call::ValueOf(_) => {
                let value = self.parse_integral(Kind::Int, args[0], radix)?;
                Ok(Value::Object(
                    self.allocate_integral_wrapper(Kind::Int, value)?,
                ))
            }
            Call::SignedText(..) => {
                let value = integral_value(args[0]).ok_or(ExecutionError::InternalInvariant(
                    "verified integral argument",
                ))?;
                self.format_integral(value, radix)
            }
            Call::UnsignedText(radix) => {
                let Value::Int(value) = args[0] else {
                    unreachable!("verified int argument");
                };
                let text = match radix {
                    UnsignedRadix::Binary => integral::integer_to_binary_string(value),
                    UnsignedRadix::Octal => integral::integer_to_octal_string(value),
                    UnsignedRadix::Hex => integral::integer_to_hex_string(value),
                }?;
                self.allocate_string(text, false).map(Value::Object)
            }
            Call::Instance(kind, member) => {
                use InstanceCall::*;
                if args[0] == Value::Null {
                    return Err(StringFault::Guest(ClassId::NullPointerException));
                }
                let value = boxed_value(&self.objects, kind, args[0])
                    .ok_or(ExecutionError::InvalidHeapState)?;
                Ok(match member {
                    ByteValue => Value::Int(i32::from(value as i8)),
                    ShortValue => Value::Int(i32::from(value as i16)),
                    IntValue => Value::Int(value as i32),
                    LongValue => Value::Long(value),
                    FloatValue => Value::Float((value as f32).to_bits()),
                    DoubleValue => Value::Double((value as f64).to_bits()),
                    Equals => Value::Int(i32::from(
                        boxed_value(&self.objects, kind, args[1]) == Some(value),
                    )),
                    HashCode => Value::Int(match kind {
                        Kind::Byte | Kind::Int => value as i32,
                        Kind::Long => (value ^ ((value as u64 >> 32) as i64)) as i32,
                    }),
                    Text => return self.format_integral(value, 10),
                })
            }
        }
    }

    fn parse_integral(&self, kind: Kind, value: Value, radix: i32) -> Result<Value, StringFault> {
        let result = if value == Value::Null {
            None
        } else {
            let source = self.string_value(value)?;
            integral::parse_long(source.as_units(), radix).and_then(|parsed| match kind {
                Kind::Byte => i8::try_from(parsed)
                    .ok()
                    .map(|value| Value::Int(i32::from(value))),
                Kind::Int => i32::try_from(parsed).ok().map(Value::Int),
                Kind::Long => Some(Value::Long(parsed)),
            })
        };
        result.ok_or(StringFault::Guest(ClassId::NumberFormatException))
    }

    pub(super) fn format_integral(&mut self, value: i64, radix: i32) -> Result<Value, StringFault> {
        let text = integral::long_to_string(value, radix)?;
        self.allocate_string(text, false).map(Value::Object)
    }
}
