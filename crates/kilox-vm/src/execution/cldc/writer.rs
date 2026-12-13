// SPDX-License-Identifier: GPL-3.0-only
//! CLDC 1.1 Writer's guest-owned lock and convenience methods.

use super::{byte_io, strings::StringCall};
use crate::classfile::ClassFile;
use crate::execution::vm::prepare_invariant;
use crate::execution::vm::{
    ensure_runtime_exception_constructor, error, parse_reference_descriptor_in, ArrayKind,
    BundleMethodQueue, ClassEnvironment, ClassId, ClassInfo, Comparison, FieldProgram, Instruction,
    MethodDeclaration, MethodProgram, Op, PrepareError, PrepareErrorKind, ValueType,
};

const CLASS: ClassId = ClassId::Writer;
const NAME: &[u8] = b"java/io/Writer";
const LOCK_DESCRIPTOR: &[u8] = b"Ljava/lang/Object;";
const RANGE: &[u8] = b"([CII)V";
const STRING_RANGE: &[u8] = b"(Ljava/lang/String;II)V";
const PUBLIC: u16 = 0x0001;
const PROTECTED: u16 = 0x0004;
const ABSTRACT: u16 = 0x0400;
const LOCK_FIELD: &[u8] = b"lock";

pub fn referenced(classes: &[ClassFile<'_>]) -> bool {
    crate::execution::vm::references(classes, &[NAME])
}

pub fn register(environment: &mut ClassEnvironment) {
    environment.by_name.insert(NAME.to_vec(), CLASS);
    environment.bootstrap.push(ClassInfo {
        id: CLASS,
        name: NAME.to_vec(),
        access_flags: PUBLIC | ABSTRACT,
        superclass: Some(ClassId::Object),
        interfaces: Vec::new(),
        is_interface: false,
        is_abstract: true,
        profile_backed_fields: false,
        instance_field_count: 0,
        instance_layout: Vec::new(),
        ref_slots: Box::default(),
        declared_fields: Vec::new(),
        methods: [
            (b"<init>".as_slice(), b"()V".as_slice(), PROTECTED),
            (
                b"<init>".as_slice(),
                b"(Ljava/lang/Object;)V".as_slice(),
                PROTECTED,
            ),
            (b"write".as_slice(), b"(I)V".as_slice(), PUBLIC),
            (b"write", b"([C)V", PUBLIC),
            (b"write", b"(Ljava/lang/String;)V", PUBLIC),
            (b"write", STRING_RANGE, PUBLIC),
            (b"write", RANGE, PUBLIC | ABSTRACT),
            (b"flush", b"()V", PUBLIC | ABSTRACT),
            (b"close", b"()V", PUBLIC | ABSTRACT),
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

pub fn install_lock(
    environment: &mut ClassEnvironment,
    fields: &mut Vec<FieldProgram>,
) -> Result<(), PrepareError> {
    if environment.class(CLASS).is_none() {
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
        owner: CLASS,
        name: LOCK_FIELD.to_vec(),
        descriptor: LOCK_DESCRIPTOR.to_vec(),
        value_type: ValueType::Reference(ClassId::Object),
        constant_value: None,
        access_flags: PROTECTED,
        is_static: false,
        slot: 0,
    });
    let class = environment
        .class_mut(CLASS)
        .ok_or(prepare_invariant(0, "Writer class"))?;
    class.declared_fields.push(id);
    class.instance_layout.push(id);
    class.ref_slots = Box::from([0u16]);
    class.instance_field_count = 1;
    Ok(())
}

pub fn enqueue(
    index: usize,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    let declaration = queue
        .environment
        .class(CLASS)
        .and_then(|class| class.methods.get(index))
        .filter(|method| method.access_flags & ABSTRACT == 0)
        .cloned()
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    if let Some(id) = declaration.program_method {
        return Ok(id);
    }
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    let id = queue.methods.len();
    queue.methods.push(None);
    queue
        .environment
        .class_mut(CLASS)
        .ok_or(prepare_invariant(0, "Writer class"))?
        .methods[index]
        .program_method = Some(id);
    queue.methods[id] = Some(build(declaration, queue, pc)?);
    Ok(id)
}

fn range_site(queue: &mut BundleMethodQueue<'_, '_>, pc: usize) -> Result<usize, PrepareError> {
    byte_io::virtual_site(queue, CLASS, b"write", RANGE, pc)
}

fn build(
    declaration: MethodDeclaration,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<MethodProgram, PrepareError> {
    let (parameters, return_type) =
        parse_reference_descriptor_in(&declaration.descriptor, queue.environment)
            .ok_or_else(|| error(pc, PrepareErrorKind::InvalidMethodReference))?;
    let constructor = declaration.name == b"<init>";
    let (ops, max_stack, max_locals) = if constructor {
        let parent = queue
            .environment
            .declared_method(ClassId::Object, b"<init>", b"()V")
            .and_then(|method| method.program_method)
            .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
        let lock = queue
            .environment
            .class(CLASS)
            .and_then(|class| class.declared_fields.first().copied())
            .ok_or_else(|| error(pc, PrepareErrorKind::InvalidFieldReference))?;
        let mut ops = vec![Op::LoadReference(0), Op::Call(parent)];
        let has_lock_argument = declaration.descriptor != b"()V";
        if has_lock_argument {
            ops.push(Op::LoadReference(1));
            let nonnull = ops.len();
            ops.push(Op::NullBranch(false, 0));
            ops.extend([Op::PushNull, Op::Throw]);
            let set_lock = ops.len();
            if let Op::NullBranch(_, target) = &mut ops[nonnull] {
                *target = set_lock;
            }
        }
        ops.extend([
            Op::LoadReference(0),
            Op::LoadReference(usize::from(has_lock_argument)),
            Op::PutField(lock, CLASS),
            Op::ReturnVoid,
        ]);
        (ops, 2, 1 + usize::from(has_lock_argument))
    } else {
        match (
            declaration.name.as_slice(),
            declaration.descriptor.as_slice(),
        ) {
            (b"write", b"(I)V") => {
                let site = range_site(queue, pc)?;
                (
                    vec![
                        Op::Push(1),
                        Op::NewArray(ArrayKind::Char),
                        Op::StoreReference(2),
                        Op::LoadReference(2),
                        Op::Push(0),
                        Op::LoadInt(1),
                        Op::ArrayStore(ArrayKind::Char),
                        Op::LoadReference(0),
                        Op::LoadReference(2),
                        Op::Push(0),
                        Op::Push(1),
                        Op::CallInstance(site),
                        Op::ReturnVoid,
                    ],
                    4,
                    3,
                )
            }
            (b"write", b"([C)V") => {
                let site = range_site(queue, pc)?;
                (
                    vec![
                        Op::LoadReference(0),
                        Op::LoadReference(1),
                        Op::Push(0),
                        Op::LoadReference(1),
                        Op::ArrayLength,
                        Op::CallInstance(site),
                        Op::ReturnVoid,
                    ],
                    4,
                    2,
                )
            }
            (b"write", b"(Ljava/lang/String;)V") => {
                let site = byte_io::virtual_site(queue, CLASS, b"write", STRING_RANGE, pc)?;
                (
                    vec![
                        Op::LoadReference(0),
                        Op::LoadReference(1),
                        Op::Push(0),
                        Op::LoadReference(1),
                        Op::StringCall(StringCall::Length),
                        Op::CallInstance(site),
                        Op::ReturnVoid,
                    ],
                    4,
                    2,
                )
            }
            (b"write", STRING_RANGE) => build_string_range(queue, pc)?,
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
        max_stack,
        max_locals,
        parameters,
        return_type,
        owner: CLASS,
        access_flags: declaration.access_flags,
        is_static: false,
        constructor,
        name: declaration.name,
        descriptor: declaration.descriptor,
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    })
}

fn build_string_range(
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<(Vec<Op>, usize, usize), PrepareError> {
    let site = range_site(queue, pc)?;
    let bounds =
        ensure_runtime_exception_constructor(queue, ClassId::IndexOutOfBoundsException, pc)?;
    let mut ops = vec![
        Op::LoadReference(1),
        Op::StringCall(StringCall::Length),
        Op::StoreInt(4),
        Op::LoadInt(2),
        Op::Push(0),
    ];
    let mut invalid = vec![ops.len()];
    ops.push(Op::CompareBranch(Comparison::Less, 0));
    ops.extend([Op::LoadInt(3), Op::Push(0)]);
    invalid.push(ops.len());
    ops.push(Op::CompareBranch(Comparison::Less, 0));
    ops.extend([Op::LoadInt(3), Op::LoadInt(4)]);
    invalid.push(ops.len());
    ops.push(Op::CompareBranch(Comparison::Greater, 0));
    ops.extend([Op::LoadInt(2), Op::LoadInt(4), Op::LoadInt(3), Op::Subtract]);
    invalid.push(ops.len());
    ops.push(Op::CompareBranch(Comparison::Greater, 0));
    ops.extend([
        Op::LoadInt(3),
        Op::NewArray(ArrayKind::Char),
        Op::StoreReference(5),
        Op::LoadReference(1),
        Op::LoadInt(2),
        Op::LoadInt(2),
        Op::LoadInt(3),
        Op::Add,
        Op::LoadReference(5),
        Op::Push(0),
        Op::StringCall(StringCall::GetChars),
        Op::LoadReference(0),
        Op::LoadReference(5),
        Op::Push(0),
        Op::LoadInt(3),
        Op::CallInstance(site),
        Op::ReturnVoid,
    ]);
    let bounds_pc = ops.len();
    ops.extend([
        Op::AllocateObject(ClassId::IndexOutOfBoundsException),
        Op::Duplicate,
        Op::Call(bounds),
        Op::Throw,
    ]);
    for branch in invalid {
        if let Op::CompareBranch(_, target) = &mut ops[branch] {
            *target = bounds_pc;
        }
    }
    Ok((ops, 5, 6))
}
