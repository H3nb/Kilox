// SPDX-License-Identifier: GPL-3.0-only
//! CLDC 1.1 java.lang.Long built on the ordinary VM object and field layout.

use super::*;
use crate::class_library::integral;

const NAME: &[u8] = b"java/lang/Long";
const CLASS: ClassId = ClassId::BoxedLong;
const CONSTRUCTOR: &[u8] = b"(J)V";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Call {
    LongValue,
    FloatValue,
    DoubleValue,
    Equals,
    HashCode,
    Text,
    Decimal,
    Radix,
    ParseDecimal,
    ParseRadix,
}

impl Call {
    pub(super) fn resolve(
        owner: &[u8],
        name: &[u8],
        descriptor: &[u8],
        is_static: bool,
    ) -> Option<Self> {
        if owner != NAME {
            return None;
        }
        Some(match (name, descriptor, is_static) {
            (b"longValue", b"()J", false) => Self::LongValue,
            (b"floatValue", b"()F", false) => Self::FloatValue,
            (b"doubleValue", b"()D", false) => Self::DoubleValue,
            (b"equals", b"(Ljava/lang/Object;)Z", false) => Self::Equals,
            (b"hashCode", b"()I", false) => Self::HashCode,
            (b"toString", b"()Ljava/lang/String;", false) => Self::Text,
            (b"toString", b"(J)Ljava/lang/String;", true) => Self::Decimal,
            (b"toString", b"(JI)Ljava/lang/String;", true) => Self::Radix,
            (b"parseLong", b"(Ljava/lang/String;)J", true) => Self::ParseDecimal,
            (b"parseLong", b"(Ljava/lang/String;I)J", true) => Self::ParseRadix,
            _ => return None,
        })
    }

    pub(super) fn arguments(self) -> &'static [ValueType] {
        use ValueType::{Int, Long, Reference};
        match self {
            Self::LongValue
            | Self::FloatValue
            | Self::DoubleValue
            | Self::HashCode
            | Self::Text => &[Reference(CLASS)],
            Self::Equals => &[Reference(CLASS), Reference(ClassId::Object)],
            Self::Decimal => &[Long],
            Self::Radix => &[Long, Int],
            Self::ParseDecimal => &[Reference(ClassId::String)],
            Self::ParseRadix => &[Reference(ClassId::String), Int],
        }
    }

    pub(super) fn result(self) -> ValueType {
        match self {
            Self::LongValue | Self::ParseDecimal | Self::ParseRadix => ValueType::Long,
            Self::FloatValue => ValueType::Float,
            Self::DoubleValue => ValueType::Double,
            Self::Equals | Self::HashCode => ValueType::Int,
            Self::Text | Self::Decimal | Self::Radix => ValueType::Reference(ClassId::String),
        }
    }

    pub(super) fn can_throw(self, class: ClassId) -> bool {
        match self {
            Self::ParseDecimal | Self::ParseRadix => class == ClassId::NumberFormatException,
            Self::Decimal | Self::Radix => false,
            _ => class == ClassId::NullPointerException,
        }
    }
}

pub(super) fn uses_parse(program: &IntProgram) -> bool {
    program
        .methods
        .iter()
        .flat_map(|method| &method.instructions)
        .any(|instruction| {
            matches!(
                instruction.op,
                Op::BoxedLong(Call::ParseDecimal | Call::ParseRadix)
            )
        })
}

