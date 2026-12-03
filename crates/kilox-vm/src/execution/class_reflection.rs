// SPDX-License-Identifier: GPL-3.0-only
//! CLDC 1.1 Class and Object.getClass, with MIDP suite resource lookup.

use super::{gc::AllocationNeed, *};

const CLASS_NAME: &[u8] = b"java/lang/Class";
const FACTORY: &[u8] = b"<kilox-reflective-new>";
const EMPTY_CONSTRUCTOR: &[u8] = b"()V";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ClassCall {
    GetClass(ClassId),
    Literal(ClassId),
    ForName,
    GetName,
    IsArray,
    IsInterface,
    IsInstance,
    IsAssignableFrom,
    ToString,
    GetResourceAsStream,
    NewInstance,
}

impl ClassCall {
    const METHODS: [Self; 9] = [
        Self::ForName,
        Self::GetName,
        Self::IsArray,
        Self::IsInterface,
        Self::IsInstance,
        Self::IsAssignableFrom,
        Self::ToString,
        Self::GetResourceAsStream,
        Self::NewInstance,
    ];

    fn signature(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::GetClass(_) => (b"getClass", b"()Ljava/lang/Class;"),
            Self::Literal(_) => (b"<ldc>", b"()Ljava/lang/Class;"),
            Self::ForName => (b"forName", b"(Ljava/lang/String;)Ljava/lang/Class;"),
            Self::GetName => (b"getName", b"()Ljava/lang/String;"),
            Self::IsArray => (b"isArray", b"()Z"),
            Self::IsInterface => (b"isInterface", b"()Z"),
            Self::IsInstance => (b"isInstance", b"(Ljava/lang/Object;)Z"),
            Self::IsAssignableFrom => (b"isAssignableFrom", b"(Ljava/lang/Class;)Z"),
            Self::ToString => (b"toString", b"()Ljava/lang/String;"),
            Self::GetResourceAsStream => (
                b"getResourceAsStream",
                b"(Ljava/lang/String;)Ljava/io/InputStream;",
            ),
            Self::NewInstance => (b"newInstance", b"()Ljava/lang/Object;"),
        }
    }

    fn declaration(self) -> MethodDeclaration {
        let (name, descriptor) = self.signature();
        MethodDeclaration {
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            access_flags: match self {
                Self::GetClass(_) => 0x0011,
                Self::ForName => 0x0009,
                _ => 0x0001,
            },
            program_method: None,
        }
    }

    pub(super) fn resolve_static(owner: &[u8], name: &[u8], descriptor: &[u8]) -> Option<Self> {
        (owner == CLASS_NAME && Self::ForName.signature() == (name, descriptor))
            .then_some(Self::ForName)
    }

    pub(super) fn resolve_virtual(
        owner: ClassId,
        receiver: ClassId,
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<Self> {
        match owner {
            ClassId::Object
                if Self::GetClass(ClassId::Object).signature() == (name, descriptor) =>
            {
                Some(Self::GetClass(receiver))
            }
            ClassId::Class => Self::METHODS
                .into_iter()
                .find(|call| *call != Self::ForName && call.signature() == (name, descriptor)),
            _ => None,
        }
    }

    /// Stack operands in call order, including the receiver of instance calls.
    pub(super) fn parameters(self) -> &'static [ValueType] {
        use ClassId::{Class, Object, String};
        use ValueType::Reference;
        match self {
            Self::Literal(_) => &[],
            Self::GetClass(_) => &[Reference(Object)],
            Self::ForName => &[Reference(String)],
            Self::GetName
            | Self::IsArray
            | Self::IsInterface
            | Self::ToString
            | Self::NewInstance => &[Reference(Class)],
            Self::IsInstance => &[Reference(Class), Reference(Object)],
            Self::IsAssignableFrom => &[Reference(Class), Reference(Class)],
            Self::GetResourceAsStream => &[Reference(Class), Reference(String)],
        }
    }

    pub(super) fn result(self) -> ValueType {
        match self {
            Self::GetClass(_) | Self::Literal(_) | Self::ForName => {
                ValueType::Reference(ClassId::Class)
            }
            Self::GetName | Self::ToString => ValueType::Reference(ClassId::String),
            Self::GetResourceAsStream => ValueType::Reference(ClassId::InputStream),
            Self::NewInstance => ValueType::Reference(ClassId::Object),
            _ => ValueType::Int,
        }
    }

    pub(super) fn can_throw(self, class: ClassId) -> bool {
        if matches!(self, Self::Literal(_)) {
            return false;
        }
        class == ClassId::NullPointerException
            || (self == Self::ForName
                && matches!(
                    class,
                    ClassId::ClassNotFoundException | ClassId::NoClassDefFoundError
                ))
            || (self == Self::NewInstance
                && matches!(
                    class,
                    ClassId::InstantiationException | ClassId::IllegalAccessException
                ))
    }
}

