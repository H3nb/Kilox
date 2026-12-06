// SPDX-License-Identifier: GPL-3.0-only

use super::*;

pub(in crate::execution) const BOOTSTRAP_CLASS_COUNT: usize = 29;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) struct ClassInfo {
    pub(in crate::execution) id: ClassId,
    pub(in crate::execution) name: Vec<u8>,
    pub(in crate::execution) access_flags: u16,
    pub(in crate::execution) superclass: Option<ClassId>,
    pub(in crate::execution) interfaces: Vec<ClassId>,
    pub(in crate::execution) is_interface: bool,
    pub(in crate::execution) is_abstract: bool,
    pub(in crate::execution) instance_field_count: usize,
    pub(in crate::execution) instance_layout: Vec<usize>,
    pub(in crate::execution) declared_fields: Vec<usize>,
    pub(in crate::execution) methods: Vec<MethodDeclaration>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) struct MethodDeclaration {
    pub(in crate::execution) name: Vec<u8>,
    pub(in crate::execution) descriptor: Vec<u8>,
    pub(in crate::execution) access_flags: u16,
    pub(in crate::execution) program_method: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) struct ClassEnvironment {
    pub(in crate::execution) bootstrap: Vec<ClassInfo>,
    pub(in crate::execution) users: Vec<ClassInfo>,
    pub(in crate::execution) guest_class_count: usize,
    pub(in crate::execution) library_field_count: usize,
    pub(in crate::execution) typed_arrays: Vec<(ClassInfo, ClassId)>,
    pub(in crate::execution) arrays_by_component: BTreeMap<ClassId, ClassId>,
    pub(in crate::execution) nested_array_name_bytes: usize,
    pub(in crate::execution) by_name: BTreeMap<Vec<u8>, ClassId>,
    pub(in crate::execution) initializers: BTreeMap<ClassId, usize>,
    pub(in crate::execution) reflection_factories: BTreeMap<ClassId, usize>,
}

impl ClassEnvironment {
    pub(in crate::execution) fn is_bootstrap_class(&self, class: ClassId) -> bool {
        !matches!(class, ClassId::User(index) if usize::from(index) < self.guest_class_count)
    }

    pub(in crate::execution) fn bundle_limits(&self) -> BundleLimits {
        let mut limits = BundleLimits::for_midlet(self.class(ClassId::Midlet).is_some());
        limits.fields = limits.fields.saturating_add(self.library_field_count);
        limits
    }

