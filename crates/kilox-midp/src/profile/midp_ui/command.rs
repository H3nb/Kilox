// SPDX-License-Identifier: GPL-3.0-only
//! MIDP command metadata and immutable guest bindings: the base API is 1.0;
//! long labels and `getLongLabel` are from MIDP 2.0.

use crate::classfile::{ClassFile, Constant};
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::MidpClass;
use crate::profile::vm::{
    bootstrap_super_constructor, error, heap_object, heap_object_mut, BundleMethodQueue,
    ClassEnvironment, ClassId, ClassInfo, ExecutionError, FieldProgram, Instruction, IntMachine,
    IntProgram, MethodDeclaration, MethodProgram, MidpCall, ObjectBody, ObjectId, ObjectRecord, Op,
    PrepareError, PrepareErrorKind, ReturnType, Value, ValueType,
};

const SHORT_LABEL_SLOT: usize = 0;
const LONG_LABEL_SLOT: usize = 1;
const COMMAND_TYPE_SLOT: usize = 2;
const PRIORITY_SLOT: usize = 3;

const COMMAND_NAME: &[u8] = b"javax/microedition/lcdui/Command";
const LISTENER_NAME: &[u8] = b"javax/microedition/lcdui/CommandListener";
pub(crate) const ACTION: (&[u8], &[u8]) = (
    b"commandAction",
    b"(Ljavax/microedition/lcdui/Command;Ljavax/microedition/lcdui/Displayable;)V",
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CommandCall {
    Type,
    Label,
    LongLabel,
    Priority,
}

impl CommandCall {
    pub(crate) fn resolve(owner: &[u8], name: &[u8], descriptor: &[u8]) -> Option<Self> {
        if owner != COMMAND_NAME {
            return None;
        }
        Some(match (name, descriptor) {
            (b"getCommandType", b"()I") => Self::Type,
            (b"getLabel", b"()Ljava/lang/String;") => Self::Label,
            (b"getLongLabel", b"()Ljava/lang/String;") => Self::LongLabel,
            (b"getPriority", b"()I") => Self::Priority,
            _ => return None,
        })
    }

    fn signature(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::Type => (b"getCommandType", b"()I"),
            Self::Label => (b"getLabel", b"()Ljava/lang/String;"),
            Self::LongLabel => (b"getLongLabel", b"()Ljava/lang/String;"),
            Self::Priority => (b"getPriority", b"()I"),
        }
    }

    pub(crate) fn result(self) -> ValueType {
        match self {
            Self::Type | Self::Priority => ValueType::Int,
            Self::Label | Self::LongLabel => ValueType::Reference(ClassId::String),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CommandConstructor {
    ShortLabel,
    LongLabel,
}

impl CommandConstructor {
    fn signature(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::ShortLabel => (b"<init>", b"(Ljava/lang/String;II)V"),
            Self::LongLabel => (b"<init>", b"(Ljava/lang/String;Ljava/lang/String;II)V"),
        }
    }

    fn parameters(self) -> Vec<ValueType> {
        match self {
            Self::ShortLabel => vec![
                ValueType::Reference(ClassId::String),
                ValueType::Int,
                ValueType::Int,
            ],
            Self::LongLabel => vec![
                ValueType::Reference(ClassId::String),
                ValueType::Reference(ClassId::String),
                ValueType::Int,
                ValueType::Int,
            ],
        }
    }

    fn resolve(descriptor: &[u8]) -> Option<Self> {
        match descriptor {
            b"(Ljava/lang/String;II)V" => Some(Self::ShortLabel),
            b"(Ljava/lang/String;Ljava/lang/String;II)V" => Some(Self::LongLabel),
            _ => None,
        }
    }
}

pub(crate) fn register_classes(environment: &mut ClassEnvironment) {
    let mut command = ClassInfo {
        id: ClassId::Object,
        name: COMMAND_NAME.to_vec(),
        access_flags: 0x0001,
        superclass: Some(ClassId::Object),
        interfaces: Vec::new(),
        is_interface: false,
        is_abstract: false,
        profile_backed_fields: false,
        instance_field_count: 0,
        instance_layout: Vec::new(),
        ref_slots: Box::default(),
        declared_fields: Vec::new(),
        methods: Vec::new(),
    };
    command.methods = [
        (b"<init>".as_slice(), b"(Ljava/lang/String;II)V".as_slice()),
        (b"<init>", b"(Ljava/lang/String;Ljava/lang/String;II)V"),
        (b"getCommandType", b"()I"),
        (b"getLabel", b"()Ljava/lang/String;"),
        (b"getLongLabel", b"()Ljava/lang/String;"),
        (b"getPriority", b"()I"),
    ]
    .into_iter()
    .map(|(name, descriptor)| MethodDeclaration {
        name: name.to_vec(),
        descriptor: descriptor.to_vec(),
        access_flags: 0x0001,
        program_method: None,
    })
    .collect();
    environment.register_midp_class(MidpClass::Command, command);

    environment.register_midp_class(
        MidpClass::CommandListener,
        ClassInfo {
            id: ClassId::Object,
            name: LISTENER_NAME.to_vec(),
            access_flags: 0x0601,
            superclass: Some(ClassId::Object),
            interfaces: Vec::new(),
            is_interface: true,
            is_abstract: true,
            profile_backed_fields: false,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            ref_slots: Box::default(),
            declared_fields: Vec::new(),
            methods: vec![MethodDeclaration {
                name: ACTION.0.to_vec(),
                descriptor: ACTION.1.to_vec(),
                access_flags: 0x0401,
                program_method: None,
            }],
        },
    );
}

pub(crate) fn referenced_in_bundle(class_files: &[ClassFile<'_>]) -> bool {
    command_object_referenced_in_bundle(class_files)
        || class_files.iter().any(|class| {
            class.constant_pool.iter().any(|constant| match constant {
                Constant::Class { name_index } => {
                    class.utf8_bytes(*name_index) == Some(LISTENER_NAME)
                }
                Constant::NameAndType {
                    descriptor_index, ..
                } => class
                    .utf8_bytes(*descriptor_index)
                    .is_some_and(|descriptor| {
                        descriptor_references_name(descriptor, LISTENER_NAME)
                    }),
                _ => false,
            }) || class.fields.iter().any(|member| {
                class
                    .utf8_bytes(member.descriptor_index)
                    .is_some_and(|descriptor| descriptor_references_name(descriptor, LISTENER_NAME))
            }) || class.methods.iter().any(|member| {
                class
                    .utf8_bytes(member.descriptor_index)
                    .is_some_and(|descriptor| descriptor_references_name(descriptor, LISTENER_NAME))
            })
        })
}

pub(crate) fn command_object_referenced_in_bundle(class_files: &[ClassFile<'_>]) -> bool {
    class_files.iter().any(|class| {
        class.constant_pool.iter().any(|constant| match constant {
            Constant::Class { name_index } => class.utf8_bytes(*name_index) == Some(COMMAND_NAME),
            Constant::NameAndType {
                descriptor_index, ..
            } => class
                .utf8_bytes(*descriptor_index)
                .is_some_and(|descriptor| descriptor_references_name(descriptor, COMMAND_NAME)),
            _ => false,
        }) || class.fields.iter().any(|member| {
            class
                .utf8_bytes(member.descriptor_index)
                .is_some_and(|descriptor| descriptor_references_name(descriptor, COMMAND_NAME))
        }) || class.methods.iter().any(|member| {
            class
                .utf8_bytes(member.descriptor_index)
                .is_some_and(|descriptor| descriptor_references_name(descriptor, COMMAND_NAME))
        })
    })
}

fn descriptor_references_name(descriptor: &[u8], name: &[u8]) -> bool {
    descriptor.windows(name.len() + 2).any(|part| {
        part.first() == Some(&b'L')
            && part.last() == Some(&b';')
            && &part[1..part.len() - 1] == name
    })
}

pub(crate) fn ensure_fields(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
    pc: usize,
) -> Result<(), PrepareError> {
    if !environment
        .class(environment.midp_id(MidpClass::Command))
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidClassReference))?
        .declared_fields
        .is_empty()
    {
        return Ok(());
    }
    let specifications: &[(&[u8], &[u8], ValueType)] = &[
        (
            b"shortLabel",
            b"Ljava/lang/String;",
            ValueType::Reference(ClassId::String),
        ),
        (
            b"longLabel",
            b"Ljava/lang/String;",
            ValueType::Reference(ClassId::String),
        ),
        (b"commandType", b"I", ValueType::Int),
        (b"priority", b"I", ValueType::Int),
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
    ids.try_reserve_exact(specifications.len())
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    for (slot, &(name, descriptor, value_type)) in specifications.iter().enumerate() {
        ids.push(fields.len());
        fields.push(FieldProgram {
            owner: environment.midp_id(MidpClass::Command),
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            value_type,
            constant_value: None,
            access_flags: 0x0012,
            is_static: false,
            slot,
        });
    }
    let class = environment
        .class_mut(environment.midp_id(MidpClass::Command))
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidClassReference))?;
    class.instance_field_count = specifications.len();
    class.instance_layout = ids.clone();
    class.ref_slots = Box::from([SHORT_LABEL_SLOT as u16, LONG_LABEL_SLOT as u16]);
    class.declared_fields = ids;
    Ok(())
}

pub(crate) fn enqueue_builtin(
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
    if declaration.access_flags & 0x0400 != 0 {
        return Err(error(pc, PrepareErrorKind::UnresolvedMethod));
    }
    let call = CommandCall::resolve(COMMAND_NAME, &declaration.name, &declaration.descriptor)
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    let method = native_method(
        call,
        declaration.access_flags,
        owner,
        MidpCall::CommandCall(call).op(queue.environment, pc)?,
    );
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let id = queue.methods.len();
    queue.methods.push(Some(method));
    queue
        .environment
        .class_mut(owner)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidClassReference))?
        .methods[index]
        .program_method = Some(id);
    Ok(id)
}

