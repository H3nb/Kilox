// SPDX-License-Identifier: GPL-3.0-only
//! InputStream defaults and dispatch to package-resource streams.

use super::byte_io::{self, IoCall, IoFault};
use crate::execution::vm::{
    bootstrap_super_constructor, error, parameter_local_slots, parse_reference_descriptor_in,
    vm_program_references_class as program_references_class, ArrayKind, BundleMethodQueue,
    ClassEnvironment, ClassId, ClassInfo, Comparison, ExceptionHandlerProgram, ExecutionError,
    Instruction, IntMachine, IntProgram, MethodDeclaration, MethodProgram, Op, PrepareError,
    PrepareErrorKind, ReturnType, Value, ValueType,
};

const BASE: ClassId = ClassId::InputStream;
const PACKAGE: ClassId = ClassId::PackageInputStream;
const ARRAY: ValueType = ValueType::Reference(ClassId::ByteArray);
const RANGE: &[ValueType] = &[ARRAY, ValueType::Int, ValueType::Int];
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::execution) enum Call {
    Read,
    ReadRange,
    Skip,
    Available,
    Mark,
    Reset,
    Close,
    MarkSupported,
    BaseAvailable,
    BaseClose,
    BaseMark,
    BaseMarkSupported,
    BaseReset,
    CheckRange,
}

impl Call {
    pub(super) fn owner(self) -> ClassId {
        match self {
            Self::BaseAvailable
            | Self::BaseClose
            | Self::BaseMark
            | Self::BaseMarkSupported
            | Self::BaseReset
            | Self::CheckRange => BASE,
            _ => PACKAGE,
        }
    }

    pub(super) fn parameters(self) -> &'static [ValueType] {
        match self {
            Self::ReadRange | Self::CheckRange => RANGE,
            Self::Skip => &[ValueType::Long],
            Self::Mark | Self::BaseMark => &[ValueType::Int],
            _ => &[],
        }
    }

    pub(super) fn result(self) -> Option<ValueType> {
        match self {
            Self::Read
            | Self::ReadRange
            | Self::Available
            | Self::MarkSupported
            | Self::BaseAvailable
            | Self::BaseMarkSupported => Some(ValueType::Int),
            Self::Skip => Some(ValueType::Long),
            _ => None,
        }
    }
}

const COMMON: &[(&[u8], &[u8], Call, Call)] = &[
    (b"available", b"()I", Call::BaseAvailable, Call::Available),
    (b"close", b"()V", Call::BaseClose, Call::Close),
    (b"mark", b"(I)V", Call::BaseMark, Call::Mark),
    (
        b"markSupported",
        b"()Z",
        Call::BaseMarkSupported,
        Call::MarkSupported,
    ),
    (b"reset", b"()V", Call::BaseReset, Call::Reset),
];

pub(in crate::execution) fn is_class(class: ClassId) -> bool {
    matches!(class, BASE | PACKAGE)
}

pub(in crate::execution) fn uses(program: &IntProgram) -> bool {
    program.class_environment.class(PACKAGE).is_some()
        || program_references_class(program, is_class)
        || program
            .class_environment
            .users
            .iter()
            .filter(|class| !crate::execution::vm::is_placeholder_name(&class.name))
            .any(|class| {
                program
                    .class_environment
                    .is_class_assignable(class.id, BASE)
            })
}

pub(in crate::execution) fn register_classes(
    environment: &mut ClassEnvironment,
    package_resources: bool,
) {
    for (id, name, parent) in [(BASE, b"java/io/InputStream".as_slice(), ClassId::Object)]
        .into_iter()
        .chain(package_resources.then_some((PACKAGE, super::package_input::NAME, BASE)))
    {
        let methods = if id == BASE {
            vec![
                (b"<init>".as_slice(), b"()V".as_slice(), 1),
                (b"read", b"()I", 0x0401),
                (b"read", b"([B)I", 1),
            ]
        } else {
            vec![(b"read".as_slice(), b"()I".as_slice(), 1)]
        };
        let methods = methods
            .into_iter()
            .chain([
                (b"read".as_slice(), b"([BII)I".as_slice(), 1),
                (b"skip".as_slice(), b"(J)J".as_slice(), 1),
            ])
            .chain(
                COMMON
                    .iter()
                    .map(|&(name, descriptor, ..)| (name, descriptor, 1)),
            )
            .map(|(name, descriptor, access_flags)| MethodDeclaration {
                name: name.to_vec(),
                descriptor: descriptor.to_vec(),
                access_flags,
                program_method: None,
            })
            .collect();
        environment.by_name.insert(name.to_vec(), id);
        environment.bootstrap.push(ClassInfo {
            id,
            name: name.to_vec(),
            superclass: Some(parent),
            access_flags: if id == BASE { 0x0401 } else { 0x0010 },
            interfaces: Vec::new(),
            is_interface: false,
            is_abstract: id == BASE,
            instance_field_count: 0,
            instance_layout: Vec::new(),
            declared_fields: Vec::new(),
            methods,
        });
    }
}

