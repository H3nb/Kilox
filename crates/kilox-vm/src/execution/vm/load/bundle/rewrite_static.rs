// SPDX-License-Identifier: GPL-3.0-only

use super::compile::BundleCompileState;
use super::*;
use crate::execution::vm::profile::ApplicationCallStage;

const ACC_PUBLIC: u16 = 0x0001;
const ACC_PRIVATE: u16 = 0x0002;
const ACC_STATIC: u16 = 0x0008;
const ACC_SUPER: u16 = 0x0020;
const ACC_NATIVE: u16 = 0x0100;

#[allow(unused_variables, clippy::too_many_arguments)]
pub fn rewrite_invoke_static<'bytes>(
    state: &mut BundleCompileState<'_, 'bytes>,
    class: &ClassFile<'bytes>,
    owner: ClassId,
    initializes_interface: bool,
    active_classes: &mut std::collections::BTreeSet<ClassId>,
    instruction: &mut Instruction,
    cp: u16,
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
    let (target_owner, name, descriptor) = method_reference(class, cp, instruction.pc)?;
    if let Some(call) = MathCall::resolve(target_owner, name, descriptor) {
        instruction.op = Op::Math(call);
        return Ok(());
    }
    if let Some(call) = DoubleTextCall::resolve(target_owner, name, descriptor) {
        instruction.op = Op::DoubleText(call);
        return Ok(());
    }
    if let Some(call) = FloatTextCall::resolve(target_owner, name, descriptor) {
        instruction.op = Op::FloatText(call);
        return Ok(());
    }
    if let Some(call) = StringCall::resolve_static(target_owner, name, descriptor) {
        instruction.op = Op::StringCall(call);
        return Ok(());
    }
    macro_rules! bundle_queue {
        () => {
            BundleMethodQueue {
                class_files,
                environment,
                methods,
                queued: pending,
                method_ids,
                user_method_count,
                fields,
                call_sites,
            }
        };
    }
    if strings::resolves_object_value(target_owner, name, descriptor) {
        let mut queue = bundle_queue!();
        instruction.op = Op::Call(strings::enqueue_object_value(
            &mut queue,
            string_literals,
            instruction.pc,
        )?);
        return Ok(());
    }
    if let Some(call) = ScalarBitsCall::resolve(target_owner, name, descriptor) {
        instruction.op = Op::ScalarBits(call);
        return Ok(());
    }
    if let Some(call) = boxed_integral::Call::resolve(target_owner, name, descriptor, true) {
        instruction.op = Op::BoxedIntegral(call);
        return Ok(());
    }
    if let Some(call) = ClassCall::resolve_static(target_owner, name, descriptor) {
        *prepare_reflective_initializers = true;
        class_reflection::ensure_field(environment, fields, instruction.pc)?;
        instruction.op = Op::ClassCall(call);
        return Ok(());
    }
    let bootstrap = environment.profile_factory.bootstrap();
    let call = (target_owner, name, descriptor);
    if let Some(op) = bootstrap.lower_library_call(
        call,
        true,
        allow_session_services,
        &mut bundle_queue!(),
        instruction.pc,
    )? {
        instruction.op = op;
        return Ok(());
    }
    if is_system_arraycopy(target_owner, name, descriptor) {
        instruction.op = Op::ArrayCopy;
        return Ok(());
    }
    if is_system_gc(target_owner, name, descriptor)
        && matches!(
            environment.id_for_name(target_owner),
            None | Some(ClassId::System)
        )
    {
        instruction.op = Op::SystemGc;
        return Ok(());
    }
    if (target_owner, name, descriptor)
        == (b"java/lang/System".as_slice(), b"currentTimeMillis", b"()J")
        && matches!(
            environment.id_for_name(target_owner),
            None | Some(ClassId::System)
        )
    {
        if !allow_session_services {
            return Err(error(
                instruction.pc,
                PrepareErrorKind::UnsupportedMethod(
                    "System.currentTimeMillis requires a package session",
                ),
            ));
        }
        instruction.op = Op::CurrentTimeMillis;
        return Ok(());
    }
    if let Some(call) = SystemCall::resolve(target_owner, name, descriptor) {
        instruction.op = Op::SystemCall(call);
        return Ok(());
    }
    let Some(symbolic_owner) = environment.id_for_name(target_owner) else {
        if midlet {
            instruction.op = Op::LinkageError(environment.record_missing_class(target_owner));
            return Ok(());
        }
        return Err(error(
            instruction.pc,
            PrepareErrorKind::InvalidMethodReference,
        ));
    };
    if !class_is_accessible_from(environment, symbolic_owner, owner) {
        if midlet {
            instruction.op = Op::DeferredTrap(DeferredTrap::LinkageOrVerify);
            return Ok(());
        }
        return Err(error(
            instruction.pc,
            PrepareErrorKind::InvalidMethodReference,
        ));
    }
    let Some((declaring_owner, target_index)) =
        resolve_symbolic_method(environment, symbolic_owner, name, descriptor)
    else {
        if midlet {
            instruction.op =
                Op::LinkageError(environment.record_missing_member(target_owner, name, descriptor));
            return Ok(());
        }
        return Err(error(instruction.pc, PrepareErrorKind::UnresolvedMethod));
    };
    if bootstrap.requires_exact_owner(environment, declaring_owner) {
        return Err(error(
            instruction.pc,
            PrepareErrorKind::UnsupportedMethod("RecordStore calls require the exact API owner"),
        ));
    }
    let target = &environment
        .class(declaring_owner)
        .ok_or(prepare_invariant(instruction.pc, "declaring class"))?
        .methods[target_index];
    match check_guest_method_access(environment, declaring_owner, target, owner, instruction.pc) {
        Ok(_) => {}
        Err(_) if midlet => {
            instruction.op = Op::DeferredTrap(DeferredTrap::LinkageOrVerify);
            return Ok(());
        }
        Err(err) => return Err(err),
    }
    if target.access_flags & ACC_STATIC == 0 {
        if midlet {
            instruction.op = Op::DeferredTrap(DeferredTrap::LinkageOrVerify);
            return Ok(());
        }
        return Err(error(
            instruction.pc,
            PrepareErrorKind::InvalidMethodReference,
        ));
    }
    if target.access_flags & ACC_NATIVE != 0 {
        let owner_name = environment
            .class_name(declaring_owner)
            .ok_or(prepare_invariant(instruction.pc, "known native owner"))?;
        if environment.is_bootstrap_class(declaring_owner)
            && natives::NativeId::resolve(environment, owner_name, name, descriptor).is_some()
        {
            // Fall through to enqueue and invoke the registered classlib native wrapper.
        } else {
            let service = SessionService::resolve(owner_name, name, descriptor)
                .ok_or_else(|| error(instruction.pc, PrepareErrorKind::InvalidNativeMethod))?;
            instruction.op = Op::SessionCall(service);
            return Ok(());
        }
    }
    let target_id = match target.program_method {
        Some(id) => id,
        None => {
            let mut queue = BundleMethodQueue {
                class_files,
                environment,
                methods,
                queued: pending,
                method_ids,
                user_method_count,
                fields,
                call_sites,
            };
            enqueue_bundle_method(declaring_owner, target_index, &mut queue, instruction.pc)
        }?,
    };
    instruction.op = Op::Call(target_id);
    active_classes.insert(declaring_owner);
    Ok(())
}

