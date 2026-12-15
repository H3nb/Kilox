// SPDX-License-Identifier: GPL-3.0-only

use super::rewrite_static::{rewrite_invoke_special, rewrite_invoke_static};
use super::rewrite_virtual::rewrite_invoke_virtual;
use super::*;

const ACC_STATIC: u16 = 0x0008;
const ACC_FINAL: u16 = 0x0010;
const ACC_SYNCHRONIZED: u16 = 0x0020;
const ACC_NATIVE: u16 = 0x0100;

pub struct BundleCompileState<'a, 'bytes> {
    pub class_files: &'a [ClassFile<'bytes>],
    pub mode: BundleMode,
    pub midlet: bool,
    pub allow_session_services: bool,
    pub entry_count: usize,
    pub environment: &'a mut ClassEnvironment,
    pub fields: &'a mut Vec<FieldProgram>,
    pub methods: &'a mut Vec<Option<MethodProgram>>,
    pub pending: &'a mut VecDeque<(ClassId, usize)>,
    pub method_ids: &'a mut BTreeMap<(ClassId, usize), usize>,
    pub user_method_count: &'a mut usize,
    pub call_sites: &'a mut Vec<CallSiteProgram>,
    pub stack_maps: &'a mut BTreeMap<usize, Vec<stack_map::Frame>>,
    pub string_literals: &'a mut Vec<JavaString>,
    pub reflection_callers: &'a mut std::collections::BTreeSet<ClassId>,
    pub deferred: Option<&'a mut (dyn DeferredBundleMethods + 'static)>,
    pub prepare_reflective_initializers: bool,
    pub reflective_initializers_prepared: bool,
}

pub(super) fn compile_queued_methods<'bytes>(
    state: &mut BundleCompileState<'_, 'bytes>,
) -> Result<(), PrepareError> {
    loop {
        let Some((owner, member_index)) = state.pending.pop_front() else {
            let mut queue = BundleMethodQueue {
                class_files: state.class_files,
                environment: state.environment,
                methods: state.methods,
                queued: state.pending,
                method_ids: state.method_ids,
                user_method_count: state.user_method_count,
                fields: state.fields,
                call_sites: state.call_sites,
            };
            if let Some(deferred) = state.deferred.as_deref_mut() {
                if deferred.enqueue_next(&mut queue)? {
                    continue;
                }
                state.deferred = None;
            }
            if state.prepare_reflective_initializers && !state.reflective_initializers_prepared {
                state.reflective_initializers_prepared = true;
                for index in 0..queue.environment.users.len() {
                    let class = queue.environment.users[index].id;
                    class_init::enqueue(class, &mut queue)?;
                }
            } else {
                break;
            }
            continue;
        };
        compile_one_method(state, owner, member_index)?;
    }
    Ok(())
}

