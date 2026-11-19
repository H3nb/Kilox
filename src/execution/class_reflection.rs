// SPDX-License-Identifier: GPL-3.0-only
//! CLDC 1.1 Class and Object.getClass, with MIDP suite resource lookup.

use super::{gc::AllocationNeed, *};

const CLASS_NAME: &[u8] = b"java/lang/Class";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ClassCall {
    GetClass(ClassId),
    ForName,
    GetName,
    IsArray,
    IsInterface,
    IsInstance,
    IsAssignableFrom,
    ToString,
    GetResourceAsStream,
}

impl ClassCall {
    const METHODS: [Self; 8] = [
        Self::ForName,
        Self::GetName,
        Self::IsArray,
        Self::IsInterface,
        Self::IsInstance,
        Self::IsAssignableFrom,
        Self::ToString,
        Self::GetResourceAsStream,
    ];

    fn signature(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::GetClass(_) => (b"getClass", b"()Ljava/lang/Class;"),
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
            Self::GetClass(_) => &[Reference(Object)],
            Self::ForName => &[Reference(String)],
            Self::GetName | Self::IsArray | Self::IsInterface | Self::ToString => {
                &[Reference(Class)]
            }
            Self::IsInstance => &[Reference(Class), Reference(Object)],
            Self::IsAssignableFrom => &[Reference(Class), Reference(Class)],
            Self::GetResourceAsStream => &[Reference(Class), Reference(String)],
        }
    }

    pub(super) fn result(self) -> ValueType {
        match self {
            Self::GetClass(_) | Self::ForName => ValueType::Reference(ClassId::Class),
            Self::GetName | Self::ToString => ValueType::Reference(ClassId::String),
            Self::GetResourceAsStream => ValueType::Reference(ClassId::InputStream),
            _ => ValueType::Int,
        }
    }

    pub(super) fn can_throw(self, class: ClassId) -> bool {
        class == ClassId::NullPointerException
            || (self == Self::ForName && class == ClassId::ClassNotFoundException)
    }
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

fn represented_class(environment: &ClassEnvironment, object: &ObjectRecord) -> Option<ClassId> {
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
    let mut seen = [None; MAX_OBJECTS];
    for (i, object) in objects
        .iter()
        .filter(|o| o.class == ClassId::Class)
        .enumerate()
    {
        let represented =
            represented_class(environment, object).ok_or(CheckpointError::InvalidObjectGraph)?;
        if seen[..i].contains(&Some(represented)) {
            return Err(CheckpointError::InvalidObjectGraph);
        }
        seen[i] = Some(represented);
    }
    Ok(())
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

fn resource_path(
    environment: &ClassEnvironment,
    mut represented: ClassId,
    name: &JavaString,
) -> Option<String> {
    // MIDP 2.1 Application Resource Files. Resolve within the suite namespace.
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
    services: Option<&dyn SessionServiceHandler>,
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
        ClassCall::GetResourceAsStream => {
            let path = (|| {
                let [receiver, name] = frame.stack.get(frame.stack.len().checked_sub(2)?..)? else {
                    return None;
                };
                let represented = machine.mirror_type(*receiver).ok()?;
                resource_path(environment, represented, machine.string_value(*name).ok()?)
            })();
            if let Some(bytes) = path
                .and_then(|path| services?.resource_size(&path))
                .filter(|bytes| *bytes <= MAX_ARRAY_ELEMENTS)
            {
                return AllocationNeed::ArrayBatch { objects: 2, bytes };
            }
            AllocationNeed::Object
        }
        _ => AllocationNeed::Object,
    }
}

impl IntMachine {
    fn reflected_object(&self, reference: Value) -> Result<&ObjectRecord, StringFault> {
        match reference {
            Value::Null => Err(StringFault::Guest(ClassId::NullPointerException)),
            Value::Object(id) => heap_object(&self.objects, id)
                .filter(|object| object.construction_complete)
                .ok_or(ExecutionError::InvalidHeapState.into()),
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
        let environment = &self.program.class_environment;
        if let Some(object) = self
            .objects
            .iter()
            .find(|obj| represented_class(environment, obj) == Some(class))
        {
            return Ok(Value::Object(object.id));
        }
        let id = self.allocate_object(ClassId::Class)?;
        let object = self.objects.last_mut().expect("allocated Class");
        object.instance_fields_mut().expect("Class fields")[0] =
            Value::Int(i32::from(class_tag(class)));
        object.construction_complete = true;
        Ok(Value::Object(id))
    }

    fn class_call(
        &mut self,
        call: ClassCall,
        receiver: Value,
        arg: Value,
        services: Option<&dyn SessionServiceHandler>,
    ) -> Result<Value, StringFault> {
        let environment = &self.program.class_environment;
        if matches!(call, ClassCall::GetClass(_)) {
            return self.class_mirror(self.reflected_object(receiver)?.class);
        }
        if call == ClassCall::ForName {
            let internal = binary_name_to_internal(self.string_value(receiver)?.as_units())?;
            let class = internal
                .and_then(|internal| environment.id_for_name(&internal))
                .ok_or(StringFault::Guest(ClassId::ClassNotFoundException))?;
            return self.class_mirror(class);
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
                let Some(bytes) = services
                    .ok_or(ExecutionError::SessionServiceUnavailable)?
                    .read_resource(&path, MAX_ARRAY_ELEMENTS)?
                else {
                    return Ok(Value::Null);
                };
                return Ok(Value::Object(self.install_resource_input(&bytes)?));
            }
            ClassCall::GetClass(_) | ClassCall::ForName => {
                unreachable!("handled before mirror access")
            }
        };
        Ok(Value::Int(i32::from(flag)))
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
        let second = stack.get(start + 1).copied().unwrap_or(Value::Null);
        match self.class_call(call, stack[start], second, services) {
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
