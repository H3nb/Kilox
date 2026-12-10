// SPDX-License-Identifier: GPL-3.0-only

use super::*;

fn is_prepared_callback(method: &MethodProgram, environment: &ClassEnvironment) -> bool {
    (environment.is_bundle_class(method.owner)
        || method.owner == environment.midp_id(MidpClass::Canvas)
            && ui::is_canvas_callback((method.name.as_slice(), method.descriptor.as_slice()))
        || game_canvas_binding::is_default_paint(method, environment))
        && !method.is_static
        && is_host_callback_access(method.access_flags)
        && !method.constructor
        && method.native_hook.is_none()
        && (is_callback_descriptor(&method.descriptor)
            || ui::is_listener_callback(method)
            || media::is_listener_callback(method))
}

pub(in crate::execution) fn prepared_callback(
    program: &IntProgram,
    receiver_class: ClassId,
    name: &[u8],
    descriptor: &[u8],
) -> Option<usize> {
    let environment = &program.class_environment;
    let (declaring, index) =
        select_class_implementation(environment, receiver_class, name, descriptor)?;
    let method = environment.class(declaring)?.methods[index].program_method?;
    is_prepared_callback(program.methods.get(method)?, environment).then_some(method)
}

pub(in crate::execution) fn argument_matches(
    value: Value,
    expected: ValueType,
    program: &IntProgram,
    objects: &[ObjectRecord],
) -> bool {
    match (value, expected) {
        (Value::Int(_), ValueType::Int)
        | (Value::Long(_), ValueType::Long)
        | (Value::Float(_), ValueType::Float)
        | (Value::Double(_), ValueType::Double)
        | (Value::Null, ValueType::Reference(_)) => true,
        (Value::Object(id), ValueType::Reference(class)) => {
            heap_object(objects, id).is_some_and(|object| {
                object.construction_complete
                    && program.class_environment.is_assignable(object.class, class)
            })
        }
        _ => false,
    }
}
