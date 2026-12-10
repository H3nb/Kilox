// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeSet;

use super::*;

/// Returns the deterministic set of all JVM internal class names (e.g.
/// `"java/lang/String"`, `"javax/microedition/m3g/World"`) supported by
/// Kilox's built-in VM runtime plus the supplied [`ClasslibBundle`] profile
/// archives.
///
/// Used by static API coverage auditing tools to identify missing JSR or
/// vendor classes without duplicating hardcoded allowlists.
pub fn supported_standard_classes(bundles: &[ClasslibBundle]) -> BTreeSet<String> {
    let mut env = ClassEnvironment::bootstrap();
    env.enable_lcdui_objects();
    byte_io::register_classes(&mut env);
    byte_input::register_classes(&mut env, true);
    reader::register(&mut env);
    writer::register(&mut env);
    http_connection::register_classes(&mut env);
    command::register_classes(&mut env);
    rms_binding::register_classes(&mut env);
    class_reflection::register_classes(&mut env);
    media::register(&mut env, true);
    env.enable_ui();
    form_binding::register_classes(&mut env, true);
    env.enable_midlet();
    env.enable_midlet_state_change_exception();
    env.enable_enumeration();
    env.enable_connection_not_found_exception();

    let mut classes = BTreeSet::new();
    for name in env.by_name.keys() {
        if !name.starts_with(b"[") {
            if let Ok(text) = std::str::from_utf8(name) {
                classes.insert(text.to_owned());
            }
        }
    }

    // Conditionally-registered or static-opcode VM built-ins (activated on
    // demand when a guest bundle references them).
    for name in [
        "java/lang/System",
        "java/lang/Float",
        "java/lang/Double",
        "java/lang/Long",
        "java/lang/Integer",
        "java/lang/Byte",
        "java/lang/Error",
        "java/lang/NoClassDefFoundError",
        "java/lang/SecurityException",
        "java/lang/InstantiationException",
        "java/lang/IllegalAccessException",
        "java/lang/ref/Reference",
        "java/lang/ref/WeakReference",
        "java/io/IOException",
        "java/io/EOFException",
        "java/io/UTFDataFormatException",
        "java/io/PrintStream",
        "java/util/NoSuchElementException",
    ] {
        classes.insert(name.to_owned());
    }

    if let Ok(catalog) = classlib::open(bundles) {
        for entry in catalog.names() {
            if let Some(internal) = entry.strip_suffix(".class") {
                classes.insert(internal.to_owned());
            }
        }
    }

    classes
}

pub(in crate::execution) fn program_references_class(
    program: &IntProgram,
    matches: impl Fn(ClassId) -> bool,
) -> bool {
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
                    .any(|handler| handler.catch_class.is_some_and(&matches))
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
                        Op::ProfileCall(ProfileCall::Media(call)) => {
                            call.operands_in(&program.class_environment)
                                .into_iter()
                                .any(matches_type)
                                || call
                                    .result(&program.class_environment)
                                    .is_some_and(matches_type)
                        }
                        Op::ClassCall(call) => {
                            call.parameters().iter().copied().any(matches_type)
                                || matches_type(call.result())
                        }
                        Op::ProfileCall(ProfileCall::RmsCall(call)) => {
                            call.parameters_in(&program.class_environment)
                                .into_iter()
                                .any(matches_type)
                                || call
                                    .result(&program.class_environment)
                                    .is_some_and(matches_type)
                        }
                        _ => false,
                    })
        })
}

pub(in crate::execution) fn uses_strings(program: &IntProgram) -> bool {
    http_connection::uses(program)
        || media::uses_listeners(&program.class_environment)
        || program_references_class(program, |class| class == ClassId::String)
        || program
            .methods
            .iter()
            .flat_map(|m| &m.instructions)
            .any(|i| {
                matches!(
                    i.op,
                    Op::StringLiteral(_)
                        | Op::ProfileCall(ProfileCall::MidletAppProperty(..))
                        | Op::ProfileCall(ProfileCall::MidletPlatformRequest(..))
                        | Op::StringCall(_)
                        | Op::DoubleText(_)
                        | Op::FloatText(_)
                        | Op::SystemCall(SystemCall::GetProperty)
                        | Op::StringInit(_)
                ) || matches!(i.op, Op::BoxedIntegral(call) if call.result() == ValueType::Reference(ClassId::String))
            })
}