    pub(in crate::execution) fn bootstrap() -> Self {
        let names = [
            (ClassId::Object, b"java/lang/Object".as_slice(), None),
            (ClassId::Math, math::CLASS_NAME, Some(ClassId::Object)),
            (ClassId::Runnable, b"java/lang/Runnable".as_slice(), None),
            (
                ClassId::String,
                b"java/lang/String".as_slice(),
                Some(ClassId::Object),
            ),
            (
                ClassId::Throwable,
                b"java/lang/Throwable".as_slice(),
                Some(ClassId::Object),
            ),
            (
                ClassId::Error,
                b"java/lang/Error".as_slice(),
                Some(ClassId::Throwable),
            ),
            (
                ClassId::NoClassDefFoundError,
                b"java/lang/NoClassDefFoundError".as_slice(),
                Some(ClassId::Error),
            ),
            (
                ClassId::Exception,
                b"java/lang/Exception".as_slice(),
                Some(ClassId::Throwable),
            ),
            (
                ClassId::RuntimeException,
                b"java/lang/RuntimeException".as_slice(),
                Some(ClassId::Exception),
            ),
            (
                ClassId::NullPointerException,
                b"java/lang/NullPointerException".as_slice(),
                Some(ClassId::RuntimeException),
            ),
            (
                ClassId::IllegalMonitorStateException,
                b"java/lang/IllegalMonitorStateException".as_slice(),
                Some(ClassId::RuntimeException),
            ),
            (
                ClassId::IllegalThreadStateException,
                b"java/lang/IllegalThreadStateException".as_slice(),
                Some(ClassId::IllegalArgumentException),
            ),
            (
                ClassId::InterruptedException,
                b"java/lang/InterruptedException".as_slice(),
                Some(ClassId::Exception),
            ),
            (ClassId::IntArray, b"[I".as_slice(), Some(ClassId::Object)),
            (ClassId::ByteArray, b"[B".as_slice(), Some(ClassId::Object)),
            (
                ClassId::BooleanArray,
                b"[Z".as_slice(),
                Some(ClassId::Object),
            ),
            (ClassId::CharArray, b"[C".as_slice(), Some(ClassId::Object)),
            (ClassId::ShortArray, b"[S".as_slice(), Some(ClassId::Object)),
            (ClassId::LongArray, b"[J".as_slice(), Some(ClassId::Object)),
            (ClassId::FloatArray, b"[F".as_slice(), Some(ClassId::Object)),
            (
                ClassId::DoubleArray,
                b"[D".as_slice(),
                Some(ClassId::Object),
            ),
            (
                ClassId::ObjectArray,
                b"[Ljava/lang/Object;".as_slice(),
                Some(ClassId::Object),
            ),
            (
                ClassId::IndexOutOfBoundsException,
                b"java/lang/IndexOutOfBoundsException".as_slice(),
                Some(ClassId::RuntimeException),
            ),
            (
                ClassId::ArrayIndexOutOfBoundsException,
                b"java/lang/ArrayIndexOutOfBoundsException".as_slice(),
                Some(ClassId::IndexOutOfBoundsException),
            ),
            (
                ClassId::StringIndexOutOfBoundsException,
                b"java/lang/StringIndexOutOfBoundsException".as_slice(),
                Some(ClassId::IndexOutOfBoundsException),
            ),
            (
                ClassId::NegativeArraySizeException,
                b"java/lang/NegativeArraySizeException".as_slice(),
                Some(ClassId::RuntimeException),
            ),
            (
                ClassId::ArrayStoreException,
                b"java/lang/ArrayStoreException".as_slice(),
                Some(ClassId::RuntimeException),
            ),
            (
                ClassId::Image,
                b"javax/microedition/lcdui/Image".as_slice(),
                Some(ClassId::Object),
            ),
            (
                ClassId::Graphics,
                b"javax/microedition/lcdui/Graphics".as_slice(),
                Some(ClassId::Object),
            ),
            (
                ClassId::Font,
                b"javax/microedition/lcdui/Font".as_slice(),
                Some(ClassId::Object),
            ),
            (
                ClassId::IllegalArgumentException,
                b"java/lang/IllegalArgumentException".as_slice(),
                Some(ClassId::RuntimeException),
            ),
            (
                ClassId::IllegalStateException,
                b"java/lang/IllegalStateException".as_slice(),
                Some(ClassId::RuntimeException),
            ),
            (
                ClassId::ArithmeticException,
                b"java/lang/ArithmeticException".as_slice(),
                Some(ClassId::RuntimeException),
            ),
            (
                ClassId::ClassCastException,
                b"java/lang/ClassCastException".as_slice(),
                Some(ClassId::RuntimeException),
            ),
            (
                ClassId::NumberFormatException,
                b"java/lang/NumberFormatException".as_slice(),
                Some(ClassId::IllegalArgumentException),
            ),
        ];
        let mut bootstrap = Vec::with_capacity(BOOTSTRAP_CLASS_COUNT);
        let mut by_name = BTreeMap::new();
        for (id, name, superclass) in names {
            bootstrap.push(ClassInfo {
                id,
                name: name.to_vec(),
                access_flags: if id == ClassId::Runnable {
                    0x0601
                } else if is_array_class(id)
                    || matches!(id, ClassId::String | ClassId::Font | ClassId::Math)
                {
                    0x0011
                } else {
                    0x0001
                },
                superclass,
                interfaces: Vec::new(),
                is_interface: id == ClassId::Runnable,
                is_abstract: id == ClassId::Runnable,
                instance_field_count: 0,
                instance_layout: Vec::new(),
                declared_fields: Vec::new(),
                methods: if id == ClassId::Runnable {
                    vec![MethodDeclaration {
                        name: b"run".to_vec(),
                        descriptor: b"()V".to_vec(),
                        access_flags: 0x0401,
                        program_method: None,
                    }]
                } else {
                    Vec::new()
                },
            });
            by_name.insert(name.to_vec(), id);
        }
        let mut environment = Self {
            bootstrap,
            users: Vec::new(),
            guest_class_count: 0,
            library_field_count: 0,
            typed_arrays: Vec::new(),
            arrays_by_component: BTreeMap::new(),
            nested_array_name_bytes: 0,
            by_name,
            initializers: BTreeMap::new(),
            reflection_factories: BTreeMap::new(),
        };
        java_thread::register_classes(&mut environment);
        environment
    }

