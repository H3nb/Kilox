// SPDX-License-Identifier: GPL-3.0-only
//! CLDC 1.1 `java.lang.Thread` metadata and typed guest bindings.

use super::*;

pub(super) const NEW: i32 = 0;
pub(super) const ALIVE: i32 = 1;
pub(super) const TERMINATED: i32 = 2;

const THREAD_NAME: &[u8] = b"java/lang/Thread";
const TARGET_NAME: &[u8] = b"target";
const TARGET_DESCRIPTOR: &[u8] = b"Ljava/lang/Runnable;";
const STATE_NAME: &[u8] = b"state";
const STATE_DESCRIPTOR: &[u8] = b"I";
const PRIORITY_NAME: &[u8] = b"priority";
const NAME_NAME: &[u8] = b"name";
const NAME_DESCRIPTOR: &[u8] = b"Ljava/lang/String;";
const MIN_PRIORITY: i32 = 1;
pub(super) const NORM_PRIORITY: i32 = 5;
pub(super) const MAX_PRIORITY: i32 = 10;
pub(super) const METHOD_ALLOWANCE: usize = 18;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ThreadCall {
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
}

impl ThreadCall {
    pub(super) fn resolve(name: &[u8], descriptor: &[u8]) -> Option<Self> {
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
            _ => None,
        }
    }

    pub(super) fn signature(self) -> (&'static [u8], &'static [u8]) {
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
        }
    }

    pub(super) fn parameters(self) -> &'static [ValueType] {
        match self {
            Self::Sleep | Self::JoinTimeout => &[ValueType::Long],
            Self::SetPriority => &[ValueType::Int],
            Self::SetName => &[ValueType::Reference(ClassId::String)],
            _ => &[],
        }
    }

    pub(super) fn result(self) -> Option<ValueType> {
        match self {
            Self::CurrentThread => Some(ValueType::Reference(ClassId::Thread)),
            Self::GetName => Some(ValueType::Reference(ClassId::String)),
            Self::IsAlive | Self::GetPriority | Self::ActiveCount => Some(ValueType::Int),
            _ => None,
        }
    }

    pub(super) fn is_static(self) -> bool {
        matches!(
            self,
            Self::CurrentThread | Self::Yield | Self::Sleep | Self::ActiveCount
        )
    }

    pub(super) fn can_throw(self, class: ClassId) -> bool {
        match self {
            Self::Start => class == ClassId::IllegalThreadStateException,
            Self::Sleep | Self::SetPriority => class == ClassId::IllegalArgumentException,
            Self::Join => class == ClassId::InterruptedException,
            Self::JoinTimeout => {
                matches!(
                    class,
                    ClassId::IllegalArgumentException | ClassId::InterruptedException
                )
            }
            Self::SetName => class == ClassId::NullPointerException,
            Self::CurrentThread
            | Self::IsAlive
            | Self::GetPriority
            | Self::GetName
            | Self::Yield
            | Self::ActiveCount
            | Self::Interrupt => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ThreadConstructor {
    Default,
    Runnable,
    Named,
    RunnableNamed,
}

impl ThreadConstructor {
    pub(super) fn signature(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::Default => (b"<init>", b"()V"),
            Self::Runnable => (b"<init>", b"(Ljava/lang/Runnable;)V"),
            Self::Named => (b"<init>", b"(Ljava/lang/String;)V"),
            Self::RunnableNamed => (b"<init>", b"(Ljava/lang/Runnable;Ljava/lang/String;)V"),
        }
    }

    pub(super) fn resolve(name: &[u8], descriptor: &[u8]) -> Option<Self> {
        match (name, descriptor) {
            (b"<init>", b"()V") => Some(Self::Default),
            (b"<init>", b"(Ljava/lang/Runnable;)V") => Some(Self::Runnable),
            (b"<init>", b"(Ljava/lang/String;)V") => Some(Self::Named),
            (b"<init>", b"(Ljava/lang/Runnable;Ljava/lang/String;)V") => Some(Self::RunnableNamed),
            _ => None,
        }
    }
}

pub(super) fn register_classes(environment: &mut ClassEnvironment) {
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
        instance_field_count: 0,
        instance_layout: Vec::new(),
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

pub(super) fn ensure_fields(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
    pc: usize,
) -> Result<(), PrepareError> {
    if environment
        .class(ClassId::Thread)
        .expect("Thread bootstrap class")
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

fn append_instance_fields(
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
        .expect("Thread bootstrap class");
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

pub(super) fn resolve_priority_constant(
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
        .expect("Thread bootstrap class")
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

fn named_field_slot(
    environment: &ClassEnvironment,
    fields: &[FieldProgram],
    field_name: &[u8],
) -> Option<usize> {
    environment
        .class(ClassId::Thread)?
        .declared_fields
        .iter()
        .find_map(|&id| {
            let field = &fields[id];
            (field.name == field_name).then_some(field.slot)
        })
}

fn priority_slot(environment: &ClassEnvironment, fields: &[FieldProgram]) -> Option<usize> {
    named_field_slot(environment, fields, PRIORITY_NAME)
}

fn name_slot(environment: &ClassEnvironment, fields: &[FieldProgram]) -> Option<usize> {
    named_field_slot(environment, fields, NAME_NAME)
}

pub(super) fn thread_name(
    program: &IntProgram,
    objects: &[ObjectRecord],
    id: ObjectId,
) -> Result<Option<ObjectId>, ExecutionError> {
    let slot = name_slot(&program.class_environment, &program.fields)
        .ok_or(ExecutionError::InvalidHeapState)?;
    let value = *heap_object(objects, id)
        .and_then(ObjectRecord::instance_fields)
        .and_then(|fields| fields.get(slot))
        .ok_or(ExecutionError::InvalidHeapState)?;
    match value {
        Value::Null => Ok(None),
        Value::Object(string_id) => Ok(Some(string_id)),
        _ => Err(ExecutionError::InvalidHeapState),
    }
}

pub(super) fn set_thread_name(
    program: &IntProgram,
    objects: &mut [ObjectRecord],
    id: ObjectId,
    name_id: ObjectId,
) -> Result<(), ExecutionError> {
    let slot = name_slot(&program.class_environment, &program.fields)
        .ok_or(ExecutionError::InvalidHeapState)?;
    let current = heap_object_mut(objects, id)
        .and_then(ObjectRecord::instance_fields_mut)
        .and_then(|fields| fields.get_mut(slot))
        .ok_or(ExecutionError::InvalidHeapState)?;
    *current = Value::Object(name_id);
    Ok(())
}

pub(super) fn has_priorities(program: &IntProgram) -> bool {
    priority_slot(&program.class_environment, &program.fields).is_some()
}

pub(super) fn valid_priority(value: i32) -> bool {
    (MIN_PRIORITY..=MAX_PRIORITY).contains(&value)
}

pub(super) fn priority(
    program: &IntProgram,
    objects: &[ObjectRecord],
    id: ObjectId,
) -> Option<i32> {
    let object = heap_object(objects, id)?;
    let slot = priority_slot(&program.class_environment, &program.fields)?;
    let Value::Int(value) = *object.instance_fields()?.get(slot)? else {
        return None;
    };
    valid_priority(value).then_some(value)
}

pub(super) fn set_priority(
    program: &IntProgram,
    objects: &mut [ObjectRecord],
    id: ObjectId,
    value: i32,
) -> Result<(), ExecutionError> {
    let slot = priority_slot(&program.class_environment, &program.fields)
        .ok_or(ExecutionError::InvalidHeapState)?;
    let current = heap_object_mut(objects, id)
        .and_then(ObjectRecord::instance_fields_mut)
        .and_then(|fields| fields.get_mut(slot))
        .ok_or(ExecutionError::InvalidHeapState)?;
    *current = Value::Int(value);
    Ok(())
}

pub(super) fn thread_class_referenced_in_bundle(class_files: &[ClassFile<'_>]) -> bool {
    class_files.iter().any(|class| {
        class.constant_pool.iter().any(|constant| match constant {
            Constant::Class { name_index } => class.utf8_bytes(*name_index) == Some(THREAD_NAME),
            Constant::NameAndType {
                descriptor_index, ..
            } => class
                .utf8_bytes(*descriptor_index)
                .is_some_and(|descriptor| descriptor_references_name(descriptor, THREAD_NAME)),
            _ => false,
        }) || class.fields.iter().any(|member| {
            class
                .utf8_bytes(member.descriptor_index)
                .is_some_and(|descriptor| descriptor_references_name(descriptor, THREAD_NAME))
        }) || class.methods.iter().any(|member| {
            class
                .utf8_bytes(member.descriptor_index)
                .is_some_and(|descriptor| descriptor_references_name(descriptor, THREAD_NAME))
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

pub(super) fn uses(program: &IntProgram) -> bool {
    program_references_class(program, |class| {
        matches!(
            class,
            ClassId::Thread | ClassId::IllegalThreadStateException | ClassId::InterruptedException
        )
    }) || program.class_environment.users.iter().any(|class| {
        program
            .class_environment
            .is_class_assignable(class.id, ClassId::Thread)
    }) || program.methods.iter().any(|method| {
        method
            .instructions
            .iter()
            .any(|instruction| matches!(instruction.op, Op::JavaThread(_) | Op::ThreadInit(_)))
    })
}

pub(super) fn uses_current_thread(program: &IntProgram) -> bool {
    program
        .methods
        .iter()
        .flat_map(|method| &method.instructions)
        .any(|instruction| instruction.op == Op::JavaThread(ThreadCall::CurrentThread))
}

pub(super) fn run_method(program: &IntProgram, actual_class: ClassId) -> Option<usize> {
    if !program
        .class_environment
        .is_class_assignable(actual_class, ClassId::Thread)
    {
        return None;
    }
    let (owner, index) =
        select_class_implementation(&program.class_environment, actual_class, b"run", b"()V")?;
    program
        .class_environment
        .class(owner)?
        .methods
        .get(index)?
        .program_method
}

pub(super) fn is_thread_execution_root(program: &IntProgram, method_id: usize) -> bool {
    if run_method(program, ClassId::Thread) == Some(method_id) {
        return true;
    }
    program.class_environment.users.iter().any(|class| {
        !class.is_abstract
            && !class.is_interface
            && run_method(program, class.id) == Some(method_id)
    })
}

pub(super) fn state(program: &IntProgram, objects: &[ObjectRecord], id: ObjectId) -> Option<i32> {
    let object = heap_object(objects, id)?;
    if (!object.construction_complete && !matches!(object.class, ClassId::User(_)))
        || !program
            .class_environment
            .is_class_assignable(object.class, ClassId::Thread)
    {
        return None;
    }
    let field = thread_state_field(program)?;
    let Value::Int(state) = *object.instance_fields()?.get(field.slot)? else {
        return None;
    };
    matches!(state, NEW | ALIVE | TERMINATED).then_some(state)
}

pub(super) fn set_state(
    program: &IntProgram,
    objects: &mut [ObjectRecord],
    id: ObjectId,
    state: i32,
) -> Result<(), ExecutionError> {
    if !matches!(state, NEW | ALIVE | TERMINATED) {
        return Err(ExecutionError::InvalidHeapState);
    }
    let field = thread_state_field(program).ok_or(ExecutionError::InvalidHeapState)?;
    let object = heap_object_mut(objects, id).ok_or(ExecutionError::InvalidHeapState)?;
    if (!object.construction_complete && !matches!(object.class, ClassId::User(_)))
        || !program
            .class_environment
            .is_class_assignable(object.class, ClassId::Thread)
    {
        return Err(ExecutionError::InvalidHeapState);
    }
    let fields = object
        .instance_fields_mut()
        .ok_or(ExecutionError::InvalidHeapState)?;
    let value = fields
        .get_mut(field.slot)
        .ok_or(ExecutionError::InvalidHeapState)?;
    *value = Value::Int(state);
    Ok(())
}

pub(super) fn valid_object_state(program: &IntProgram, object: &ObjectRecord) -> bool {
    if !program
        .class_environment
        .is_class_assignable(object.class, ClassId::Thread)
    {
        return true;
    }
    thread_state_field(program)
        .and_then(|field| object.instance_fields()?.get(field.slot))
        .is_some_and(|value| matches!(value, Value::Int(NEW | ALIVE | TERMINATED)))
        && priority_slot(&program.class_environment, &program.fields).is_none_or(|slot| {
            matches!(
                object.instance_fields().and_then(|fields| fields.get(slot)),
                Some(Value::Int(value)) if valid_priority(*value)
            )
        })
        && name_slot(&program.class_environment, &program.fields).is_none_or(|slot| {
            matches!(
                object.instance_fields().and_then(|fields| fields.get(slot)),
                Some(Value::Null | Value::Object(_))
            )
        })
}

pub(super) fn is_alive(
    program: &IntProgram,
    objects: &[ObjectRecord],
    receiver: Value,
) -> Result<i32, ExecutionError> {
    let Value::Object(id) = receiver else {
        return Err(ExecutionError::InvalidHeapState);
    };
    state(program, objects, id)
        .map(|state| i32::from(state == ALIVE))
        .ok_or(ExecutionError::InvalidHeapState)
}

pub(super) fn initialize(
    program: &IntProgram,
    objects: &mut [ObjectRecord],
    receiver: ObjectId,
    constructor: ThreadConstructor,
    target: Value,
    name: Value,
    creator_priority: i32,
) -> Result<(), ExecutionError> {
    let target_field = thread_target_field(program).ok_or(ExecutionError::InvalidHeapState)?;
    let state_field = thread_state_field(program).ok_or(ExecutionError::InvalidHeapState)?;
    if !matches!(target, Value::Null)
        && !matches!(
            target,
            Value::Object(id)
                if heap_object(objects, id).is_some_and(|object| program
                    .class_environment
                    .is_assignable(object.class, ClassId::Runnable))
        )
    {
        return Err(ExecutionError::InvalidConstructorState);
    }
    let object = heap_object_mut(objects, receiver).ok_or(ExecutionError::InvalidHeapState)?;
    if object.construction_complete
        || !program
            .class_environment
            .is_class_assignable(object.class, ClassId::Thread)
    {
        return Err(ExecutionError::InvalidConstructorState);
    }
    let fields = object
        .instance_fields_mut()
        .ok_or(ExecutionError::InvalidHeapState)?;
    let target_value = fields
        .get_mut(target_field.slot)
        .ok_or(ExecutionError::InvalidHeapState)?;
    *target_value = if matches!(
        constructor,
        ThreadConstructor::Default | ThreadConstructor::Named
    ) {
        Value::Null
    } else {
        target
    };
    let state = fields
        .get_mut(state_field.slot)
        .ok_or(ExecutionError::InvalidHeapState)?;
    *state = Value::Int(NEW);
    if let Some(slot) = priority_slot(&program.class_environment, &program.fields) {
        fields[slot] = Value::Int(creator_priority);
    }
    if let Some(slot) = name_slot(&program.class_environment, &program.fields) {
        fields[slot] = if matches!(
            constructor,
            ThreadConstructor::Named | ThreadConstructor::RunnableNamed
        ) {
            name
        } else {
            Value::Null
        };
    }
    Ok(())
}

pub(super) fn resumable_frame(method: &MethodProgram) -> bool {
    method.owner == ClassId::Thread && !method.constructor && generated(method)
}

pub(super) fn generated(method: &MethodProgram) -> bool {
    method.owner == ClassId::Thread
        && (method.constructor
            || method.name == b"run"
            || method
                .instructions
                .iter()
                .any(|instruction| matches!(instruction.op, Op::JavaThread(_))))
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
    if owner != ClassId::Thread {
        return Err(error(pc, PrepareErrorKind::UnresolvedMethod));
    }
    ensure_fields(queue.environment, queue.fields, pc)?;
    let constructor = ThreadConstructor::resolve(&declaration.name, &declaration.descriptor);
    let call = ThreadCall::resolve(&declaration.name, &declaration.descriptor);
    if matches!(
        call,
        Some(ThreadCall::GetPriority | ThreadCall::SetPriority)
    ) && priority_slot(queue.environment, queue.fields).is_none()
    {
        append_instance_fields(
            queue.environment,
            queue.fields,
            &[(PRIORITY_NAME, b"I", ValueType::Int)],
            pc,
        )?;
    }
    if matches!(call, Some(ThreadCall::GetName | ThreadCall::SetName))
        && name_slot(queue.environment, queue.fields).is_none()
    {
        append_instance_fields(
            queue.environment,
            queue.fields,
            &[(
                NAME_NAME,
                NAME_DESCRIPTOR,
                ValueType::Reference(ClassId::String),
            )],
            pc,
        )?;
    }
    if constructor.is_none() && call.is_none() && declaration.name != b"run" {
        return Err(error(pc, PrepareErrorKind::UnresolvedMethod));
    }
    let id = queue.methods.len();
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    queue.methods.push(None);
    queue.environment.class_mut(owner).unwrap().methods[index].program_method = Some(id);
    let method = build_method(constructor, call, queue, pc)?;
    queue.methods[id] = Some(method);
    Ok(id)
}

fn build_method(
    constructor: Option<ThreadConstructor>,
    call: Option<ThreadCall>,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<MethodProgram, PrepareError> {
    if let Some(constructor) = constructor {
        let parent = queue
            .environment
            .class(ClassId::Object)
            .and_then(|class| {
                class
                    .methods
                    .iter()
                    .position(|method| method.name == b"<init>" && method.descriptor == b"()V")
            })
            .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
        let parent = queue
            .environment
            .class(ClassId::Object)
            .and_then(|class| class.methods.get(parent))
            .and_then(|method| method.program_method)
            .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
        let (name, descriptor) = constructor.signature();
        let instructions = vec![
            Instruction {
                pc: 0,
                op: Op::LoadReference(0),
            },
            Instruction {
                pc: 1,
                op: Op::Call(parent),
            },
            Instruction {
                pc: 4,
                op: Op::ThreadInit(constructor),
            },
            Instruction {
                pc: 5,
                op: Op::ReturnVoid,
            },
        ];
        Ok(MethodProgram {
            instructions,
            code_len: 6,
            max_stack: 2,
            max_locals: match constructor {
                ThreadConstructor::Default => 1,
                ThreadConstructor::Runnable | ThreadConstructor::Named => 2,
                ThreadConstructor::RunnableNamed => 3,
            },
            parameters: match constructor {
                ThreadConstructor::Default => Vec::new(),
                ThreadConstructor::Runnable => vec![ValueType::Reference(ClassId::Runnable)],
                ThreadConstructor::Named => vec![ValueType::Reference(ClassId::String)],
                ThreadConstructor::RunnableNamed => vec![
                    ValueType::Reference(ClassId::Runnable),
                    ValueType::Reference(ClassId::String),
                ],
            },
            return_type: ReturnType::Void,
            owner: ClassId::Thread,
            access_flags: 1,
            is_static: false,
            constructor: true,
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            exception_handlers: Vec::new(),
            native_hook: None,
            switches: Vec::new(),
        })
    } else if let Some(call) = call {
        let (name, descriptor) = call.signature();
        let mut operations = Vec::new();
        if !call.is_static() {
            operations.push(Op::LoadReference(0));
            if call == ThreadCall::SetPriority {
                operations.push(Op::LoadInt(1));
            } else if call == ThreadCall::SetName {
                operations.push(Op::LoadReference(1));
            } else if call == ThreadCall::JoinTimeout {
                operations.push(Op::LoadLong(1));
            }
        } else if call == ThreadCall::Sleep {
            operations.push(Op::LoadLong(0));
        }
        operations.push(Op::JavaThread(call));
        operations.push(match call.result() {
            Some(ValueType::Reference(_)) => Op::ReturnReference,
            Some(ValueType::Int) => Op::ReturnInt,
            Some(_) => return Err(error(pc, PrepareErrorKind::UnresolvedMethod)),
            None => Op::ReturnVoid,
        });
        Ok(MethodProgram {
            code_len: operations.len(),
            instructions: operations
                .into_iter()
                .enumerate()
                .map(|(pc, op)| Instruction { pc, op })
                .collect(),
            max_stack: match call {
                ThreadCall::JoinTimeout => 3,
                ThreadCall::Sleep | ThreadCall::SetPriority | ThreadCall::SetName => 2,
                _ => 1,
            },
            max_locals: call
                .parameters()
                .iter()
                .map(|parameter| parameter.local_slots())
                .sum::<usize>()
                + usize::from(!call.is_static()),
            parameters: call.parameters().to_vec(),
            return_type: call
                .result()
                .map_or(ReturnType::Void, |result| match result {
                    ValueType::Int => ReturnType::Int,
                    ValueType::Long => ReturnType::Long,
                    ValueType::Float => ReturnType::Float,
                    ValueType::Double => ReturnType::Double,
                    ValueType::Reference(class) => ReturnType::Reference(class),
                }),
            owner: ClassId::Thread,
            access_flags: match call {
                ThreadCall::IsAlive
                | ThreadCall::GetPriority
                | ThreadCall::SetPriority
                | ThreadCall::Join
                | ThreadCall::JoinTimeout => 0x0011,
                ThreadCall::CurrentThread
                | ThreadCall::Yield
                | ThreadCall::Sleep
                | ThreadCall::ActiveCount => 0x0009,
                ThreadCall::Start
                | ThreadCall::Interrupt
                | ThreadCall::GetName
                | ThreadCall::SetName => 0x0001,
            },
            is_static: call.is_static(),
            constructor: false,
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            exception_handlers: Vec::new(),
            native_hook: None,
            switches: Vec::new(),
        })
    } else {
        build_run_method(queue, pc)
    }
}

fn build_run_method(
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<MethodProgram, PrepareError> {
    let site = runnable_site(queue, pc)?;
    let target = queue
        .environment
        .class(ClassId::Thread)
        .expect("Thread bootstrap class")
        .declared_fields
        .iter()
        .find(|field_id| {
            let field = &queue.fields[**field_id];
            field.name == TARGET_NAME && field.descriptor == TARGET_DESCRIPTOR
        })
        .copied()
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedField))?;
    Ok(MethodProgram {
        instructions: vec![
            Instruction {
                pc: 0,
                op: Op::LoadReference(0),
            },
            Instruction {
                pc: 1,
                op: Op::GetField(target, ClassId::Thread),
            },
            Instruction {
                pc: 2,
                op: Op::Duplicate,
            },
            Instruction {
                pc: 3,
                op: Op::NullBranch(true, 6),
            },
            Instruction {
                pc: 4,
                op: Op::CallInstance(site),
            },
            Instruction {
                pc: 5,
                op: Op::ReturnVoid,
            },
            Instruction { pc: 6, op: Op::Pop },
            Instruction {
                pc: 7,
                op: Op::ReturnVoid,
            },
        ],
        code_len: 8,
        max_stack: 2,
        max_locals: 1,
        parameters: Vec::new(),
        return_type: ReturnType::Void,
        owner: ClassId::Thread,
        access_flags: 1,
        is_static: false,
        constructor: false,
        name: b"run".to_vec(),
        descriptor: b"()V".to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    })
}

fn runnable_site(queue: &mut BundleMethodQueue<'_, '_>, pc: usize) -> Result<usize, PrepareError> {
    let receivers = queue
        .environment
        .users
        .iter()
        .filter(|class| {
            !class.is_abstract
                && !class.is_interface
                && queue.environment.is_assignable(class.id, ClassId::Runnable)
        })
        .map(|class| class.id)
        .chain(std::iter::once(ClassId::Thread))
        .collect::<Vec<_>>();
    let mut targets = Vec::new();
    for receiver in receivers {
        let Some((owner, index)) =
            select_class_implementation(queue.environment, receiver, b"run", b"()V")
        else {
            continue;
        };
        let declaration = &queue.environment.class(owner).unwrap().methods[index];
        if declaration.access_flags & 0x0400 != 0 {
            continue;
        }
        if declaration.access_flags & 0x0001 == 0 {
            return Err(error(pc, PrepareErrorKind::InvalidMethodAccessFlags));
        }
        let target = enqueue_bundle_method(owner, index, queue, pc)?;
        targets.push((receiver, target));
    }
    if targets.is_empty() {
        return Err(error(pc, PrepareErrorKind::UnresolvedMethod));
    }
    let site_id = queue.call_sites.len();
    queue.call_sites.push(CallSiteProgram {
        owner: ClassId::Runnable,
        kind: CallKind::Interface,
        name: b"run".to_vec(),
        descriptor: b"()V".to_vec(),
        parameters: Vec::new(),
        return_type: ReturnType::Void,
        targets,
    });
    Ok(site_id)
}

pub(super) fn prepare_run_methods(
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<(), PrepareError> {
    let receivers = queue
        .environment
        .users
        .iter()
        .filter(|class| {
            !class.is_abstract
                && !class.is_interface
                && queue
                    .environment
                    .is_class_assignable(class.id, ClassId::Thread)
        })
        .map(|class| class.id)
        .chain(std::iter::once(ClassId::Thread))
        .collect::<Vec<_>>();
    for receiver in receivers {
        let (owner, index) =
            select_class_implementation(queue.environment, receiver, b"run", b"()V")
                .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
        enqueue_bundle_method(owner, index, queue, pc)?;
    }
    Ok(())
}

fn thread_state_field(program: &IntProgram) -> Option<&FieldProgram> {
    program.fields.iter().find(|field| {
        field.owner == ClassId::Thread
            && field.name == STATE_NAME
            && field.descriptor == STATE_DESCRIPTOR
            && !field.is_static
    })
}

fn thread_target_field(program: &IntProgram) -> Option<&FieldProgram> {
    program.fields.iter().find(|field| {
        field.owner == ClassId::Thread
            && field.name == TARGET_NAME
            && field.descriptor == TARGET_DESCRIPTOR
            && !field.is_static
    })
}