pub(super) fn referenced(classes: &[ClassFile<'_>]) -> bool {
    const DESCRIPTOR: &[u8] = b"Ljava/lang/Long;";
    classes.iter().any(|class| {
        class.constant_pool.iter().any(|entry| {
            matches!(entry, Constant::Utf8(bytes)
                if *bytes == NAME || bytes.windows(DESCRIPTOR.len()).any(|part| part == DESCRIPTOR))
        })
    })
}

pub(super) fn register(environment: &mut ClassEnvironment) {
    environment.by_name.insert(NAME.to_vec(), CLASS);
    environment.bootstrap.push(ClassInfo {
        id: CLASS,
        name: NAME.to_vec(),
        access_flags: 0x0011,
        superclass: Some(ClassId::Object),
        interfaces: Vec::new(),
        is_interface: false,
        is_abstract: false,
        instance_field_count: 0,
        instance_layout: Vec::new(),
        declared_fields: Vec::new(),
        methods: vec![MethodDeclaration {
            name: b"<init>".to_vec(),
            descriptor: CONSTRUCTOR.to_vec(),
            access_flags: 0x0001,
            program_method: None,
        }],
    });
}

pub(super) fn install_fields(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
    static_slot: usize,
) -> Result<(), PrepareError> {
    if environment.class(CLASS).is_none() {
        return Ok(());
    }
    if environment
        .bundle_limits()
        .fields
        .saturating_sub(fields.len())
        < 3
    {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    fields
        .try_reserve(3)
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    let value = fields.len();
    fields.push(FieldProgram {
        owner: CLASS,
        name: b"value".to_vec(),
        descriptor: b"J".to_vec(),
        value_type: ValueType::Long,
        constant_value: None,
        access_flags: 0x0012,
        is_static: false,
        slot: 0,
    });
    let class = environment.class_mut(CLASS).expect("Long registered");
    class.instance_layout.push(value);
    class.instance_field_count = 1;
    for (offset, (name, constant)) in [(b"MIN_VALUE", i64::MIN), (b"MAX_VALUE", i64::MAX)]
        .into_iter()
        .enumerate()
    {
        class.declared_fields.push(fields.len());
        fields.push(FieldProgram {
            owner: CLASS,
            name: name.to_vec(),
            descriptor: b"J".to_vec(),
            value_type: ValueType::Long,
            constant_value: Some(Value::Long(constant)),
            access_flags: 0x0019,
            is_static: true,
            slot: static_slot + offset,
        });
    }
    Ok(())
}

pub(super) fn enqueue(
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    let class = queue.environment.class(CLASS).expect("Long registered");
    if let Some(id) = class.methods[0].program_method {
        return Ok(id);
    }
    let field = class.instance_layout[0];
    let object_ctor = queue
        .environment
        .declared_method(ClassId::Object, b"<init>", b"()V")
        .and_then(|method| method.program_method)
        .expect("Object constructor registered");
    let mut method = bootstrap_super_constructor(CLASS, object_ctor);
    method.instructions.pop();
    method.instructions.extend([
        Instruction {
            pc: 4,
            op: Op::LoadReference(0),
        },
        Instruction {
            pc: 5,
            op: Op::LoadLong(1),
        },
        Instruction {
            pc: 6,
            op: Op::PutField(field, CLASS),
        },
        Instruction {
            pc: 9,
            op: Op::ReturnVoid,
        },
    ]);
    method.code_len = 10;
    method.max_locals = 3;
    method.max_stack = 3;
    method.parameters.push(ValueType::Long);
    method.descriptor = CONSTRUCTOR.to_vec();
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let id = queue.methods.len();
    queue.methods.push(Some(method));
    queue
        .environment
        .class_mut(CLASS)
        .expect("Long registered")
        .methods[0]
        .program_method = Some(id);
    Ok(id)
}

fn boxed_value(objects: &[ObjectRecord], value: Value) -> Option<i64> {
    let Value::Object(id) = value else {
        return None;
    };
    let object = heap_object(objects, id)?;
    if object.class != CLASS || !object.construction_complete {
        return None;
    }
    match object.instance_fields()? {
        [Value::Long(value)] => Some(*value),
        _ => None,
    }
}

impl IntMachine {
    pub(super) fn allocate_boxed_long(&mut self, value: i64) -> Result<ObjectId, ExecutionError> {
        let id = self.allocate_object(CLASS)?;
        let object = self.objects.last_mut().expect("new Long");
        let ObjectBody::Instance(fields) = &mut object.body else {
            unreachable!("Long instance");
        };
        fields[0] = Value::Long(value);
        object.construction_complete = true;
        Ok(id)
    }

    pub(super) fn call_boxed_long(
        &mut self,
        call: Call,
        args: &[Value],
    ) -> Result<Value, StringFault> {
        let radix = match args.get(1) {
            Some(Value::Int(radix)) => *radix,
            _ => 10,
        };
        match call {
            Call::ParseDecimal | Call::ParseRadix => {
                let fault = StringFault::Guest(ClassId::NumberFormatException);
                if args[0] == Value::Null {
                    return Err(fault);
                }
                let source = self.string_value(args[0])?;
                integral::parse_long(source.as_units(), radix)
                    .map(Value::Long)
                    .ok_or(fault)
            }
            Call::Decimal | Call::Radix => {
                let Value::Long(value) = args[0] else {
                    unreachable!("verified primitive long argument");
                };
                self.format_boxed_long(value, radix)
            }
            _ => {
                if args[0] == Value::Null {
                    return Err(StringFault::Guest(ClassId::NullPointerException));
                }
                let value =
                    boxed_value(&self.objects, args[0]).ok_or(ExecutionError::InvalidHeapState)?;
                Ok(match call {
                    Call::LongValue => Value::Long(value),
                    Call::FloatValue => Value::Float((value as f32).to_bits()),
                    Call::DoubleValue => Value::Double((value as f64).to_bits()),
                    Call::Equals => Value::Int(i32::from(
                        boxed_value(&self.objects, args[1]) == Some(value),
                    )),
                    Call::HashCode => Value::Int((value ^ ((value as u64 >> 32) as i64)) as i32),
                    Call::Text => return self.format_boxed_long(value, 10),
                    _ => unreachable!("instance Long call"),
                })
            }
        }
    }

    fn format_boxed_long(&mut self, value: i64, radix: i32) -> Result<Value, StringFault> {
        let text = integral::long_to_string(value, radix)?;
        self.allocate_string(text, false).map(Value::Object)
    }
}