    pub(in crate::execution) fn enable_enumeration(&mut self) {
        let name = b"java/util/Enumeration".to_vec();
        self.by_name.insert(name.clone(), ClassId::Enumeration);
        self.bootstrap.push(ClassInfo {
            id: ClassId::Enumeration,
            name,
            access_flags: 0x0601,
            superclass: None,
            interfaces: Vec::new(),
            is_interface: true,
            is_abstract: true,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods: [
                (b"hasMoreElements".as_slice(), b"()Z".as_slice()),
                (
                    b"nextElement".as_slice(),
                    b"()Ljava/lang/Object;".as_slice(),
                ),
            ]
            .into_iter()
            .map(|(name, descriptor)| MethodDeclaration {
                name: name.to_vec(),
                descriptor: descriptor.to_vec(),
                access_flags: 0x0401,
                program_method: None,
            })
            .collect(),
        });
    }

    pub(in crate::execution) fn one_user_class(name: &[u8]) -> Self {
        let mut environment = Self::bootstrap();
        environment.users.push(ClassInfo {
            id: ClassId::User(0),
            name: name.to_vec(),
            access_flags: 0x0001,
            superclass: Some(ClassId::Object),
            interfaces: Vec::new(),
            is_interface: false,
            is_abstract: false,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods: Vec::new(),
        });
        environment.by_name.insert(name.to_vec(), ClassId::User(0));
        environment
    }

