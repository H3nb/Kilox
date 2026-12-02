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

pub(super) fn register(environment: &mut ClassEnvironment, classes: &[ClassFile<'_>]) {
    if !form::references(classes, &[NAME, WEAK_NAME]) {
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
            instance_field_count: 0,
            instance_layout: Vec::new(),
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
        .expect("registered Reference");
    reference.declared_fields.push(id);
    for class in [ClassId::Reference, ClassId::WeakReference] {
        let class = environment
            .class_mut(class)
            .expect("registered reference class");
        class.instance_field_count = 1;
        class.instance_layout.push(id);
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

pub(super) fn generated(method: &MethodProgram) -> bool {
    is_class(method.owner)
}

pub(super) fn valid_receiver(frame: &IntFrame, method: &MethodProgram, id: ObjectId) -> bool {
    if !generated(method) {
        return true;
    }
    let receiver = Value::Object(id);
    frame.locals.first() == Some(&Some(receiver))
        && (!matches!(
            method.instructions[frame.position].op,
            Op::GetField(..) | Op::PutField(..)
        ) || frame.stack.first() == Some(&receiver))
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
            let return_pc = method.instructions.pop().expect("constructor return").pc;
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
        .expect("registered reference class")
        .methods[index]
        .program_method = Some(id);
    Ok(id)
}

#[cfg(all(test, feature = "legacy-checkpoint"))]
mod tests {
    use super::*;

    const PROOF: &[u8] =
        include_bytes!("../../../../tests/fixtures/compiled/WeakReferenceProof.class");
    const NODE: &[u8] = include_bytes!("../../../../tests/fixtures/compiled/WeakNode.class");
    const SUBCLASS: &[u8] =
        include_bytes!("../../../../tests/fixtures/compiled/RetainedWeakReference.class");

    fn referent_id_offset(image: &[u8], program: &IntProgram) -> usize {
        let identity = program
            .checkpoint_identity
            .as_ref()
            .expect("byte-backed test program");
        let features = HeapFeatures::of(program);
        let explicit_ids = usize::from(u16::from_be_bytes([image[8], image[9]]))
            == usize::from(EXPLICIT_HEAP_FORMAT_VERSION);
        let mut reader = CheckpointReader::new(&image[CHECKPOINT_HEADER_LEN..]);
        reader.explicit_ids = explicit_ids;
        reader.floats = features.floats;
        reader.doubles = features.doubles;
        verify_program_identity(&mut reader, identity).unwrap();
        assert_eq!(reader.u8().unwrap(), 0);
        reader.u64().unwrap();
        decode_field_values(&mut reader, program.fields.len()).unwrap();
        class_init::decode(&mut reader, program).unwrap();
        let object_count = reader.u16().unwrap();
        if explicit_ids {
            reader.u64().unwrap();
        }
        let mut budget = HeapDecodeBudget::default();
        for index in 0..object_count {
            let start = reader.offset;
            let object = decode_object_record(
                &mut reader,
                index + 1,
                &program.class_environment,
                features,
                &mut budget,
            )
            .unwrap();
            if !is_weak_reference(&program.class_environment, object.class) {
                continue;
            }
            let slot = referent_slot(program).expect("Reference field layout");
            let mut record = CheckpointReader::new(&reader.bytes[start..]);
            record.explicit_ids = explicit_ids;
            record.floats = features.floats;
            record.doubles = features.doubles;
            record.object_id().unwrap();
            record.u16().unwrap();
            record.u8().unwrap();
            let field_count = record.u16().unwrap();
            assert!(slot < field_count);
            for field in 0..field_count {
                let tag_offset = record.offset;
                let value = decode_value(&mut record, false).unwrap().unwrap();
                if field == slot {
                    assert!(matches!(value, Value::Object(_)));
                    assert_eq!(record.bytes[tag_offset], 3);
                    return CHECKPOINT_HEADER_LEN + start + tag_offset + 1;
                }
            }
            panic!("weak reference object had no referent field");
        }
        panic!("checkpoint did not contain a weak reference");
    }

    #[test]
    fn restore_rejects_a_dangling_weak_referent_without_mutating_the_target() {
        let classes = [PROOF, NODE, SUBCLASS];
        let program = IntProgram::prepare_class_bundle_from_bytes(
            &classes,
            b"WeakReferenceProof",
            b"liveCheckpoint",
            b"()I",
        )
        .unwrap();
        let mut source = IntMachine::new(program.clone());
        for _ in 0..4_000 {
            if source.static_field(b"liveReady", b"I") == Some(Value::Int(1)) {
                break;
            }
            assert!(matches!(
                source.step(),
                Step::Advanced { .. } | Step::GarbageCollected { .. }
            ));
        }
        assert_eq!(source.static_field(b"liveReady", b"I"), Some(Value::Int(1)));
        let mut image = source.checkpoint().unwrap();
        let id_offset = referent_id_offset(&image, &program);
        if usize::from(u16::from_be_bytes([image[8], image[9]]))
            == usize::from(EXPLICIT_HEAP_FORMAT_VERSION)
        {
            image[id_offset..id_offset + 8].copy_from_slice(&u64::MAX.to_be_bytes());
        } else {
            image[id_offset..id_offset + 2].copy_from_slice(&u16::MAX.to_be_bytes());
        }
        let checksum = crc32_parts(&image[..16], &image[CHECKPOINT_HEADER_LEN..]);
        image[16..20].copy_from_slice(&checksum.to_be_bytes());

        let mut target = IntMachine::new(program);
        let before = target.checkpoint().unwrap();
        assert_eq!(
            target.restore_checkpoint(&image),
            Err(CheckpointError::InvalidObjectGraph)
        );
        assert_eq!(target.checkpoint().unwrap(), before);
    }
}
