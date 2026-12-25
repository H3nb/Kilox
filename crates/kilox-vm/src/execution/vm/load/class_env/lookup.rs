// SPDX-License-Identifier: MPL-2.0
use super::super::*;

impl super::ClassEnvironment {
    pub fn register_profile_class(&mut self, mut info: ClassInfo) -> ClassId {
        if let Some(id) = self.id_for_name(&info.name) {
            return id;
        }
        // Profiles register a bounded set of built-ins before guest or classlib loading.
        let id = ClassId::User(self.users.len() as u16);
        info.id = id;
        self.by_name.insert(info.name.clone(), id);
        self.users.push(info);
        id
    }

    pub fn class(&self, id: ClassId) -> Option<&ClassInfo> {
        match id {
            ClassId::User(index) => self.users.get(usize::from(index)),
            ClassId::TypedArray(index) => self
                .typed_arrays
                .get(usize::from(index))
                .map(|(info, _)| info),
            _ => self.bootstrap.iter().find(|class| class.id == id),
        }
    }

    pub fn class_mut(&mut self, id: ClassId) -> Option<&mut ClassInfo> {
        match id {
            ClassId::User(index) => self.users.get_mut(usize::from(index)),
            ClassId::TypedArray(index) => self
                .typed_arrays
                .get_mut(usize::from(index))
                .map(|(info, _)| info),
            _ => self.bootstrap.iter_mut().find(|class| class.id == id),
        }
    }

    pub fn id_for_name(&self, name: &[u8]) -> Option<ClassId> {
        self.by_name.get(name).copied()
    }

    pub fn reference_component(&self, array: ClassId) -> Option<ClassId> {
        match array {
            ClassId::ObjectArray => Some(ClassId::Object),
            ClassId::TypedArray(index) => {
                self.typed_arrays.get(usize::from(index)).map(|(_, id)| *id)
            }
            _ => None,
        }
    }

    pub fn reference_array_of(&self, component: ClassId) -> Option<ClassId> {
        if component == ClassId::Object {
            Some(ClassId::ObjectArray)
        } else {
            self.arrays_by_component.get(&component).copied()
        }
    }

    pub fn is_assignable(&self, actual: ClassId, expected: ClassId) -> bool {
        if actual == expected
            || expected == ClassId::Object
                && self.class(actual).is_some_and(|info| info.is_interface)
        {
            return true;
        }
        if let Some(expected_component) = self.reference_component(expected) {
            return self
                .reference_component(actual)
                .is_some_and(|actual_component| {
                    self.is_assignable(actual_component, expected_component)
                });
        }
        if !self.class(expected).is_some_and(|info| info.is_interface) {
            return self.is_class_assignable(actual, expected);
        }
        let mut direct = Some(actual);
        while let Some(class) = direct {
            let Some(info) = self.class(class) else {
                break;
            };
            if info.interfaces.contains(&expected) {
                return true;
            }
            direct = info.superclass;
        }
        // Stack-backed fast path avoids heap allocation for shallow J2ME interface hierarchies.
        let mut stack_pending = [ClassId::Object; 32];
        let mut stack_visited = [ClassId::Object; 32];
        let mut sp = 1usize;
        let mut vp = 0usize;
        stack_pending[0] = actual;
        let mut overflow = false;
        while sp > 0 {
            sp -= 1;
            let class = stack_pending[sp];
            if class == expected {
                return true;
            }
            if stack_visited[..vp].contains(&class) {
                continue;
            }
            if vp >= stack_visited.len() {
                overflow = true;
                break;
            }
            stack_visited[vp] = class;
            vp += 1;
            let Some(info) = self.class(class) else {
                continue;
            };
            let need = info.interfaces.len() + usize::from(info.superclass.is_some());
            if sp + need > stack_pending.len() {
                overflow = true;
                break;
            }
            for &iface in &info.interfaces {
                stack_pending[sp] = iface;
                sp += 1;
            }
            if let Some(superclass) = info.superclass {
                stack_pending[sp] = superclass;
                sp += 1;
            }
        }
        if !overflow {
            return false;
        }
        let mut pending = vec![actual];
        let mut visited = Vec::new();
        while let Some(class) = pending.pop() {
            if class == expected {
                return true;
            }
            if visited.contains(&class) {
                continue;
            }
            visited.push(class);
            let Some(info) = self.class(class) else {
                continue;
            };
            pending.extend(info.interfaces.iter().copied());
            if let Some(superclass) = info.superclass {
                pending.push(superclass);
            }
        }
        false
    }

