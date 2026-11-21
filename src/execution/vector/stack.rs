// SPDX-License-Identifier: GPL-3.0-only
//! CLDC Stack shares Vector's guest storage and monitor.

use super::*;

pub(super) const CLASS: ClassId = ClassId::Stack;
pub(super) const NAME: &[u8] = b"java/util/Stack";

const METHODS: &[(&[u8], &[u8])] = &[
    (b"<init>", b"()V"),
    (b"empty", b"()Z"),
    (b"peek", b"()Ljava/lang/Object;"),
    (b"pop", b"()Ljava/lang/Object;"),
    (b"push", b"(Ljava/lang/Object;)Ljava/lang/Object;"),
    (b"search", b"(Ljava/lang/Object;)I"),
];

pub(super) fn register(environment: &mut ClassEnvironment) {
    environment.by_name.insert(NAME.to_vec(), CLASS);
    environment.bootstrap.push(ClassInfo {
        id: CLASS,
        name: NAME.to_vec(),
        access_flags: 0x0001,
        superclass: Some(super::CLASS),
        interfaces: Vec::new(),
        is_interface: false,
        is_abstract: false,
        instance_field_count: 0,
        instance_layout: Vec::new(),
        declared_fields: Vec::new(),
        methods: METHODS
            .iter()
            .map(|&(name, descriptor)| MethodDeclaration {
                name: name.to_vec(),
                descriptor: descriptor.to_vec(),
                access_flags: if name == b"<init>" { 0x0001 } else { 0x0021 },
                program_method: None,
            })
            .collect(),
    });
}

fn vector_site(
    queue: &mut BundleMethodQueue<'_, '_>,
    name: &[u8],
    descriptor: &[u8],
    pc: usize,
) -> Result<usize, PrepareError> {
    byte_io::virtual_site(queue, super::CLASS, name, descriptor, pc)
}

pub(super) fn build(
    declaration: MethodDeclaration,
    parameters: Vec<ValueType>,
    return_type: ReturnType,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<MethodProgram, PrepareError> {
    if declaration.name == b"<init>" {
        let parent = enqueue(super::CLASS, 0, queue, pc)?;
        return Ok(bootstrap_super_constructor(CLASS, parent));
    }

    let mut ops = vec![Op::LoadReference(0), Op::MonitorEnter];
    let exception_slot = match declaration.name.as_slice() {
        b"empty" => {
            ops.push(Op::Vector(Call::IsEmpty));
            1
        }
        b"peek" | b"pop" => {
            let throw = checked_exception::enqueue(ClassId::EmptyStackException, 0, queue, pc)?;
            ops.push(Op::Vector(Call::Size));
            let nonempty = ops.len() + 5;
            ops.extend([
                Op::ZeroBranch(Comparison::Greater, nonempty),
                Op::AllocateObject(ClassId::EmptyStackException),
                Op::Duplicate,
                Op::Call(throw),
                Op::Throw,
            ]);
            if declaration.name == b"pop" {
                ops.extend([
                    Op::Vector(Call::Size),
                    Op::Push(1),
                    Op::Subtract,
                    Op::StoreInt(1),
                ]);
            }
            ops.push(Op::Vector(Call::Last));
            if declaration.name == b"pop" {
                ops.push(Op::Vector(Call::Remove));
            }
            2
        }
        b"push" => {
            let add = vector_site(queue, b"addElement", b"(Ljava/lang/Object;)V", pc)?;
            ops.extend([
                Op::LoadReference(0),
                Op::LoadReference(1),
                Op::CallInstance(add),
                Op::LoadReference(1),
            ]);
            2
        }
        b"search" => {
            let last = vector_site(queue, b"lastIndexOf", b"(Ljava/lang/Object;)I", pc)?;
            ops.extend([
                Op::LoadReference(0),
                Op::LoadReference(1),
                Op::CallInstance(last),
                Op::StoreInt(2),
                Op::LoadInt(2),
            ]);
            let missing = ops.len() + 5;
            ops.extend([
                Op::ZeroBranch(Comparison::Less, missing),
                Op::Vector(Call::Size),
                Op::LoadInt(2),
                Op::Subtract,
                Op::Goto(missing + 1),
                Op::Push(-1),
            ]);
            3
        }
        _ => return Err(error(pc, PrepareErrorKind::UnresolvedMethod)),
    };
    Ok(synchronized_method(
        CLASS,
        declaration,
        parameters,
        return_type,
        ops,
        exception_slot,
        2,
    ))
}
