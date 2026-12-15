// SPDX-License-Identifier: GPL-3.0-only
//! CLDC exception constructors and Throwable message/description methods.

use super::*;

#[path = "checked_exception/synth.rs"]
mod synth;
#[path = "checked_exception/trace.rs"]
mod trace;
#[cfg(test)]
use trace::trace_frame_length;

pub use synth::{enqueue, ensure_bootstrap_throwable_constructor};
pub use trace::{step_trace, trace_frame_allocation_need};
const GET_MESSAGE: &[u8] = b"getMessage";
const TO_STRING: &[u8] = b"toString";
const DESCRIPTION_DESCRIPTOR: &[u8] = b"()Ljava/lang/String;";
const PRINT_STACK_TRACE: &[u8] = b"printStackTrace";
const VOID_DESCRIPTOR: &[u8] = b"()V";
const MESSAGE_CONSTRUCTOR: &[u8] = b"(Ljava/lang/String;)V";
const INT_CONSTRUCTOR: &[u8] = b"(I)V";
const NO_SUCH_ELEMENT: &[u8] = b"java/util/NoSuchElementException";

pub fn is_class(class: ClassId) -> bool {
    matches!(
        class,
        ClassId::IoException
            | ClassId::EofException
            | ClassId::UtfDataFormatException
            | ClassId::NoSuchElementException
            | ClassId::SecurityException
            | ClassId::Error
            | ClassId::NoClassDefFoundError
    ) || is_reflection_class(class)
}

pub fn is_reflection_class(class: ClassId) -> bool {
    matches!(
        class,
        ClassId::InstantiationException | ClassId::IllegalAccessException
    )
}

pub fn is_getter(name: &[u8], descriptor: &[u8]) -> bool {
    name == GET_MESSAGE && descriptor == DESCRIPTION_DESCRIPTOR
}

pub fn is_dispatch_method(name: &[u8], descriptor: &[u8]) -> bool {
    (descriptor == DESCRIPTION_DESCRIPTOR && matches!(name, GET_MESSAGE | TO_STRING))
        || (name == PRINT_STACK_TRACE && descriptor == VOID_DESCRIPTOR)
}

pub fn register(
    environment: &mut ClassEnvironment,
    classes: &[ClassFile<'_>],
) -> Result<(), PrepareError> {
    register_with_security(environment, classes, false)
}

pub fn register_with_security(
    environment: &mut ClassEnvironment,
    classes: &[ClassFile<'_>],
    always_security: bool,
) -> Result<(), PrepareError> {
    let no_such_element = references(classes, &[NO_SUCH_ELEMENT]).then_some((
        ClassId::NoSuchElementException,
        NO_SUCH_ELEMENT,
        ClassId::RuntimeException,
    ));
    let security = (environment.class(ClassId::SecurityException).is_none()
        && (always_security
            || references(classes, &[b"java/lang/SecurityException"])
            || system::exit_referenced(classes)))
    .then_some((
        ClassId::SecurityException,
        b"java/lang/SecurityException".as_slice(),
        ClassId::RuntimeException,
    ));
    for (id, name, parent) in [
        (
            ClassId::IoException,
            b"java/io/IOException".as_slice(),
            ClassId::Exception,
        ),
        (
            ClassId::EofException,
            b"java/io/EOFException".as_slice(),
            ClassId::IoException,
        ),
        (
            ClassId::UtfDataFormatException,
            b"java/io/UTFDataFormatException".as_slice(),
            ClassId::IoException,
        ),
        (
            ClassId::InstantiationException,
            b"java/lang/InstantiationException".as_slice(),
            ClassId::Exception,
        ),
        (
            ClassId::IllegalAccessException,
            b"java/lang/IllegalAccessException".as_slice(),
            ClassId::Exception,
        ),
    ]
    .into_iter()
    .chain(no_such_element)
    .chain(security)
    {
        environment.by_name.insert(name.to_vec(), id);
        environment.bootstrap.push(ClassInfo {
            id,
            name: name.to_vec(),
            access_flags: 0x0001,
            superclass: Some(parent),
            interfaces: Vec::new(),
            is_interface: false,
            is_abstract: false,
            profile_backed_fields: false,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            ref_slots: Box::default(),
            declared_fields: Vec::new(),
            methods: constructors(id).collect(),
        });
    }
    for id in [ClassId::Error, ClassId::NoClassDefFoundError] {
        environment
            .class_mut(id)
            .ok_or_else(|| prepare_invariant(0, "bootstrap error"))?
            .methods
            .extend(constructors(id));
    }
    if let Some(sec) = environment.class_mut(ClassId::SecurityException) {
        if sec.methods.is_empty() {
            sec.methods.extend(constructors(ClassId::SecurityException));
        }
    }
    environment
        .class_mut(ClassId::Throwable)
        .ok_or_else(|| prepare_invariant(0, "Throwable bootstrap class"))?
        .methods
        .extend([
            MethodDeclaration {
                name: GET_MESSAGE.to_vec(),
                descriptor: DESCRIPTION_DESCRIPTOR.to_vec(),
                access_flags: 0x0001,
                program_method: None,
            },
            MethodDeclaration {
                name: TO_STRING.to_vec(),
                descriptor: DESCRIPTION_DESCRIPTOR.to_vec(),
                access_flags: 0x0001,
                program_method: None,
            },
            MethodDeclaration {
                name: PRINT_STACK_TRACE.to_vec(),
                descriptor: VOID_DESCRIPTOR.to_vec(),
                access_flags: 0x0001,
                program_method: None,
            },
        ]);
    Ok(())
}

fn constructors(_id: ClassId) -> impl Iterator<Item = MethodDeclaration> {
    [VOID_DESCRIPTOR, MESSAGE_CONSTRUCTOR]
        .into_iter()
        .map(|descriptor| MethodDeclaration {
            name: b"<init>".to_vec(),
            descriptor: descriptor.to_vec(),
            access_flags: 0x0001,
            program_method: None,
        })
}

fn ensure_message_field(
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    ensure_message_field_in(queue.environment, queue.fields, pc)
}

pub fn ensure_message_field_in(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
    pc: usize,
) -> Result<usize, PrepareError> {
    let throwable = environment
        .class(ClassId::Throwable)
        .ok_or(prepare_invariant(0, "Throwable bootstrap class"))?;
    if let Some(&field) = throwable.instance_layout.first() {
        return Ok(field);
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
        owner: ClassId::Throwable,
        name: b"detailMessage".to_vec(),
        descriptor: b"Ljava/lang/String;".to_vec(),
        value_type: ValueType::Reference(ClassId::String),
        constant_value: None,
        access_flags: 0x0002,
        is_static: false,
        slot: 0,
    });
    let owners = environment
        .bootstrap
        .iter()
        .map(|class| class.id)
        .filter(|&id| environment.is_throwable(id))
        .collect::<Vec<_>>();
    // The slot is VM-owned and omitted from symbolic guest field resolution.
    for id in owners {
        let class = environment
            .class_mut(id)
            .ok_or(prepare_invariant(0, "bootstrap exception"))?;
        debug_assert!(class.instance_layout.is_empty());
        class.instance_layout.push(field);
        class.instance_field_count = 1;
    }
    rebuild_instance_layouts(environment, fields)?;
    Ok(field)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trace_sizing_counts_modified_utf8_utf16_units() {
        assert_eq!(
            trace_frame_length(b"p/\xe2\x82\xac\xed\xa0\xbd\xed\xb8\x80", b"method", 123),
            Ok(24)
        );
    }
}