fn native_method(
    call: CommandCall,
    access_flags: u16,
    owner: ClassId,
    profile_op: Op,
) -> MethodProgram {
    let (name, descriptor) = call.signature();
    let result = call.result();
    let return_op = match result {
        ValueType::Int => Op::ReturnInt,
        ValueType::Reference(_) => Op::ReturnReference,
        ValueType::Long | ValueType::Float | ValueType::Double => {
            unreachable!("Command getter result")
        }
    };
    MethodProgram {
        instructions: vec![
            Instruction {
                pc: 0,
                op: Op::LoadReference(0),
            },
            Instruction {
                pc: 1,
                op: profile_op,
            },
            Instruction {
                pc: 2,
                op: return_op,
            },
        ],
        code_len: 3,
        max_stack: 1,
        max_locals: 1,
        parameters: Vec::new(),
        return_type: match result {
            ValueType::Int => ReturnType::Int,
            ValueType::Reference(class) => ReturnType::Reference(class),
            ValueType::Long | ValueType::Float | ValueType::Double => {
                unreachable!("Command getter result")
            }
        },
        owner,
        access_flags,
        is_static: false,
        constructor: false,
        name: name.to_vec(),
        descriptor: descriptor.to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    }
}

pub(crate) fn constructor_target(
    owner: ClassId,
    descriptor: &[u8],
    methods: &mut Vec<Option<MethodProgram>>,
    environment: &mut ClassEnvironment,
    pc: usize,
) -> Result<usize, PrepareError> {
    let constructor = CommandConstructor::resolve(descriptor)
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    if let Some(id) = methods.iter().position(|method| {
        method.as_ref().is_some_and(|method| {
            method.owner == owner && method.constructor && method.descriptor == descriptor
        })
    }) {
        return Ok(id);
    }
    methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let id = methods.len();
    methods.push(Some(constructor_method(
        constructor,
        owner,
        MidpCall::CommandInit(constructor).op(environment, pc)?,
    )));
    Ok(id)
}

