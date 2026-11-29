// SPDX-License-Identifier: GPL-3.0-only
//! CLDC Object methods and their bound platform overrides.

use super::*;

const CLASSES: [ClassId; 5] = [
    ClassId::Object,
    ClassId::String,
    ClassId::BoxedByte,
    ClassId::BoxedInteger,
    ClassId::BoxedLong,
];

#[derive(Clone, Copy)]
enum Method {
    Equals,
    HashCode,
    ToString,
}

impl Method {
    fn signature(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Self::Equals => (b"equals", b"(Ljava/lang/Object;)Z"),
            Self::HashCode => (b"hashCode", b"()I"),
            Self::ToString => (b"toString", b"()Ljava/lang/String;"),
        }
    }

    fn resolve(name: &[u8], descriptor: &[u8]) -> Option<Self> {
        [Self::Equals, Self::HashCode, Self::ToString]
            .into_iter()
            .find(|method| method.signature() == (name, descriptor))
    }

    fn parameter_count(self) -> usize {
        usize::from(matches!(self, Self::Equals))
    }

    fn body(
        self,
        owner: ClassId,
        queue: &mut BundleMethodQueue<'_, '_>,
        pc: usize,
    ) -> Result<Vec<Op>, PrepareError> {
        if matches!(self, Self::ToString) {
            return description(owner, queue, pc);
        }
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
                return Ok(ops);
            }
            (ClassId::Object, Self::HashCode) => Op::SystemCall(SystemCall::IdentityHashCode),
            (ClassId::String, Self::Equals) => Op::StringCall(StringCall::Equals),
            (ClassId::String, Self::HashCode) => Op::StringCall(StringCall::HashCode),
            (ClassId::BoxedByte | ClassId::BoxedInteger | ClassId::BoxedLong, method) => {
                let kind = boxed_integral::Kind::of_class(owner).expect("bound wrapper");
                let call = match method {
                    Self::Equals => boxed_integral::InstanceCall::Equals,
                    Self::HashCode => boxed_integral::InstanceCall::HashCode,
                    Self::ToString => unreachable!("description handled separately"),
                };
                Op::BoxedIntegral(boxed_integral::Call::Instance(kind, call))
            }
            _ => unreachable!("unbound equality or hash implementation"),
        };
        ops.extend([op, Op::ReturnInt]);
        Ok(ops)
    }
}