fn compile_one_method<'bytes>(
    state: &mut BundleCompileState<'_, 'bytes>,
    owner: ClassId,
    member_index: usize,
) -> Result<(), PrepareError> {
    let method_id = *state
        .method_ids
        .get(&(owner, member_index))
        .ok_or_else(|| error(0, PrepareErrorKind::UnresolvedMethod))?;
    let class_index = match owner {
        ClassId::User(index) => usize::from(index)
            .checked_sub(state.environment.guest_offset)
            .ok_or_else(|| error(0, PrepareErrorKind::UnresolvedMethod))?,
        _ => unreachable!(),
    };
    let class = &state.class_files[class_index];
    let member = &class.methods[member_index];
    let mut method_diag = diagnostics::MethodContextGuard::new(
        class,
        class.utf8_bytes(member.name_index).unwrap_or(b"<unknown>"),
        class
            .utf8_bytes(member.descriptor_index)
            .unwrap_or(b"<unknown>"),
    );
    let declaration = &state
        .environment
        .class(owner)
        .ok_or(prepare_invariant(0, "known owner"))?
        .methods[member_index];
    let is_constructor = declaration.name == b"<init>";
    let is_static = declaration.access_flags & ACC_STATIC != 0;
    if declaration.access_flags & ACC_NATIVE != 0 {
        if state.environment.is_bootstrap_class(owner) {
            let owner_name = state
                .environment
                .class_name(owner)
                .ok_or(prepare_invariant(0, "known native owner"))?;
            let native_id = natives::NativeId::resolve(
                state.environment,
                owner_name,
                &declaration.name,
                &declaration.descriptor,
            )
            .ok_or_else(|| {
                error(
                    0,
                    PrepareErrorKind::UnsupportedNativeMethod(
                        "unregistered classlib native method",
                    ),
                )
            })?;
            let (parameters, return_type) =
                parse_reference_descriptor_in(&declaration.descriptor, state.environment)
                    .ok_or_else(|| error(0, PrepareErrorKind::InvalidMethodReference))?;
            state.methods[method_id] = Some(natives::build_method_program(
                native_id,
                owner,
                declaration,
                parameters,
                return_type,
                is_static,
            ));
            method_diag.finish();
            return Ok(());
        }
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("native methods are unsupported"),
        ));
    }
    if declaration.access_flags & ACC_SYNCHRONIZED != 0 && is_constructor {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("synchronized constructors are unsupported"),
        ));
    }
    let (parameters, return_type, catch_classes) = bundle_method_shape(
        class,
        member,
        state.environment,
        owner,
        state.midlet,
        is_constructor,
    )?;
    let code = member
        .code
        .as_ref()
        .ok_or(prepare_invariant(0, "checked Code"))?;
    let stack_map = stack_map::attribute(class, code)?;
    let mut method = MethodProgram::decode_typed_with_admission(
        code,
        parameters,
        return_type,
        owner,
        is_constructor,
        OpcodeAdmission {
            calls: true,
            references: true,
            monitors: state.mode != BundleMode::Singleton,
            large_methods: state.midlet,
        },
        is_static,
    )?;
    method.access_flags = declaration.access_flags;
    method.name = declaration.name.clone();
    method.descriptor = declaration.descriptor.clone();
    if is_static && method.access_flags & ACC_SYNCHRONIZED != 0 {
        class_reflection::ensure_field(state.environment, state.fields, 0)?;
    }
    let initializes_interface = method.name == b"<clinit>";
    let mut active_classes = std::collections::BTreeSet::new();
    if method.exception_handlers.len() != catch_classes.len() {
        return Err(error(0, PrepareErrorKind::InvalidExceptionHandler));
    }
    let mut resolved_handlers = Vec::with_capacity(method.exception_handlers.len());
    for (mut handler, catch_class) in method.exception_handlers.into_iter().zip(catch_classes) {
        if let Some(catch_opt) = catch_class {
            handler.catch_class = catch_opt;
            resolved_handlers.push(handler);
        }
    }
    method.exception_handlers = resolved_handlers;

    for instruction in &mut method.instructions {
        method_diag.set_instruction(instruction.pc, instruction.op);
        match instruction.op {
            Op::Invoke(cp) => rewrite_invoke_static(
                state,
                class,
                owner,
                initializes_interface,
                &mut active_classes,
                instruction,
                cp,
            )?,
            Op::InvokeSpecial(cp) => rewrite_invoke_special(
                state,
                class,
                owner,
                is_constructor,
                &mut active_classes,
                instruction,
                cp,
            )?,
            Op::InvokeVirtual(cp) | Op::InvokeInterface { index: cp, .. } => {
                rewrite_invoke_virtual(state, class, owner, instruction, cp)?;
            }
            _ => rewrite_constant_or_field(
                state,
                class,
                owner,
                initializes_interface,
                &mut active_classes,
                instruction,
            )?,
        }
    }
    method_diag.clear_instruction();
    lazy_link::record_stack_map_in_mode(
        state.stack_maps,
        method_id,
        stack_map,
        &method,
        class,
        state.environment,
        state.midlet,
    )?;
    state.methods[method_id] = Some(method);
    let mut queue = BundleMethodQueue {
        class_files: state.class_files,
        environment: state.environment,
        methods: state.methods,
        queued: state.pending,
        method_ids: state.method_ids,
        user_method_count: state.user_method_count,
        fields: state.fields,
        call_sites: state.call_sites,
    };
    for class in active_classes {
        class_init::enqueue(class, &mut queue)?;
    }
    method_diag.finish();
    Ok(())
}