fn constructor_method(
    constructor: CommandConstructor,
    owner: ClassId,
    profile_op: Op,
) -> MethodProgram {
    let (name, descriptor) = constructor.signature();
    let mut method = bootstrap_super_constructor(owner, 1);
    method.parameters = constructor.parameters();
    method.max_locals = 1 + method.parameters.len();
    method.descriptor = descriptor.to_vec();
    method.instructions.insert(
        2,
        Instruction {
            pc: 4,
            op: profile_op,
        },
    );
    method.instructions[3].pc = 5;
    method.code_len = 6;
    method.name = name.to_vec();
    method
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CommandData<'a> {
    pub short_label: &'a [u16],
    pub long_label: Option<&'a [u16]>,
    pub command_type: i32,
    pub priority: i32,
}

pub(crate) trait CommandDataExt {
    fn command_data(&self, id: ObjectId) -> Option<CommandData<'_>>;
}

impl CommandDataExt for IntMachine {
    fn command_data(&self, id: ObjectId) -> Option<CommandData<'_>> {
        command_data(&self.program, &self.objects, id)
    }
}

pub(super) fn command_data<'a>(
    program: &IntProgram,
    objects: &'a [ObjectRecord],
    id: ObjectId,
) -> Option<CommandData<'a>> {
    let object = heap_object(objects, id)?;
    if !object.construction_complete
        || !program.class_environment.is_assignable(
            object.class,
            program.class_environment.midp_id(MidpClass::Command),
        )
    {
        return None;
    }
    let fields = object.instance_fields()?;
    let short_id = crate::profile::vm::decode_ref_field(*fields.get(SHORT_LABEL_SLOT)?)?;
    let short_label = string_units(objects, short_id)?;
    let long_label = match crate::profile::vm::decode_ref_field(*fields.get(LONG_LABEL_SLOT)?) {
        None => None,
        Some(long_id) => Some(string_units(objects, long_id)?),
    };
    let command_type = crate::profile::vm::decode_int_field(*fields.get(COMMAND_TYPE_SLOT)?);
    let priority = crate::profile::vm::decode_int_field(*fields.get(PRIORITY_SLOT)?);
    (1..=8).contains(&command_type).then_some(CommandData {
        short_label,
        long_label,
        command_type,
        priority,
    })
}