fn resolve_call(owner: ClassId, name: &[u8], descriptor: &[u8]) -> Option<IoCall> {
    if !is_class(owner) {
        return None;
    }
    let call = match (owner, name, descriptor) {
        (PACKAGE, b"read", b"()I") => Some(Call::Read),
        (PACKAGE, b"read", b"([BII)I") => Some(Call::ReadRange),
        (PACKAGE, b"skip", b"(J)J") => Some(Call::Skip),
        _ => COMMON
            .iter()
            .find(|&&(member, desc, ..)| name == member && descriptor == desc)
            .map(|&(_, _, base, buffer)| if owner == BASE { base } else { buffer }),
    }?;
    Some(if owner == PACKAGE {
        IoCall::PackageInput(call)
    } else {
        IoCall::Input(call)
    })
}

pub(in crate::execution) fn native_call(method: &MethodProgram) -> Option<IoCall> {
    resolve_call(method.owner, &method.name, &method.descriptor)
}

pub(in crate::execution) fn enqueue_builtin(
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
    if declaration.access_flags & 0x0400 != 0 {
        return Err(error(pc, PrepareErrorKind::UnresolvedMethod));
    }
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let id = queue.methods.len();
    queue.methods.push(None);
    queue
        .environment
        .class_mut(owner)
        .and_then(|class| class.methods.get_mut(index))
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?
        .program_method = Some(id);
    queue.methods[id] = Some(build(owner, &declaration, queue, pc)?);
    Ok(id)
}

