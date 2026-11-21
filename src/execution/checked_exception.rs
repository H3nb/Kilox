// SPDX-License-Identifier: GPL-3.0-only
//! CLDC exception constructors and the shared Throwable detail message.

use super::*;

const GET_MESSAGE: &[u8] = b"getMessage";
const GET_MESSAGE_DESCRIPTOR: &[u8] = b"()Ljava/lang/String;";
const MESSAGE_CONSTRUCTOR: &[u8] = b"(Ljava/lang/String;)V";
const NO_SUCH_ELEMENT: &[u8] = b"java/util/NoSuchElementException";
const EMPTY_STACK: &[u8] = b"java/util/EmptyStackException";

pub(super) fn is_class(class: ClassId) -> bool {
    matches!(
        class,
        ClassId::IoException
            | ClassId::EofException
            | ClassId::UtfDataFormatException
            | ClassId::NoSuchElementException
            | ClassId::EmptyStackException
    ) || is_reflection_class(class)
}

pub(super) fn is_reflection_class(class: ClassId) -> bool {
    matches!(
        class,
        ClassId::InstantiationException | ClassId::IllegalAccessException
    )
}

pub(super) fn is_getter(name: &[u8], descriptor: &[u8]) -> bool {
    name == GET_MESSAGE && descriptor == GET_MESSAGE_DESCRIPTOR
}

pub(super) fn is_generated_getter(method: &MethodProgram) -> bool {
    method.owner == ClassId::Throwable && is_getter(&method.name, &method.descriptor)
}

pub(super) fn register(environment: &mut ClassEnvironment, classes: &[ClassFile<'_>]) {
    let no_such_element = (environment.class(ClassId::Vector).is_some()
        || form::references(classes, &[NO_SUCH_ELEMENT]))
    .then_some((
        ClassId::NoSuchElementException,
        NO_SUCH_ELEMENT,
        ClassId::RuntimeException,
    ));
    let empty_stack = (environment.class(ClassId::Stack).is_some()
        || form::references(classes, &[EMPTY_STACK]))
    .then_some((
        ClassId::EmptyStackException,
        EMPTY_STACK,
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
    .chain(empty_stack)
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
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods: [b"()V".as_slice(), MESSAGE_CONSTRUCTOR]
                .into_iter()
                .take(if id == ClassId::EmptyStackException {
                    1
                } else {
                    2
                })
                .map(|descriptor| MethodDeclaration {
                    name: b"<init>".to_vec(),
                    descriptor: descriptor.to_vec(),
                    access_flags: 0x0001,
                    program_method: None,
                })
                .collect(),
        });
    }
    environment
        .class_mut(ClassId::Throwable)
        .expect("Throwable bootstrap class")
        .methods
        .push(MethodDeclaration {
            name: GET_MESSAGE.to_vec(),
            descriptor: GET_MESSAGE_DESCRIPTOR.to_vec(),
            access_flags: 0x0001,
            program_method: None,
        });
}

fn ensure_message_field(
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    let throwable = queue
        .environment
        .class(ClassId::Throwable)
        .expect("Throwable bootstrap class");
    if let Some(&field) = throwable.instance_layout.first() {
        return Ok(field);
    }
    if queue.fields.len() >= queue.environment.bundle_limits().fields {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    queue
        .fields
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let field = queue.fields.len();
    queue.fields.push(FieldProgram {
        owner: ClassId::Throwable,
        name: b"detailMessage".to_vec(),
        descriptor: b"Ljava/lang/String;".to_vec(),
        value_type: ValueType::Reference(ClassId::String),
        constant_value: None,
        access_flags: 0x0002,
        is_static: false,
        slot: 0,
    });
    let owners = queue
        .environment
        .bootstrap
        .iter()
        .map(|class| class.id)
        .filter(|&id| queue.environment.is_throwable(id))
        .collect::<Vec<_>>();
    // The slot is VM-owned and omitted from symbolic guest field resolution.
    for id in owners {
        let class = queue
            .environment
            .class_mut(id)
            .expect("bootstrap exception");
        debug_assert!(class.instance_layout.is_empty());
        class.instance_layout.push(field);
        class.instance_field_count = 1;
    }
    rebuild_instance_layouts(queue.environment, queue.fields)?;
    Ok(field)
}

pub(super) fn enqueue(
    owner: ClassId,
    member_index: usize,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    let declaration = queue
        .environment
        .class(owner)
        .and_then(|class| class.methods.get(member_index))
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    if let Some(id) = declaration.program_method {
        return Ok(id);
    }
    let method = if owner == ClassId::Throwable {
        if !is_getter(&declaration.name, &declaration.descriptor) {
            return Err(error(pc, PrepareErrorKind::UnresolvedMethod));
        }
        let field = ensure_message_field(queue, pc)?;
        getter(field)
    } else {
        let with_message = declaration.descriptor == MESSAGE_CONSTRUCTOR;
        let parent = superclass(owner).expect("checked exception superclass");
        let superclass_constructor = if parent == ClassId::IoException {
            enqueue(parent, 0, queue, pc)?
        } else {
            queue
                .environment
                .declared_method(parent, b"<init>", b"()V")
                .and_then(|method| method.program_method)
                .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?
        };
        let mut method = bootstrap_super_constructor(owner, superclass_constructor);
        if with_message {
            let field = ensure_message_field(queue, pc)?;
            method.instructions.pop();
            method.instructions.extend([
                Instruction {
                    pc: 4,
                    op: Op::LoadReference(0),
                },
                Instruction {
                    pc: 5,
                    op: Op::LoadReference(1),
                },
                Instruction {
                    pc: 6,
                    op: Op::PutField(field, ClassId::Throwable),
                },
                Instruction {
                    pc: 9,
                    op: Op::ReturnVoid,
                },
            ]);
            method.code_len = 10;
            method.max_stack = 2;
            method.max_locals = 2;
            method
                .parameters
                .push(ValueType::Reference(ClassId::String));
            method.descriptor = MESSAGE_CONSTRUCTOR.to_vec();
        }
        method
    };
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let id = queue.methods.len();
    queue.methods.push(Some(method));
    queue
        .environment
        .class_mut(owner)
        .expect("checked exception method owner")
        .methods[member_index]
        .program_method = Some(id);
    Ok(id)
}

fn getter(field: usize) -> MethodProgram {
    MethodProgram {
        instructions: vec![
            Instruction {
                pc: 0,
                op: Op::LoadReference(0),
            },
            Instruction {
                pc: 1,
                op: Op::GetField(field, ClassId::Throwable),
            },
            Instruction {
                pc: 4,
                op: Op::ReturnReference,
            },
        ],
        code_len: 5,
        max_stack: 1,
        max_locals: 1,
        parameters: Vec::new(),
        return_type: ReturnType::Reference(ClassId::String),
        owner: ClassId::Throwable,
        access_flags: 0x0001,
        is_static: false,
        constructor: false,
        name: GET_MESSAGE.to_vec(),
        descriptor: GET_MESSAGE_DESCRIPTOR.to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    }
}
