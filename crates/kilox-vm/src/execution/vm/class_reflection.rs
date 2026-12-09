// SPDX-License-Identifier: GPL-3.0-only
//! CLDC 1.1 Class and Object.getClass, with MIDP suite resource lookup.

use super::*;
mod mirror_tags;
pub(in crate::execution) use mirror_tags::class_tag;

const CLASS_NAME: &[u8] = b"java/lang/Class";
const FACTORY: &[u8] = b"<kilox-reflective-new>";
const EMPTY_CONSTRUCTOR: &[u8] = b"()V";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum ClassCall {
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

    pub(in crate::execution) fn resolve_static(
        owner: &[u8],
        name: &[u8],
        descriptor: &[u8],
    ) -> Option<Self> {
        (owner == CLASS_NAME && Self::ForName.signature() == (name, descriptor))
            .then_some(Self::ForName)
    }

    pub(in crate::execution) fn resolve_virtual(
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
    pub(in crate::execution) fn parameters(self) -> &'static [ValueType] {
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

    pub(in crate::execution) fn result(self) -> ValueType {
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
}

mod factories;
mod runtime;

pub(in crate::execution) use factories::{
    allocation_need, ensure_field, find_class_mirror, is_class, prepare_factories,
    register_classes, represented_class, resource_path, resource_referenced,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn class_mirror_resolves_only_a_registered_type() {
        let mut environment = ClassEnvironment::bootstrap();
        register_classes(&mut environment);
        let mut mirror = ObjectRecord {
            id: ObjectId(1),
            class: ClassId::Class,
            construction_complete: true,
            throwable_trace: None,
            body: ObjectBody::Instance(vec![Value::Int(i32::from(class_tag(ClassId::Runnable)))]),
        };
        assert_eq!(
            represented_class(&environment, &mirror),
            Some(ClassId::Runnable)
        );
        assert_eq!(
            find_class_mirror(
                &environment,
                std::slice::from_ref(&mirror),
                ClassId::Runnable
            ),
            Some(mirror.id)
        );
        mirror.instance_fields_mut().unwrap()[0] = Value::Int(i32::MAX);
        assert_eq!(represented_class(&environment, &mirror), None);
    }
}