fn build(
    owner: ClassId,
    declaration: &MethodDeclaration,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<MethodProgram, PrepareError> {
    let name = declaration.name.as_slice();
    let descriptor = declaration.descriptor.as_slice();
    if owner == BASE && name == b"<init>" {
        return Ok(bootstrap_super_constructor(BASE, 1));
    }
    let (parameters, return_type) = parse_reference_descriptor_in(descriptor, queue.environment)
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    let mut max_locals = parameter_local_slots(&parameters, true);
    let mut handlers = Vec::new();
    let ops = if let Some(call) = resolve_call(owner, name, descriptor) {
        let mut ops = vec![Op::LoadReference(0)];
        for (index, parameter) in parameters.iter().enumerate() {
            let local = index + 1;
            ops.push(match parameter {
                ValueType::Int => Op::LoadInt(local),
                ValueType::Long => Op::LoadLong(local),
                ValueType::Reference(_) => Op::LoadReference(local),
                _ => unreachable!("input argument type"),
            });
        }
        ops.push(Op::ByteIo(call));
        ops.push(match return_type {
            ReturnType::Int => Op::ReturnInt,
            ReturnType::Long => Op::ReturnLong,
            ReturnType::Void => Op::ReturnVoid,
            _ => unreachable!("input result type"),
        });
        ops
    } else {
        match descriptor {
            b"([B)I" => {
                max_locals = 3;
                let site = byte_io::virtual_site(queue, BASE, b"read", b"([BII)I", pc)?;
                vec![
                    Op::LoadReference(1),
                    Op::ArrayLength,
                    Op::StoreInt(2),
                    Op::LoadInt(2),
                    Op::ZeroBranch(Comparison::Equal, 11),
                    Op::LoadReference(0),
                    Op::LoadReference(1),
                    Op::Push(0),
                    Op::LoadInt(2),
                    Op::CallInstance(site),
                    Op::ReturnInt,
                    Op::Push(0),
                    Op::ReturnInt,
                ]
            }
            b"([BII)I" => {
                max_locals = 7;
                let site = byte_io::virtual_site(queue, BASE, b"read", b"()I", pc)?;
                let (ops, handler) = default_read(site);
                handlers.push(handler);
                ops
            }
            b"(J)J" => {
                max_locals = 8;
                let site = byte_io::virtual_site(queue, BASE, b"read", b"([BII)I", pc)?;
                default_skip(site)
            }
            _ => return Err(error(pc, PrepareErrorKind::UnresolvedMethod)),
        }
    };
    Ok(MethodProgram {
        code_len: ops.len(),
        instructions: ops
            .into_iter()
            .enumerate()
            .map(|(pc, op)| Instruction { pc, op })
            .collect(),
        max_stack: 4,
        max_locals,
        parameters,
        return_type,
        owner,
        access_flags: 1,
        is_static: false,
        constructor: false,
        name: name.to_vec(),
        descriptor: descriptor.to_vec(),
        exception_handlers: handlers,
        native_hook: None,
        switches: Vec::new(),
    })
}

fn default_read(site: usize) -> (Vec<Op>, ExceptionHandlerProgram) {
    const LOOP: usize = 7;
    const CALL: usize = 11;
    const EOF: usize = 24;
    const CATCH: usize = 28;
    const RETURN_COUNT: usize = 33;
    let ops = vec![
        Op::LoadReference(0),
        Op::LoadReference(1),
        Op::LoadInt(2),
        Op::LoadInt(3),
        Op::ByteIo(IoCall::Input(Call::CheckRange)),
        Op::Push(0),
        Op::StoreInt(4),
        Op::LoadInt(4),
        Op::LoadInt(3),
        Op::CompareBranch(Comparison::Equal, RETURN_COUNT),
        Op::LoadReference(0),
        Op::CallInstance(site),
        Op::StoreInt(5),
        Op::LoadInt(5),
        Op::Push(-1),
        Op::CompareBranch(Comparison::Equal, EOF),
        Op::LoadReference(1),
        Op::LoadInt(2),
        Op::LoadInt(4),
        Op::Add,
        Op::LoadInt(5),
        Op::ArrayStore(ArrayKind::Byte),
        Op::Increment(4, 1),
        Op::Goto(LOOP),
        Op::LoadInt(4),
        Op::ZeroBranch(Comparison::NotEqual, RETURN_COUNT),
        Op::Push(-1),
        Op::ReturnInt,
        Op::StoreReference(6),
        Op::LoadInt(4),
        Op::ZeroBranch(Comparison::NotEqual, RETURN_COUNT),
        Op::LoadReference(6),
        Op::Throw,
        Op::LoadInt(4),
        Op::ReturnInt,
    ];
    (
        ops,
        ExceptionHandlerProgram {
            start_pc: CALL,
            end_pc: CALL + 1,
            handler_index: CATCH,
            catch_class: Some(ClassId::IoException),
        },
    )
}

fn default_skip(site: usize) -> Vec<Op> {
    const LOOP: usize = 9;
    const CHUNK: usize = 20;
    const STORE: usize = 21;
    const RETURN_TOTAL: usize = 41;
    vec![
        Op::PushLong(0),
        Op::StoreLong(3),
        Op::LoadLong(1),
        Op::PushLong(0),
        Op::CompareLong,
        Op::ZeroBranch(Comparison::LessOrEqual, RETURN_TOTAL),
        Op::Push(256),
        Op::NewArray(ArrayKind::Byte),
        Op::StoreReference(5),
        Op::LoadLong(1),
        Op::PushLong(0),
        Op::CompareLong,
        Op::ZeroBranch(Comparison::Equal, RETURN_TOTAL),
        Op::LoadLong(1),
        Op::PushLong(256),
        Op::CompareLong,
        Op::ZeroBranch(Comparison::Greater, CHUNK),
        Op::LoadLong(1),
        Op::LongToInt,
        Op::Goto(STORE),
        Op::Push(256),
        Op::StoreInt(6),
        Op::LoadReference(0),
        Op::LoadReference(5),
        Op::Push(0),
        Op::LoadInt(6),
        Op::CallInstance(site),
        Op::StoreInt(7),
        Op::LoadInt(7),
        Op::ZeroBranch(Comparison::LessOrEqual, RETURN_TOTAL),
        Op::LoadLong(1),
        Op::LoadInt(7),
        Op::IntToLong,
        Op::SubtractLong,
        Op::StoreLong(1),
        Op::LoadLong(3),
        Op::LoadInt(7),
        Op::IntToLong,
        Op::AddLong,
        Op::StoreLong(3),
        Op::Goto(LOOP),
        Op::LoadLong(3),
        Op::ReturnLong,
    ]
}

impl IntMachine {
    pub(super) fn call_byte_input(
        &self,
        call: Call,
        args: &[Value],
    ) -> Result<Option<Value>, IoFault> {
        match args.first() {
            Some(Value::Object(_)) => {}
            Some(Value::Null) => return Err(IoFault::Guest(ClassId::NullPointerException)),
            _ => return Err(ExecutionError::InvalidHeapState.into()),
        }
        match call {
            Call::CheckRange => {
                let [_, array, Value::Int(offset), Value::Int(length)] = *args else {
                    return Err(ExecutionError::InvalidHeapState.into());
                };
                self.byte_array_range(array, offset, length)?;
                Ok(None)
            }
            Call::BaseClose | Call::BaseMark => Ok(None),
            Call::BaseAvailable | Call::BaseMarkSupported => Ok(Some(Value::Int(0))),
            Call::BaseReset => Err(IoFault::Guest(ClassId::IoException)),
            _ => Err(ExecutionError::InvalidHeapState.into()),
        }
    }
}
