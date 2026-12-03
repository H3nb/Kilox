// SPDX-License-Identifier: GPL-3.0-only
//! Callback programs for building RMS enumeration indexes.
//! Their instruction positions and local slots are part of legacy restore.

use super::*;

const FACTORY_DESCRIPTOR: &[u8] = b"(Ljavax/microedition/rms/RecordStore;Ljavax/microedition/rms/RecordFilter;Ljavax/microedition/rms/RecordComparator;Z)Ljavax/microedition/rms/RecordEnumeration;";
const INDEX_LOCAL: usize = 5;
const REBUILD_INDEX_LOCAL: usize = 2;
const REBUILD_COMPARISON_LOCAL: usize = 3;
const COMPARISON_LOCAL: usize = 6;

#[cfg(feature = "legacy-checkpoint")]
pub(in crate::execution) fn generated(method: &MethodProgram) -> bool {
    (method.owner == ClassId::RecordStore && method.name == FACTORY_NAME)
        || (method.owner == ClassId::RecordEnumerationImpl && !method.constructor)
}

#[cfg(feature = "legacy-checkpoint")]
pub(in crate::execution) fn resumable_frame(method: &MethodProgram) -> bool {
    method.owner == ClassId::RecordStore && method.name == FACTORY_NAME
        || method.owner == ClassId::RecordEnumerationImpl
}

pub(in crate::execution) fn enqueue_factory(
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    if let Some(id) = queue.methods.iter().position(|method| {
        method.as_ref().is_some_and(|method| {
            method.owner == ClassId::RecordStore && method.name == FACTORY_NAME
        })
    }) {
        return Ok(id);
    }
    let filter = byte_io::virtual_site(queue, ClassId::RecordFilter, b"matches", b"([B)Z", pc)?;
    let comparator =
        byte_io::virtual_site(queue, ClassId::RecordComparator, b"compare", b"([B[B)I", pc)?;
    enqueue_rebuild(queue, pc)?;
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let id = queue.methods.len();
    queue
        .methods
        .push(Some(build_index_method(IndexProgramSpec {
            owner: ClassId::RecordStore,
            name: FACTORY_NAME,
            descriptor: FACTORY_DESCRIPTOR,
            is_static: true,
            parameters: &[
                ValueType::Reference(ClassId::RecordStore),
                ValueType::Reference(ClassId::RecordFilter),
                ValueType::Reference(ClassId::RecordComparator),
                ValueType::Int,
            ],
            return_type: ReturnType::Reference(ClassId::RecordEnumeration),
            filter_site: filter,
            comparator_site: comparator,
            rebuilding: false,
        })));
    Ok(id)
}

pub(in crate::execution) fn enqueue_builtin(
    index: usize,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    let declaration = queue
        .environment
        .class(ClassId::RecordEnumerationImpl)
        .and_then(|class| class.methods.get(index))
        .cloned()
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    if let Some(id) = declaration.program_method {
        return Ok(id);
    }
    let call = Call::resolve(&declaration.name, &declaration.descriptor)
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    if call == Call::KeepUpdated {
        enqueue_rebuild(queue, pc)?;
    }
    let method = if call == Call::Rebuild {
        let filter = byte_io::virtual_site(queue, ClassId::RecordFilter, b"matches", b"([B)Z", pc)?;
        let comparator =
            byte_io::virtual_site(queue, ClassId::RecordComparator, b"compare", b"([B[B)I", pc)?;
        build_index_method(IndexProgramSpec {
            owner: ClassId::RecordEnumerationImpl,
            name: &declaration.name,
            descriptor: &declaration.descriptor,
            is_static: false,
            parameters: &[],
            return_type: ReturnType::Void,
            filter_site: filter,
            comparator_site: comparator,
            rebuilding: true,
        })
    } else {
        build_native_method(&declaration, call)
    };
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let id = queue.methods.len();
    queue.methods.push(Some(method));
    queue
        .environment
        .class_mut(ClassId::RecordEnumerationImpl)
        .expect("registered enumeration implementation")
        .methods[index]
        .program_method = Some(id);
    Ok(id)
}

fn enqueue_rebuild(
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    let method_index = queue
        .environment
        .class(ClassId::RecordEnumerationImpl)
        .and_then(|class| {
            class
                .methods
                .iter()
                .position(|method| method.name == b"rebuild" && method.descriptor == b"()V")
        })
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    enqueue_builtin(method_index, queue, pc)
}