    pub fn is_constructor_delegation(&self, owner: ClassId, target: ClassId) -> bool {
        owner == target || self.class(owner).and_then(|class| class.superclass) == Some(target)
    }

    pub fn common_superclass(&self, left: ClassId, right: ClassId) -> ClassId {
        if let (Some(left), Some(right)) = (
            self.reference_component(left),
            self.reference_component(right),
        ) {
            let component = self.common_superclass(left, right);
            return self
                .reference_array_of(component)
                .unwrap_or(ClassId::ObjectArray);
        }
        let mut current = Some(left);
        while let Some(class) = current {
            if self.is_class_assignable(right, class) {
                return class;
            }
            current = self.class(class).and_then(|info| info.superclass);
        }
        ClassId::Object
    }

    pub fn is_class_assignable(&self, actual: ClassId, expected: ClassId) -> bool {
        let mut current = Some(actual);
        while let Some(class) = current {
            if class == expected {
                return true;
            }
            current = self.class(class).and_then(|info| info.superclass);
        }
        false
    }

    pub fn is_throwable(&self, class: ClassId) -> bool {
        self.is_assignable(class, ClassId::Throwable)
    }

    pub fn class_name(&self, id: ClassId) -> Option<&[u8]> {
        self.class(id).map(|info| info.name.as_slice())
    }

