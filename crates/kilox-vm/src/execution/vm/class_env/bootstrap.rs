// SPDX-License-Identifier: GPL-3.0-only
use super::super::*;

impl super::ClassEnvironment {
    pub(in crate::execution) fn is_bootstrap_class(&self, class: ClassId) -> bool {
        !self.is_guest_class(class)
    }

    pub(in crate::execution) fn is_guest_class(&self, class: ClassId) -> bool {
        let ClassId::User(index) = class else {
            return false;
        };
        let index = usize::from(index);
        index >= self.guest_offset && index < self.guest_offset + self.guest_class_count
    }

    /// Guest and classlib declarations follow the profile classes.
    pub(in crate::execution) fn is_bundle_class(&self, class: ClassId) -> bool {
        let ClassId::User(index) = class else {
            return false;
        };
        (self.guest_offset..self.users.len()).contains(&usize::from(index))
    }

    pub(in crate::execution) fn bundle_limits(&self) -> BundleLimits {
        let mut limits =
            BundleLimits::for_midlet(self.class(self.midp_id(MidpClass::Midlet)).is_some());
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
            let info = ClassInfo {
                id,
                name: name.to_vec(),
                access_flags: if id == ClassId::Runnable {
                    0x0601
                } else if is_array_class(id) || matches!(id, ClassId::String | ClassId::Math) {
                    0x0011
                } else {
                    0x0001
                },
                superclass,
                interfaces: Vec::new(),
                is_interface: id == ClassId::Runnable,
                is_abstract: id == ClassId::Runnable,
                profile_backed_fields: false,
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
            };
            bootstrap.push(info);
            by_name.insert(name.to_vec(), id);
        }
        let mut environment = Self {
            bootstrap,
            users: Vec::new(),
            midp_classes: Default::default(),
            profile_calls: Vec::new(),
            profile_factory: ProfileFactory::default(),
            guest_class_count: 0,
            guest_offset: 0,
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
            profile_backed_fields: false,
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
        let info = ClassInfo {
            id: ClassId::User(0),
            name: name.to_vec(),
            access_flags: 0x0001,
            superclass: Some(ClassId::Object),
            interfaces: Vec::new(),
            is_interface: false,
            is_abstract: false,
            profile_backed_fields: false,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods: Vec::new(),
        };
        environment.users.push(info);
        environment.by_name.insert(name.to_vec(), ClassId::User(0));
        environment.guest_class_count = 1;
        environment.guest_offset = 0;
        environment
    }

    pub(in crate::execution) fn enable_midlet(&mut self) {
        let name = b"javax/microedition/midlet/MIDlet".to_vec();
        self.register_midp_class(
            MidpClass::Midlet,
            ClassInfo {
                id: ClassId::Object,
                name,
                access_flags: 0x0401,
                superclass: Some(ClassId::Object),
                interfaces: Vec::new(),
                is_interface: false,
                is_abstract: true,
                profile_backed_fields: false,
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
            },
        );
    }

    pub(in crate::execution) fn enable_connection_not_found_exception(&mut self) {
        let name = http_connection::NOT_FOUND_NAME.to_vec();
        self.register_midp_class(
            MidpClass::ConnectionNotFoundException,
            ClassInfo {
                id: ClassId::Object,
                name,
                access_flags: 0x0001,
                superclass: Some(ClassId::IoException),
                interfaces: Vec::new(),
                is_interface: false,
                is_abstract: false,
                profile_backed_fields: false,
                instance_field_count: 0,
                instance_layout: Vec::new(),
                declared_fields: Vec::new(),
                methods: Vec::new(),
            },
        );
    }

    pub(in crate::execution) fn enable_midlet_state_change_exception(&mut self) {
        self.register_midp_class(
            MidpClass::MidletStateChangeException,
            ClassInfo {
                id: ClassId::Object,
                name: MIDLET_STATE_CHANGE_EXCEPTION.to_vec(),
                access_flags: 0x0001,
                superclass: Some(ClassId::Exception),
                interfaces: Vec::new(),
                is_interface: false,
                is_abstract: false,
                profile_backed_fields: false,
                instance_field_count: 0,
                instance_layout: Vec::new(),
                declared_fields: Vec::new(),
                methods: Vec::new(),
            },
        );
    }

    #[cfg(test)]
    pub(in crate::execution) fn test_environment() -> Self {
        Self::one_user_class(b"TestGuest")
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
                .chain(self.users.iter())
                .filter(|component| {
                    !checked_exception::is_class(component.id)
                        && !http_connection::is_class(component.id, &self.midp_classes)
                        && !byte_input::is_class(component.id)
                        && !class_reflection::is_class(component.id)
                        && !font::is_class(component.id, &self.midp_classes)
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
                        .filter(|class| font::is_class(class.id, &self.midp_classes)),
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
}
