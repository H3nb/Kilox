// SPDX-License-Identifier: GPL-3.0-only
//! CLDC 1.1 weak references backed by one inherited guest heap field.

use super::*;

const NAME: &[u8] = b"java/lang/ref/Reference";
const WEAK_NAME: &[u8] = b"java/lang/ref/WeakReference";

pub(super) fn is_class(class: ClassId) -> bool {
    matches!(class, ClassId::Reference | ClassId::WeakReference)
}

pub(super) fn is_weak_reference(environment: &ClassEnvironment, class: ClassId) -> bool {
    environment.is_class_assignable(class, ClassId::WeakReference)
}

pub fn register(environment: &mut ClassEnvironment, classes: &[ClassFile<'_>]) {
    if !references(classes, &[NAME, WEAK_NAME]) {
        return;
    }
    for (id, name, superclass, constructor, constructor_flags) in [
        (
            ClassId::Reference,
            NAME,
            ClassId::Object,
            b"()V".as_slice(),
            0,
        ),
        (
            ClassId::WeakReference,
            WEAK_NAME,
            ClassId::Reference,
            b"(Ljava/lang/Object;)V".as_slice(),
            0x0001,
        ),
    ] {
        let is_abstract = id == ClassId::Reference;
        environment.by_name.insert(name.to_vec(), id);
        environment.bootstrap.push(ClassInfo {
            id,
            name: name.to_vec(),
            access_flags: if is_abstract { 0x0401 } else { 0x0001 },
            superclass: Some(superclass),
            interfaces: Vec::new(),
            is_interface: false,
            is_abstract,
            profile_backed_fields: false,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            ref_slots: Box::default(),
            declared_fields: Vec::new(),
            methods: [
                (b"<init>".as_slice(), constructor, constructor_flags),
                (
                    b"get".as_slice(),
                    b"()Ljava/lang/Object;".as_slice(),
                    0x0001,
                ),
                (b"clear".as_slice(), b"()V".as_slice(), 0x0001),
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
}

pub(super) fn install_field(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
) -> Result<(), PrepareError> {
    if environment.class(ClassId::Reference).is_none() {
        return Ok(());
    }
    if fields.len() >= environment.bundle_limits().fields {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    fields
        .try_reserve(1)
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    let id = fields.len();
    fields.push(FieldProgram {
        owner: ClassId::Reference,
        name: b"referent".to_vec(),
        descriptor: b"Ljava/lang/Object;".to_vec(),
        value_type: ValueType::Reference(ClassId::Object),
        constant_value: None,
        access_flags: 0x0002,
        is_static: false,
        slot: 0,
    });
    let reference = environment
        .class_mut(ClassId::Reference)
        .ok_or(prepare_invariant(0, "registered Reference"))?;
    reference.declared_fields.push(id);
    for class in [ClassId::Reference, ClassId::WeakReference] {
        let class = environment
            .class_mut(class)
            .ok_or(prepare_invariant(0, "registered reference class"))?;
        class.instance_field_count = 1;
        class.instance_layout.push(id);
        class.ref_slots = Box::from([0u16]);
    }
    Ok(())
}

fn referent_field(environment: &ClassEnvironment) -> Option<usize> {
    environment
        .class(ClassId::Reference)?
        .declared_fields
        .first()
        .copied()
}

pub(super) fn referent_slot(program: &IntProgram) -> Option<usize> {
    Some(
        program
            .fields
            .get(referent_field(&program.class_environment)?)?
            .slot,
    )
}

pub(super) fn enqueue(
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
    let field = referent_field(queue.environment)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidFieldReference))?;
    let method = if declaration.name == b"<init>" {
        let parent = if owner == ClassId::WeakReference {
            enqueue(ClassId::Reference, 0, queue, pc)?
        } else {
            queue
                .environment
                .declared_method(ClassId::Object, b"<init>", b"()V")
                .and_then(|method| method.program_method)
                .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?
        };
        let mut method = bootstrap_super_constructor(owner, parent);
        method.access_flags = declaration.access_flags;
        method.descriptor = declaration.descriptor;
        if owner == ClassId::WeakReference {
            method
                .parameters
                .push(ValueType::Reference(ClassId::Object));
            method.max_locals = 2;
            method.max_stack = 2;
            let return_pc = method
                .instructions
                .pop()
                .ok_or(prepare_invariant(0, "constructor return"))?
                .pc;
            method.instructions.extend(
                [
                    Op::LoadReference(0),
                    Op::LoadReference(1),
                    Op::PutField(field, ClassId::Reference),
                    Op::ReturnVoid,
                ]
                .into_iter()
                .enumerate()
                .map(|(offset, op)| Instruction {
                    pc: return_pc + offset,
                    op,
                }),
            );
            method.code_len = return_pc + 4;
        }
        method
    } else {
        let (ops, return_type, max_stack) = match declaration.name.as_slice() {
            b"get" => (
                vec![
                    Op::LoadReference(0),
                    Op::GetField(field, ClassId::Reference),
                    Op::ReturnReference,
                ],
                ReturnType::Reference(ClassId::Object),
                1,
            ),
            b"clear" => (
                vec![
                    Op::LoadReference(0),
                    Op::PushNull,
                    Op::PutField(field, ClassId::Reference),
                    Op::ReturnVoid,
                ],
                ReturnType::Void,
                2,
            ),
            _ => return Err(error(pc, PrepareErrorKind::UnresolvedMethod)),
        };
        MethodProgram {
            code_len: ops.len(),
            instructions: ops
                .into_iter()
                .enumerate()
                .map(|(pc, op)| Instruction { pc, op })
                .collect(),
            max_stack,
            max_locals: 1,
            parameters: Vec::new(),
            return_type,
            owner,
            access_flags: declaration.access_flags,
            is_static: false,
            constructor: false,
            name: declaration.name,
            descriptor: declaration.descriptor,
            exception_handlers: Vec::new(),
            native_hook: None,
            switches: Vec::new(),
        }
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
        .ok_or(prepare_invariant(0, "registered reference class"))?
        .methods[index]
        .program_method = Some(id);
    Ok(id)
}