fn string_units(objects: &[ObjectRecord], id: ObjectId) -> Option<&[u16]> {
    let object = heap_object(objects, id)?;
    if object.class != ClassId::String || !object.construction_complete {
        return None;
    }
    match &object.body {
        ObjectBody::String { value, .. } => Some(value.as_units()),
        _ => None,
    }
}

pub(crate) enum CommandFault {
    Guest(ClassId),
    Host(ExecutionError),
}

impl From<ExecutionError> for CommandFault {
    fn from(error: ExecutionError) -> Self {
        Self::Host(error)
    }
}

pub(crate) trait CommandDispatchExt {
    fn initialize_command(
        &mut self,
        current: usize,
        constructor: CommandConstructor,
    ) -> Result<(), CommandFault>;
    fn call_command(
        &self,
        call: CommandCall,
        arguments: &[Value],
    ) -> Result<Option<Value>, CommandFault>;
}

impl CommandDispatchExt for IntMachine {
    fn initialize_command(
        &mut self,
        current: usize,
        constructor: CommandConstructor,
    ) -> Result<(), CommandFault> {
        let receiver = self.frames[current]
            .invocation_receiver
            .ok_or(ExecutionError::InvalidConstructorState)?;
        let (short_label, long_label, command_type, priority) = match constructor {
            CommandConstructor::ShortLabel => match (
                self.frame_local(current, 1),
                self.frame_local(current, 2),
                self.frame_local(current, 3),
            ) {
                (Some(short), Some(Value::Int(kind)), Some(Value::Int(priority))) => {
                    (short, Value::Null, kind, priority)
                }
                _ => return Err(ExecutionError::InvalidConstructorState.into()),
            },
            CommandConstructor::LongLabel => match (
                self.frame_local(current, 1),
                self.frame_local(current, 2),
                self.frame_local(current, 3),
                self.frame_local(current, 4),
            ) {
                (Some(short), Some(long), Some(Value::Int(kind)), Some(Value::Int(priority))) => {
                    (short, long, kind, priority)
                }
                _ => return Err(ExecutionError::InvalidConstructorState.into()),
            },
        };
        if short_label == Value::Null {
            return Err(CommandFault::Guest(ClassId::NullPointerException));
        }
        if !(1..=8).contains(&command_type) {
            return Err(CommandFault::Guest(ClassId::IllegalArgumentException));
        }
        let command_class = self.midp_id(MidpClass::Command);
        let object =
            heap_object_mut(&mut self.objects, receiver).ok_or(ExecutionError::InvalidHeapState)?;
        if !self
            .program
            .class_environment
            .is_assignable(object.class, command_class)
            || object.construction_complete
        {
            return Err(ExecutionError::InvalidConstructorState.into());
        }
        let fields = object
            .instance_fields_mut()
            .ok_or(ExecutionError::InvalidHeapState)?;
        if fields.len() < 4 {
            return Err(ExecutionError::InvalidHeapState.into());
        }
        fields[SHORT_LABEL_SLOT] = crate::profile::vm::encode_ref_value(short_label)
            .ok_or(ExecutionError::InvalidConstructorState)?;
        fields[LONG_LABEL_SLOT] = crate::profile::vm::encode_ref_value(long_label)
            .ok_or(ExecutionError::InvalidConstructorState)?;
        fields[COMMAND_TYPE_SLOT] = crate::profile::vm::encode_int_field(command_type);
        fields[PRIORITY_SLOT] = crate::profile::vm::encode_int_field(priority);
        Ok(())
    }
    fn call_command(
        &self,
        call: CommandCall,
        arguments: &[Value],
    ) -> Result<Option<Value>, CommandFault> {
        let Some(Value::Object(receiver)) = arguments.first().copied() else {
            return Err(if arguments.first() == Some(&Value::Null) {
                CommandFault::Guest(ClassId::NullPointerException)
            } else {
                ExecutionError::InvalidHeapState.into()
            });
        };
        let object =
            heap_object(&self.objects, receiver).ok_or(ExecutionError::InvalidHeapState)?;
        if !self
            .program
            .class_environment
            .is_assignable(object.class, self.midp_id(MidpClass::Command))
        {
            return Err(ExecutionError::UnsupportedClassOperation.into());
        }
        let fields = object
            .instance_fields()
            .ok_or(ExecutionError::InvalidHeapState)?;
        // The subclass may call getters after super() but before returning
        // from its own constructor. Only initialize_command sets this final,
        // non-null base field, after validating all constructor arguments.
        if !object.construction_complete
            && !fields
                .get(SHORT_LABEL_SLOT)
                .copied()
                .is_some_and(|raw| raw != 0)
        {
            return Err(ExecutionError::UnsupportedClassOperation.into());
        }
        let value = match call {
            CommandCall::Type => Value::Int(crate::profile::vm::decode_int_field(
                *fields
                    .get(COMMAND_TYPE_SLOT)
                    .ok_or(ExecutionError::InvalidHeapState)?,
            )),
            CommandCall::Label => crate::profile::vm::decode_ref_value(
                *fields
                    .get(SHORT_LABEL_SLOT)
                    .ok_or(ExecutionError::InvalidHeapState)?,
            ),
            CommandCall::LongLabel => crate::profile::vm::decode_ref_value(
                *fields
                    .get(LONG_LABEL_SLOT)
                    .ok_or(ExecutionError::InvalidHeapState)?,
            ),
            CommandCall::Priority => Value::Int(crate::profile::vm::decode_int_field(
                *fields
                    .get(PRIORITY_SLOT)
                    .ok_or(ExecutionError::InvalidHeapState)?,
            )),
        };
        if !matches!(call.result(), ValueType::Int) && value != Value::Null {
            let Value::Object(id) = value else {
                return Err(ExecutionError::InvalidHeapState.into());
            };
            if string_units(&self.objects, id).is_none() {
                return Err(ExecutionError::InvalidHeapState.into());
            }
        }
        Ok(Some(value))
    }
}