#[allow(unused_variables, clippy::too_many_arguments)]
pub fn rewrite_invoke_special<'bytes>(
    state: &mut BundleCompileState<'_, 'bytes>,
    class: &ClassFile<'bytes>,
    owner: ClassId,
    is_constructor: bool,
    active_classes: &mut std::collections::BTreeSet<ClassId>,
    instruction: &mut Instruction,
    cp: u16,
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
    let BundleMethodReference {
        owner: target_owner_name,
        name,
        descriptor,
        interface: interface_ref,
    } = bundle_method_reference(class, cp, instruction.pc)?;
    if interface_ref {
        return Err(error(
            instruction.pc,
            PrepareErrorKind::InvalidMethodReference,
        ));
    }
    let Some(symbolic_owner) = environment.id_for_name(target_owner_name) else {
        if midlet {
            instruction.op = Op::LinkageError(environment.record_missing_class(target_owner_name));
            return Ok(());
        }
        return Err(error(
            instruction.pc,
            PrepareErrorKind::InvalidMethodReference,
        ));
    };
    if !class_is_accessible_from(environment, symbolic_owner, owner) {
        if midlet {
            instruction.op = Op::DeferredTrap(DeferredTrap::LinkageOrVerify);
            return Ok(());
        }
        return Err(error(
            instruction.pc,
            PrepareErrorKind::InvalidMethodReference,
        ));
    }
    let symbolic_class = environment
        .class(symbolic_owner)
        .ok_or(prepare_invariant(instruction.pc, "symbolic owner"))?;
    if symbolic_class.is_interface {
        if midlet {
            instruction.op = Op::DeferredTrap(DeferredTrap::LinkageOrVerify);
            return Ok(());
        }
        return Err(error(
            instruction.pc,
            PrepareErrorKind::InvalidMethodReference,
        ));
    }
    if symbolic_owner == ClassId::String && name == b"<init>" {
        instruction.op = Op::Call(if descriptor == strings::BUFFER_CONSTRUCTOR {
            strings::enqueue_buffer_constructor(
                &mut BundleMethodQueue {
                    class_files,
                    environment,
                    methods,
                    queued: pending,
                    method_ids,
                    user_method_count,
                    fields,
                    call_sites,
                },
                instruction.pc,
            )?
        } else {
            strings::constructor_target(descriptor, methods, instruction.pc)?
        });
        return Ok(());
    }
    let bootstrap = environment.profile_factory.bootstrap();
    if let Some(op) = bootstrap.lower_profile_constructor(
        symbolic_owner,
        name,
        descriptor,
        methods,
        environment,
        instruction.pc,
    )? {
        instruction.op = op;
        return Ok(());
    }
    if symbolic_owner == ClassId::NumberFormatException && name == b"<init>" && descriptor == b"()V"
    {
        instruction.op = Op::Call(number_format_exception_constructor_target(
            environment,
            methods,
            instruction.pc,
        )?);
        return Ok(());
    }
    if name == b"<init>" {
        if lazy_link::parse_reference_descriptor_in_mode(descriptor, environment, midlet)
            .is_none_or(|(_, result)| result != ReturnType::Void)
        {
            return Err(error(instruction.pc, PrepareErrorKind::InvalidConstructor));
        }
        let declaration = environment.declared_method(symbolic_owner, name, descriptor);
        if let Some(method) = declaration {
            if is_protected_method(method.access_flags)
                && !same_runtime_package(environment, symbolic_owner, owner)
                && (!is_constructor
                    || !environment.is_constructor_delegation(owner, symbolic_owner))
            {
                return Err(error(
                    instruction.pc,
                    PrepareErrorKind::UnsupportedMethod(
                        "protected constructor requires superclass initialization",
                    ),
                ));
            }
            if !member_is_accessible_from(environment, symbolic_owner, method.access_flags, owner) {
                if midlet {
                    instruction.op = Op::DeferredTrap(DeferredTrap::LinkageOrVerify);
                    return Ok(());
                }
                return Err(error(instruction.pc, PrepareErrorKind::InvalidConstructor));
            }
        }
        let target = if let Some(id) = declaration.and_then(|method| method.program_method) {
            id
        } else if let Some(member_index) = environment.class(symbolic_owner).and_then(|info| {
            info.methods
                .iter()
                .position(|method| method.name == name && method.descriptor == descriptor)
        }) {
            {
                let mut queue = BundleMethodQueue {
                    class_files,
                    environment,
                    methods,
                    queued: pending,
                    method_ids,
                    user_method_count,
                    fields,
                    call_sites,
                };
                enqueue_bundle_method(symbolic_owner, member_index, &mut queue, instruction.pc)
            }?
        } else if descriptor == b"()V"
            && superclass(symbolic_owner) == Some(ClassId::RuntimeException)
        {
            let mut queue = BundleMethodQueue {
                class_files,
                environment,
                methods,
                queued: pending,
                method_ids,
                user_method_count,
                fields,
                call_sites,
            };
            ensure_runtime_exception_constructor(&mut queue, symbolic_owner, instruction.pc)?
        } else if !environment.is_bundle_class(symbolic_owner)
            && environment.is_throwable(symbolic_owner)
            && (descriptor == b"()V"
                || descriptor == b"(Ljava/lang/String;)V"
                || (matches!(
                    symbolic_owner,
                    ClassId::ArrayIndexOutOfBoundsException
                        | ClassId::StringIndexOutOfBoundsException
                ) && descriptor == b"(I)V"))
        {
            let mut queue = BundleMethodQueue {
                class_files,
                environment,
                methods,
                queued: pending,
                method_ids,
                user_method_count,
                fields,
                call_sites,
            };
            checked_exception::ensure_bootstrap_throwable_constructor(
                &mut queue,
                symbolic_owner,
                descriptor,
                instruction.pc,
            )?
        } else if midlet {
            instruction.op = Op::LinkageError(environment.record_missing_member(
                target_owner_name,
                name,
                descriptor,
            ));
            return Ok(());
        } else {
            return Err(error(instruction.pc, PrepareErrorKind::UnresolvedMethod));
        };
        instruction.op = Op::Call(target);
    } else {
        let invalid_reference = || error(instruction.pc, PrepareErrorKind::InvalidMethodReference);
        let unresolved = || error(instruction.pc, PrepareErrorKind::UnresolvedMethod);
        if !environment.is_class_assignable(owner, symbolic_owner) {
            return Err(invalid_reference());
        }
        let Some((resolved_owner, resolved_index)) =
            resolve_symbolic_method(environment, symbolic_owner, name, descriptor)
        else {
            if midlet {
                instruction.op = Op::LinkageError(environment.record_missing_member(
                    target_owner_name,
                    name,
                    descriptor,
                ));
                return Ok(());
            }
            return Err(unresolved());
        };
        if let Some(op) = bootstrap.lower_application_call(
            environment,
            resolved_owner,
            symbolic_owner,
            (name, descriptor),
            ApplicationCallStage::SpecialResolve,
            instruction.pc,
        )? {
            instruction.op = op;
            return Ok(());
        }
        if resolved_owner == ClassId::Object {
            if let Some(call) = ObjectMonitorCall::resolve(name, descriptor) {
                instruction.op = Op::ObjectMonitor(call);
                return Ok(());
            }
        }
        if let Some(call @ ClassCall::GetClass(_)) =
            ClassCall::resolve_virtual(resolved_owner, owner, name, descriptor)
        {
            class_reflection::ensure_field(environment, fields, instruction.pc)?;
            instruction.op = Op::ClassCall(call);
            return Ok(());
        }
        let declaration = &environment
            .class(resolved_owner)
            .ok_or(prepare_invariant(instruction.pc, "resolved owner"))?
            .methods[resolved_index];
        let protected_get_graphics = bootstrap.permits_protected_profile_call(
            environment,
            owner,
            resolved_owner,
            declaration.access_flags,
            name,
            descriptor,
        );
        let protected_guest = if protected_get_graphics {
            false
        } else {
            match check_guest_method_access(
                environment,
                resolved_owner,
                declaration,
                owner,
                instruction.pc,
            ) {
                Ok(protected) => protected,
                Err(_) if midlet => {
                    instruction.op = Op::DeferredTrap(DeferredTrap::LinkageOrVerify);
                    return Ok(());
                }
                Err(err) => return Err(err),
            }
        };
        let package_private = is_package_private_method(declaration.access_flags);
        let access_matches = if resolved_owner == owner {
            declaration.access_flags & ACC_STATIC == 0
        } else if protected_get_graphics || protected_guest || package_private {
            declaration.access_flags & (ACC_PRIVATE | ACC_STATIC) == 0
        } else {
            declaration.access_flags & (ACC_PUBLIC | ACC_PRIVATE | ACC_STATIC) == ACC_PUBLIC
        };
        if !environment.is_class_assignable(owner, resolved_owner) || !access_matches {
            if midlet && environment.is_class_assignable(owner, resolved_owner) {
                instruction.op = Op::DeferredTrap(DeferredTrap::LinkageOrVerify);
                return Ok(());
            }
            return Err(invalid_reference());
        }
        let caller = environment
            .class(owner)
            .ok_or(prepare_invariant(instruction.pc, "caller"))?;
        let (target_owner, target_index) =
            if resolved_owner != owner && caller.access_flags & ACC_SUPER != 0 {
                let direct_super = caller.superclass.ok_or_else(invalid_reference)?;
                select_class_implementation(environment, direct_super, name, descriptor)
                    .ok_or_else(unresolved)?
            } else {
                (resolved_owner, resolved_index)
            };
        if target_owner == ClassId::Object
            && object_methods::missing_description_override(
                environment,
                caller.superclass.unwrap_or(symbolic_owner),
                name,
                descriptor,
            )
        {
            return Err(unresolved());
        }
        let target_flags = environment
            .class(target_owner)
            .ok_or(prepare_invariant(instruction.pc, "method owner"))?
            .methods[target_index]
            .access_flags;
        if !protected_get_graphics
            && !protected_guest
            && !package_private
            && !member_is_accessible_from(environment, target_owner, target_flags, owner)
        {
            reject_protected_guest_call(target_flags, instruction.pc)?;
        }
        if let Some(op) = bootstrap.lower_application_call(
            environment,
            target_owner,
            owner,
            (name, descriptor),
            ApplicationCallStage::SpecialTarget,
            instruction.pc,
        )? {
            instruction.op = op;
            return Ok(());
        }
        let target_id = environment
            .class(target_owner)
            .ok_or(prepare_invariant(instruction.pc, "method owner"))?
            .methods[target_index]
            .program_method
            .map_or_else(
                || {
                    let mut queue = BundleMethodQueue {
                        class_files,
                        environment,
                        methods,
                        queued: pending,
                        method_ids,
                        user_method_count,
                        fields,
                        call_sites,
                    };
                    enqueue_bundle_method(target_owner, target_index, &mut queue, instruction.pc)
                },
                Ok,
            )?;
        let (parameters, return_type) =
            lazy_link::parse_reference_descriptor_in_mode(descriptor, environment, midlet)
                .ok_or_else(|| error(instruction.pc, PrepareErrorKind::InvalidMethodReference))?;
        call_sites.push(CallSiteProgram {
            owner,
            kind: CallKind::Special,
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            parameters,
            return_type,
            targets: vec![(owner, target_id)],
            monomorphic_target: Some(target_id),
        });
        instruction.op = Op::CallInstance(call_sites.len() - 1);
    }
    Ok(())
}
