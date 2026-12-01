// SPDX-License-Identifier: GPL-3.0-only
//! MIDP RecordEnumeration snapshots and callback-driven index refreshes.

use super::*;
use crate::records::{RecordError, SessionRecords};

const FILTER_NAME: &[u8] = b"javax/microedition/rms/RecordFilter";
const COMPARATOR_NAME: &[u8] = b"javax/microedition/rms/RecordComparator";
const ENUMERATION_NAME: &[u8] = b"javax/microedition/rms/RecordEnumeration";
const IMPLEMENTATION_NAME: &[u8] = b"kilox/internal/RecordEnumerationImpl";
const FACTORY_NAME: &[u8] = b"$enumerateRecords";
const FACTORY_DESCRIPTOR: &[u8] = b"(Ljavax/microedition/rms/RecordStore;Ljavax/microedition/rms/RecordFilter;Ljavax/microedition/rms/RecordComparator;Z)Ljavax/microedition/rms/RecordEnumeration;";
const MAX_RECORDS: usize = crate::records::MAX_RECORDS;
const MAX_RECORD_BYTES: usize = crate::records::MAX_RECORD_BYTES;
const MAX_CAPTURE_BYTES: usize = crate::records::MAX_PAYLOAD_BYTES;
const ENUMERATION_LOCAL: usize = 4;
const INDEX_LOCAL: usize = 5;
const REBUILD_TARGET_LOCAL: usize = 0;
const REBUILD_ENUMERATION_LOCAL: usize = 1;
const REBUILD_INDEX_LOCAL: usize = 2;
const REBUILD_COMPARISON_LOCAL: usize = 3;
const COMPARISON_LOCAL: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SnapshotRecord {
    id: u32,
    data: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cursor {
    Initial,
    Between(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Index {
    Building(Vec<SnapshotRecord>),
    Ready(Vec<u32>),
    Destroyed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct State {
    store: ObjectId,
    filter: Option<ObjectId>,
    comparator: Option<ObjectId>,
    rebuild_target: Option<ObjectId>,
    keep_updated: bool,
    revision: u64,
    indexed_revision: u64,
    build_revision: u64,
    preserve_cursor: bool,
    index: Index,
    cursor: Cursor,
}

#[cfg(test)]
pub(super) fn checkpoint_test_state(store: ObjectId) -> State {
    State {
        store,
        filter: None,
        comparator: None,
        rebuild_target: None,
        keep_updated: false,
        revision: 0,
        indexed_revision: 0,
        build_revision: 0,
        preserve_cursor: false,
        index: Index::Ready(Vec::new()),
        cursor: Cursor::Initial,
    }
}

struct BuilderRequest {
    store: ObjectId,
    filter: Option<ObjectId>,
    comparator: Option<ObjectId>,
    rebuild_target: Option<ObjectId>,
    keep_updated: bool,
    build_revision: u64,
    preserve_cursor: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Call {
    Begin,
    BeginRebuild,
    GetFilter,
    GetComparator,
    CandidateCount,
    CandidateData,
    ContinueRefresh,
    RemoveCandidate,
    SwapCandidates,
    Finish,
    Destroy,
    HasNext,
    HasPrevious,
    IsKeptUpdated,
    KeepUpdated,
    NextRecord,
    NextRecordId,
    NumRecords,
    PreviousRecord,
    PreviousRecordId,
    Rebuild,
    Reset,
}

impl Call {
    fn signature(self) -> Option<(&'static [u8], &'static [u8])> {
        Some(match self {
            Self::Destroy => (b"destroy", b"()V"),
            Self::HasNext => (b"hasNextElement", b"()Z"),
            Self::HasPrevious => (b"hasPreviousElement", b"()Z"),
            Self::IsKeptUpdated => (b"isKeptUpdated", b"()Z"),
            Self::KeepUpdated => (b"keepUpdated", b"(Z)V"),
            Self::NextRecord => (b"nextRecord", b"()[B"),
            Self::NextRecordId => (b"nextRecordId", b"()I"),
            Self::NumRecords => (b"numRecords", b"()I"),
            Self::PreviousRecord => (b"previousRecord", b"()[B"),
            Self::PreviousRecordId => (b"previousRecordId", b"()I"),
            Self::Rebuild => (b"rebuild", b"()V"),
            Self::Reset => (b"reset", b"()V"),
            _ => return None,
        })
    }

    fn resolve(name: &[u8], descriptor: &[u8]) -> Option<Self> {
        [
            Self::Destroy,
            Self::HasNext,
            Self::HasPrevious,
            Self::IsKeptUpdated,
            Self::KeepUpdated,
            Self::NextRecord,
            Self::NextRecordId,
            Self::NumRecords,
            Self::PreviousRecord,
            Self::PreviousRecordId,
            Self::Rebuild,
            Self::Reset,
        ]
        .into_iter()
        .find(|call| call.signature() == Some((name, descriptor)))
    }

    pub(super) fn is_static(self) -> bool {
        matches!(
            self,
            Self::Begin | Self::BeginRebuild | Self::ContinueRefresh
        )
    }

    pub(super) fn receiver(self) -> ValueType {
        ValueType::Reference(ClassId::RecordEnumerationImpl)
    }

    pub(super) fn parameters(self) -> &'static [ValueType] {
        use ValueType::{Int, Reference};
        match self {
            Self::Begin => &[
                Reference(ClassId::RecordStore),
                Reference(ClassId::RecordFilter),
                Reference(ClassId::RecordComparator),
                Int,
            ],
            Self::BeginRebuild => &[Reference(ClassId::RecordEnumerationImpl)],
            Self::GetFilter
            | Self::GetComparator
            | Self::CandidateCount
            | Self::ContinueRefresh
            | Self::Finish
            | Self::Destroy
            | Self::HasNext
            | Self::HasPrevious
            | Self::IsKeptUpdated
            | Self::NextRecord
            | Self::NextRecordId
            | Self::NumRecords
            | Self::PreviousRecord
            | Self::PreviousRecordId
            | Self::Rebuild
            | Self::Reset => &[],
            Self::CandidateData | Self::RemoveCandidate | Self::KeepUpdated => &[Int],
            Self::SwapCandidates => &[Int, Int],
        }
    }

    pub(super) fn result(self) -> Option<ValueType> {
        use ValueType::{Int, Reference};
        match self {
            Self::Begin | Self::BeginRebuild => Some(Reference(ClassId::RecordEnumerationImpl)),
            Self::GetFilter => Some(Reference(ClassId::RecordFilter)),
            Self::GetComparator => Some(Reference(ClassId::RecordComparator)),
            Self::CandidateCount
            | Self::NextRecordId
            | Self::NumRecords
            | Self::PreviousRecordId => Some(Int),
            Self::CandidateData | Self::NextRecord | Self::PreviousRecord => {
                Some(Reference(ClassId::ByteArray))
            }
            Self::HasNext | Self::HasPrevious | Self::IsKeptUpdated => Some(Int),
            Self::RemoveCandidate
            | Self::SwapCandidates
            | Self::ContinueRefresh
            | Self::Finish
            | Self::Destroy
            | Self::KeepUpdated
            | Self::Rebuild
            | Self::Reset => None,
        }
    }

    pub(super) fn can_throw(self, class: ClassId) -> bool {
        match class {
            ClassId::NullPointerException => self == Self::Begin,
            ClassId::IllegalStateException => matches!(
                self,
                Self::Destroy
                    | Self::HasNext
                    | Self::HasPrevious
                    | Self::KeepUpdated
                    | Self::NextRecord
                    | Self::NextRecordId
                    | Self::NumRecords
                    | Self::PreviousRecord
                    | Self::PreviousRecordId
                    | Self::Rebuild
                    | Self::Reset
            ),
            ClassId::RecordStoreNotOpenException => matches!(
                self,
                Self::Begin
                    | Self::BeginRebuild
                    | Self::Finish
                    | Self::KeepUpdated
                    | Self::NextRecord
                    | Self::NextRecordId
                    | Self::NumRecords
                    | Self::PreviousRecord
                    | Self::PreviousRecordId
                    | Self::Rebuild
                    | Self::Reset
            ),
            ClassId::InvalidRecordIdException => matches!(
                self,
                Self::NextRecord
                    | Self::NextRecordId
                    | Self::PreviousRecord
                    | Self::PreviousRecordId
            ),
            ClassId::RecordStoreException => matches!(
                self,
                Self::Begin | Self::BeginRebuild | Self::Finish | Self::KeepUpdated | Self::Rebuild
            ),
            _ => false,
        }
    }
}

pub(super) fn register_classes(environment: &mut ClassEnvironment) {
    register_interface(
        environment,
        ClassId::RecordFilter,
        FILTER_NAME,
        &[(b"matches", b"([B)Z")],
    );
    register_interface(
        environment,
        ClassId::RecordComparator,
        COMPARATOR_NAME,
        &[(b"compare", b"([B[B)I")],
    );
    let enumeration_methods = [
        Call::Destroy,
        Call::HasNext,
        Call::HasPrevious,
        Call::IsKeptUpdated,
        Call::KeepUpdated,
        Call::NextRecord,
        Call::NextRecordId,
        Call::NumRecords,
        Call::PreviousRecord,
        Call::PreviousRecordId,
        Call::Rebuild,
        Call::Reset,
    ];
    let interface_methods = enumeration_methods
        .iter()
        .map(|call| {
            let (name, descriptor) = call.signature().expect("public enumeration method");
            MethodDeclaration {
                name: name.to_vec(),
                descriptor: descriptor.to_vec(),
                access_flags: 0x0401,
                program_method: None,
            }
        })
        .collect();
    environment
        .by_name
        .insert(ENUMERATION_NAME.to_vec(), ClassId::RecordEnumeration);
    environment.bootstrap.push(ClassInfo {
        id: ClassId::RecordEnumeration,
        name: ENUMERATION_NAME.to_vec(),
        access_flags: 0x0601,
        superclass: Some(ClassId::Object),
        interfaces: Vec::new(),
        is_interface: true,
        is_abstract: true,
        instance_field_count: 0,
        instance_layout: Vec::new(),
        declared_fields: Vec::new(),
        methods: interface_methods,
    });
    environment
        .by_name
        .insert(IMPLEMENTATION_NAME.to_vec(), ClassId::RecordEnumerationImpl);
    environment.bootstrap.push(ClassInfo {
        id: ClassId::RecordEnumerationImpl,
        name: IMPLEMENTATION_NAME.to_vec(),
        access_flags: 0x1000,
        superclass: Some(ClassId::Object),
        interfaces: vec![ClassId::RecordEnumeration],
        is_interface: false,
        is_abstract: false,
        instance_field_count: 0,
        instance_layout: Vec::new(),
        declared_fields: Vec::new(),
        methods: enumeration_methods
            .into_iter()
            .map(|call| {
                let (name, descriptor) = call.signature().expect("public enumeration method");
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

fn register_interface(
    environment: &mut ClassEnvironment,
    id: ClassId,
    name: &[u8],
    methods: &[(&[u8], &[u8])],
) {
    environment.by_name.insert(name.to_vec(), id);
    environment.bootstrap.push(ClassInfo {
        id,
        name: name.to_vec(),
        access_flags: 0x0601,
        superclass: Some(ClassId::Object),
        interfaces: Vec::new(),
        is_interface: true,
        is_abstract: true,
        instance_field_count: 0,
        instance_layout: Vec::new(),
        declared_fields: Vec::new(),
        methods: methods
            .iter()
            .map(|(name, descriptor)| MethodDeclaration {
                name: name.to_vec(),
                descriptor: descriptor.to_vec(),
                access_flags: 0x0401,
                program_method: None,
            })
            .collect(),
    });
}

pub(super) fn is_class(class: ClassId) -> bool {
    matches!(
        class,
        ClassId::RecordEnumeration
            | ClassId::RecordEnumerationImpl
            | ClassId::RecordFilter
            | ClassId::RecordComparator
    )
}

pub(super) fn uses(program: &IntProgram) -> bool {
    program_references_class(program, is_class)
        || program
            .methods
            .iter()
            .flat_map(|method| &method.instructions)
            .any(|instruction| matches!(instruction.op, Op::RmsEnumeration(_)))
}

pub(super) fn generated(method: &MethodProgram) -> bool {
    (method.owner == ClassId::RecordStore && method.name == FACTORY_NAME)
        || (method.owner == ClassId::RecordEnumerationImpl && !method.constructor)
}

pub(super) fn resumable_frame(method: &MethodProgram) -> bool {
    method.owner == ClassId::RecordStore && method.name == FACTORY_NAME
        || method.owner == ClassId::RecordEnumerationImpl
}

pub(super) fn enqueue_factory(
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

pub(super) fn enqueue_builtin(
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

enum Fault {
    Guest(ClassId),
    Host(ExecutionError),
}

impl From<ExecutionError> for Fault {
    fn from(error: ExecutionError) -> Self {
        Self::Host(error)
    }
}

impl From<RecordError> for Fault {
    fn from(error: RecordError) -> Self {
        match error {
            RecordError::AllocationFailed => Self::Host(ExecutionError::AllocationFailed),
            _ => Self::Guest(ClassId::RecordStoreException),
        }
    }
}

pub(super) fn preflight_record_mutation(
    machine: &IntMachine,
    store: ObjectId,
) -> Result<(), ClassId> {
    for object in &machine.objects {
        let ObjectBody::RecordEnumeration(state) = &object.body else {
            continue;
        };
        if state.store == store
            && state.keep_updated
            && !matches!(state.index, Index::Destroyed)
            && state.revision.checked_add(1).is_none()
        {
            return Err(ClassId::RecordStoreException);
        }
    }
    Ok(())
}

pub(super) fn record_store_changed(machine: &mut IntMachine, store: ObjectId) {
    for object in &mut machine.objects {
        let ObjectBody::RecordEnumeration(state) = &mut object.body else {
            continue;
        };
        if state.store == store && state.keep_updated && !matches!(state.index, Index::Destroyed) {
            state.revision = state
                .revision
                .checked_add(1)
                .expect("mutation revision was preflighted");
        }
    }
}

pub(super) fn close_store(machine: &mut IntMachine, store: ObjectId) {
    for object in &mut machine.objects {
        let ObjectBody::RecordEnumeration(state) = &mut object.body else {
            continue;
        };
        if state.store == store {
            state.keep_updated = false;
            state.indexed_revision = state.revision;
        }
    }
}

pub(super) fn has_active_builder_ancestor_for_store(
    machine: &IntMachine,
    current: usize,
    store: ObjectId,
) -> bool {
    machine.frames[..current]
        .iter()
        .any(|frame| builder_store(machine, frame) == Some(store))
}

pub(super) fn callback_failure(machine: &IntMachine, frame: &IntFrame) -> Option<ObjectId> {
    let target = refresh_target(frame, &machine.program)?;
    let Value::Object(builder) = frame
        .locals
        .get(REBUILD_ENUMERATION_LOCAL)
        .copied()
        .flatten()?
    else {
        return None;
    };
    let ObjectBody::RecordEnumeration(state) = &heap_object(&machine.objects, builder)?.body else {
        return None;
    };
    (state.rebuild_target == Some(target) && state.preserve_cursor).then_some(target)
}

pub(super) fn callback_failed(machine: &mut IntMachine, target: ObjectId) {
    let store = match heap_object(&machine.objects, target).map(|object| &object.body) {
        Some(ObjectBody::RecordEnumeration(state)) => state.store,
        _ => return,
    };
    for object in &mut machine.objects {
        if let ObjectBody::RecordEnumeration(state) = &mut object.body {
            if state.store == store
                && state.keep_updated
                && state.revision != state.indexed_revision
            {
                state.keep_updated = false;
                state.indexed_revision = state.revision;
            }
        }
    }
}

pub(super) fn refresh_target(frame: &IntFrame, program: &IntProgram) -> Option<ObjectId> {
    let method = program.methods.get(frame.method)?;
    if method.owner != ClassId::RecordEnumerationImpl || method.name != b"rebuild" {
        return None;
    }
    frame.invocation_receiver
}

pub(super) fn checkpoint_refresh_edge(
    operation: &Op,
    caller: &MethodProgram,
    child: &IntFrame,
    program: &IntProgram,
    objects: &[ObjectRecord],
) -> bool {
    let Some(target) = refresh_target(child, program) else {
        return false;
    };
    let Some(object) = objects.iter().find(|object| object.id == target) else {
        return false;
    };
    let ObjectBody::RecordEnumeration(state) = &object.body else {
        return false;
    };
    if !state.keep_updated
        || state.revision == state.indexed_revision
        || !matches!(state.index, Index::Ready(_))
    {
        return false;
    }

    match operation {
        Op::RmsCall(RmsCall::AddRecord | RmsCall::SetRecord | RmsCall::DeleteRecord) => true,
        Op::RmsEnumeration(Call::ContinueRefresh) => {
            caller.owner == ClassId::RecordEnumerationImpl
                || caller.owner == ClassId::RecordStore && caller.name == FACTORY_NAME
        }
        _ => false,
    }
}

impl IntMachine {
    pub(super) fn step_rms_refresh(
        &mut self,
        current: usize,
        store: ObjectId,
        pc: usize,
        reserved_frames: usize,
        contexts: Option<&[SchedulerContext]>,
    ) -> Step {
        self.continue_refresh(current, store, pc, reserved_frames, contexts, false)
    }

    pub(super) fn step_rms_enumeration(
        &mut self,
        current: usize,
        call: Call,
        pc: usize,
        owns_monitor: bool,
        reserved_frames: usize,
        mut scheduler: Option<&mut SchedulerInstructionContext<'_, '_>>,
    ) -> Step {
        if call == Call::ContinueRefresh {
            let Some(store) = continuation_store(self, current) else {
                self.outcome = MachineOutcome::Failed(ExecutionError::InvalidHeapState);
                return Step::Failed(ExecutionError::InvalidHeapState);
            };
            let contexts = scheduler.as_ref().map(|context| context.contexts);
            return self.continue_refresh(current, store, pc, reserved_frames, contexts, true);
        }
        let count = call.parameters().len() + usize::from(!call.is_static());
        let start = self.frames[current].stack.len() - count;
        let mut args = [Value::Null; 5];
        args[..count].copy_from_slice(&self.frames[current].stack[start..]);
        let services = scheduler
            .as_mut()
            .and_then(|context| context.session_services.take());
        let result = self.call_rms_enumeration(call, &args[..count], services);
        match result {
            Ok(value) => {
                let frame = &mut self.frames[current];
                frame.stack.truncate(start);
                frame.stack.extend(value);
                frame.position += 1;
                Step::Advanced { next_pc: self.pc() }
            }
            Err(Fault::Guest(class)) => self.throw_implicit_exception(class, pc, owns_monitor),
            Err(Fault::Host(reason)) => {
                self.outcome = MachineOutcome::Failed(reason);
                Step::Failed(reason)
            }
        }
    }

    fn call_rms_enumeration(
        &mut self,
        call: Call,
        args: &[Value],
        services: Option<&mut dyn SessionServiceHandler>,
    ) -> Result<Option<Value>, Fault> {
        match call {
            Call::Begin => {
                let store = object_argument(args[0])?;
                let store_name = open_store_name(&self.objects, store)?;
                let keep_updated = int(args[3]) != 0;
                let filter = optional_object(args[1])?;
                let comparator = optional_object(args[2])?;
                let records = services
                    .as_deref()
                    .and_then(|services| services.rms_records())
                    .ok_or(Fault::Host(ExecutionError::SessionServiceUnavailable))?;
                let snapshots = records
                    .record_snapshots(store_name, filter.is_some() || comparator.is_some())
                    .map_err(Fault::from)?;
                self.new_builder(
                    BuilderRequest {
                        store,
                        filter,
                        comparator,
                        rebuild_target: None,
                        keep_updated,
                        build_revision: 0,
                        preserve_cursor: false,
                    },
                    snapshots,
                )
                .map(Value::Object)
                .map(Some)
            }
            Call::BeginRebuild => {
                let target = object_argument(args[0])?;
                let (store, filter, comparator, keep_updated, revision, indexed_revision) = {
                    let state = self.enumeration_state(target)?;
                    ensure_live(state)?;
                    let Index::Ready(_) = state.index else {
                        return Err(ExecutionError::InvalidHeapState.into());
                    };
                    (
                        state.store,
                        state.filter,
                        state.comparator,
                        state.keep_updated,
                        state.revision,
                        state.indexed_revision,
                    )
                };
                let store_name = open_store_name(&self.objects, store)?;
                let records = services
                    .as_deref()
                    .and_then(|services| services.rms_records())
                    .ok_or(Fault::Host(ExecutionError::SessionServiceUnavailable))?;
                let snapshots = records
                    .record_snapshots(store_name, filter.is_some() || comparator.is_some())
                    .map_err(Fault::from)?;
                self.new_builder(
                    BuilderRequest {
                        store,
                        filter,
                        comparator,
                        rebuild_target: Some(target),
                        keep_updated,
                        build_revision: revision,
                        preserve_cursor: keep_updated && revision != indexed_revision,
                    },
                    snapshots,
                )
                .map(Value::Object)
                .map(Some)
            }
            Call::GetFilter | Call::GetComparator => {
                let id = object_argument(args[0])?;
                let state = self.enumeration_state(id)?;
                ensure_building(state)?;
                let value = if call == Call::GetFilter {
                    state.filter
                } else {
                    state.comparator
                };
                Ok(Some(value.map_or(Value::Null, Value::Object)))
            }
            Call::CandidateCount => {
                let state = self.enumeration_state(object_argument(args[0])?)?;
                let Index::Building(rows) = &state.index else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                Ok(Some(Value::Int(rows.len() as i32)))
            }
            Call::CandidateData => {
                let data = {
                    let state = self.enumeration_state(object_argument(args[0])?)?;
                    let Index::Building(rows) = &state.index else {
                        return Err(ExecutionError::InvalidHeapState.into());
                    };
                    &rows
                        .get(
                            usize::try_from(int(args[1]))
                                .map_err(|_| ExecutionError::InvalidHeapState)?,
                        )
                        .ok_or(ExecutionError::InvalidHeapState)?
                        .data
                };
                let mut owned = Vec::new();
                owned
                    .try_reserve_exact(data.len())
                    .map_err(|_| Fault::Host(ExecutionError::AllocationFailed))?;
                owned.extend_from_slice(data);
                copy_payload(self, &owned).map(Some)
            }
            Call::RemoveCandidate => {
                let state = self.enumeration_state_mut(object_argument(args[0])?)?;
                let Index::Building(rows) = &mut state.index else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                let index =
                    usize::try_from(int(args[1])).map_err(|_| ExecutionError::InvalidHeapState)?;
                if index >= rows.len() {
                    return Err(ExecutionError::InvalidHeapState.into());
                }
                rows.remove(index);
                Ok(None)
            }
            Call::SwapCandidates => {
                let state = self.enumeration_state_mut(object_argument(args[0])?)?;
                let Index::Building(rows) = &mut state.index else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                let first =
                    usize::try_from(int(args[1])).map_err(|_| ExecutionError::InvalidHeapState)?;
                let second =
                    usize::try_from(int(args[2])).map_err(|_| ExecutionError::InvalidHeapState)?;
                if first >= rows.len() || second >= rows.len() {
                    return Err(ExecutionError::InvalidHeapState.into());
                }
                rows.swap(first, second);
                Ok(None)
            }
            Call::Finish => {
                let builder = object_argument(args[0])?;
                let (store, target, build_revision, preserve_cursor, new_ids) = {
                    let state = self.enumeration_state(builder)?;
                    ensure_building(state)?;
                    let Index::Building(rows) = &state.index else {
                        unreachable!("checked building state")
                    };
                    let mut ids = Vec::new();
                    ids.try_reserve_exact(rows.len())
                        .map_err(|_| ExecutionError::AllocationFailed)?;
                    ids.extend(rows.iter().map(|row| row.id));
                    (
                        state.store,
                        state.rebuild_target,
                        state.build_revision,
                        state.preserve_cursor,
                        ids,
                    )
                };
                if let Some(target) = target {
                    let target_state = self.enumeration_state(target)?;
                    if matches!(target_state.index, Index::Destroyed)
                        || (self.enumeration_state(builder)?.keep_updated
                            && !target_state.keep_updated)
                    {
                        *self.enumeration_state_mut(builder)? = destroyed_state();
                        return Ok(None);
                    }
                    if target_state.store != store {
                        return Err(ExecutionError::InvalidHeapState.into());
                    }
                    if self.enumeration_state(builder)?.keep_updated
                        && target_state.keep_updated
                        && target_state.revision != build_revision
                    {
                        *self.enumeration_state_mut(builder)? = destroyed_state();
                        return Ok(None);
                    }
                }
                if let Err(error) = open_store_name(&self.objects, store) {
                    if target.is_some()
                        && self.enumeration_state(builder)?.keep_updated
                        && matches!(error, Fault::Guest(ClassId::RecordStoreNotOpenException))
                    {
                        *self.enumeration_state_mut(builder)? = destroyed_state();
                        return Ok(None);
                    }
                    return Err(error);
                }
                if let Some(target) = target {
                    if target == builder {
                        return Err(ExecutionError::InvalidHeapState.into());
                    }
                    let (target_index, builder_index) = {
                        let first = object_index(&self.objects, target)
                            .ok_or(ExecutionError::InvalidHeapState)?;
                        let second = object_index(&self.objects, builder)
                            .ok_or(ExecutionError::InvalidHeapState)?;
                        if first < second {
                            (first, second)
                        } else {
                            (second, first)
                        }
                    };
                    let (target_object, builder_object) = {
                        let (first, second) =
                            distinct_objects_mut(&mut self.objects, target_index, builder_index);
                        if first.id == target {
                            (first, second)
                        } else {
                            (second, first)
                        }
                    };
                    let (
                        ObjectBody::RecordEnumeration(target_state),
                        ObjectBody::RecordEnumeration(builder_state),
                    ) = (&mut target_object.body, &mut builder_object.body)
                    else {
                        return Err(ExecutionError::InvalidHeapState.into());
                    };
                    if matches!(target_state.index, Index::Destroyed) {
                        *builder_state = destroyed_state();
                        return Ok(None);
                    }
                    if target_state.store != builder_state.store {
                        return Err(ExecutionError::InvalidHeapState.into());
                    }
                    let cursor = if preserve_cursor {
                        let Index::Ready(old_ids) = &target_state.index else {
                            return Err(ExecutionError::InvalidHeapState.into());
                        };
                        preserve_cursor_after_refresh(old_ids, &new_ids, target_state.cursor)
                    } else {
                        Cursor::Initial
                    };
                    target_state.index = Index::Ready(new_ids);
                    target_state.cursor = cursor;
                    target_state.indexed_revision = build_revision;
                    *builder_state = destroyed_state();
                } else {
                    let state = self.enumeration_state_mut(builder)?;
                    state.index = Index::Ready(new_ids);
                    state.cursor = Cursor::Initial;
                    state.indexed_revision = build_revision;
                }
                Ok(None)
            }
            Call::Destroy => {
                let state = self.enumeration_state_mut(object_argument(args[0])?)?;
                ensure_live(state)?;
                *state = destroyed_state();
                Ok(None)
            }
            Call::HasNext | Call::HasPrevious => {
                let state = self.enumeration_state(object_argument(args[0])?)?;
                ensure_live(state)?;
                let available = match open_store_name(&self.objects, state.store) {
                    Err(Fault::Guest(ClassId::RecordStoreNotOpenException)) => false,
                    Err(error) => return Err(error),
                    Ok(_) => {
                        let Index::Ready(ids) = &state.index else {
                            return Err(ExecutionError::InvalidHeapState.into());
                        };
                        match (state.cursor, call) {
                            (Cursor::Initial, _) => !ids.is_empty(),
                            (Cursor::Between(position), Call::HasNext) => position < ids.len(),
                            (Cursor::Between(position), Call::HasPrevious) => position > 0,
                            _ => unreachable!("has-next or has-previous"),
                        }
                    }
                };
                Ok(Some(Value::Int(i32::from(available))))
            }
            Call::IsKeptUpdated => {
                let state = self.enumeration_state(object_argument(args[0])?)?;
                ensure_live(state)?;
                Ok(Some(Value::Int(i32::from(state.keep_updated))))
            }
            Call::KeepUpdated => {
                let id = object_argument(args[0])?;
                let state = self.enumeration_state(id)?;
                ensure_live(state)?;
                open_store_name(&self.objects, state.store)?;
                let next_revision = state
                    .revision
                    .checked_add(1)
                    .ok_or(Fault::Guest(ClassId::RecordStoreException))?;
                let state = self.enumeration_state_mut(id)?;
                state.keep_updated = int(args[1]) != 0;
                state.revision = next_revision;
                if !state.keep_updated {
                    state.indexed_revision = next_revision;
                }
                Ok(None)
            }
            Call::NextRecordId | Call::PreviousRecordId => {
                let id = object_argument(args[0])?;
                let state = self.enumeration_state(id)?;
                ensure_live(state)?;
                let store = state.store;
                open_store_name(&self.objects, store)?;
                let state = self.enumeration_state_mut(id)?;
                ensure_live(state)?;
                let record_id = advance(state, call)?;
                Ok(Some(Value::Int(record_id as i32)))
            }
            Call::NextRecord | Call::PreviousRecord => {
                let id = object_argument(args[0])?;
                let state = self.enumeration_state(id)?;
                ensure_live(state)?;
                let store = state.store;
                open_store_name(&self.objects, store)?;
                let record_id = {
                    let state = self.enumeration_state_mut(id)?;
                    ensure_live(state)?;
                    advance(state, call)?
                };
                let store_name = {
                    let state = self.enumeration_state(id)?;
                    open_store_name(&self.objects, state.store)?.to_owned()
                };
                let records = services
                    .as_deref()
                    .and_then(|services| services.rms_records())
                    .ok_or(Fault::Host(ExecutionError::SessionServiceUnavailable))?;
                let payload = records
                    .get(&store_name, record_id)
                    .ok_or(Fault::Guest(ClassId::InvalidRecordIdException))?;
                copy_payload(self, payload).map(Some)
            }
            Call::NumRecords => {
                let state = self.enumeration_state(object_argument(args[0])?)?;
                ensure_live(state)?;
                open_store_name(&self.objects, state.store)?;
                let Index::Ready(ids) = &state.index else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                Ok(Some(Value::Int(ids.len() as i32)))
            }
            Call::Reset => {
                let id = object_argument(args[0])?;
                let state = self.enumeration_state(id)?;
                ensure_live(state)?;
                let store = state.store;
                open_store_name(&self.objects, store)?;
                let state = self.enumeration_state_mut(id)?;
                ensure_live(state)?;
                let Index::Ready(_) = state.index else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                state.cursor = Cursor::Initial;
                Ok(None)
            }
            Call::Rebuild => Err(ExecutionError::InvalidHeapState.into()),
            Call::ContinueRefresh => unreachable!("refresh driver is handled by the stepper"),
        }
    }

    fn continue_refresh(
        &mut self,
        current: usize,
        store: ObjectId,
        pc: usize,
        reserved_frames: usize,
        contexts: Option<&[SchedulerContext]>,
        advance_caller: bool,
    ) -> Step {
        if advance_caller && has_active_builder_ancestor_for_store(self, current, store) {
            self.frames[current].position += 1;
            return Step::Advanced { next_pc: self.pc() };
        }
        let target = self.objects.iter().find_map(|object| match &object.body {
            ObjectBody::RecordEnumeration(state)
                if state.store == store
                    && state.keep_updated
                    && state.revision != state.indexed_revision
                    && matches!(state.index, Index::Ready(_))
                    && !refresh_is_active(self, object.id, state.revision, contexts, current) =>
            {
                Some(object.id)
            }
            _ => None,
        });
        let Some(target) = target else {
            if advance_caller {
                self.frames[current].position += 1;
            }
            return Step::Advanced { next_pc: self.pc() };
        };
        let Some(method) = self
            .program
            .class_environment
            .class(ClassId::RecordEnumerationImpl)
            .and_then(|class| {
                class.methods.iter().find_map(|method| {
                    (method.name == b"rebuild" && method.descriptor == b"()V")
                        .then_some(method.program_method)
                        .flatten()
                })
            })
        else {
            self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
            return Step::Failed(ExecutionError::UnsupportedClassOperation);
        };
        let tail_call = self.program.methods[self.frames[current].method].owner
            == ClassId::RecordEnumerationImpl
            && self.program.methods[self.frames[current].method].name == b"rebuild";
        if !tail_call && self.frames.len().saturating_add(reserved_frames) >= MAX_FRAMES {
            self.outcome = MachineOutcome::Failed(ExecutionError::CallDepthExceeded);
            return Step::Failed(ExecutionError::CallDepthExceeded);
        }
        let callee = &self.program.methods[method];
        let call_site_pc = if tail_call {
            self.frames[current].call_site_pc
        } else {
            Some(pc)
        };
        let frame = IntFrame::new(
            method,
            callee,
            Some(Value::Object(target)),
            &[],
            call_site_pc,
        );
        if tail_call {
            self.frames[current] = frame;
        } else {
            if advance_caller {
                self.frames[current].position += 1;
            }
            self.frames.push(frame);
        }
        Step::Advanced { next_pc: self.pc() }
    }

    fn new_builder(
        &mut self,
        request: BuilderRequest,
        snapshots: Vec<(u32, Vec<u8>)>,
    ) -> Result<ObjectId, Fault> {
        let BuilderRequest {
            store,
            filter,
            comparator,
            rebuild_target,
            keep_updated,
            build_revision,
            preserve_cursor,
        } = request;
        if snapshots.len() > MAX_RECORDS
            || snapshots
                .iter()
                .any(|(id, data)| *id == 0 || data.len() > MAX_RECORD_BYTES)
        {
            return Err(Fault::Guest(ClassId::RecordStoreException));
        }
        let retained = captured_bytes(&self.objects)?;
        let adding = snapshots
            .iter()
            .try_fold(0usize, |sum, (_, data)| {
                sum.checked_add(data.len())?
                    .checked_add(ROW_ACCOUNTED_BYTES + size_of::<u32>())
            })
            .ok_or(Fault::Guest(ClassId::RecordStoreException))?;
        if retained
            .checked_add(adding)
            .is_none_or(|total| total > MAX_CAPTURE_BYTES)
        {
            return Err(Fault::Guest(ClassId::RecordStoreException));
        }
        if self.objects.len() >= self.heap_limits.object_records {
            return Err(Fault::Host(ExecutionError::ObjectLimitExceeded));
        }
        self.objects
            .try_reserve(1)
            .map_err(|_| Fault::Host(ExecutionError::AllocationFailed))?;
        let mut rows = Vec::new();
        rows.try_reserve_exact(snapshots.len())
            .map_err(|_| Fault::Host(ExecutionError::AllocationFailed))?;
        rows.extend(
            snapshots
                .into_iter()
                .map(|(id, data)| SnapshotRecord { id, data }),
        );
        let id = self.available_object_id()?;
        self.push_non_user_object(ObjectRecord {
            id,
            class: ClassId::RecordEnumerationImpl,
            construction_complete: true,
            throwable_trace: None,
            body: ObjectBody::RecordEnumeration(State {
                store,
                filter,
                comparator,
                rebuild_target,
                keep_updated,
                revision: 0,
                indexed_revision: 0,
                build_revision,
                preserve_cursor,
                index: Index::Building(rows),
                cursor: Cursor::Initial,
            }),
        });
        Ok(id)
    }

    fn enumeration_state(&self, id: ObjectId) -> Result<&State, Fault> {
        match heap_object(&self.objects, id).map(|object| &object.body) {
            Some(ObjectBody::RecordEnumeration(state)) => Ok(state),
            _ => Err(ExecutionError::InvalidHeapState.into()),
        }
    }

    fn enumeration_state_mut(&mut self, id: ObjectId) -> Result<&mut State, Fault> {
        match heap_object_mut(&mut self.objects, id).map(|object| &mut object.body) {
            Some(ObjectBody::RecordEnumeration(state)) => Ok(state),
            _ => Err(ExecutionError::InvalidHeapState.into()),
        }
    }
}

fn builder_store(machine: &IntMachine, frame: &IntFrame) -> Option<ObjectId> {
    let method = machine.program.methods.get(frame.method)?;
    match (method.owner, method.name.as_slice()) {
        (ClassId::RecordStore, FACTORY_NAME) => match frame.locals.first().copied().flatten()? {
            Value::Object(store) => Some(store),
            _ => None,
        },
        (ClassId::RecordEnumerationImpl, b"rebuild") => {
            let builder = frame
                .locals
                .get(REBUILD_ENUMERATION_LOCAL)
                .copied()
                .flatten()
                .and_then(|value| match value {
                    Value::Object(id) => Some(id),
                    _ => None,
                })
                .or(frame.invocation_receiver)?;
            match heap_object(&machine.objects, builder).map(|object| &object.body) {
                Some(ObjectBody::RecordEnumeration(state)) => Some(state.store),
                _ => None,
            }
        }
        _ => None,
    }
}

fn active_refresh_revision(machine: &IntMachine, frame: &IntFrame) -> Option<(ObjectId, u64)> {
    let method = machine.program.methods.get(frame.method)?;
    if method.owner != ClassId::RecordEnumerationImpl || method.name != b"rebuild" {
        return None;
    }
    let builder = match frame
        .locals
        .get(REBUILD_ENUMERATION_LOCAL)
        .copied()
        .flatten()?
    {
        Value::Object(id) => id,
        _ => return None,
    };
    match heap_object(&machine.objects, builder).map(|object| &object.body) {
        Some(ObjectBody::RecordEnumeration(State {
            rebuild_target: Some(target),
            build_revision,
            index: Index::Building(_),
            ..
        })) => Some((*target, *build_revision)),
        _ => None,
    }
}

fn refresh_is_active(
    machine: &IntMachine,
    target: ObjectId,
    revision: u64,
    contexts: Option<&[SchedulerContext]>,
    current: usize,
) -> bool {
    machine.frames.iter().enumerate().any(|(index, frame)| {
        index != current && active_refresh_revision(machine, frame) == Some((target, revision))
    }) || contexts.is_some_and(|contexts| {
        contexts
            .iter()
            .flat_map(|context| &context.frames)
            .any(|frame| active_refresh_revision(machine, frame) == Some((target, revision)))
    })
}

fn continuation_store(machine: &IntMachine, current: usize) -> Option<ObjectId> {
    let frame = machine.frames.get(current)?;
    let method = machine.program.methods.get(frame.method)?;
    let enumeration = match method.owner {
        ClassId::RecordStore if method.name == FACTORY_NAME => {
            match frame.locals.get(ENUMERATION_LOCAL).copied().flatten()? {
                Value::Object(id) => id,
                _ => return None,
            }
        }
        ClassId::RecordEnumerationImpl => frame.invocation_receiver?,
        _ => return None,
    };
    match heap_object(&machine.objects, enumeration).map(|object| &object.body) {
        Some(ObjectBody::RecordEnumeration(state)) => Some(state.store),
        _ => None,
    }
}

fn object_argument(value: Value) -> Result<ObjectId, Fault> {
    match value {
        Value::Object(id) => Ok(id),
        Value::Null => Err(Fault::Guest(ClassId::NullPointerException)),
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}

fn optional_object(value: Value) -> Result<Option<ObjectId>, Fault> {
    match value {
        Value::Object(id) => Ok(Some(id)),
        Value::Null => Ok(None),
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}

fn int(value: Value) -> i32 {
    let Value::Int(value) = value else {
        unreachable!("verified RMS enumeration integer")
    };
    value
}

fn open_store_name(objects: &[ObjectRecord], store: ObjectId) -> Result<&str, Fault> {
    match heap_object(objects, store).map(|object| &object.body) {
        Some(ObjectBody::RecordStore { name, opens }) if *opens != 0 => Ok(name),
        Some(ObjectBody::RecordStore { .. }) => {
            Err(Fault::Guest(ClassId::RecordStoreNotOpenException))
        }
        _ => Err(ExecutionError::InvalidHeapState.into()),
    }
}

fn ensure_live(state: &State) -> Result<(), Fault> {
    if matches!(state.index, Index::Destroyed) {
        Err(Fault::Guest(ClassId::IllegalStateException))
    } else {
        Ok(())
    }
}

fn ensure_building(state: &State) -> Result<(), Fault> {
    if matches!(state.index, Index::Building(_)) {
        Ok(())
    } else {
        Err(ExecutionError::InvalidHeapState.into())
    }
}

fn destroyed_state() -> State {
    State {
        store: ObjectId(0),
        filter: None,
        comparator: None,
        rebuild_target: None,
        keep_updated: false,
        revision: 0,
        indexed_revision: 0,
        build_revision: 0,
        preserve_cursor: false,
        index: Index::Destroyed,
        cursor: Cursor::Initial,
    }
}

fn preserve_cursor_after_refresh(old_ids: &[u32], new_ids: &[u32], cursor: Cursor) -> Cursor {
    let Cursor::Between(position) = cursor else {
        return Cursor::Initial;
    };
    if let Some(next) = old_ids.get(position..).and_then(|remaining| {
        remaining
            .iter()
            .find_map(|id| new_ids.iter().position(|new| new == id))
    }) {
        return Cursor::Between(next);
    }
    if let Some(previous) = old_ids.get(..position).and_then(|previous| {
        previous
            .iter()
            .rev()
            .find_map(|id| new_ids.iter().position(|new| new == id))
    }) {
        return Cursor::Between(previous + 1);
    }
    Cursor::Between(new_ids.len())
}

fn advance(state: &mut State, call: Call) -> Result<u32, Fault> {
    let Index::Ready(ids) = &state.index else {
        return Err(ExecutionError::InvalidHeapState.into());
    };
    let (index, next_cursor) = match (state.cursor, call) {
        (Cursor::Initial, Call::NextRecord | Call::NextRecordId) if !ids.is_empty() => {
            (0, Cursor::Between(1))
        }
        (Cursor::Initial, Call::PreviousRecord | Call::PreviousRecordId) if !ids.is_empty() => {
            (ids.len() - 1, Cursor::Between(ids.len() - 1))
        }
        (Cursor::Between(position), Call::NextRecord | Call::NextRecordId)
            if position < ids.len() =>
        {
            (position, Cursor::Between(position + 1))
        }
        (Cursor::Between(position), Call::PreviousRecord | Call::PreviousRecordId)
            if position > 0 =>
        {
            (position - 1, Cursor::Between(position - 1))
        }
        _ => return Err(Fault::Guest(ClassId::InvalidRecordIdException)),
    };
    let id = ids[index];
    state.cursor = next_cursor;
    Ok(id)
}

fn copy_payload(machine: &mut IntMachine, data: &[u8]) -> Result<Value, Fault> {
    let mut copy = Vec::new();
    copy.try_reserve_exact(data.len())
        .map_err(|_| Fault::Host(ExecutionError::AllocationFailed))?;
    copy.extend(data.iter().map(|byte| *byte as i8));
    machine
        .install_byte_array(copy)
        .map(Value::Object)
        .map_err(Fault::from)
}

const ROW_ACCOUNTED_BYTES: usize = 32;

pub(super) fn heap_bytes(state: &State) -> Option<usize> {
    match &state.index {
        Index::Building(rows) => rows.iter().try_fold(0usize, |sum, row| {
            sum.checked_add(row.data.len())?
                .checked_add(ROW_ACCOUNTED_BYTES + size_of::<u32>())
        }),
        Index::Ready(ids) => ids.len().checked_mul(size_of::<u32>()),
        Index::Destroyed => Some(0),
    }
}

fn captured_bytes(objects: &[ObjectRecord]) -> Result<usize, Fault> {
    objects
        .iter()
        .try_fold(0usize, |total, object| {
            let ObjectBody::RecordEnumeration(state) = &object.body else {
                return Some(total);
            };
            let bytes = heap_bytes(state)?;
            total.checked_add(bytes)
        })
        .filter(|total| *total <= MAX_CAPTURE_BYTES)
        .ok_or(Fault::Guest(ClassId::RecordStoreException))
}

pub(super) fn allocation_need(
    call: Call,
    frame: &IntFrame,
    objects: &[ObjectRecord],
    records: Option<&SessionRecords>,
) -> Option<gc::AllocationNeed> {
    let count = call.parameters().len() + usize::from(!call.is_static());
    let start = frame.stack.len().checked_sub(count)?;
    let args = &frame.stack[start..];
    match call {
        Call::Begin | Call::BeginRebuild => Some(gc::AllocationNeed::Object),
        Call::CandidateData => {
            let Value::Object(id) = args.first().copied()? else {
                return Some(gc::AllocationNeed::Object);
            };
            let Value::Int(index) = args.get(1).copied()? else {
                return Some(gc::AllocationNeed::Object);
            };
            match heap_object(objects, id).map(|object| &object.body) {
                Some(ObjectBody::RecordEnumeration(State {
                    index: Index::Building(rows),
                    ..
                })) => rows
                    .get(usize::try_from(index).ok()?)
                    .map(|row| gc::AllocationNeed::Array(row.data.len())),
                _ => Some(gc::AllocationNeed::Object),
            }
        }
        Call::NextRecord | Call::PreviousRecord => {
            let Value::Object(id) = args.first().copied()? else {
                return Some(gc::AllocationNeed::Object);
            };
            let Some(ObjectBody::RecordEnumeration(State {
                store,
                index: Index::Ready(ids),
                cursor,
                ..
            })) = heap_object(objects, id).map(|object| &object.body)
            else {
                return Some(gc::AllocationNeed::Object);
            };
            let index = match (*cursor, call) {
                (Cursor::Initial, Call::NextRecord) if !ids.is_empty() => 0,
                (Cursor::Initial, Call::PreviousRecord) if !ids.is_empty() => ids.len() - 1,
                (Cursor::Between(position), Call::NextRecord) if position < ids.len() => position,
                (Cursor::Between(position), Call::PreviousRecord) if position > 0 => position - 1,
                _ => return None,
            };
            let Some(ObjectBody::RecordStore { name, opens }) =
                heap_object(objects, *store).map(|object| &object.body)
            else {
                return Some(gc::AllocationNeed::Object);
            };
            if *opens == 0 {
                return None;
            }
            records
                .and_then(|records| records.get(name, ids[index]))
                .map(|data| gc::AllocationNeed::Array(data.len()))
        }
        Call::Destroy
        | Call::HasNext
        | Call::HasPrevious
        | Call::IsKeptUpdated
        | Call::KeepUpdated
        | Call::NextRecordId
        | Call::NumRecords
        | Call::PreviousRecordId
        | Call::Rebuild
        | Call::Reset
        | Call::GetFilter
        | Call::GetComparator
        | Call::CandidateCount
        | Call::RemoveCandidate
        | Call::SwapCandidates
        | Call::ContinueRefresh
        | Call::Finish => None,
    }
}

pub(super) fn references(state: &State) -> impl Iterator<Item = ObjectId> + '_ {
    [
        Some(state.store),
        state.filter,
        state.comparator,
        state.rebuild_target,
    ]
    .into_iter()
    .flatten()
    .filter(|id| id.0 != 0)
}

#[cfg(test)]
pub(super) fn shift_heap_ids(state: &mut State) {
    if state.store.0 != 0 {
        state.store.0 += 1;
    }
    for id in [
        &mut state.filter,
        &mut state.comparator,
        &mut state.rebuild_target,
    ]
    .into_iter()
    .flatten()
    .filter(|id| id.0 != 0)
    {
        id.0 += 1;
    }
}

#[cfg(feature = "legacy-checkpoint")]
pub(super) fn encode(writer: &mut CheckpointWriter, state: &State) -> Result<(), CheckpointError> {
    writer.object_id(state.store)?;
    encode_optional_object(writer, state.filter)?;
    encode_optional_object(writer, state.comparator)?;
    encode_optional_object(writer, state.rebuild_target)?;
    writer.u8(u8::from(state.keep_updated))?;
    writer.u64(state.revision)?;
    writer.u64(state.indexed_revision)?;
    writer.u64(state.build_revision)?;
    writer.u8(u8::from(state.preserve_cursor))?;
    match state.cursor {
        Cursor::Initial => writer.u8(0)?,
        Cursor::Between(position) => {
            writer.u8(1)?;
            writer.u16(position)?;
        }
    }
    match &state.index {
        Index::Building(rows) => {
            writer.u8(0)?;
            writer.u16(rows.len())?;
            for row in rows {
                writer.u32(row.id as usize)?;
                writer.u32(row.data.len())?;
                writer.push(&row.data)?;
            }
        }
        Index::Ready(ids) => {
            writer.u8(1)?;
            writer.u16(ids.len())?;
            for id in ids {
                writer.u32(*id as usize)?;
            }
        }
        Index::Destroyed => writer.u8(2)?,
    }
    Ok(())
}

#[cfg(feature = "legacy-checkpoint")]
pub(super) fn decode(
    reader: &mut CheckpointReader<'_>,
    budget: &mut HeapDecodeBudget,
) -> Result<State, CheckpointError> {
    let store = reader.object_id()?;
    let filter = decode_optional_object(reader)?;
    let comparator = decode_optional_object(reader)?;
    let rebuild_target = decode_optional_object(reader)?;
    let keep_updated = decode_bool(reader)?;
    let revision = reader.u64()?;
    let indexed_revision = reader.u64()?;
    let build_revision = reader.u64()?;
    let preserve_cursor = decode_bool(reader)?;
    let cursor = match reader.u8()? {
        0 => Cursor::Initial,
        1 => Cursor::Between(bounded_count(reader.u16()?, MAX_RECORDS)?),
        _ => return Err(CheckpointError::InvalidEncoding),
    };
    let index = match reader.u8()? {
        0 => {
            let count = bounded_count(reader.u16()?, MAX_RECORDS)?;
            let mut rows = Vec::new();
            rows.try_reserve_exact(count)
                .map_err(|_| CheckpointError::AllocationFailed)?;
            let mut row_bytes = 0usize;
            for _ in 0..count {
                let id = u32::try_from(reader.u32()?)
                    .map_err(|_| CheckpointError::InvalidObjectGraph)?;
                if id == 0 || id > i32::MAX as u32 {
                    return Err(CheckpointError::InvalidObjectGraph);
                }
                let length = bounded_count(reader.u32()?, MAX_RECORD_BYTES)?;
                row_bytes = row_bytes
                    .checked_add(length)
                    .filter(|total| *total <= MAX_CAPTURE_BYTES)
                    .ok_or(CheckpointError::InputTooLarge)?;
                let mut data = Vec::new();
                data.try_reserve_exact(length)
                    .map_err(|_| CheckpointError::AllocationFailed)?;
                data.extend_from_slice(reader.take(length)?);
                rows.push(SnapshotRecord { id, data });
            }
            if row_bytes > MAX_CAPTURE_BYTES {
                return Err(CheckpointError::InputTooLarge);
            }
            if !unique_rows(&rows) {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            Index::Building(rows)
        }
        1 => {
            let count = bounded_count(reader.u16()?, MAX_RECORDS)?;
            let mut ids = Vec::new();
            ids.try_reserve_exact(count)
                .map_err(|_| CheckpointError::AllocationFailed)?;
            for _ in 0..count {
                let id = u32::try_from(reader.u32()?)
                    .map_err(|_| CheckpointError::InvalidObjectGraph)?;
                if id == 0 || id > i32::MAX as u32 {
                    return Err(CheckpointError::InvalidObjectGraph);
                }
                ids.push(id);
            }
            if !unique_ids(&ids) {
                return Err(CheckpointError::InvalidObjectGraph);
            }
            Index::Ready(ids)
        }
        2 => Index::Destroyed,
        _ => return Err(CheckpointError::InvalidEncoding),
    };
    let state = State {
        store,
        filter,
        comparator,
        rebuild_target,
        keep_updated,
        revision,
        indexed_revision,
        build_revision,
        preserve_cursor,
        index,
        cursor,
    };
    budget.rms_enumeration_bytes = budget
        .rms_enumeration_bytes
        .checked_add(heap_bytes(&state).ok_or(CheckpointError::InputTooLarge)?)
        .filter(|total| *total <= MAX_CAPTURE_BYTES)
        .ok_or(CheckpointError::InputTooLarge)?;
    Ok(state)
}

#[cfg(feature = "legacy-checkpoint")]
fn decode_bool(reader: &mut CheckpointReader<'_>) -> Result<bool, CheckpointError> {
    match reader.u8()? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(CheckpointError::InvalidEncoding),
    }
}

#[cfg(feature = "legacy-checkpoint")]
fn encode_optional_object(
    writer: &mut CheckpointWriter,
    value: Option<ObjectId>,
) -> Result<(), CheckpointError> {
    match value {
        None => writer.u8(0),
        Some(id) => {
            writer.u8(1)?;
            writer.object_id(id)
        }
    }
}

#[cfg(feature = "legacy-checkpoint")]
fn decode_optional_object(
    reader: &mut CheckpointReader<'_>,
) -> Result<Option<ObjectId>, CheckpointError> {
    match reader.u8()? {
        0 => Ok(None),
        1 => Ok(Some(reader.object_id()?)),
        _ => Err(CheckpointError::InvalidEncoding),
    }
}

fn unique_rows(rows: &[SnapshotRecord]) -> bool {
    rows.iter()
        .enumerate()
        .all(|(index, row)| rows[index + 1..].iter().all(|other| other.id != row.id))
}

fn unique_ids(ids: &[u32]) -> bool {
    ids.iter()
        .enumerate()
        .all(|(index, id)| ids[index + 1..].iter().all(|other| other != id))
}

pub(super) fn valid_body(
    object: &ObjectRecord,
    objects: &[ObjectRecord],
    environment: &ClassEnvironment,
) -> bool {
    let ObjectBody::RecordEnumeration(state) = &object.body else {
        return false;
    };
    if object.class != ClassId::RecordEnumerationImpl || object.throwable_trace.is_some() {
        return false;
    }
    if state
        .filter
        .is_some_and(|id| !assignable_ref(id, ClassId::RecordFilter, objects, environment))
        || state
            .comparator
            .is_some_and(|id| !assignable_ref(id, ClassId::RecordComparator, objects, environment))
    {
        return false;
    }
    match &state.index {
        Index::Destroyed => {
            state.store.0 == 0
                && state.filter.is_none()
                && state.comparator.is_none()
                && state.rebuild_target.is_none()
                && !state.keep_updated
                && state.revision == 0
                && state.indexed_revision == 0
                && state.build_revision == 0
                && !state.preserve_cursor
                && state.cursor == Cursor::Initial
        }
        Index::Building(rows) => {
            let Some(ObjectRecord {
                class: ClassId::RecordStore,
                body: ObjectBody::RecordStore { .. },
                ..
            }) = heap_object(objects, state.store)
            else {
                return false;
            };
            let total_bytes = rows
                .iter()
                .try_fold(0usize, |sum, row| sum.checked_add(row.data.len()));
            let target_valid = state.rebuild_target.is_none_or(|target| {
                target != object.id
                    && match heap_object(objects, target).map(|object| &object.body) {
                        Some(ObjectBody::RecordEnumeration(State {
                            store,
                            index: Index::Ready(_),
                            ..
                        })) => *store == state.store,
                        Some(ObjectBody::RecordEnumeration(State {
                            index: Index::Destroyed,
                            ..
                        })) => true,
                        _ => false,
                    }
            });
            rows.len() <= MAX_RECORDS
                && rows.iter().all(|row| {
                    row.id != 0 && row.id <= i32::MAX as u32 && row.data.len() <= MAX_RECORD_BYTES
                })
                && unique_rows(rows)
                && total_bytes.is_some_and(|bytes| bytes <= MAX_CAPTURE_BYTES)
                && (state.filter.is_some()
                    || state.comparator.is_some()
                    || rows.iter().all(|row| row.data.is_empty()))
                && state.cursor == Cursor::Initial
                && (state.keep_updated || state.revision == state.indexed_revision)
                && (!state.preserve_cursor || state.rebuild_target.is_some() && state.keep_updated)
                && target_valid
        }
        Index::Ready(ids) => {
            let Some(ObjectRecord {
                class: ClassId::RecordStore,
                body: ObjectBody::RecordStore { .. },
                ..
            }) = heap_object(objects, state.store)
            else {
                return false;
            };
            ids.len() <= MAX_RECORDS
                && ids.iter().all(|id| *id != 0 && *id <= i32::MAX as u32)
                && unique_ids(ids)
                && state.rebuild_target.is_none()
                && state.build_revision == 0
                && !state.preserve_cursor
                && (state.keep_updated || state.revision == state.indexed_revision)
                && match state.cursor {
                    Cursor::Initial => true,
                    Cursor::Between(position) => position <= ids.len(),
                }
        }
    }
}

fn assignable_ref(
    id: ObjectId,
    expected: ClassId,
    objects: &[ObjectRecord],
    environment: &ClassEnvironment,
) -> bool {
    heap_object(objects, id).is_some_and(|object| environment.is_assignable(object.class, expected))
}

pub(super) fn validate_all(objects: &[ObjectRecord]) -> Result<(), CheckpointError> {
    let total = objects.iter().try_fold(0usize, |sum, object| {
        let ObjectBody::RecordEnumeration(state) = &object.body else {
            return Some(sum);
        };
        let bytes = heap_bytes(state)?;
        sum.checked_add(bytes)
    });
    if total.is_none_or(|bytes| bytes > MAX_CAPTURE_BYTES) {
        Err(CheckpointError::InputTooLarge)
    } else {
        Ok(())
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
