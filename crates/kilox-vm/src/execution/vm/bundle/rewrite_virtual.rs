// SPDX-License-Identifier: GPL-3.0-only

use super::super::*;
use super::compile::BundleCompileState;

const ACC_PUBLIC: u16 = 0x0001;
const ACC_PRIVATE: u16 = 0x0002;
const ACC_STATIC: u16 = 0x0008;
const ACC_ABSTRACT: u16 = 0x0400;

#[allow(unused_variables, clippy::too_many_arguments)]
pub(super) fn rewrite_invoke_virtual<'bytes>(
    state: &mut BundleCompileState<'_, 'bytes>,
    class: &ClassFile<'bytes>,
    owner: ClassId,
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
    let is_interface_instruction = matches!(instruction.op, Op::InvokeInterface { .. });
    let BundleMethodReference {
        owner: target_owner_name,
        name,
        descriptor,
        interface: interface_ref,
    } = bundle_method_reference(class, cp, instruction.pc)?;
    if is_interface_instruction != interface_ref
        || method_reference_name_kind_in(name, instruction.pc, midlet)? != MethodNameKind::Ordinary
    {
        return Err(error(
            instruction.pc,
            PrepareErrorKind::InvalidMethodReference,
        ));
    }
    let Some(symbolic_owner) = environment.id_for_name(target_owner_name) else {
        if midlet {
            instruction.op = Op::LinkageError;
            return Ok(());
        }
        return Err(error(
            instruction.pc,
            PrepareErrorKind::InvalidMethodReference,
        ));
    };
    if !class_is_accessible_from(environment, symbolic_owner, owner) {
        return Err(error(
            instruction.pc,
            PrepareErrorKind::InvalidMethodReference,
        ));
    }
    let owner_is_interface = environment
        .class(symbolic_owner)
        .is_some_and(|info| info.is_interface);
    if owner_is_interface != is_interface_instruction {
        return Err(error(
            instruction.pc,
            PrepareErrorKind::InvalidMethodReference,
        ));
    }
    if let Some(reason) = http_connection::unsupported_member(target_owner_name, name, descriptor) {
        return Err(error(
            instruction.pc,
            PrepareErrorKind::UnsupportedMethod(reason),
        ));
    }
    if !is_interface_instruction {
        if let Some(call) =
            boxed_integral::Call::resolve(target_owner_name, name, descriptor, false)
        {
            instruction.op = Op::BoxedIntegral(call);
            return Ok(());
        }
        if let Some(call) = RmsCall::resolve(target_owner_name, name, descriptor, false) {
            if call == RmsCall::EnumerateRecords {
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
                instruction.op = Op::Call(rms_binding::enqueue_enumeration_factory(
                    &mut queue,
                    instruction.pc,
                )?);
            } else {
                if matches!(
                    call,
                    RmsCall::AddRecord | RmsCall::SetRecord | RmsCall::DeleteRecord
                ) {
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
                    rms_binding::enqueue_event_dispatch(&mut queue, instruction.pc)?;
                }
                instruction.op = MidpCall::RmsCall(call).op(environment, instruction.pc)?;
            }
            return Ok(());
        }
        if let Some(call) = StringCall::resolve(target_owner_name, name, descriptor) {
            instruction.op = Op::StringCall(call);
            return Ok(());
        }
        if let Some(call) = LcduiCall::resolve(target_owner_name, name, descriptor, false) {
            instruction.op = MidpCall::Lcdui(call).op(environment, instruction.pc)?;
            return Ok(());
        }
    }
    let Some(resolved) = resolve_symbolic_method(environment, symbolic_owner, name, descriptor)
    else {
        if std::env::var_os("KILOX_DEBUG_ENV").is_some() {
            eprintln!(
                "DEBUG unresolved symbolic pc={} symbolic={:?} name={:?} desc={:?}",
                instruction.pc,
                symbolic_owner,
                String::from_utf8_lossy(name),
                String::from_utf8_lossy(descriptor)
            );
        }
        if midlet {
            instruction.op = Op::LinkageError;
            return Ok(());
        }
        return Err(error(instruction.pc, PrepareErrorKind::UnresolvedMethod));
    };
    if resolved.0 == ClassId::Object {
        if let Some(call) = ObjectMonitorCall::resolve(name, descriptor) {
            instruction.op = Op::ObjectMonitor(call);
            return Ok(());
        }
    }
    if let Some(call) = ClassCall::resolve_virtual(resolved.0, symbolic_owner, name, descriptor) {
        if matches!(call, ClassCall::GetClass(_)) {
            class_reflection::ensure_field(environment, fields, instruction.pc)?;
        }
        if call == ClassCall::GetResourceAsStream && !allow_session_services {
            return Err(error(
                instruction.pc,
                PrepareErrorKind::UnsupportedMethod("class resources require a package session"),
            ));
        }
        if call == ClassCall::NewInstance && reflection_callers.insert(owner) {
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
            class_reflection::prepare_factories(&mut queue, owner, instruction.pc)?;
        }
        instruction.op = Op::ClassCall(call);
        return Ok(());
    }
    if resolved.0 == environment.midp_id(MidpClass::RecordStore) {
        return Err(error(
            instruction.pc,
            PrepareErrorKind::UnsupportedMethod("RecordStore calls require the exact API owner"),
        ));
    }
    let declaration = &environment
        .class(resolved.0)
        .expect("resolved owner")
        .methods[resolved.1];
    let protected_get_graphics = game_canvas_binding::permits_protected_get_graphics(
        environment,
        owner,
        resolved.0,
        declaration.access_flags,
        name,
        descriptor,
    );
    let protected_guest = !protected_get_graphics
        && check_guest_method_access(environment, resolved.0, declaration, owner, instruction.pc)?;
    if declaration.access_flags & ACC_STATIC != 0
        || (is_interface_instruction && declaration.access_flags & ACC_PRIVATE != 0)
    {
        return Err(error(
            instruction.pc,
            PrepareErrorKind::InvalidMethodReference,
        ));
    }
    let (parameters, return_type) = if (name, descriptor) == (b"isShown", b"()Z")
        && resolved.0 == environment.midp_id(MidpClass::Displayable)
        || (resolved.0, name, descriptor) == (ClassId::Thread, b"isAlive", b"()Z")
    {
        (Vec::new(), ReturnType::Int)
    } else {
        lazy_link::parse_reference_descriptor_in_mode(descriptor, environment, midlet)
            .ok_or_else(|| error(instruction.pc, PrepareErrorKind::InvalidMethodReference))?
    };
    if let Op::InvokeInterface {
        count, reserved, ..
    } = instruction.op
    {
        let words = parameters
            .iter()
            .map(|parameter| parameter.local_slots())
            .sum::<usize>()
            + 1;
        if reserved != 0 || usize::from(count) != words {
            return Err(error(
                instruction.pc,
                PrepareErrorKind::InvalidMethodReference,
            ));
        }
    }
    if !is_interface_instruction && resolved.0 == environment.midp_id(MidpClass::Midlet) {
        if is_midlet_app_property(name, descriptor) {
            instruction.op =
                MidpCall::MidletAppProperty(symbolic_owner).op(environment, instruction.pc)?;
            return Ok(());
        }
        if is_midlet_platform_request(name, descriptor) {
            instruction.op =
                MidpCall::MidletPlatformRequest(symbolic_owner).op(environment, instruction.pc)?;
            return Ok(());
        }
        if let Some(notification) = MidletNotification::resolve(name, descriptor) {
            instruction.op = MidpCall::MidletNotify(notification, symbolic_owner)
                .op(environment, instruction.pc)?;
            return Ok(());
        }
    }
    // ProGuard and some obfuscators rewrite private helper calls
    // to `invokevirtual`; JVMS treats private methods as non-virtual
    // within the declaring class, so route them through `Special`.
    if declaration.access_flags & ACC_PRIVATE != 0 {
        let target_id = match declaration.program_method {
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
                enqueue_bundle_method(resolved.0, resolved.1, &mut queue, instruction.pc)?
            }
        };
        let site_id = call_sites.len();
        call_sites.push(CallSiteProgram {
            owner: symbolic_owner,
            kind: CallKind::Special,
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            parameters,
            return_type,
            targets: vec![(resolved.0, target_id)],
        });
        instruction.op = Op::CallInstance(site_id);
        return Ok(());
    }
    // JVMS Second Edition invokevirtual only considers a declaring
    // class whose code can access the resolved method.
    let package_private = is_package_private_method(declaration.access_flags);
    let receiver_owner = if protected_get_graphics {
        owner
    } else if protected_guest {
        protected_receiver_owner(environment, resolved.0, symbolic_owner, owner)
            .ok_or_else(|| error(instruction.pc, PrepareErrorKind::InvalidMethodReference))?
    } else {
        symbolic_owner
    };
    let mut targets = Vec::new();
    let object_method = object_methods::supports(name, descriptor);
    let receiver_classes = environment
        .users
        .iter()
        .chain(environment.bootstrap.iter().filter(|c| {
            object_method
                || [
                    ClassId::PackageInputStream,
                    ClassId::WeakReference,
                    environment.midp_id(MidpClass::PcmPlayer),
                    environment.midp_id(MidpClass::Display),
                    environment.midp_id(MidpClass::Form),
                    environment.midp_id(MidpClass::HttpConnectionImpl),
                    environment.midp_id(MidpClass::HttpInputStream),
                ]
                .contains(&c.id)
                || (c.id == ClassId::Thread && !c.declared_fields.is_empty())
                || (c.id == ClassId::StandardOutputSink && !c.declared_fields.is_empty())
                || (c.id == environment.midp_id(MidpClass::Command)
                    && !c.declared_fields.is_empty())
                || (checked_exception::is_dispatch_method(name, descriptor)
                    && environment.is_throwable(c.id))
        }))
        .chain(
            environment
                .typed_arrays
                .iter()
                .filter_map(|(info, _)| object_method.then_some(info)),
        )
        .map(|info| info.id)
        .collect::<Vec<_>>();
    for receiver_class in receiver_classes {
        let receiver = environment
            .class(receiver_class)
            .expect("bundle receiver class");
        if receiver.is_interface
            || receiver.is_abstract
            || !environment.is_assignable(receiver_class, symbolic_owner)
            || !environment.is_assignable(receiver_class, receiver_owner)
        {
            continue;
        }
        let Some((implementation_owner, implementation_index)) = select_instance_method(
            environment,
            receiver_class,
            name,
            descriptor,
            package_private.then_some(resolved.0),
        ) else {
            continue;
        };
        if implementation_owner == ClassId::Object
            && object_methods::missing_description_override(
                environment,
                receiver_class,
                name,
                descriptor,
            )
        {
            continue;
        }
        let implementation = &environment
            .class(implementation_owner)
            .expect("implementation owner")
            .methods[implementation_index];
        let implementation_flags = implementation.access_flags;
        let existing_target = implementation.program_method;
        let accessible_visibility = implementation_flags & ACC_PUBLIC != 0
            || is_protected_method(implementation_flags) && !is_interface_instruction
            || package_private && !is_interface_instruction;
        if !accessible_visibility || implementation_flags & ACC_ABSTRACT != 0 {
            continue;
        }
        let target_id = match existing_target {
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
                enqueue_bundle_method(
                    implementation_owner,
                    implementation_index,
                    &mut queue,
                    instruction.pc,
                )
            }?,
        };
        targets.push((receiver_class, target_id));
    }
    // An interface declaration resolves independently of the receiver's
    // implementation. Dispatch checks for a target when the call runs.
    if !is_interface_instruction
        && targets.is_empty()
        && (is_array_class(receiver_owner)
            || environment
                .bootstrap
                .iter()
                .chain(environment.users.iter())
                .any(|info| {
                    !info.is_interface
                        && !info.is_abstract
                        && environment.is_assignable(info.id, symbolic_owner)
                        && environment.is_assignable(info.id, receiver_owner)
                }))
    {
        if std::env::var_os("KILOX_DEBUG_ENV").is_some() {
            eprintln!(
                "DEBUG unresolved virtual pc={} owner={:?} symbolic={:?} receiver={:?} resolved={:?} name={:?} desc={:?}",
                instruction.pc,
                owner,
                symbolic_owner,
                receiver_owner,
                resolved,
                String::from_utf8_lossy(name),
                String::from_utf8_lossy(descriptor)
            );
        }
        return Err(error(instruction.pc, PrepareErrorKind::UnresolvedMethod));
    }
    let site_id = call_sites.len();
    call_sites.push(CallSiteProgram {
        owner: receiver_owner,
        kind: if is_interface_instruction {
            CallKind::Interface
        } else {
            CallKind::Virtual
        },
        name: name.to_vec(),
        descriptor: descriptor.to_vec(),
        parameters,
        return_type,
        targets,
    });
    instruction.op = Op::CallInstance(site_id);
    Ok(())
}