fn empty_constructor(info: &ClassInfo) -> Option<(usize, &MethodDeclaration)> {
    info.methods
        .iter()
        .enumerate()
        .find(|(_, method)| method.name == b"<init>" && method.descriptor == EMPTY_CONSTRUCTOR)
}

fn check_factory_access(
    environment: &ClassEnvironment,
    class: ClassId,
    caller: ClassId,
) -> Result<(), StringFault> {
    let info = environment.class(class).expect("valid Class mirror");
    if info.is_abstract
        || info.is_interface
        || is_array_class(class)
        || matches!(class, ClassId::Class | ClassId::Math)
    {
        return Err(StringFault::Guest(ClassId::InstantiationException));
    }
    if !class_is_accessible_from(environment, class, caller) {
        return Err(StringFault::Guest(ClassId::IllegalAccessException));
    }
    let flags = match empty_constructor(info) {
        Some((_, declaration)) => declaration.access_flags,
        None if matches!(class, ClassId::String | ClassId::NumberFormatException) => 0x0001,
        None if matches!(class, ClassId::User(_)) => {
            return Err(StringFault::Guest(ClassId::InstantiationException));
        }
        None => return Err(ExecutionError::UnsupportedClassOperation.into()),
    };
    // A cross-package protected superclass constructor is accessible on the
    // subclass's own receiver, so it cannot construct the declaring class here.
    if !member_is_accessible_from(environment, class, flags, caller)
        || is_protected_method(flags) && !same_runtime_package(environment, class, caller)
    {
        return Err(StringFault::Guest(ClassId::IllegalAccessException));
    }
    Ok(())
}