fn build_native_method(declaration: &MethodDeclaration, call: Call) -> MethodProgram {
    let (parameters, return_type) = method_types(call);
    let return_op = match return_type {
        ReturnType::Void => Op::ReturnVoid,
        ReturnType::Int => Op::ReturnInt,
        ReturnType::Reference(_) => Op::ReturnReference,
        ReturnType::Long => Op::ReturnLong,
        ReturnType::Float => Op::ReturnFloat,
        ReturnType::Double => Op::ReturnDouble,
    };
    let mut ops = vec![Op::LoadReference(0)];
    let mut local = 1;
    for parameter in &parameters {
        ops.push(match parameter {
            ValueType::Int => Op::LoadInt(local),
            ValueType::Long => Op::LoadLong(local),
            ValueType::Float => Op::LoadFloat(local),
            ValueType::Double => Op::LoadDouble(local),
            ValueType::Reference(_) => Op::LoadReference(local),
        });
        local += parameter.local_slots();
    }
    ops.push(Op::RmsEnumeration(call));
    if call == Call::KeepUpdated {
        ops.push(Op::RmsEnumeration(Call::ContinueRefresh));
    }
    ops.push(return_op);
    let instructions = ops
        .into_iter()
        .enumerate()
        .map(|(pc, op)| Instruction { pc, op })
        .collect::<Vec<_>>();
    MethodProgram {
        code_len: instructions.len(),
        instructions,
        max_stack: 4,
        max_locals: parameters.len() + 1,
        parameters,
        return_type,
        owner: ClassId::RecordEnumerationImpl,
        access_flags: declaration.access_flags,
        is_static: false,
        constructor: false,
        name: declaration.name.clone(),
        descriptor: declaration.descriptor.clone(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    }
}

fn method_types(call: Call) -> (Vec<ValueType>, ReturnType) {
    let (parameters, result) = match call {
        Call::Destroy => (&[][..], None),
        Call::HasNext | Call::HasPrevious | Call::IsKeptUpdated => (&[][..], Some(ValueType::Int)),
        Call::KeepUpdated => (&[ValueType::Int][..], None),
        Call::NextRecord | Call::PreviousRecord => {
            (&[][..], Some(ValueType::Reference(ClassId::ByteArray)))
        }
        Call::NextRecordId | Call::PreviousRecordId | Call::NumRecords => {
            (&[][..], Some(ValueType::Int))
        }
        Call::Reset => (&[][..], None),
        _ => unreachable!("internal enumeration operation is not a public method"),
    };
    (
        parameters.to_vec(),
        result.map_or(ReturnType::Void, |value| match value {
            ValueType::Int => ReturnType::Int,
            ValueType::Reference(class) => ReturnType::Reference(class),
            _ => unreachable!("enumeration method result"),
        }),
    )
}

struct IndexProgramSpec<'a> {
    owner: ClassId,
    name: &'a [u8],
    descriptor: &'a [u8],
    is_static: bool,
    parameters: &'a [ValueType],
    return_type: ReturnType,
    filter_site: usize,
    comparator_site: usize,
    rebuilding: bool,
}