#[allow(unused_variables, clippy::too_many_arguments)]
fn rewrite_constant_or_field<'bytes>(
    state: &mut BundleCompileState<'_, 'bytes>,
    class: &ClassFile<'bytes>,
    owner: ClassId,
    initializes_interface: bool,
    active_classes: &mut std::collections::BTreeSet<ClassId>,
    instruction: &mut Instruction,
) -> Result<(), PrepareError> {
    let BundleCompileState {
        class_files,
        mode,
        midlet,
        allow_session_services,
        entry_count,
        environment,
        fields,
        methods,
        pending,
        method_ids,
        user_method_count,
        call_sites,
        string_literals,
        reflection_callers,
        prepare_reflective_initializers,
        ..
    } = state;
    let mode = *mode;
    let midlet = *midlet;
    let allow_session_services = *allow_session_services;
    let entry_count = *entry_count;
    match instruction.op {
        Op::LoadConstant(cp) => {
            instruction.op = match class.constant_pool.get(cp as usize) {
                Some(Constant::Integer(value)) => Op::Push(*value),
                Some(Constant::String { .. }) => {
                    strings::literal(class, cp, string_literals, instruction.pc)?
                }
                Some(Constant::Float(bits)) => Op::PushFloat(*bits),
                Some(Constant::Class { .. }) => {
                    let name = referenced_class_name(class, cp, instruction.pc)?;
                    let Some(target) = environment.id_for_name(name) else {
                        if midlet {
                            instruction.op =
                                Op::LinkageError(environment.record_missing_class(name));
                            return Ok(());
                        }
                        return Err(error(
                            instruction.pc,
                            PrepareErrorKind::InvalidClassReference,
                        ));
                    };
                    class_reflection::ensure_field(environment, fields, instruction.pc)?;
                    Op::ClassCall(class_reflection::ClassCall::Literal(target))
                }
                _ => {
                    return Err(error(
                        instruction.pc,
                        PrepareErrorKind::InvalidConstantReference,
                    ))
                }
            };
        }
        Op::WideConstant(cp) => {
            instruction.op = match class.constant_pool.get(cp as usize) {
                Some(Constant::Long(value)) => Op::PushLong(*value),
                Some(Constant::Double(bits)) => Op::PushDouble(*bits),
                _ => {
                    return Err(error(
                        instruction.pc,
                        PrepareErrorKind::InvalidConstantReference,
                    ))
                }
            };
        }
        Op::CheckCastConstant(_)
        | Op::InstanceOfConstant(_)
        | Op::New(_)
        | Op::NewReferenceArrayConstant(_)
        | Op::NewMultiArrayConstant { .. } => {
            instruction.op = lazy_link::rewrite_class_constant_op(
                instruction.op,
                instruction.pc,
                class,
                owner,
                environment,
                active_classes,
                midlet,
            )?;
        }
        Op::GetField(cp, _) | Op::PutField(cp, _) | Op::GetStatic(cp) | Op::PutStatic(cp) => {
            let (field_owner_name, name, descriptor) =
                field_reference(class, cp as u16, instruction.pc)?;
            if field_owner_name == math::CLASS_NAME {
                instruction.op =
                    math::read_constant(instruction.op, name, descriptor, instruction.pc)?;
                return Ok(());
            }
            if let Some(stroke) = environment.profile_factory.bootstrap().integer_constant(
                field_owner_name,
                name,
                descriptor,
            ) {
                if !matches!(instruction.op, Op::GetStatic(_)) {
                    return Err(error(
                        instruction.pc,
                        PrepareErrorKind::InvalidFieldReference,
                    ));
                }
                instruction.op = Op::Push(stroke);
                return Ok(());
            }
            let Some(field_owner) = environment.id_for_name(field_owner_name) else {
                if midlet {
                    instruction.op =
                        Op::LinkageError(environment.record_missing_class(field_owner_name));
                    return Ok(());
                }
                return Err(error(
                    instruction.pc,
                    PrepareErrorKind::InvalidFieldReference,
                ));
            };
            if !class_is_accessible_from(environment, field_owner, owner) {
                if midlet {
                    instruction.op = Op::DeferredTrap(DeferredTrap::LinkageOrVerify);
                    return Ok(());
                }
                return Err(error(
                    instruction.pc,
                    PrepareErrorKind::InvalidFieldReference,
                ));
            }
            let field_id = match environment.resolve_field(fields, field_owner, name, descriptor) {
                Some(field_id) => field_id,
                None => match java_thread::resolve_priority_constant(
                    environment,
                    fields,
                    field_owner,
                    name,
                    descriptor,
                    instruction.pc,
                )? {
                    Some(field_id) => field_id,
                    None => {
                        if let Some(constant) = environment
                            .profile_factory
                            .bootstrap()
                            .inherited_integer_constant(environment, field_owner, name, descriptor)
                        {
                            if !matches!(instruction.op, Op::GetStatic(_)) {
                                return Err(error(
                                    instruction.pc,
                                    PrepareErrorKind::InvalidFieldReference,
                                ));
                            }
                            instruction.op = Op::Push(constant);
                            return Ok(());
                        }
                        if midlet {
                            instruction.op = Op::LinkageError(environment.record_missing_member(
                                field_owner_name,
                                name,
                                descriptor,
                            ));
                            return Ok(());
                        }
                        return Err(error(instruction.pc, PrepareErrorKind::UnresolvedField));
                    }
                },
            };
            let field = &fields[field_id];
            let is_static = matches!(instruction.op, Op::GetStatic(_) | Op::PutStatic(_));
            let is_write = matches!(instruction.op, Op::PutField(..) | Op::PutStatic(_));
            if field.is_static != is_static
                || !member_is_accessible_from(environment, field.owner, field.access_flags, owner)
                || (is_write && field.access_flags & ACC_FINAL != 0 && field.owner != owner)
                || (is_write
                    && is_static
                    && !initializes_interface
                    && environment
                        .class(field.owner)
                        .is_some_and(|class| class.is_interface))
            {
                if midlet {
                    instruction.op = Op::DeferredTrap(DeferredTrap::LinkageOrVerify);
                    return Ok(());
                }
                return Err(error(
                    instruction.pc,
                    PrepareErrorKind::InvalidFieldReference,
                ));
            }
            if is_static {
                active_classes.insert(field.owner);
            }
            instruction.op = match instruction.op {
                Op::GetField(..) => Op::GetField(field_id, field_owner),
                Op::PutField(..) => Op::PutField(field_id, field_owner),
                Op::GetStatic(_) => Op::GetStatic(field_id),
                Op::PutStatic(_) => Op::PutStatic(field_id),
                _ => unreachable!(),
            };
        }
        _ => {}
    }
    Ok(())
}