    pub(in crate::execution) fn enable_midlet(&mut self) {
        let name = b"javax/microedition/midlet/MIDlet".to_vec();
        self.by_name.insert(name.clone(), ClassId::Midlet);
        self.bootstrap.push(ClassInfo {
            id: ClassId::Midlet,
            name,
            access_flags: 0x0401,
            superclass: Some(ClassId::Object),
            interfaces: Vec::new(),
            is_interface: false,
            is_abstract: true,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods: [
                (b"startApp".as_slice(), b"()V".as_slice(), 0x0404),
                (b"pauseApp", b"()V", 0x0404),
                (b"destroyApp", b"(Z)V", 0x0404),
                (
                    b"getAppProperty",
                    b"(Ljava/lang/String;)Ljava/lang/String;",
                    0x0011,
                ),
                (b"platformRequest", b"(Ljava/lang/String;)Z", 0x0011),
                (b"notifyPaused", b"()V", 0x0011),
                (b"notifyDestroyed", b"()V", 0x0011),
                (b"resumeRequest", b"()V", 0x0011),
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

    pub(in crate::execution) fn enable_connection_not_found_exception(&mut self) {
        if self.class(ClassId::ConnectionNotFoundException).is_some() {
            return;
        }
        let name = http_connection::NOT_FOUND_NAME.to_vec();
        self.by_name
            .insert(name.clone(), ClassId::ConnectionNotFoundException);
        self.bootstrap.push(ClassInfo {
            id: ClassId::ConnectionNotFoundException,
            name,
            access_flags: 0x0001,
            superclass: Some(ClassId::IoException),
            interfaces: Vec::new(),
            is_interface: false,
            is_abstract: false,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods: Vec::new(),
        });
    }

    pub(in crate::execution) fn enable_midlet_state_change_exception(&mut self) {
        self.by_name.insert(
            MIDLET_STATE_CHANGE_EXCEPTION.to_vec(),
            ClassId::MidletStateChangeException,
        );
        self.bootstrap.push(ClassInfo {
            id: ClassId::MidletStateChangeException,
            name: MIDLET_STATE_CHANGE_EXCEPTION.to_vec(),
            access_flags: 0x0001,
            superclass: Some(ClassId::Exception),
            interfaces: Vec::new(),
            is_interface: false,
            is_abstract: false,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods: Vec::new(),
        });
    }

    #[cfg(test)]
    pub(in crate::execution) fn test_environment() -> Self {
        Self::one_user_class(b"TestGuest")
    }

    pub(in crate::execution) fn class(&self, id: ClassId) -> Option<&ClassInfo> {
        match id {
            ClassId::User(index) => self.users.get(usize::from(index)),
            ClassId::TypedArray(index) => self
                .typed_arrays
                .get(usize::from(index))
                .map(|(info, _)| info),
            _ => self.bootstrap.iter().find(|class| class.id == id),
        }
    }

    pub(in crate::execution) fn class_mut(&mut self, id: ClassId) -> Option<&mut ClassInfo> {
        match id {
            ClassId::User(index) => self.users.get_mut(usize::from(index)),
            ClassId::TypedArray(index) => self
                .typed_arrays
                .get_mut(usize::from(index))
                .map(|(info, _)| info),
            _ => self.bootstrap.iter_mut().find(|class| class.id == id),
        }
    }

    pub(in crate::execution) fn id_for_name(&self, name: &[u8]) -> Option<ClassId> {
        self.by_name.get(name).copied()
    }

    pub(in crate::execution) fn enable_typed_arrays(&mut self) {
        let number_format_exception = self
            .bootstrap
            .iter()
            .find(|component| component.id == ClassId::NumberFormatException);
        let io_exceptions = self
            .bootstrap
            .iter()
            .filter(|class| matches!(class.id, ClassId::IoException | ClassId::EofException));
        let input_streams = self
            .bootstrap
            .iter()
            .filter(|class| byte_input::is_class(class.id));
        // Append new platform components to preserve existing typed-array tags.
        // Math starts with descriptor-driven arrays to preserve nested tags too.
        for component in
            self.bootstrap
                .iter()
                .chain(&self.users)
                .filter(|component| {
                    !checked_exception::is_class(component.id)
                        && !http_connection::is_class(component.id)
                        && !byte_input::is_class(component.id)
                        && !class_reflection::is_class(component.id)
                        && !font::is_class(component.id)
                        && !matches!(component.id, ClassId::Error | ClassId::NoClassDefFoundError)
                        && !matches!(
                            component.id,
                            ClassId::NumberFormatException
                                | ClassId::Math
                                | ClassId::Reader
                                | ClassId::Writer
                                | ClassId::Reference
                                | ClassId::WeakReference
                                | ClassId::BoxedLong
                                | ClassId::BoxedInteger
                                | ClassId::BoxedByte
                                | ClassId::System
                        )
                })
                .chain(number_format_exception)
                .chain(io_exceptions)
                .chain(input_streams)
                .chain(
                    self.bootstrap
                        .iter()
                        .filter(|class| class.id == ClassId::UtfDataFormatException),
                )
                .chain(
                    self.bootstrap
                        .iter()
                        .filter(|class| class_reflection::is_class(class.id)),
                )
                .chain(
                    self.bootstrap
                        .iter()
                        .filter(|class| font::is_class(class.id)),
                )
                .chain(self.bootstrap.iter().filter(|class| {
                    matches!(class.id, ClassId::Error | ClassId::NoClassDefFoundError)
                }))
                .chain(
                    self.bootstrap
                        .iter()
                        .filter(|class| checked_exception::is_reflection_class(class.id)),
                )
                .chain(
                    self.bootstrap
                        .iter()
                        .filter(|class| boxed_integral::Kind::of_class(class.id).is_some()),
                )
                .chain(
                    self.bootstrap
                        .iter()
                        .filter(|class| class.id == ClassId::System),
                )
                .chain(
                    self.bootstrap
                        .iter()
                        .filter(|class| class.id == ClassId::Writer),
                )
                .chain(
                    self.bootstrap
                        .iter()
                        .filter(|class| reference::is_class(class.id)),
                )
        {
            if component.id == ClassId::Object || is_array_class(component.id) {
                continue;
            }
            let index = u16::try_from(self.typed_arrays.len()).expect("bounded component classes");
            let id = ClassId::TypedArray(index);
            let info = multi_array::reference_array_info(id, component);
            self.by_name.insert(info.name.clone(), id);
            self.arrays_by_component.insert(component.id, id);
            self.typed_arrays.push((info, component.id));
        }
    }

    pub(in crate::execution) fn reference_component(&self, array: ClassId) -> Option<ClassId> {
        match array {
            ClassId::ObjectArray => Some(ClassId::Object),
            ClassId::TypedArray(index) => {
                self.typed_arrays.get(usize::from(index)).map(|(_, id)| *id)
            }
            _ => None,
        }
    }

    pub(in crate::execution) fn reference_array_of(&self, component: ClassId) -> Option<ClassId> {
        if component == ClassId::Object {
            Some(ClassId::ObjectArray)
        } else {
            self.arrays_by_component.get(&component).copied()
        }
    }

    pub(in crate::execution) fn is_assignable(&self, actual: ClassId, expected: ClassId) -> bool {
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

    pub(in crate::execution) fn is_constructor_delegation(
        &self,
        owner: ClassId,
        target: ClassId,
    ) -> bool {
        owner == target || self.class(owner).and_then(|class| class.superclass) == Some(target)
    }

    pub(in crate::execution) fn common_superclass(&self, left: ClassId, right: ClassId) -> ClassId {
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

    pub(in crate::execution) fn is_class_assignable(
        &self,
        actual: ClassId,
        expected: ClassId,
    ) -> bool {
        let mut current = Some(actual);
        while let Some(class) = current {
            if class == expected {
                return true;
            }
            current = self.class(class).and_then(|info| info.superclass);
        }
        false
    }

    pub(in crate::execution) fn is_throwable(&self, class: ClassId) -> bool {
        self.is_assignable(class, ClassId::Throwable)
    }

    pub(in crate::execution) fn class_name(&self, id: ClassId) -> Option<&[u8]> {
        self.class(id).map(|info| info.name.as_slice())
    }

    pub(in crate::execution) fn declared_method(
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

    pub(in crate::execution) fn resolve_field(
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

pub(in crate::execution) fn resolve_symbolic_method(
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

pub(in crate::execution) fn select_class_implementation(
    environment: &ClassEnvironment,
    receiver_class: ClassId,
    name: &[u8],
    descriptor: &[u8],
) -> Option<(ClassId, usize)> {
    select_instance_method(environment, receiver_class, name, descriptor, None)
}

pub(in crate::execution) fn select_instance_method(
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

pub(in crate::execution) fn is_callback_descriptor(descriptor: &[u8]) -> bool {
    matches!(
        descriptor,
        b"()V"
            | b"(I)V"
            | b"(Z)V"
            | b"(II)V"
            | b"(Ljavax/microedition/lcdui/Graphics;)V"
            | b"(Ljavax/microedition/lcdui/Graphics;II)V"
    )
}

pub(in crate::execution) fn callback_member(
    environment: &ClassEnvironment,
    callback: &CallbackEntry<'_>,
) -> Result<(ClassId, usize), PrepareError> {
    let receiver = environment
        .id_for_name(callback.receiver_class)
        .and_then(|id| environment.class(id))
        .ok_or_else(|| error(0, PrepareErrorKind::InvalidClassReference))?;
    if !matches!(receiver.id, ClassId::User(_))
        || receiver.access_flags & 0x0001 == 0
        || receiver.is_interface
        || receiver.is_abstract
    {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("callback receiver must be a concrete guest class"),
        ));
    }
    if !is_callback_descriptor(callback.descriptor)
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
    let declaration = &environment.class(owner).expect("selected owner").methods[index];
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

pub(in crate::execution) fn is_host_callback_access(flags: u16) -> bool {
    const ACC_PUBLIC: u16 = 0x0001;
    const ACC_PROTECTED: u16 = 0x0004;
    const ACC_STATIC: u16 = 0x0008;
    const ACC_NATIVE: u16 = 0x0100;
    const ACC_ABSTRACT: u16 = 0x0400;
    flags & (ACC_PUBLIC | ACC_PROTECTED) != 0
        && flags & (ACC_STATIC | ACC_NATIVE | ACC_ABSTRACT) == 0
}

pub(in crate::execution) fn reject_protected_guest_call(
    flags: u16,
    pc: usize,
) -> Result<(), PrepareError> {
    if is_protected_method(flags) {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("protected guest invocation unsupported"),
        ));
    }
    Ok(())
}

pub(in crate::execution) type ReferenceMethodShape =
    (Vec<ValueType>, ReturnType, Vec<Option<ClassId>>);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum ValueType {
    Int,
    Long,
    Float,
    Double,
    Reference(ClassId),
}

impl ValueType {
    pub(in crate::execution) fn local_slots(self) -> usize {
        if matches!(self, Self::Long | Self::Double) {
            2
        } else {
            1
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum VerificationValue {
    Int,
    Long,
    Float,
    Double,
    WideTail,
    Reference(ClassId),
    Null,
    Uninitialized { site: usize, class: ClassId },
    UninitializedThis(ClassId),
}

impl VerificationValue {
    pub(in crate::execution) fn is_wide(self) -> bool {
        matches!(self, Self::Long | Self::Double)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum ReturnType {
    Int,
    Long,
    Float,
    Double,
    Reference(ClassId),
    Void,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) struct Instruction {
    pub(in crate::execution) pc: usize,
    pub(in crate::execution) op: Op,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) struct ExceptionHandlerProgram {
    pub(in crate::execution) start_pc: usize,
    pub(in crate::execution) end_pc: usize,
    pub(in crate::execution) handler_index: usize,
    pub(in crate::execution) catch_class: Option<ClassId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) struct MethodProgram {
    pub(in crate::execution) instructions: Vec<Instruction>,
    pub(in crate::execution) code_len: usize,
    pub(in crate::execution) max_stack: usize,
    pub(in crate::execution) max_locals: usize,
    pub(in crate::execution) parameters: Vec<ValueType>,
    pub(in crate::execution) return_type: ReturnType,
    pub(in crate::execution) owner: ClassId,
    pub(in crate::execution) access_flags: u16,
    pub(in crate::execution) is_static: bool,
    pub(in crate::execution) constructor: bool,
    pub(in crate::execution) name: Vec<u8>,
    pub(in crate::execution) descriptor: Vec<u8>,
    pub(in crate::execution) exception_handlers: Vec<ExceptionHandlerProgram>,
    pub(in crate::execution) native_hook: Option<HostOperation>,
    pub(in crate::execution) switches: Vec<SwitchProgram>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum CallKind {
    Virtual,
    Interface,
    Special,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) struct CallSiteProgram {
    pub(in crate::execution) owner: ClassId,
    pub(in crate::execution) kind: CallKind,
    pub(in crate::execution) name: Vec<u8>,
    pub(in crate::execution) descriptor: Vec<u8>,
    pub(in crate::execution) parameters: Vec<ValueType>,
    pub(in crate::execution) return_type: ReturnType,
    pub(in crate::execution) targets: Vec<(ClassId, usize)>,
}

impl CallSiteProgram {
    pub(in crate::execution) fn target_for(&self, receiver: ClassId) -> Option<usize> {
        match self.kind {
            CallKind::Special => self.targets.first().map(|(_, target)| *target),
            CallKind::Virtual | CallKind::Interface => self
                .targets
                .iter()
                .find(|(class, _)| *class == receiver)
                .map(|(_, target)| *target),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::execution) struct FieldProgram {
    pub(in crate::execution) owner: ClassId,
    pub(in crate::execution) name: Vec<u8>,
    pub(in crate::execution) descriptor: Vec<u8>,
    pub(in crate::execution) value_type: ValueType,
    pub(in crate::execution) constant_value: Option<FieldConstantValue>,
    pub(in crate::execution) access_flags: u16,
    pub(in crate::execution) is_static: bool,
    pub(in crate::execution) slot: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum FieldConstantValue {
    Primitive(Value),
    StringLiteral(usize),
}

impl FieldProgram {
    pub(in crate::execution) fn initial_value(&self) -> Value {
        match self.constant_value {
            Some(FieldConstantValue::Primitive(value)) => self.normalize_store_value(value),
            Some(FieldConstantValue::StringLiteral(_)) | None => default_value(self.value_type),
        }
    }

    pub(in crate::execution) fn normalize_store_value(&self, value: Value) -> Value {
        match (self.descriptor.as_slice(), value) {
            (b"Z", Value::Int(raw)) => Value::Int(raw & 1),
            (b"B", Value::Int(raw)) => Value::Int(i32::from(raw as i8)),
            (b"C", Value::Int(raw)) => Value::Int(i32::from(raw as u16)),
            (b"S", Value::Int(raw)) => Value::Int(i32::from(raw as i16)),
            _ => value,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntProgram {
    pub(in crate::execution) methods: Vec<MethodProgram>,
    pub(in crate::execution) entry: usize,
    pub(in crate::execution) entries: Vec<usize>,
    pub(in crate::execution) fields: Vec<FieldProgram>,
    pub(in crate::execution) call_sites: Vec<CallSiteProgram>,
    pub(in crate::execution) class_environment: ClassEnvironment,
    pub(in crate::execution) string_literals: Vec<JavaString>,
}

#[derive(Clone, PartialEq, Eq)]
pub(in crate::execution) struct FrameShape {
    pub(in crate::execution) stack: Vec<VerificationValue>,
    pub(in crate::execution) locals: Vec<Option<VerificationValue>>,
    pub(in crate::execution) constructor_super_initialized: bool,
}

#[derive(Clone, Copy)]
pub(in crate::execution) struct OpcodeAdmission {
    pub(in crate::execution) calls: bool,
    pub(in crate::execution) references: bool,
    pub(in crate::execution) monitors: bool,
    pub(in crate::execution) large_methods: bool,
}

pub(in crate::execution) fn error(pc: usize, kind: PrepareErrorKind) -> PrepareError {
    PrepareError { pc, kind }
}

pub(in crate::execution) fn parameter_local_slots(
    parameters: &[ValueType],
    has_receiver: bool,
) -> usize {
    parameters
        .iter()
        .map(|parameter| parameter.local_slots())
        .sum::<usize>()
        + usize::from(has_receiver)
}

pub(in crate::execution) fn verification_stack_words(stack: &[VerificationValue]) -> usize {
    stack
        .iter()
        .map(|value| usize::from(value.is_wide()) + 1)
        .sum()
}

pub(in crate::execution) fn runtime_stack_words(stack: &[Value]) -> usize {
    stack
        .iter()
        .map(|value| usize::from(value.is_wide()) + 1)
        .sum()
}

pub(in crate::execution) fn stack_group_start<T>(
    stack: &[T],
    mut words: u8,
    is_wide: impl Fn(&T) -> bool,
) -> Result<usize, PrepareErrorKind> {
    let mut start = stack.len();
    while words != 0 {
        start = start
            .checked_sub(1)
            .ok_or(PrepareErrorKind::StackUnderflow)?;
        let width = 1 + u8::from(is_wide(&stack[start]));
        words = words
            .checked_sub(width)
            .ok_or(PrepareErrorKind::TypeMismatch)?;
    }
    Ok(start)
}

pub(in crate::execution) fn apply_stack_operation<T: Copy>(
    op: Op,
    stack: &mut Vec<T>,
    is_wide: impl Fn(&T) -> bool,
) -> Result<(), PrepareErrorKind> {
    // JVM stack instructions address one- or two-word groups. A group boundary
    // may fall between values but may never split a long or double.
    let (words, beneath) = match op {
        Op::Pop | Op::Duplicate => (1, 0),
        Op::Pop2 | Op::Duplicate2 => (2, 0),
        Op::DuplicateUnder { words, beneath } => (words, beneath),
        Op::Swap => (1, 1),
        _ => unreachable!("typed stack operation"),
    };
    let top = stack_group_start(stack, words, &is_wide)?;
    let base = stack_group_start(&stack[..top], beneath, is_wide)?;
    match op {
        Op::Pop | Op::Pop2 => stack.truncate(top),
        Op::Swap => stack.swap(base, top),
        _ => {
            let copied = stack.len() - top;
            stack.extend_from_within(top..);
            if base != top {
                stack[base..].rotate_right(copied);
            }
        }
    }
    Ok(())
}

pub(in crate::execution) fn operand(
    bytes: &[u8],
    at: usize,
    offset: usize,
) -> Result<u8, PrepareError> {
    bytes
        .get(offset)
        .copied()
        .ok_or_else(|| error(at, PrepareErrorKind::TruncatedOperand))
}

pub(in crate::execution) fn branch_target(bytes: &[u8], at: usize) -> Result<usize, PrepareError> {
    let hi = operand(bytes, at, at + 1)?;
    let lo = operand(bytes, at, at + 2)?;
    let offset = i16::from_be_bytes([hi, lo]) as i32;
    let target = at as i32 + offset;
    if target < 0 || target >= bytes.len() as i32 {
        return Err(error(at, PrepareErrorKind::InvalidBranchTarget));
    }
    Ok(target as usize)
}
