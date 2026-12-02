// SPDX-License-Identifier: GPL-3.0-only
//! MIDP command metadata and immutable guest bindings: the base API is 1.0;
//! long labels and `getLongLabel` are from MIDP 2.0.

use super::*;

const SHORT_LABEL_SLOT: usize = 0;
const LONG_LABEL_SLOT: usize = 1;
const COMMAND_TYPE_SLOT: usize = 2;
const PRIORITY_SLOT: usize = 3;

pub(super) const METHOD_ALLOWANCE: usize = 6;
const COMMAND_NAME: &[u8] = b"javax/microedition/lcdui/Command";
const LISTENER_NAME: &[u8] = b"javax/microedition/lcdui/CommandListener";
pub(super) const ACTION: (&[u8], &[u8]) = (
    b"commandAction",
    b"(Ljavax/microedition/lcdui/Command;Ljavax/microedition/lcdui/Displayable;)V",
);

fn command_integer(value: Value) -> i32 {
    match value {
        Value::Int(value) => value,
        _ => unreachable!("verified Command integer parameter"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CommandCall {
    Type,
    Label,
    LongLabel,
    Priority,
}

impl CommandCall {
    pub(super) fn resolve(owner: &[u8], name: &[u8], descriptor: &[u8]) -> Option<Self> {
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

    pub(super) fn result(self) -> ValueType {
        match self {
            Self::Type | Self::Priority => ValueType::Int,
            Self::Label | Self::LongLabel => ValueType::Reference(ClassId::String),
        }
    }

    pub(super) fn can_throw(self, class: ClassId) -> bool {
        class == ClassId::NullPointerException
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CommandConstructor {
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

    pub(super) fn can_throw(self, class: ClassId) -> bool {
        matches!(
            class,
            ClassId::NullPointerException | ClassId::IllegalArgumentException
        )
    }
}

pub(super) fn register_classes(environment: &mut ClassEnvironment) {
    let mut command = ClassInfo {
        id: ClassId::Command,
        name: COMMAND_NAME.to_vec(),
        access_flags: 0x0001,
        superclass: Some(ClassId::Object),
        interfaces: Vec::new(),
        is_interface: false,
        is_abstract: false,
        instance_field_count: 0,
        instance_layout: Vec::new(),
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
    environment
        .by_name
        .insert(COMMAND_NAME.to_vec(), ClassId::Command);
    environment.bootstrap.push(command);

    environment
        .by_name
        .insert(LISTENER_NAME.to_vec(), ClassId::CommandListener);
    environment.bootstrap.push(ClassInfo {
        id: ClassId::CommandListener,
        name: LISTENER_NAME.to_vec(),
        access_flags: 0x0601,
        superclass: Some(ClassId::Object),
        interfaces: Vec::new(),
        is_interface: true,
        is_abstract: true,
        instance_field_count: 0,
        instance_layout: Vec::new(),
        declared_fields: Vec::new(),
        methods: vec![MethodDeclaration {
            name: ACTION.0.to_vec(),
            descriptor: ACTION.1.to_vec(),
            access_flags: 0x0401,
            program_method: None,
        }],
    });
}

pub(super) fn referenced_in_bundle(class_files: &[ClassFile<'_>]) -> bool {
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

pub(super) fn command_object_referenced_in_bundle(class_files: &[ClassFile<'_>]) -> bool {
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

pub(super) fn ensure_fields(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
    pc: usize,
) -> Result<(), PrepareError> {
    if !environment
        .class(ClassId::Command)
        .expect("Command bootstrap class")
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
            owner: ClassId::Command,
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
        .class_mut(ClassId::Command)
        .expect("Command bootstrap class");
    class.instance_field_count = specifications.len();
    class.instance_layout = ids.clone();
    class.declared_fields = ids;
    Ok(())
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
    if declaration.access_flags & 0x0400 != 0 {
        return Err(error(pc, PrepareErrorKind::UnresolvedMethod));
    }
    let call = CommandCall::resolve(COMMAND_NAME, &declaration.name, &declaration.descriptor)
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    let method = native_method(call, declaration.access_flags);
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let id = queue.methods.len();
    queue.methods.push(Some(method));
    queue
        .environment
        .class_mut(owner)
        .expect("Command owner")
        .methods[index]
        .program_method = Some(id);
    Ok(id)
}

pub(super) fn resumable_frame(method: &MethodProgram) -> bool {
    method.owner == ClassId::Command
        && method
            .instructions
            .iter()
            .any(|instruction| matches!(instruction.op, Op::CommandCall(_)))
}

fn native_method(call: CommandCall, access_flags: u16) -> MethodProgram {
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
                op: Op::CommandCall(call),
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
        owner: ClassId::Command,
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

pub(super) fn constructor_target(
    descriptor: &[u8],
    methods: &mut Vec<Option<MethodProgram>>,
    pc: usize,
) -> Result<usize, PrepareError> {
    let constructor = CommandConstructor::resolve(descriptor)
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    if let Some(id) = methods.iter().position(|method| {
        method.as_ref().is_some_and(|method| {
            method.owner == ClassId::Command
                && method.constructor
                && method.descriptor == descriptor
        })
    }) {
        return Ok(id);
    }
    methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let id = methods.len();
    methods.push(Some(constructor_method(constructor)));
    Ok(id)
}

fn constructor_method(constructor: CommandConstructor) -> MethodProgram {
    let (name, descriptor) = constructor.signature();
    let mut method = bootstrap_super_constructor(ClassId::Command, 1);
    method.parameters = constructor.parameters();
    method.max_locals = 1 + method.parameters.len();
    method.descriptor = descriptor.to_vec();
    method.instructions.insert(
        2,
        Instruction {
            pc: 4,
            op: Op::CommandInit(constructor),
        },
    );
    method.instructions[3].pc = 5;
    method.code_len = 6;
    method.name = name.to_vec();
    method
}

pub(super) fn uses(program: &IntProgram) -> bool {
    form::uses_alerts(program)
        || program_references_class(program, |class| {
            matches!(class, ClassId::Command | ClassId::CommandListener)
        })
        || program.class_environment.users.iter().any(|class| {
            program
                .class_environment
                .is_assignable(class.id, ClassId::Command)
                || program
                    .class_environment
                    .is_assignable(class.id, ClassId::CommandListener)
        })
        || program
            .methods
            .iter()
            .flat_map(|method| &method.instructions)
            .any(|instruction| matches!(instruction.op, Op::CommandCall(_) | Op::CommandInit(_)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CommandData<'a> {
    pub short_label: &'a [u16],
    pub long_label: Option<&'a [u16]>,
    pub command_type: i32,
    pub priority: i32,
}

impl IntMachine {
    pub(crate) fn command_data(&self, id: ObjectId) -> Option<CommandData<'_>> {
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
        || !program
            .class_environment
            .is_assignable(object.class, ClassId::Command)
    {
        return None;
    }
    let fields = object.instance_fields()?;
    let Value::Object(short_id) = *fields.get(SHORT_LABEL_SLOT)? else {
        return None;
    };
    let short_label = string_units(objects, short_id)?;
    let long_label = match *fields.get(LONG_LABEL_SLOT)? {
        Value::Null => None,
        Value::Object(long_id) => Some(string_units(objects, long_id)?),
        _ => return None,
    };
    let Value::Int(command_type) = *fields.get(COMMAND_TYPE_SLOT)? else {
        return None;
    };
    let Value::Int(priority) = *fields.get(PRIORITY_SLOT)? else {
        return None;
    };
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

pub(super) enum CommandFault {
    Guest(ClassId),
    Host(ExecutionError),
}

impl From<ExecutionError> for CommandFault {
    fn from(error: ExecutionError) -> Self {
        Self::Host(error)
    }
}

impl IntMachine {
    pub(super) fn initialize_command(
        &mut self,
        current: usize,
        constructor: CommandConstructor,
    ) -> Result<(), CommandFault> {
        let frame = &self.frames[current];
        let receiver = frame
            .invocation_receiver
            .ok_or(ExecutionError::InvalidConstructorState)?;
        let (short_label, long_label, command_type, priority) = match constructor {
            CommandConstructor::ShortLabel => (
                frame.locals[1].expect("short label"),
                Value::Null,
                command_integer(frame.locals[2].expect("command type")),
                command_integer(frame.locals[3].expect("priority")),
            ),
            CommandConstructor::LongLabel => (
                frame.locals[1].expect("short label"),
                frame.locals[2].expect("long label"),
                command_integer(frame.locals[3].expect("command type")),
                command_integer(frame.locals[4].expect("priority")),
            ),
        };
        if short_label == Value::Null {
            return Err(CommandFault::Guest(ClassId::NullPointerException));
        }
        if !(1..=8).contains(&command_type) {
            return Err(CommandFault::Guest(ClassId::IllegalArgumentException));
        }
        let object =
            heap_object_mut(&mut self.objects, receiver).ok_or(ExecutionError::InvalidHeapState)?;
        if !self
            .program
            .class_environment
            .is_assignable(object.class, ClassId::Command)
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
        fields[SHORT_LABEL_SLOT] = short_label;
        fields[LONG_LABEL_SLOT] = long_label;
        fields[COMMAND_TYPE_SLOT] = Value::Int(command_type);
        fields[PRIORITY_SLOT] = Value::Int(priority);
        Ok(())
    }

    pub(super) fn call_command(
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
        if !object.construction_complete
            || !self
                .program
                .class_environment
                .is_assignable(object.class, ClassId::Command)
        {
            return Err(ExecutionError::UnsupportedClassOperation.into());
        }
        let fields = object
            .instance_fields()
            .ok_or(ExecutionError::InvalidHeapState)?;
        let value = match call {
            CommandCall::Type => *fields
                .get(COMMAND_TYPE_SLOT)
                .ok_or(ExecutionError::InvalidHeapState)?,
            CommandCall::Label => *fields
                .get(SHORT_LABEL_SLOT)
                .ok_or(ExecutionError::InvalidHeapState)?,
            CommandCall::LongLabel => *fields
                .get(LONG_LABEL_SLOT)
                .ok_or(ExecutionError::InvalidHeapState)?,
            CommandCall::Priority => *fields
                .get(PRIORITY_SLOT)
                .ok_or(ExecutionError::InvalidHeapState)?,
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

pub(super) fn constant_record(id: ObjectId, label: ObjectId, command_type: i32) -> ObjectRecord {
    ObjectRecord {
        id,
        class: ClassId::Command,
        construction_complete: true,
        throwable_trace: None,
        body: ObjectBody::Instance(vec![
            Value::Object(label),
            Value::Null,
            Value::Int(command_type),
            Value::Int(0),
        ]),
    }
}

pub(super) fn valid_object(
    program: &IntProgram,
    object: &ObjectRecord,
    objects: &[ObjectRecord],
) -> bool {
    command_data(program, objects, object.id).is_some()
}