fn description(
    owner: ClassId,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<Vec<Op>, PrepareError> {
    let op = match owner {
        ClassId::Object => {
            class_reflection::ensure_field(queue.environment, queue.fields, pc)?;
            let hash = byte_io::virtual_site(queue, owner, b"hashCode", b"()I", pc)?;
            return Ok(vec![
                Op::LoadReference(0),
                Op::ClassCall(ClassCall::GetClass(ClassId::Object)),
                Op::ClassCall(ClassCall::GetName),
                Op::Push(i32::from(b'@')),
                Op::StringCall(StringCall::CharValue),
                Op::StringCall(StringCall::Concat),
                Op::LoadReference(0),
                Op::CallInstance(hash),
                Op::BoxedIntegral(boxed_integral::Call::UnsignedText(
                    boxed_integral::UnsignedRadix::Hex,
                )),
                Op::StringCall(StringCall::Concat),
                Op::ReturnReference,
            ]);
        }
        ClassId::String => Op::StringCall(StringCall::ToString),
        ClassId::Class => Op::ClassCall(ClassCall::ToString),
        ClassId::BoxedByte | ClassId::BoxedInteger | ClassId::BoxedLong => {
            Op::BoxedIntegral(boxed_integral::Call::Instance(
                boxed_integral::Kind::of_class(owner).expect("bound wrapper"),
                boxed_integral::InstanceCall::Text,
            ))
        }
        _ => unreachable!("unbound description"),
    };
    Ok(vec![Op::LoadReference(0), op, Op::ReturnReference])
}

pub(super) fn missing_description_override(
    environment: &ClassEnvironment,
    receiver: ClassId,
    name: &[u8],
    descriptor: &[u8],
) -> bool {
    (name, descriptor) == Method::ToString.signature()
        && [ClassId::Thread, ClassId::Vector, ClassId::Hashtable]
            .into_iter()
            .any(|class| environment.is_assignable(receiver, class))
}

pub(super) fn supports(name: &[u8], descriptor: &[u8]) -> bool {
    Method::resolve(name, descriptor).is_some()
}

pub(super) fn generated(method: &MethodProgram) -> bool {
    (CLASSES.contains(&method.owner) && supports(&method.name, &method.descriptor))
        || (method.owner == ClassId::Class
            && (method.name.as_slice(), method.descriptor.as_slice())
                == Method::ToString.signature())
}

pub(super) fn valid_receiver(frame: &IntFrame, method: &MethodProgram, id: ObjectId) -> bool {
    if !generated(method) {
        return true;
    }
    let receiver = Value::Object(id);
    let arguments = method.parameters.len() + 1;
    frame.locals.first() == Some(&Some(receiver))
        && (!(1..=arguments).contains(&frame.position) || frame.stack.first() == Some(&receiver))
        && (!matches!(method.instructions[frame.position].op, Op::CallInstance(_))
            || frame.stack.last() == Some(&receiver))
}

pub(super) fn register(environment: &mut ClassEnvironment) {
    for owner in CLASSES {
        if let Some(class) = environment.class_mut(owner) {
            for method in [Method::Equals, Method::HashCode, Method::ToString] {
                let (name, descriptor) = method.signature();
                class.methods.push(MethodDeclaration {
                    name: name.to_vec(),
                    descriptor: descriptor.to_vec(),
                    access_flags: 0x0001,
                    program_method: None,
                });
            }
            if owner == ClassId::Object {
                for call in [
                    ObjectMonitorCall::Wait,
                    ObjectMonitorCall::WaitTimeout,
                    ObjectMonitorCall::WaitTimeoutNanos,
                    ObjectMonitorCall::Notify,
                    ObjectMonitorCall::NotifyAll,
                ] {
                    let (name, descriptor) = call.signature();
                    class.methods.push(MethodDeclaration {
                        name: name.to_vec(),
                        descriptor: descriptor.to_vec(),
                        access_flags: 0x0011,
                        program_method: None,
                    });
                }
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
    let member = queue.environment.class(owner)?.methods.get(index)?;
    let method = Method::resolve(&member.name, &member.descriptor)?;
    if !(CLASSES.contains(&owner) || owner == ClassId::Class && matches!(method, Method::ToString))
    {
        return None;
    }
    let member = member.clone();
    if let Some(id) = member.program_method {
        return Some(Ok(id));
    }
    let body = match method.body(owner, queue, pc) {
        Ok(body) => body,
        Err(reason) => return Some(Err(reason)),
    };
    let arguments = method.parameter_count();
    if queue.methods.try_reserve(1).is_err() {
        return Some(Err(error(pc, PrepareErrorKind::AllocationFailed)));
    }
    let id = queue.methods.len();
    queue.methods.push(Some(MethodProgram {
        code_len: body.len(),
        instructions: body
            .into_iter()
            .enumerate()
            .map(|(pc, op)| Instruction { pc, op })
            .collect(),
        max_locals: arguments + 1,
        max_stack: if matches!(method, Method::ToString) {
            2
        } else {
            arguments + 1
        },
        parameters: vec![ValueType::Reference(ClassId::Object); arguments],
        return_type: if matches!(method, Method::ToString) {
            ReturnType::Reference(ClassId::String)
        } else {
            ReturnType::Int
        },
        owner,
        access_flags: member.access_flags,
        is_static: false,
        constructor: false,
        name: member.name,
        descriptor: member.descriptor,
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    }));
    queue.environment.class_mut(owner).unwrap().methods[index].program_method = Some(id);
    Some(Ok(id))
}
