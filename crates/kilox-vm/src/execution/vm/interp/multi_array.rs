// SPDX-License-Identifier: GPL-3.0-only
//! Closed-bundle array types and transactional allocation for multianewarray.

use super::*;
use std::collections::BTreeSet;

// Class-mirror tags reserve 4,096 typed array identities.
const MAX_TYPED_ARRAY_CLASSES: usize = 0x1000;

pub(super) fn rank(descriptor: &[u8]) -> usize {
    descriptor.iter().take_while(|&&byte| byte == b'[').count()
}

pub(super) fn descriptor_len(descriptor: &[u8]) -> Option<usize> {
    let rank = rank(descriptor);
    if rank == 0 || rank > usize::from(u8::MAX) {
        return None;
    }
    match *descriptor.get(rank)? {
        b'L' => descriptor[rank + 1..]
            .iter()
            .position(|&byte| byte == b';')
            .filter(|&length| length != 0)
            .map(|length| rank + length + 2),
        b'B' | b'C' | b'D' | b'F' | b'I' | b'J' | b'S' | b'Z' => Some(rank + 1),
        _ => None,
    }
}

impl ClassEnvironment {
    pub(super) fn enable_descriptor_arrays(
        &mut self,
        classes: &[ClassFile<'_>],
    ) -> Result<(), PrepareError> {
        for class in classes {
            let mut names = BTreeSet::new();
            let mut signatures = BTreeSet::new();
            for entry in &class.constant_pool {
                match entry {
                    Constant::Class { name_index } => {
                        names.insert(*name_index);
                    }
                    Constant::NameAndType {
                        descriptor_index, ..
                    } => {
                        signatures.insert(*descriptor_index);
                    }
                    _ => {}
                }
            }
            for index in names {
                if let Some(name) = class
                    .utf8_bytes(index)
                    .filter(|name| descriptor_len(name) == Some(name.len()))
                {
                    self.register_nested_descriptor(name, false)?;
                }
            }
            signatures.extend(
                class
                    .fields
                    .iter()
                    .chain(&class.methods)
                    .map(|member| member.descriptor_index),
            );
            for index in signatures {
                if let Some(descriptor) = class.utf8_bytes(index) {
                    self.register_signature_arrays(descriptor)?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn prepare_anewarray(
        &mut self,
        component: ClassId,
        name: &[u8],
    ) -> Result<Option<ClassId>, PrepareError> {
        if is_array_class(component) && rank(name) < usize::from(u8::MAX) {
            self.register_nested_descriptor(name, true)?;
        } else if !is_array_class(component) && self.reference_array_of(component).is_none() {
            self.append_reference_array(component)?;
        }
        Ok(self.reference_array_of(component))
    }

    fn register_signature_arrays(&mut self, mut descriptor: &[u8]) -> Result<(), PrepareError> {
        if !descriptor.starts_with(b"(") {
            if descriptor_len(descriptor) == Some(descriptor.len()) {
                self.register_nested_descriptor(descriptor, false)?;
            }
            return Ok(());
        }
        while let Some(start) = descriptor.iter().position(|&byte| byte == b'[') {
            descriptor = &descriptor[start..];
            let Some(length) = descriptor_len(descriptor) else {
                break;
            };
            self.register_nested_descriptor(&descriptor[..length], false)?;
            descriptor = &descriptor[length..];
        }
        Ok(())
    }

    fn register_nested_descriptor(
        &mut self,
        descriptor: &[u8],
        component_of_anewarray: bool,
    ) -> Result<(), PrepareError> {
        let rank = rank(descriptor);
        let (leaf, layers) = if descriptor[rank] == b'L' {
            (&descriptor[rank + 1..descriptor.len() - 1], rank)
        } else {
            (&descriptor[rank - 1..], rank - 1)
        };
        let layers = layers + usize::from(component_of_anewarray);
        let Some(mut leaf) = self.id_for_name(leaf) else {
            return Ok(());
        };
        // Register the array types needed as covariant join points in the verifier.
        loop {
            let mut component = leaf;
            let mut created = false;
            for _ in 0..layers {
                component = if let Some(array) = self.reference_array_of(component) {
                    array
                } else {
                    created = true;
                    self.append_reference_array(component)?
                };
            }
            if !created || leaf == ClassId::Object {
                return Ok(());
            }
            leaf = self
                .class(leaf)
                .and_then(|info| info.superclass)
                .unwrap_or(ClassId::Object);
        }
    }

    fn append_reference_array(&mut self, component: ClassId) -> Result<ClassId, PrepareError> {
        if self.typed_arrays.len() == MAX_TYPED_ARRAY_CLASSES {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("typed array class limit"),
            ));
        }
        let id = ClassId::TypedArray(self.typed_arrays.len() as u16);
        let component_info = self
            .class(component)
            .ok_or(prepare_invariant(0, "known array component"))?;
        let name_length = reference_array_name_len(component_info);
        let name_bytes = self
            .nested_array_name_bytes
            .checked_add(name_length)
            .filter(|&bytes| bytes <= self.bundle_limits().class_bytes)
            .ok_or_else(|| {
                error(
                    0,
                    PrepareErrorKind::UnsupportedMethod("nested array descriptor byte limit"),
                )
            })?;
        let info = reference_array_info(id, component_info);
        self.by_name.insert(info.name.clone(), id);
        self.arrays_by_component.insert(component, id);
        self.typed_arrays.push((info, component));
        self.nested_array_name_bytes = name_bytes;
        Ok(id)
    }
}

fn reference_array_name_len(component: &ClassInfo) -> usize {
    component.name.len() + if is_array_class(component.id) { 1 } else { 3 }
}

pub(super) fn reference_array_info(id: ClassId, component: &ClassInfo) -> ClassInfo {
    let mut name = Vec::with_capacity(reference_array_name_len(component));
    if is_array_class(component.id) {
        name.push(b'[');
        name.extend_from_slice(&component.name);
    } else {
        name.extend_from_slice(b"[L");
        name.extend_from_slice(&component.name);
        name.push(b';');
    }
    ClassInfo {
        id,
        name,
        access_flags: 0x0010 | (component.access_flags & 0x0001),
        superclass: Some(ClassId::Object),
        interfaces: Vec::new(),
        is_interface: false,
        is_abstract: false,
        profile_backed_fields: false,
        instance_field_count: 0,
        instance_layout: Vec::new(),
        ref_slots: Box::default(),
        declared_fields: Vec::new(),
        methods: Vec::new(),
    }
}

fn length(count: Value) -> i32 {
    match count {
        Value::Int(count) => count,
        _ => unreachable!("verified array size"),
    }
}

pub(super) fn plan(
    environment: &ClassEnvironment,
    mut class: ClassId,
    counts: &[Value],
    heap_limits: MidletHeapLimits,
) -> Result<Option<(usize, usize)>, ExecutionError> {
    if counts.iter().any(|&count| length(count) < 0) {
        return Ok(None);
    }
    let mut arrays_at_level = 1usize;
    let mut objects = 0usize;
    let mut bytes = 0usize;
    for (dimension, &count) in counts.iter().enumerate() {
        let length = length(count) as usize;
        let kind = ArrayKind::of_class(class)
            .ok_or(ExecutionError::InternalInvariant("verified array class"))?;
        if length > kind.element_limit(heap_limits) {
            return Err(ExecutionError::ArrayLimitExceeded);
        }
        objects = objects
            .checked_add(arrays_at_level)
            .filter(|count| *count <= heap_limits.object_records)
            .ok_or(ExecutionError::ObjectLimitExceeded)?;
        let has_children = dimension + 1 < counts.len();
        let elements = arrays_at_level
            .checked_mul(length)
            .ok_or(ExecutionError::ArrayLimitExceeded)?;
        let dimension_bytes = elements
            .checked_mul(kind.element_bytes())
            .ok_or(ExecutionError::ArrayLimitExceeded)?;
        bytes = bytes
            .checked_add(dimension_bytes)
            .filter(|total| *total <= heap_limits.array_bytes)
            .ok_or(ExecutionError::ArrayLimitExceeded)?;
        if elements == 0 || !has_children {
            break;
        }
        if elements > heap_limits.object_records {
            return Err(ExecutionError::ObjectLimitExceeded);
        }
        arrays_at_level = elements;
        class = environment
            .reference_component(class)
            .ok_or(ExecutionError::InternalInvariant("verified array rank"))?;
    }
    Ok(Some((objects, bytes)))
}

pub(super) fn zeroed_body(kind: ArrayKind, length: usize) -> Result<ObjectBody, ExecutionError> {
    fn zeroed<T: Copy>(length: usize, zero: T) -> Result<Box<[T]>, ExecutionError> {
        let mut elements = Vec::new();
        elements
            .try_reserve_exact(length)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        elements.resize(length, zero);
        Ok(elements.into_boxed_slice())
    }
    Ok(match kind {
        ArrayKind::Int => ObjectBody::IntArray(zeroed(length, 0)?),
        ArrayKind::Byte => ObjectBody::ByteArray(zeroed(length, 0)?),
        ArrayKind::Boolean => ObjectBody::BooleanArray(zeroed(length, false)?),
        ArrayKind::Char => ObjectBody::CharArray(zeroed(length, 0)?),
        ArrayKind::Short => ObjectBody::ShortArray(zeroed(length, 0)?),
        ArrayKind::Long => ObjectBody::LongArray(zeroed(length, 0)?),
        ArrayKind::Float => ObjectBody::FloatArray(zeroed(length, 0)?),
        ArrayKind::Double => ObjectBody::DoubleArray(zeroed(length, 0)?),
        ArrayKind::Reference => ObjectBody::ReferenceArray(zeroed(length, ObjectId(0))?),
    })
}

impl IntMachine {
    pub(super) fn allocate_multi_array(
        &mut self,
        frame: usize,
        class: ClassId,
        dimensions: usize,
    ) -> Result<Option<ObjectId>, ExecutionError> {
        let mut counts_buf = [Value::Null; 255];
        self.frame_stack_args(frame, dimensions, &mut counts_buf)?;
        let counts = &counts_buf[..dimensions];
        let environment = &self.program.class_environment;
        let Some((object_count, bytes)) = plan(environment, class, counts, self.heap_limits)?
        else {
            return Ok(None);
        };
        if self
            .objects
            .len()
            .checked_add(object_count)
            .is_none_or(|total| total > self.heap_limits.object_records)
        {
            return Err(ExecutionError::ObjectLimitExceeded);
        }
        if gc::under_pressure(
            self,
            gc::AllocationNeed::ArrayBatch {
                objects: object_count,
                bytes,
            },
        ) {
            return Err(ExecutionError::ArrayLimitExceeded);
        }
        let first_id = self.next_object_id;
        let next_id = first_id
            .checked_add(object_count as u64)
            .ok_or(ExecutionError::ObjectIdExhausted)?;
        let mut staged = Vec::new();
        staged
            .try_reserve_exact(object_count)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        let root = stage_tree(&mut staged, first_id, class, counts, environment)?;
        debug_assert_eq!(staged.len(), object_count);
        self.objects
            .try_reserve(object_count)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        self.objects.extend(staged);
        self.fixed_array_bytes += bytes;
        self.next_object_id = next_id;
        Ok(Some(root))
    }
}

fn stage_tree(
    records: &mut Vec<ObjectRecord>,
    first_id: u64,
    class: ClassId,
    counts: &[Value],
    environment: &ClassEnvironment,
) -> Result<ObjectId, ExecutionError> {
    let (&count, inner) = counts
        .split_first()
        .ok_or(ExecutionError::InternalInvariant("verified dimensions"))?;
    let length = length(count) as usize;
    let kind = ArrayKind::of_class(class)
        .ok_or(ExecutionError::InternalInvariant("verified array class"))?;
    let index = records.len();
    let id = ObjectId(first_id + index as u64);
    records.push(ObjectRecord {
        id,
        class,
        construction_complete: true,
        throwable_trace: None,
        body: zeroed_body(kind, length)?,
    });
    if !inner.is_empty() && length != 0 {
        let component = environment
            .reference_component(class)
            .ok_or(ExecutionError::InternalInvariant("verified array rank"))?;
        for element in 0..length {
            let child = stage_tree(records, first_id, component, inner, environment)?;
            let ObjectBody::ReferenceArray(values) = &mut records[index].body else {
                unreachable!("verified array rank");
            };
            values[element] = child;
        }
    }
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn over_budget_tree_leaves_counts_heap_and_next_id_unchanged() {
        let bytes = include_bytes!("../../../../../../tests/fixtures/compiled/MinimalClass.class");
        let fixture = parse_class(bytes).unwrap();
        let mut program = IntProgram::prepare(&fixture, b"answer").unwrap();
        let environment = &mut program.class_environment;
        environment
            .register_nested_descriptor(b"[[S", false)
            .unwrap();
        let target = environment.id_for_name(b"[[S").unwrap();
        let mut vm = IntMachine::new(program);
        for (counts, error) in [
            ([64, 1], ExecutionError::ObjectLimitExceeded),
            ([16, 131_072], ExecutionError::ArrayLimitExceeded),
        ] {
            let operands = counts.map(Value::Int);
            vm.frames[0].sp = vm.frames[0].stack_base;
            for operand in operands {
                vm.thread_stack
                    .push_value(&mut vm.frames[0], operand)
                    .unwrap();
            }
            assert_eq!(vm.allocate_multi_array(0, target, 2), Err(error));
            assert_eq!(vm.operand_stack(), operands);
            assert!(vm.objects.is_empty());
            assert_eq!(vm.next_object_id, 1);
        }
    }

    #[test]
    fn nested_descriptor_budget_rejects_new_names_at_the_limit() {
        let mut environment = ClassEnvironment::bootstrap();
        environment.nested_array_name_bytes = environment.bundle_limits().class_bytes;
        let result = environment.register_nested_descriptor(b"[[I", false);
        assert!(matches!(
            result,
            Err(PrepareError {
                kind: PrepareErrorKind::UnsupportedMethod("nested array descriptor byte limit"),
                ..
            })
        ));
        assert!(environment.id_for_name(b"[[I").is_none());
    }
}