fn build_index_method(spec: IndexProgramSpec<'_>) -> MethodProgram {
    let IndexProgramSpec {
        owner,
        name,
        descriptor,
        is_static,
        parameters,
        return_type,
        filter_site,
        comparator_site,
        rebuilding,
    } = spec;
    let mut ops = Vec::new();
    if rebuilding {
        ops.extend([
            Op::LoadReference(REBUILD_TARGET_LOCAL),
            Op::RmsEnumeration(Call::BeginRebuild),
            Op::StoreReference(REBUILD_ENUMERATION_LOCAL),
            Op::LoadReference(REBUILD_ENUMERATION_LOCAL),
            Op::RmsEnumeration(Call::GetFilter),
            Op::StoreReference(4),
            Op::LoadReference(REBUILD_ENUMERATION_LOCAL),
            Op::RmsEnumeration(Call::GetComparator),
            Op::StoreReference(5),
            Op::Push(0),
            Op::StoreInt(REBUILD_INDEX_LOCAL),
        ]);
    } else {
        ops.extend([
            Op::LoadReference(0),
            Op::LoadReference(1),
            Op::LoadReference(2),
            Op::LoadInt(3),
            Op::RmsEnumeration(Call::Begin),
            Op::StoreReference(ENUMERATION_LOCAL),
            Op::Push(0),
            Op::StoreInt(INDEX_LOCAL),
        ]);
    }
    let enumeration_local = if rebuilding {
        REBUILD_ENUMERATION_LOCAL
    } else {
        ENUMERATION_LOCAL
    };
    let index_local = if rebuilding {
        REBUILD_INDEX_LOCAL
    } else {
        INDEX_LOCAL
    };
    let comparison_local = if rebuilding {
        REBUILD_COMPARISON_LOCAL
    } else {
        COMPARISON_LOCAL
    };
    let filter_local = if rebuilding { 4 } else { 1 };
    let comparator_local = if rebuilding { 5 } else { 2 };

    let filter_done_branch = ops.len();
    ops.extend([
        Op::LoadReference(filter_local),
        Op::NullBranch(true, 0),
        Op::LoadInt(index_local),
        Op::LoadReference(enumeration_local),
        Op::RmsEnumeration(Call::CandidateCount),
        Op::CompareBranch(Comparison::GreaterOrEqual, 0),
        Op::LoadReference(filter_local),
        Op::LoadReference(enumeration_local),
        Op::LoadInt(index_local),
        Op::RmsEnumeration(Call::CandidateData),
        Op::CallInstance(filter_site),
        Op::ZeroBranch(Comparison::Equal, 0),
        Op::Increment(index_local, 1),
        Op::Goto(filter_done_branch + 2),
        Op::LoadReference(enumeration_local),
        Op::LoadInt(index_local),
        Op::RmsEnumeration(Call::RemoveCandidate),
        Op::Goto(filter_done_branch + 2),
    ]);
    let filter_end = ops.len();
    patch_branch(&mut ops, filter_done_branch + 1, filter_end);
    patch_branch(&mut ops, filter_done_branch + 5, filter_end);
    patch_branch(&mut ops, filter_done_branch + 11, filter_done_branch + 14);

    let sort_done = ops.len();
    ops.extend([
        Op::LoadReference(comparator_local),
        Op::NullBranch(true, 0),
        Op::Push(1),
        Op::StoreInt(index_local),
    ]);
    let outer_loop = ops.len();
    ops.extend([
        Op::LoadInt(index_local),
        Op::LoadReference(enumeration_local),
        Op::RmsEnumeration(Call::CandidateCount),
        Op::CompareBranch(Comparison::GreaterOrEqual, 0),
        Op::LoadInt(index_local),
        Op::StoreInt(comparison_local),
    ]);
    let inner_loop = ops.len();
    ops.extend([
        Op::LoadInt(comparison_local),
        Op::Push(0),
        Op::CompareBranch(Comparison::LessOrEqual, 0),
        Op::LoadReference(comparator_local),
        Op::LoadReference(enumeration_local),
        Op::LoadInt(comparison_local),
        Op::RmsEnumeration(Call::CandidateData),
        Op::LoadReference(enumeration_local),
        Op::LoadInt(comparison_local),
        Op::Push(1),
        Op::Subtract,
        Op::RmsEnumeration(Call::CandidateData),
        Op::CallInstance(comparator_site),
        Op::StoreInt(if rebuilding { 6 } else { 7 }),
        Op::LoadInt(if rebuilding { 6 } else { 7 }),
        Op::ZeroBranch(Comparison::Less, 0),
        Op::Goto(0),
        Op::LoadReference(enumeration_local),
        Op::LoadInt(comparison_local),
        Op::LoadInt(comparison_local),
        Op::Push(1),
        Op::Subtract,
        Op::RmsEnumeration(Call::SwapCandidates),
        Op::Increment(comparison_local, -1),
        Op::Goto(inner_loop),
    ]);
    let next_outer = ops.len();
    ops.extend([Op::Increment(index_local, 1), Op::Goto(outer_loop)]);
    let finalize = ops.len();
    ops.extend([
        Op::LoadReference(enumeration_local),
        Op::RmsEnumeration(Call::Finish),
        Op::RmsEnumeration(Call::ContinueRefresh),
    ]);
    if rebuilding {
        ops.push(Op::ReturnVoid);
    } else {
        ops.extend([
            Op::LoadReference(enumeration_local),
            match return_type {
                ReturnType::Reference(_) => Op::ReturnReference,
                _ => unreachable!("enumeration factory result"),
            },
        ]);
    }
    patch_branch(&mut ops, sort_done + 1, finalize);
    patch_branch(&mut ops, outer_loop + 3, finalize);
    patch_branch(&mut ops, inner_loop + 2, next_outer);
    patch_branch(&mut ops, inner_loop + 15, inner_loop + 17);
    patch_branch(&mut ops, inner_loop + 16, next_outer);
    MethodProgram {
        code_len: ops.len(),
        instructions: ops
            .into_iter()
            .enumerate()
            .map(|(pc, op)| Instruction { pc, op })
            .collect(),
        max_stack: 6,
        max_locals: if rebuilding { 7 } else { 8 },
        parameters: parameters.to_vec(),
        return_type,
        owner,
        access_flags: if is_static { 0x100a } else { 0x0001 },
        is_static,
        constructor: false,
        name: name.to_vec(),
        descriptor: descriptor.to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    }
}

fn patch_branch(ops: &mut [Op], at: usize, destination: usize) {
    match &mut ops[at] {
        Op::CompareBranch(_, target)
        | Op::ZeroBranch(_, target)
        | Op::NullBranch(_, target)
        | Op::Goto(target) => {
            *target = destination;
        }
        _ => unreachable!("index builder branch"),
    }
}
