// SPDX-License-Identifier: GPL-3.0-only
use crate::execution::vm::prepare_invariant;
use crate::execution::vm::{
    error, rebuild_instance_layouts, ClassEnvironment, ClassId, ClassInfo, FieldConstantValue,
    FieldProgram, MethodDeclaration, PrepareError, PrepareErrorKind, Value, ValueType,
};

use super::{
    MAX_PRIORITY, MIN_PRIORITY, NORM_PRIORITY, STATE_DESCRIPTOR, STATE_NAME, TARGET_DESCRIPTOR,
    TARGET_NAME, THREAD_NAME,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadCall {
    Start,
    CurrentThread,
    IsAlive,
    GetPriority,
    SetPriority,
    GetName,
    SetName,
    Yield,
    Sleep,
    Join,
    JoinTimeout,
    ActiveCount,
    Interrupt,
    ToString,
}

impl ThreadCall {
    pub fn resolve(name: &[u8], descriptor: &[u8]) -> Option<Self> {
        match (name, descriptor) {
            (b"start", b"()V") => Some(Self::Start),
            (b"currentThread", b"()Ljava/lang/Thread;") => Some(Self::CurrentThread),
            (b"isAlive", b"()Z") => Some(Self::IsAlive),
            (b"getPriority", b"()I") => Some(Self::GetPriority),
            (b"setPriority", b"(I)V") => Some(Self::SetPriority),
            (b"getName", b"()Ljava/lang/String;") => Some(Self::GetName),
            (b"setName", b"(Ljava/lang/String;)V") => Some(Self::SetName),
            (b"yield", b"()V") => Some(Self::Yield),
            (b"sleep", b"(J)V") => Some(Self::Sleep),
            (b"join", b"()V") => Some(Self::Join),
            (b"join", b"(J)V") => Some(Self::JoinTimeout),
            (b"activeCount", b"()I") => Some(Self::ActiveCount),
            (b"interrupt", b"()V") => Some(Self::Interrupt),
            (b"toString", b"()Ljava/lang/String;") => Some(Self::ToString),
            _ => None,
        }
    }

    pub fn signature(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::Start => (b"start", b"()V"),
            Self::CurrentThread => (b"currentThread", b"()Ljava/lang/Thread;"),
            Self::IsAlive => (b"isAlive", b"()Z"),
            Self::GetPriority => (b"getPriority", b"()I"),
            Self::SetPriority => (b"setPriority", b"(I)V"),
            Self::GetName => (b"getName", b"()Ljava/lang/String;"),
            Self::SetName => (b"setName", b"(Ljava/lang/String;)V"),
            Self::Yield => (b"yield", b"()V"),
            Self::Sleep => (b"sleep", b"(J)V"),
            Self::Join => (b"join", b"()V"),
            Self::JoinTimeout => (b"join", b"(J)V"),
            Self::ActiveCount => (b"activeCount", b"()I"),
            Self::Interrupt => (b"interrupt", b"()V"),
            Self::ToString => (b"toString", b"()Ljava/lang/String;"),
        }
    }

    pub fn parameters(self) -> &'static [ValueType] {
        match self {
            Self::Sleep | Self::JoinTimeout => &[ValueType::Long],
            Self::SetPriority => &[ValueType::Int],
            Self::SetName => &[ValueType::Reference(ClassId::String)],
            _ => &[],
        }
    }

    pub fn result(self) -> Option<ValueType> {
        match self {
            Self::CurrentThread => Some(ValueType::Reference(ClassId::Thread)),
            Self::GetName | Self::ToString => Some(ValueType::Reference(ClassId::String)),
            Self::IsAlive | Self::GetPriority | Self::ActiveCount => Some(ValueType::Int),
            _ => None,
        }
    }

    pub fn is_static(self) -> bool {
        matches!(
            self,
            Self::CurrentThread | Self::Yield | Self::Sleep | Self::ActiveCount
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadConstructor {
    Default,
    Runnable,
    Named,
    RunnableNamed,
}

impl ThreadConstructor {
    pub fn signature(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::Default => (b"<init>", b"()V"),
            Self::Runnable => (b"<init>", b"(Ljava/lang/Runnable;)V"),
            Self::Named => (b"<init>", b"(Ljava/lang/String;)V"),
            Self::RunnableNamed => (b"<init>", b"(Ljava/lang/Runnable;Ljava/lang/String;)V"),
        }
    }

    pub fn resolve(name: &[u8], descriptor: &[u8]) -> Option<Self> {
        match (name, descriptor) {
            (b"<init>", b"()V") => Some(Self::Default),
            (b"<init>", b"(Ljava/lang/Runnable;)V") => Some(Self::Runnable),
            (b"<init>", b"(Ljava/lang/String;)V") => Some(Self::Named),
            (b"<init>", b"(Ljava/lang/Runnable;Ljava/lang/String;)V") => Some(Self::RunnableNamed),
            _ => None,
        }
    }
}

pub fn register_classes(environment: &mut ClassEnvironment) {
    environment
        .by_name
        .insert(THREAD_NAME.to_vec(), ClassId::Thread);
    environment.bootstrap.push(ClassInfo {
        id: ClassId::Thread,
        name: THREAD_NAME.to_vec(),
        access_flags: 0x0001,
        superclass: Some(ClassId::Object),
        interfaces: vec![ClassId::Runnable],
        is_interface: false,
        is_abstract: false,
        profile_backed_fields: false,
        instance_field_count: 0,
        instance_layout: Vec::new(),
        ref_slots: Box::default(),
        declared_fields: Vec::new(),
        methods: [
            (b"<init>".as_slice(), b"()V".as_slice(), 0x0001),
            (b"<init>", b"(Ljava/lang/Runnable;)V", 0x0001),
            (b"<init>", b"(Ljava/lang/String;)V", 0x0001),
            (
                b"<init>",
                b"(Ljava/lang/Runnable;Ljava/lang/String;)V",
                0x0001,
            ),
            (b"run", b"()V", 0x0001),
            (b"start", b"()V", 0x0001),
            (b"currentThread", b"()Ljava/lang/Thread;", 0x0009),
            (b"isAlive", b"()Z", 0x0011),
            (b"getPriority", b"()I", 0x0011),
            (b"setPriority", b"(I)V", 0x0011),
            (b"getName", b"()Ljava/lang/String;", 0x0001),
            (b"setName", b"(Ljava/lang/String;)V", 0x0001),
            (b"yield", b"()V", 0x0009),
            (b"sleep", b"(J)V", 0x0009),
            (b"join", b"()V", 0x0011),
            (b"join", b"(J)V", 0x0011),
            (b"activeCount", b"()I", 0x0009),
            (b"interrupt", b"()V", 0x0001),
            (b"toString", b"()Ljava/lang/String;", 0x0001),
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

pub fn ensure_fields(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
    pc: usize,
) -> Result<(), PrepareError> {
    if environment
        .class(ClassId::Thread)
        .ok_or(prepare_invariant(0, "Thread bootstrap class"))?
        .instance_field_count
        != 0
    {
        return Ok(());
    }
    append_instance_fields(
        environment,
        fields,
        &[
            (
                TARGET_NAME,
                TARGET_DESCRIPTOR,
                ValueType::Reference(ClassId::Runnable),
            ),
            (STATE_NAME, STATE_DESCRIPTOR, ValueType::Int),
        ],
        pc,
    )
}

pub(super) fn append_instance_fields(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
    specifications: &[(&[u8], &[u8], ValueType)],
    pc: usize,
) -> Result<(), PrepareError> {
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
    let class = environment
        .class_mut(ClassId::Thread)
        .ok_or(prepare_invariant(0, "Thread bootstrap class"))?;
    for &(name, descriptor, value_type) in specifications {
        let id = fields.len();
        fields.push(FieldProgram {
            owner: ClassId::Thread,
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            value_type,
            constant_value: None,
            access_flags: 0x0002,
            is_static: false,
            slot: class.instance_field_count,
        });
        class.declared_fields.push(id);
        class.instance_layout.push(id);
        class.instance_field_count += 1;
    }
    rebuild_instance_layouts(environment, fields)
}

pub fn resolve_priority_constant(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
    owner: ClassId,
    name: &[u8],
    descriptor: &[u8],
    pc: usize,
) -> Result<Option<usize>, PrepareError> {
    if descriptor != b"I" || !environment.is_class_assignable(owner, ClassId::Thread) {
        return Ok(None);
    }
    let value = match name {
        b"MIN_PRIORITY" => MIN_PRIORITY,
        b"NORM_PRIORITY" => NORM_PRIORITY,
        b"MAX_PRIORITY" => MAX_PRIORITY,
        _ => return Ok(None),
    };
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
    let slot = fields.iter().filter(|field| field.is_static).count();
    environment
        .class_mut(ClassId::Thread)
        .ok_or(prepare_invariant(0, "Thread bootstrap class"))?
        .declared_fields
        .push(id);
    fields.push(FieldProgram {
        owner: ClassId::Thread,
        name: name.to_vec(),
        descriptor: b"I".to_vec(),
        value_type: ValueType::Int,
        constant_value: Some(FieldConstantValue::Primitive(Value::Int(value))),
        access_flags: 0x0019,
        is_static: true,
        slot,
    });
    Ok(Some(id))
}
