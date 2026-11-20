// SPDX-License-Identifier: GPL-3.0-only
//! Virtual equality and hashing for the CLDC root class and bound overrides.

use super::*;

const CLASSES: [ClassId; 4] = [
    ClassId::Object,
    ClassId::String,
    ClassId::BoxedInteger,
    ClassId::BoxedLong,
];

#[derive(Clone, Copy)]
enum Method {
    Equals,
    HashCode,
}

impl Method {
    fn signature(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::Equals => (b"equals", b"(Ljava/lang/Object;)Z"),
            Self::HashCode => (b"hashCode", b"()I"),
        }
    }

    fn resolve(name: &[u8], descriptor: &[u8]) -> Option<Self> {
        [Self::Equals, Self::HashCode]
            .into_iter()
            .find(|method| method.signature() == (name, descriptor))
    }

    fn parameter_count(self) -> usize {
        usize::from(matches!(self, Self::Equals))
    }

    fn body(self, owner: ClassId) -> Vec<Op> {
        let mut ops = vec![Op::LoadReference(0)];
        if matches!(self, Self::Equals) {
            ops.push(Op::LoadReference(1));
        }
        let op = match (owner, self) {
            (ClassId::Object, Self::Equals) => {
                ops.extend([
                    Op::ReferenceCompareBranch(Comparison::Equal, 5),
                    Op::Push(0),
                    Op::ReturnInt,
                    Op::Push(1),
                    Op::ReturnInt,
                ]);
                return ops;
            }
            (ClassId::Object, Self::HashCode) => Op::SystemCall(SystemCall::IdentityHashCode),
            (ClassId::String, Self::Equals) => Op::StringCall(StringCall::Equals),
            (ClassId::String, Self::HashCode) => Op::StringCall(StringCall::HashCode),
            (ClassId::BoxedInteger | ClassId::BoxedLong, method) => {
                let kind = boxed_integral::Kind::of_class(owner).expect("bound wrapper");
                let call = match method {
                    Self::Equals => boxed_integral::InstanceCall::Equals,
                    Self::HashCode => boxed_integral::InstanceCall::HashCode,
                };
                Op::BoxedIntegral(boxed_integral::Call::Instance(kind, call))
            }
            _ => unreachable!("unbound equality or hash implementation"),
        };
        ops.extend([op, Op::ReturnInt]);
        ops
    }
}

pub(super) fn supports(name: &[u8], descriptor: &[u8]) -> bool {
    Method::resolve(name, descriptor).is_some()
}

pub(super) fn generated(method: &MethodProgram) -> bool {
    CLASSES.contains(&method.owner) && supports(&method.name, &method.descriptor)
}

pub(super) fn valid_receiver(frame: &IntFrame, method: &MethodProgram, id: ObjectId) -> bool {
    if !generated(method) {
        return true;
    }
    let receiver = Value::Object(id);
    let arguments = method.parameters.len() + 1;
    frame.locals.first() == Some(&Some(receiver))
        && (!(1..=arguments).contains(&frame.position) || frame.stack.first() == Some(&receiver))
}

pub(super) fn register(environment: &mut ClassEnvironment) {
    for owner in CLASSES {
        if let Some(class) = environment.class_mut(owner) {
            for method in [Method::Equals, Method::HashCode] {
                let (name, descriptor) = method.signature();
                class.methods.push(MethodDeclaration {
                    name: name.to_vec(),
                    descriptor: descriptor.to_vec(),
                    access_flags: 0x0001,
                    program_method: None,
                });
            }
        }
    }
}

pub(super) fn enqueue(
    owner: ClassId,
    index: usize,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Option<Result<usize, PrepareError>> {
    if !CLASSES.contains(&owner) {
        return None;
    }
    let class = queue.environment.class_mut(owner)?;
    let member = class.methods.get_mut(index)?;
    let method = Method::resolve(&member.name, &member.descriptor)?;
    if let Some(id) = member.program_method {
        return Some(Ok(id));
    }
    if queue.methods.try_reserve(1).is_err() {
        return Some(Err(error(pc, PrepareErrorKind::AllocationFailed)));
    }
    let body = method.body(owner);
    let arguments = method.parameter_count();
    let id = queue.methods.len();
    queue.methods.push(Some(MethodProgram {
        code_len: body.len(),
        instructions: body
            .into_iter()
            .enumerate()
            .map(|(pc, op)| Instruction { pc, op })
            .collect(),
        max_locals: arguments + 1,
        max_stack: arguments + 1,
        parameters: vec![ValueType::Reference(ClassId::Object); arguments],
        return_type: ReturnType::Int,
        owner,
        access_flags: member.access_flags,
        is_static: false,
        constructor: false,
        name: member.name.clone(),
        descriptor: member.descriptor.clone(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    }));
    member.program_method = Some(id);
    Some(Ok(id))
}
