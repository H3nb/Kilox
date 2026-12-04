// SPDX-License-Identifier: GPL-3.0-only

use super::*;

pub(super) fn program_references_class(program: &IntProgram, matches: fn(ClassId) -> bool) -> bool {
    let matches_type = |value_type| match value_type {
        ValueType::Reference(class) => matches(class),
        _ => false,
    };
    program
        .fields
        .iter()
        .any(|field| matches_type(field.value_type))
        || program.methods.iter().any(|method| {
            let matches_return = match method.return_type {
                ReturnType::Reference(class) => matches(class),
                _ => false,
            };
            matches(method.owner)
                || method.parameters.iter().copied().any(matches_type)
                || matches_return
                || method
                    .exception_handlers
                    .iter()
                    .any(|handler| handler.catch_class.is_some_and(matches))
                || method
                    .instructions
                    .iter()
                    .any(|instruction| match instruction.op {
                        Op::AllocateObject(class)
                        | Op::NewTypedArray(class)
                        | Op::CheckCast(class)
                        | Op::InstanceOf(class) => matches(class),
                        Op::NewMultiArray {
                            mut class,
                            dimensions,
                        } => {
                            for _ in 0..dimensions {
                                if matches(class) {
                                    return true;
                                }
                                class = match program.class_environment.reference_component(class) {
                                    Some(component) => component,
                                    None => return false,
                                };
                            }
                            false
                        }
                        Op::Media(call) => {
                            call.operands().iter().copied().any(matches_type)
                                || call
                                    .result(&program.class_environment)
                                    .is_some_and(matches_type)
                        }
                        Op::ClassCall(call) => {
                            call.parameters().iter().copied().any(matches_type)
                                || matches_type(call.result())
                        }
                        Op::RmsCall(call) => {
                            call.parameters().iter().copied().any(matches_type)
                                || call
                                    .result(&program.class_environment)
                                    .is_some_and(matches_type)
                        }
                        Op::RmsEnumeration(call) => {
                            call.parameters().iter().copied().any(matches_type)
                                || call.result().is_some_and(matches_type)
                                || matches_type(call.receiver())
                        }
                        _ => false,
                    })
        })
}

pub(super) fn uses_strings(program: &IntProgram) -> bool {
    http_connection::uses(program)
        || list::uses(program)
        || media::uses_listeners(&program.class_environment)
        || string_buffer::uses(program)
        || form::uses_text(program)
        || form::uses_choice(program)
        || form::uses_alerts(program)
        || program_references_class(program, |class| class == ClassId::String)
        || program
            .methods
            .iter()
            .flat_map(|m| &m.instructions)
            .any(|i| {
                matches!(
                    i.op,
                    Op::StringLiteral(_)
                        | Op::MidletAppProperty(..)
                        | Op::MidletPlatformRequest(..)
                        | Op::StringCall(_)
                        | Op::DoubleText(_)
                        | Op::FloatText(_)
                        | Op::SystemCall(SystemCall::GetProperty)
                        | Op::StringInit(_)
                ) || matches!(i.op, Op::BoxedIntegral(call) if call.result() == ValueType::Reference(ClassId::String))
            })
}