pub(super) fn prepare_factories(
    queue: &mut BundleMethodQueue<'_, '_>,
    caller: ClassId,
    pc: usize,
) -> Result<(), PrepareError> {
    let environment = &*queue.environment;
    let candidates = environment
        .users
        .iter()
        .chain(&environment.bootstrap)
        .filter(|info| {
            let class = info.id;
            !environment.reflection_factories.contains_key(&class)
                && !environment.is_class_assignable(class, ClassId::Midlet)
                && (matches!(
                    class,
                    ClassId::User(_)
                        | ClassId::Object
                        | ClassId::Throwable
                        | ClassId::Exception
                        | ClassId::RuntimeException
                        | ClassId::NullPointerException
                        | ClassId::IllegalMonitorStateException
                        | ClassId::MidletStateChangeException
                        | ClassId::String
                        | ClassId::StringBuffer
                        | ClassId::NumberFormatException
                ) || checked_exception::is_class(class))
                && check_factory_access(environment, class, caller).is_ok()
        })
        .map(|info| info.id)
        .collect::<Vec<_>>();
    for class in candidates {
        let constructor = match class {
            ClassId::String => strings::constructor_target(EMPTY_CONSTRUCTOR, queue.methods, pc)?,
            ClassId::StringBuffer => {
                string_buffer::constructor_target(EMPTY_CONSTRUCTOR, queue.methods, pc)?
            }
            ClassId::NumberFormatException => {
                number_format_exception_constructor_target(queue.environment, queue.methods, pc)?
            }
            _ => {
                let info = queue.environment.class(class).expect("factory class");
                let (index, method) = empty_constructor(info).expect("factory constructor");
                match method.program_method {
                    Some(id) => id,
                    None => enqueue_bundle_method(class, index, queue, pc)?,
                }
            }
        };
        class_init::enqueue(class, queue)?;
        if queue.methods.len() >= u16::MAX as usize {
            return Err(error(
                pc,
                PrepareErrorKind::UnsupportedMethod("reflective method count limit"),
            ));
        }
        queue
            .methods
            .try_reserve(1)
            .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
        queue
            .environment
            .reflection_factories
            .insert(class, queue.methods.len());
        // Ordinary allocation and constructor instructions keep initialization,
        // collection, guest throws and the final reference on the VM stack.
        let ops = [
            Op::AllocateObject(class),
            Op::Duplicate,
            Op::Call(constructor),
            Op::ReturnReference,
        ];
        queue.methods.push(Some(MethodProgram {
            instructions: ops
                .into_iter()
                .enumerate()
                .map(|(pc, op)| Instruction { pc, op })
                .collect(),
            code_len: ops.len(),
            max_stack: 2,
            max_locals: 1,
            parameters: vec![ValueType::Reference(ClassId::Class)],
            return_type: ReturnType::Reference(ClassId::Object),
            owner: class,
            access_flags: 0x0008,
            is_static: true,
            constructor: false,
            name: FACTORY.to_vec(),
            descriptor: b"(Ljava/lang/Class;)Ljava/lang/Object;".to_vec(),
            exception_handlers: Vec::new(),
            native_hook: None,
            switches: Vec::new(),
        }));
    }
    Ok(())
}

pub(super) fn is_factory(method: &MethodProgram) -> bool {
    method.name == FACTORY
}

fn factory_target(
    environment: &ClassEnvironment,
    class: ClassId,
    caller: ClassId,
) -> Result<usize, StringFault> {
    check_factory_access(environment, class, caller)?;
    environment
        .reflection_factories
        .get(&class)
        .copied()
        .ok_or(ExecutionError::UnsupportedClassOperation.into())
}

pub(super) fn checkpoint_edge(
    program: &IntProgram,
    caller: ClassId,
    child: &IntFrame,
    objects: &[ObjectRecord],
) -> bool {
    let [Some(Value::Object(id))] = child.locals.as_slice() else {
        return false;
    };
    child.invocation_receiver.is_none()
        && heap_object(objects, *id)
            .and_then(|object| represented_class(&program.class_environment, object))
            .and_then(|class| factory_target(&program.class_environment, class, caller).ok())
            == Some(child.method)
}

pub(super) fn trace_edge(program: &IntProgram, caller: ClassId, callee: usize) -> bool {
    program.methods.get(callee).is_some_and(|method| {
        factory_target(&program.class_environment, method.owner, caller).ok() == Some(callee)
    })
}

pub(super) fn is_class(id: ClassId) -> bool {
    matches!(id, ClassId::Class | ClassId::ClassNotFoundException)
}

pub(super) fn register_classes(environment: &mut ClassEnvironment) {
    environment
        .class_mut(ClassId::Object)
        .expect("bootstrap Object")
        .methods
        .push(ClassCall::GetClass(ClassId::Object).declaration());
    for (id, name, parent, access_flags, methods) in [
        (
            ClassId::Class,
            CLASS_NAME,
            ClassId::Object,
            0x0011,
            ClassCall::METHODS
                .into_iter()
                .map(ClassCall::declaration)
                .collect(),
        ),
        (
            ClassId::ClassNotFoundException,
            b"java/lang/ClassNotFoundException".as_slice(),
            ClassId::Exception,
            0x0001,
            Vec::new(),
        ),
    ] {
        environment.by_name.insert(name.to_vec(), id);
        environment.bootstrap.push(ClassInfo {
            id,
            name: name.to_vec(),
            superclass: Some(parent),
            access_flags,
            interfaces: Vec::new(),
            is_interface: false,
            is_abstract: false,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods,
        });
    }
}

