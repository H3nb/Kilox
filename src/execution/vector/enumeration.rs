// SPDX-License-Identifier: GPL-3.0-only
//! A guest enumeration owns its position and keeps the source Vector live.

use super::*;

pub(super) const CLASS: ClassId = ClassId::VectorEnumeration;
const NAME: &[u8] = b"org/kilox/internal/VectorEnumeration";

const METHODS: [Call; 2] = [Call::HasMoreElements, Call::NextElement];

pub(in crate::execution) fn register(
    environment: &mut ClassEnvironment,
    classes: &[ClassFile<'_>],
) {
    if environment.class(super::CLASS).is_none() {
        return;
    }
    let (name, descriptor) = Call::Elements.signature();
    let referenced = classes.iter().any(|class| {
        class.constant_pool.iter().any(|entry| {
            let Constant::Methodref {
                name_and_type_index,
                ..
            } = entry
            else {
                return false;
            };
            matches!(
                class.constant_pool.get(usize::from(*name_and_type_index)),
                Some(Constant::NameAndType { name_index, descriptor_index })
                    if class.utf8_bytes(*name_index) == Some(name)
                        && class.utf8_bytes(*descriptor_index) == Some(descriptor)
            )
        })
    });
    if !referenced && !hashtable::references_enumeration(classes) {
        return;
    }
    environment.bootstrap.push(ClassInfo {
        id: CLASS,
        name: NAME.to_vec(),
        access_flags: 0x0010,
        superclass: Some(ClassId::Object),
        interfaces: vec![ClassId::Enumeration],
        is_interface: false,
        is_abstract: false,
        instance_field_count: 0,
        instance_layout: Vec::new(),
        declared_fields: Vec::new(),
        methods: METHODS
            .into_iter()
            .map(|call| {
                let (name, descriptor) = call.signature();
                MethodDeclaration {
                    name: name.to_vec(),
                    descriptor: descriptor.to_vec(),
                    access_flags: 0x0001,
                    program_method: None,
                }
            })
            .collect(),
    });
}

pub(in crate::execution) fn install_fields(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
) -> Result<(), PrepareError> {
    if environment.class(CLASS).is_none() {
        return Ok(());
    }
    let layout = [
        (
            b"vector".as_slice(),
            b"Ljava/util/Vector;".as_slice(),
            ValueType::Reference(super::CLASS),
        ),
        (b"position".as_slice(), b"I".as_slice(), ValueType::Int),
    ];
    if fields.len() + layout.len() > environment.bundle_limits().fields {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    fields
        .try_reserve(layout.len())
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    let start = fields.len();
    for (slot, (name, descriptor, value_type)) in layout.into_iter().enumerate() {
        fields.push(FieldProgram {
            owner: CLASS,
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            value_type,
            constant_value: None,
            access_flags: 0x0002,
            is_static: false,
            slot,
        });
    }
    let class = environment
        .class_mut(CLASS)
        .expect("registered enumeration");
    class.declared_fields = (start..fields.len()).collect();
    class.instance_layout.clone_from(&class.declared_fields);
    class.instance_field_count = layout.len();
    Ok(())
}

pub(super) fn build(declaration: MethodDeclaration) -> Result<MethodProgram, PrepareError> {
    let call = METHODS
        .into_iter()
        .find(|call| {
            call.signature()
                == (
                    declaration.name.as_slice(),
                    declaration.descriptor.as_slice(),
                )
        })
        .ok_or_else(|| error(0, PrepareErrorKind::UnresolvedMethod))?;
    let (ret, return_type) = if call == Call::NextElement {
        (Op::ReturnReference, ReturnType::Reference(ClassId::Object))
    } else {
        (Op::ReturnInt, ReturnType::Int)
    };
    Ok(MethodProgram {
        instructions: [Op::Vector(call), ret]
            .into_iter()
            .enumerate()
            .map(|(pc, op)| Instruction { pc, op })
            .collect(),
        code_len: 2,
        max_stack: 1,
        max_locals: 1,
        parameters: Vec::new(),
        return_type,
        owner: CLASS,
        access_flags: declaration.access_flags,
        is_static: false,
        constructor: false,
        name: declaration.name,
        descriptor: declaration.descriptor,
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    })
}

fn parts(record: &ObjectRecord) -> Option<(ObjectId, usize)> {
    let [Value::Object(vector), Value::Int(position)] = record.instance_fields()? else {
        return None;
    };
    let position = usize::try_from(*position).ok()?;
    (position <= MAX_ARRAY_ELEMENTS).then_some((*vector, position))
}

pub(in crate::execution) fn valid(record: &ObjectRecord) -> bool {
    record.class != CLASS || parts(record).is_some()
}

pub(super) fn create(machine: &mut IntMachine, vector: ObjectId) -> Result<Value, StringFault> {
    let cursor = machine.allocate_object(CLASS)?;
    let object = machine.objects.last_mut().expect("just allocated cursor");
    object
        .instance_fields_mut()
        .expect("cursor instance fields")[0] = Value::Object(vector);
    object.construction_complete = true;
    Ok(Value::Object(cursor))
}

pub(super) fn read(
    machine: &mut IntMachine,
    receiver: ObjectId,
    call: Call,
) -> Result<Value, StringFault> {
    let (vector, position) = heap_object(&machine.objects, receiver)
        .and_then(parts)
        .ok_or(ExecutionError::InvalidHeapState)?;
    let state = state(&machine.objects, vector)?;
    let has_more = position < state.len;
    if call == Call::HasMoreElements {
        return Ok(Value::Int(i32::from(has_more)));
    }
    if !has_more {
        return Err(StringFault::Guest(ClassId::NoSuchElementException));
    }
    let id = machine.vector_elements(state.data)[position];
    heap_object_mut(&mut machine.objects, receiver)
        .and_then(ObjectRecord::instance_fields_mut)
        .expect("validated cursor")[1] = Value::Int((position + 1) as i32);
    Ok(if id == ObjectId(0) {
        Value::Null
    } else {
        Value::Object(id)
    })
}