    pub fn declared_method(
        &self,
        owner: ClassId,
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<&MethodDeclaration> {
        self.class(owner)?
            .methods
            .iter()
            .find(|method| method.name == name && method.descriptor == descriptor)
    }

    pub fn resolve_field(
        &self,
        fields: &[FieldProgram],
        owner: ClassId,
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<usize> {
        let info = self.class(owner)?;
        if let Some(field) = info.declared_fields.iter().find(|field_id| {
            fields
                .get(**field_id)
                .is_some_and(|field| field.name == name && field.descriptor == descriptor)
        }) {
            return Some(*field);
        }
        let mut pending = Vec::new();
        if !info.is_interface {
            pending.extend(info.superclass);
        }
        pending.extend(info.interfaces.iter().rev().copied());
        let mut visited = std::collections::BTreeSet::new();
        while let Some(class) = pending.pop() {
            if !visited.insert(class) {
                continue;
            }
            let info = self.class(class)?;
            if let Some(field) = info.declared_fields.iter().find(|&&id| {
                fields
                    .get(id)
                    .is_some_and(|field| field.name == name && field.descriptor == descriptor)
            }) {
                return Some(*field);
            }
            if !info.is_interface {
                pending.extend(info.superclass);
            }
            pending.extend(info.interfaces.iter().rev().copied());
        }
        None
    }
}

pub fn resolve_symbolic_method(
    environment: &ClassEnvironment,
    owner: ClassId,
    name: &[u8],
    descriptor: &[u8],
) -> Option<(ClassId, usize)> {
    if name == b"<clinit>" {
        return None;
    }
    fn visit(
        environment: &ClassEnvironment,
        class: ClassId,
        name: &[u8],
        descriptor: &[u8],
        visited: &mut Vec<ClassId>,
    ) -> Option<(ClassId, usize)> {
        if visited.contains(&class) {
            return None;
        }
        visited.push(class);
        let info = environment.class(class)?;
        if let Some(index) = info
            .methods
            .iter()
            .position(|method| method.name == name && method.descriptor == descriptor)
        {
            return Some((class, index));
        }
        if let Some(parent) = info.superclass {
            if let Some(found) = visit(environment, parent, name, descriptor, visited) {
                return Some(found);
            }
        }
        for interface in &info.interfaces {
            if let Some(found) = visit(environment, *interface, name, descriptor, visited) {
                return Some(found);
            }
        }
        None
    }
    visit(environment, owner, name, descriptor, &mut Vec::new())
}

pub fn select_class_implementation(
    environment: &ClassEnvironment,
    receiver_class: ClassId,
    name: &[u8],
    descriptor: &[u8],
) -> Option<(ClassId, usize)> {
    select_instance_method(environment, receiver_class, name, descriptor, None)
}

pub fn select_instance_method(
    environment: &ClassEnvironment,
    receiver_class: ClassId,
    name: &[u8],
    descriptor: &[u8],
    required_package: Option<ClassId>,
) -> Option<(ClassId, usize)> {
    let mut current = Some(receiver_class);
    while let Some(class) = current {
        let info = environment.class(class)?;
        current = info.superclass;
        if required_package.is_some_and(|owner| !same_runtime_package(environment, owner, class)) {
            continue;
        }
        if let Some(index) = info.methods.iter().position(|method| {
            method.name == name
                && method.descriptor == descriptor
                && method.access_flags & (0x0008 | 0x0002) == 0
        }) {
            return Some((class, index));
        }
    }
    None
}

pub fn is_callback_descriptor(descriptor: &[u8]) -> bool {
    matches!(descriptor, b"()V" | b"(I)V" | b"(Z)V" | b"(II)V")
}

pub fn callback_member(
    environment: &ClassEnvironment,
    callback: &CallbackEntry<'_>,
) -> Result<(ClassId, usize), PrepareError> {
    let receiver = environment
        .id_for_name(callback.receiver_class)
        .and_then(|id| environment.class(id))
        .ok_or_else(|| error(0, PrepareErrorKind::InvalidClassReference))?;
    if !environment.is_bundle_class(receiver.id)
        || receiver.access_flags & 0x0001 == 0
        || receiver.is_interface
        || receiver.is_abstract
    {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("callback receiver must be a concrete guest class"),
        ));
    }
    if !(is_callback_descriptor(callback.descriptor)
        || environment
            .profile_factory
            .bootstrap()
            .host_callback_descriptor(callback.descriptor))
        || method_name_kind(callback.name, 0)? != MethodNameKind::Ordinary
    {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod(
                "callback descriptor outside the admitted argument shapes",
            ),
        ));
    }
    let (owner, index) =
        select_class_implementation(environment, receiver.id, callback.name, callback.descriptor)
            .ok_or_else(|| error(0, PrepareErrorKind::MethodNotFound))?;
    let declaration = &environment
        .class(owner)
        .ok_or(prepare_invariant(0, "selected owner"))?
        .methods[index];
    if !is_host_callback_access(declaration.access_flags) {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod(
                "callback must be public or protected and concrete",
            ),
        ));
    }
    Ok((owner, index))
}

pub fn is_host_callback_access(flags: u16) -> bool {
    const ACC_PUBLIC: u16 = 0x0001;
    const ACC_PROTECTED: u16 = 0x0004;
    const ACC_STATIC: u16 = 0x0008;
    const ACC_NATIVE: u16 = 0x0100;
    const ACC_ABSTRACT: u16 = 0x0400;
    flags & (ACC_PUBLIC | ACC_PROTECTED) != 0
        && flags & (ACC_STATIC | ACC_NATIVE | ACC_ABSTRACT) == 0
}

pub fn reject_protected_guest_call(flags: u16, pc: usize) -> Result<(), PrepareError> {
    if is_protected_method(flags) {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("protected guest invocation unsupported"),
        ));
    }
    Ok(())
}