pub(super) fn resource_referenced(classes: &[ClassFile<'_>]) -> bool {
    let (name, descriptor) = ClassCall::GetResourceAsStream.signature();
    classes.iter().any(|class| {
        class
            .constant_pool
            .iter()
            .enumerate()
            .any(|(index, entry)| {
                matches!(entry, Constant::Methodref { .. })
                    && method_reference(class, index as u16, 0)
                        .is_ok_and(|reference| reference == (CLASS_NAME, name, descriptor))
            })
    })
}

pub(super) fn ensure_field(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
    pc: usize,
) -> Result<(), PrepareError> {
    let class = environment.class(ClassId::Class).expect("bootstrap Class");
    if class.instance_field_count != 0 {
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
        owner: ClassId::Class,
        name: b"type".to_vec(),
        descriptor: b"I".to_vec(),
        value_type: ValueType::Int,
        constant_value: None,
        access_flags: 0x0012,
        is_static: false,
        slot: 0,
    });
    let class = environment
        .class_mut(ClassId::Class)
        .expect("bootstrap Class");
    class.instance_field_count = 1;
    class.instance_layout.push(field);
    // Leave declared_fields empty. A guest Fieldref cannot reach this slot.
    Ok(())
}

pub(super) fn represented_class(
    environment: &ClassEnvironment,
    object: &ObjectRecord,
) -> Option<ClassId> {
    if object.class != ClassId::Class || !object.construction_complete {
        return None;
    }
    let [Value::Int(tag)] = object.instance_fields()? else {
        return None;
    };
    let id = class_from_tag(usize::try_from(*tag).ok()?, environment).ok()?;
    environment.class(id).map(|_| id)
}

pub(super) fn validate_mirrors(
    environment: &ClassEnvironment,
    objects: &[ObjectRecord],
) -> Result<(), CheckpointError> {
    let mut seen = Vec::new();
    for object in objects.iter().filter(|o| o.class == ClassId::Class) {
        let class =
            represented_class(environment, object).ok_or(CheckpointError::InvalidObjectGraph)?;
        seen.try_reserve(1)
            .map_err(|_| CheckpointError::AllocationFailed)?;
        seen.push(class);
    }
    seen.sort_unstable();
    if seen.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(CheckpointError::InvalidObjectGraph);
    }
    Ok(())
}

pub(super) fn find_class_mirror(
    environment: &ClassEnvironment,
    objects: &[ObjectRecord],
    class: ClassId,
) -> Option<ObjectId> {
    objects
        .iter()
        .find(|object| represented_class(environment, object) == Some(class))
        .map(|object| object.id)
}

fn binary_name_to_internal(units: &[u16]) -> Result<Option<Vec<u8>>, ExecutionError> {
    if units.is_empty() || units.len() > u16::MAX as usize || units.contains(&u16::from(b'/')) {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(units.len() * 3)
        .map_err(|_| ExecutionError::AllocationFailed)?;
    for &unit in units {
        match unit {
            0x2e => bytes.push(b'/'),
            1..=0x7f => bytes.push(unit as u8),
            0..=0x7ff => {
                bytes.push(0xc0 | (unit >> 6) as u8);
                bytes.push(0x80 | (unit & 0x3f) as u8);
            }
            _ => {
                bytes.push(0xe0 | (unit >> 12) as u8);
                bytes.push(0x80 | ((unit >> 6) & 0x3f) as u8);
                bytes.push(0x80 | (unit & 0x3f) as u8);
            }
        }
    }
    Ok(Some(bytes))
}

fn resolve_name(environment: &ClassEnvironment, name: &JavaString) -> Result<ClassId, StringFault> {
    binary_name_to_internal(name.as_units())?
        .and_then(|internal| environment.id_for_name(&internal))
        .ok_or(StringFault::Guest(ClassId::ClassNotFoundException))
}

pub(super) fn for_name_argument(
    environment: &ClassEnvironment,
    frame: &IntFrame,
    objects: &[ObjectRecord],
) -> Option<ClassId> {
    let Value::Object(id) = *frame.stack.last()? else {
        return None;
    };
    let ObjectBody::String { value, .. } = &heap_object(objects, id)?.body else {
        return None;
    };
    resolve_name(environment, value).ok()
}

pub(super) fn resource_path(
    environment: &ClassEnvironment,
    mut represented: ClassId,
    name: &JavaString,
) -> Option<String> {
    // MIDP 2.0 Application Resource Files. Resolve within the suite namespace.
    let name = String::from_utf16(name.as_units()).ok()?;
    let mut segments = Vec::new();
    let package;
    let path = if let Some(absolute) = name.strip_prefix('/') {
        absolute
    } else {
        while let Some(component) = environment.reference_component(represented) {
            represented = component;
        }
        let class_name = &environment.class(represented)?.name;
        if let Some(separator) = class_name.iter().rposition(|byte| *byte == b'/') {
            let units = JavaString::from_modified_utf8(&class_name[..separator]).ok()?;
            package = String::from_utf16(units.as_units()).ok()?;
            segments.extend(package.split('/'));
        }
        name.as_str()
    };
    if path.ends_with('/') {
        return None;
    }
    for segment in path.split('/') {
        match segment {
            "" => return None,
            "." => {}
            ".." => {
                segments.pop()?;
            }
            _ => segments.push(segment),
        }
    }
    let file = segments.last()?;
    // A terminal dot segment does not name a file, even when its parent does.
    if path.ends_with("/.")
        || path.ends_with("/..")
        || path == "."
        || path == ".."
        || file.ends_with(".class")
    {
        return None;
    }
    let len = segments.iter().map(|segment| segment.len()).sum::<usize>() + segments.len() - 1;
    (len <= crate::archive::MAX_NAME_BYTES).then(|| segments.join("/"))
}

pub(super) fn allocation_need(
    machine: &IntMachine,
    frame: &IntFrame,
    call: ClassCall,
) -> AllocationNeed {
    let environment = &machine.program.class_environment;
    match call {
        ClassCall::GetName | ClassCall::ToString => {
            let bytes = frame
                .stack
                .last()
                .and_then(|value| machine.mirror_type(*value).ok())
                .and_then(|id| environment.class(id))
                .map_or(0, |info| (info.name.len() + 10) * 2);
            AllocationNeed::String(bytes)
        }
        ClassCall::NewInstance if machine.heap_limits.instance_field_slots.is_some() => {
            let Some(caller) = machine
                .program
                .methods
                .get(frame.method)
                .map(|method| method.owner)
            else {
                return AllocationNeed::Object;
            };
            let Some(receiver) = frame.stack.last().copied() else {
                return AllocationNeed::Object;
            };
            let Ok(class) = machine.mirror_type(receiver) else {
                return AllocationNeed::Object;
            };
            if factory_target(environment, class, caller).is_err() {
                return AllocationNeed::Object;
            }
            if matches!(class, ClassId::User(_)) {
                let fields = environment
                    .class(class)
                    .map_or(0, |info| info.instance_layout.len());
                AllocationNeed::ObjectFields(fields)
            } else {
                AllocationNeed::Object
            }
        }
        ClassCall::NewInstance => AllocationNeed::Object,
        _ => AllocationNeed::Object,
    }
}

impl IntMachine {
    fn reflected_object(&self, reference: Value) -> Result<&ObjectRecord, StringFault> {
        match reference {
            Value::Null => Err(StringFault::Guest(ClassId::NullPointerException)),
            // The verifier admits ordinary reference use after the superclass
            // call returns, while the most-derived constructor may still run.
            Value::Object(id) => {
                heap_object(&self.objects, id).ok_or(ExecutionError::InvalidHeapState.into())
            }
            _ => Err(ExecutionError::InvalidHeapState.into()),
        }
    }

    fn mirror_type(&self, value: Value) -> Result<ClassId, StringFault> {
        represented_class(
            &self.program.class_environment,
            self.reflected_object(value)?,
        )
        .ok_or(ExecutionError::InvalidHeapState.into())
    }

    fn class_mirror(&mut self, class: ClassId) -> Result<Value, StringFault> {
        Ok(Value::Object(self.get_or_create_class_mirror(class)?))
    }

    pub(super) fn get_or_create_class_mirror(
        &mut self,
        class: ClassId,
    ) -> Result<ObjectId, ExecutionError> {
        if let Some(id) = find_class_mirror(&self.program.class_environment, &self.objects, class) {
            return Ok(id);
        }
        let id = self.allocate_object(ClassId::Class)?;
        let object = self
            .objects
            .last_mut()
            .ok_or(ExecutionError::InvalidHeapState)?;
        let tag = object
            .instance_fields_mut()
            .and_then(|fields| fields.first_mut())
            .ok_or(ExecutionError::InvalidHeapState)?;
        *tag = Value::Int(i32::from(class_tag(class)));
        object.construction_complete = true;
        Ok(id)
    }

    fn class_call(
        &mut self,
        call: ClassCall,
        receiver: Value,
        arg: Value,
        services: Option<&dyn SessionServiceHandler>,
    ) -> Result<Value, StringFault> {
        let environment = &self.program.class_environment;
        if let ClassCall::Literal(class) = call {
            return self.class_mirror(class);
        }
        if matches!(call, ClassCall::GetClass(_)) {
            return self.class_mirror(self.reflected_object(receiver)?.class);
        }
        let class = self.mirror_type(receiver)?;
        let info = environment.class(class).expect("validated Class type");
        let flag = match call {
            ClassCall::IsArray => is_array_class(class),
            ClassCall::IsInterface => info.is_interface,
            ClassCall::IsInstance if arg == Value::Null => false,
            ClassCall::IsInstance => {
                environment.is_assignable(self.reflected_object(arg)?.class, class)
            }
            ClassCall::IsAssignableFrom => environment.is_assignable(self.mirror_type(arg)?, class),
            ClassCall::GetName | ClassCall::ToString => {
                let name = JavaString::from_modified_utf8(&info.name)?;
                let prefix = if call == ClassCall::GetName {
                    ""
                } else if info.is_interface {
                    "interface "
                } else {
                    "class "
                };
                let mut units = Vec::new();
                units
                    .try_reserve_exact(prefix.len() + name.as_units().len())
                    .map_err(|_| ExecutionError::AllocationFailed)?;
                units.extend(prefix.encode_utf16());
                units.extend(name.as_units().iter().map(|&unit| {
                    if unit == u16::from(b'/') {
                        u16::from(b'.')
                    } else {
                        unit
                    }
                }));
                return Ok(Value::Object(
                    self.allocate_string(JavaString::from_owned_units(units)?, false)?,
                ));
            }
            ClassCall::GetResourceAsStream => {
                let Some(path) = resource_path(environment, class, self.string_value(arg)?) else {
                    return Ok(Value::Null);
                };
                let services = services.ok_or(ExecutionError::SessionServiceUnavailable)?;
                return Ok(self
                    .open_package_input(path, services)?
                    .map_or(Value::Null, Value::Object));
            }
            ClassCall::GetClass(_)
            | ClassCall::Literal(_)
            | ClassCall::ForName
            | ClassCall::NewInstance => {
                unreachable!("handled by dedicated dispatch")
            }
        };
        Ok(Value::Int(i32::from(flag)))
    }

    pub(super) fn step_reflective_new(
        &mut self,
        current: usize,
        pc: usize,
        owns_monitor: bool,
        reserved_frames: usize,
    ) -> Step {
        let caller = &self.frames[current];
        let receiver = *caller.stack.last().expect("verified Class receiver");
        let owner = self.program.methods[caller.method].owner;
        let target = match self
            .mirror_type(receiver)
            .and_then(|class| factory_target(&self.program.class_environment, class, owner))
        {
            Ok(target) => target,
            Err(StringFault::Guest(class)) => {
                return self.throw_implicit_exception(class, pc, owns_monitor)
            }
            Err(StringFault::Host(reason)) => {
                self.outcome = MachineOutcome::Failed(reason);
                return Step::Failed(reason);
            }
        };
        if self.frames.len().saturating_add(reserved_frames) >= MAX_FRAMES {
            self.outcome = MachineOutcome::Failed(ExecutionError::CallDepthExceeded);
            return Step::Failed(ExecutionError::CallDepthExceeded);
        }
        let factory = IntFrame::new(
            target,
            &self.program.methods[target],
            None,
            &[receiver],
            Some(pc),
        );
        let caller = &mut self.frames[current];
        caller.stack.pop();
        caller.position += 1;
        self.frames.push(factory);
        Step::Advanced { next_pc: self.pc() }
    }

    pub(super) fn step_class(
        &mut self,
        current: usize,
        call: ClassCall,
        pc: usize,
        owns_monitor: bool,
        services: Option<&dyn SessionServiceHandler>,
    ) -> Step {
        let stack = &self.frames[current].stack;
        let start = stack.len() - call.parameters().len();
        let first = stack.get(start).copied().unwrap_or(Value::Null);
        let second = stack.get(start + 1).copied().unwrap_or(Value::Null);
        let result = self.class_call(call, first, second, services);
        self.complete_class_call(current, start, pc, owns_monitor, result)
    }

    pub(super) fn step_for_name(
        &mut self,
        current: usize,
        pc: usize,
        owns_monitor: bool,
        thread: u64,
        reserved_frames: usize,
    ) -> Step {
        let stack = &self.frames[current].stack;
        let start = stack.len() - 1;
        let target = self
            .string_value(stack[start])
            .and_then(|name| resolve_name(&self.program.class_environment, name));
        if let Ok(class) = target {
            if self.class_initialization.contains_key(&class) {
                if let Some(step) = self.request_class_initialization(
                    class,
                    thread,
                    pc,
                    owns_monitor,
                    reserved_frames,
                ) {
                    return step;
                }
            }
        }
        let result = target.and_then(|class| self.class_mirror(class));
        self.complete_class_call(current, start, pc, owns_monitor, result)
    }

    fn complete_class_call(
        &mut self,
        current: usize,
        start: usize,
        pc: usize,
        owns_monitor: bool,
        result: Result<Value, StringFault>,
    ) -> Step {
        match result {
            Ok(value) => {
                let frame = &mut self.frames[current];
                frame.stack.truncate(start);
                frame.stack.push(value);
                frame.position += 1;
                Step::Advanced { next_pc: self.pc() }
            }
            Err(StringFault::Guest(class)) => {
                self.throw_implicit_exception(class, pc, owns_monitor)
            }
            Err(StringFault::Host(reason)) => {
                self.outcome = MachineOutcome::Failed(reason);
                Step::Failed(reason)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn class_mirrors_reject_unknown_types_and_duplicate_identities() {
        let mut environment = ClassEnvironment::bootstrap();
        register_classes(&mut environment);
        let mirror = |id, tag| ObjectRecord {
            id: ObjectId(id),
            class: ClassId::Class,
            construction_complete: true,
            throwable_trace: None,
            body: ObjectBody::Instance(vec![Value::Int(tag)]),
        };
        let tag = i32::from(class_tag(ClassId::Runnable));
        assert_eq!(validate_mirrors(&environment, &[mirror(1, tag)]), Ok(()));
        assert_eq!(
            validate_mirrors(&environment, &[mirror(1, tag), mirror(2, tag)]),
            Err(CheckpointError::InvalidObjectGraph)
        );
        assert_eq!(
            validate_mirrors(&environment, &[mirror(1, i32::MAX)]),
            Err(CheckpointError::InvalidObjectGraph)
        );
    }
}
