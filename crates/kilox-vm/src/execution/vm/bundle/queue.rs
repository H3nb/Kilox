// SPDX-License-Identifier: GPL-3.0-only

use super::super::*;

pub(in crate::execution) struct BundleMethodReference<'bytes> {
    pub(in crate::execution) owner: &'bytes [u8],
    pub(in crate::execution) name: &'bytes [u8],
    pub(in crate::execution) descriptor: &'bytes [u8],
    pub(in crate::execution) interface: bool,
}

pub(in crate::execution) fn bundle_method_reference<'bytes>(
    class: &ClassFile<'bytes>,
    cp_index: u16,
    pc: usize,
) -> Result<BundleMethodReference<'bytes>, PrepareError> {
    let (class_index, name_and_type_index, interface_ref) =
        match class.constant_pool.get(cp_index as usize) {
            Some(Constant::Methodref {
                class_index,
                name_and_type_index,
            }) => (*class_index, *name_and_type_index, false),
            Some(Constant::InterfaceMethodref {
                class_index,
                name_and_type_index,
            }) => (*class_index, *name_and_type_index, true),
            _ => return Err(error(pc, PrepareErrorKind::InvalidMethodReference)),
        };
    let owner = referenced_class_name(class, class_index, pc)?;
    let Some(Constant::NameAndType {
        name_index,
        descriptor_index,
    }) = class.constant_pool.get(name_and_type_index as usize)
    else {
        return Err(error(pc, PrepareErrorKind::InvalidMethodReference));
    };
    let name = class
        .utf8_bytes(*name_index)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidMethodReference))?;
    let descriptor = class
        .utf8_bytes(*descriptor_index)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidMethodReference))?;
    Ok(BundleMethodReference {
        owner,
        name,
        descriptor,
        interface: interface_ref,
    })
}

pub(in crate::execution) fn bundle_hierarchy_order(
    environment: &ClassEnvironment,
) -> Result<Vec<usize>, PrepareError> {
    let count = environment.users.len();
    let live: Vec<bool> = environment
        .users
        .iter()
        .map(|info| !crate::execution::vm::is_placeholder_name(&info.name))
        .collect();
    let mut remaining_parents = vec![0; count];
    let mut dependents = vec![Vec::new(); count];
    for (index, info) in environment.users.iter().enumerate() {
        if !live[index] {
            continue;
        }
        for class in info.superclass.iter().chain(&info.interfaces) {
            if let ClassId::User(parent) = *class {
                let parent = usize::from(parent);
                if parent < count && live[parent] {
                    dependents[parent].push(index);
                    remaining_parents[index] += 1;
                }
            }
        }
    }
    let expected_live = live.iter().filter(|&&is_live| is_live).count();
    let mut order = Vec::with_capacity(expected_live);
    order.extend((0..count).filter(|&index| live[index] && remaining_parents[index] == 0));
    let mut next = 0;
    while let Some(&index) = order.get(next) {
        for &dependent in &dependents[index] {
            remaining_parents[dependent] -= 1;
            if remaining_parents[dependent] == 0 {
                order.push(dependent);
            }
        }
        next += 1;
    }
    if order.len() != expected_live {
        return Err(error(0, PrepareErrorKind::InvalidClassReference));
    }
    Ok(order)
}

pub(in crate::execution) fn bundle_method_shape(
    class: &ClassFile<'_>,
    member: &Member<'_>,
    environment: &ClassEnvironment,
    owner: ClassId,
    large_methods: bool,
    constructor: bool,
) -> Result<(Vec<ValueType>, ReturnType, lazy_link::CatchClasses), PrepareError> {
    let descriptor = class
        .utf8_bytes(member.descriptor_index)
        .ok_or_else(|| error(0, PrepareErrorKind::InvalidMethodReference))?;
    let (parameters, return_type) =
        lazy_link::parse_reference_descriptor_in_mode(descriptor, environment, large_methods)
            .ok_or_else(|| {
                error(
                    0,
                    if constructor {
                        PrepareErrorKind::InvalidConstructor
                    } else {
                        PrepareErrorKind::UnsupportedMethod("descriptor outside bundle subset")
                    },
                )
            })?;
    if constructor && return_type != ReturnType::Void {
        return Err(error(0, PrepareErrorKind::InvalidConstructor));
    }
    let code = member
        .code
        .as_ref()
        .ok_or_else(|| error(0, PrepareErrorKind::UnsupportedMethod("missing Code")))?;
    verify::check_exception_table_budget(code, large_methods)?;
    let catch_classes = lazy_link::resolve_catch_classes(
        class,
        member,
        descriptor,
        code,
        environment,
        owner,
        large_methods,
    )?;
    Ok((parameters, return_type, catch_classes))
}

pub(in crate::execution) struct BundleMethodQueue<'a, 'bytes> {
    pub(in crate::execution) class_files: &'a [ClassFile<'bytes>],
    pub(in crate::execution) environment: &'a mut ClassEnvironment,
    pub(in crate::execution) methods: &'a mut Vec<Option<MethodProgram>>,
    pub(in crate::execution) queued: &'a mut VecDeque<(ClassId, usize)>,
    pub(in crate::execution) method_ids: &'a mut BTreeMap<(ClassId, usize), usize>,
    pub(in crate::execution) user_method_count: &'a mut usize,
    pub(in crate::execution) fields: &'a mut Vec<FieldProgram>,
    pub(in crate::execution) call_sites: &'a mut Vec<CallSiteProgram>,
}

pub(in crate::execution) fn enqueue_bundle_method(
    owner: ClassId,
    member_index: usize,
    queue: &mut BundleMethodQueue<'_, '_>,
    pc: usize,
) -> Result<usize, PrepareError> {
    if let Some(result) = object_methods::enqueue(owner, member_index, queue, pc) {
        return result;
    }
    if let Some(kind) = boxed_integral::Kind::of_class(owner).filter(|_| member_index == 0) {
        return boxed_integral::enqueue(kind, queue, pc);
    }
    if owner == MIDP_GAME_CANVAS {
        return game_canvas_binding::enqueue_builtin(owner, member_index, queue, pc);
    }
    if form_binding::is_class(owner) {
        return form_binding::enqueue_builtin(owner, member_index, queue, pc);
    }
    if ui::is_ui_class(owner) {
        return ui::enqueue_builtin(owner, member_index, queue, pc);
    }
    if owner == MIDP_COMMAND {
        return command::enqueue_builtin(owner, member_index, queue, pc);
    }
    if owner == ClassId::Thread {
        return java_thread::enqueue_builtin(owner, member_index, queue, pc);
    }
    if http_connection::is_class(owner) {
        return http_connection::enqueue_builtin(owner, member_index, queue, pc);
    }
    if byte_io::is_class(owner) {
        return byte_io::enqueue_builtin(owner, member_index, queue, pc);
    }
    if byte_input::is_class(owner) {
        return byte_input::enqueue_builtin(owner, member_index, queue, pc);
    }
    if owner == ClassId::Reader {
        return reader::enqueue(member_index, queue, pc);
    }
    if owner == ClassId::Writer {
        return writer::enqueue(member_index, queue, pc);
    }
    if reference::is_class(owner) {
        return reference::enqueue(owner, member_index, queue, pc);
    }
    if matches!(owner, MIDP_MEDIA_MANAGER | MIDP_PCM_PLAYER) {
        return media::enqueue(owner, member_index, queue, pc);
    }
    if checked_exception::is_class(owner) || owner == ClassId::Throwable {
        return checked_exception::enqueue(owner, member_index, queue, pc);
    }
    if let Some(id) = queue.method_ids.get(&(owner, member_index)) {
        return Ok(*id);
    }
    let is_guest = !queue.environment.is_bootstrap_class(owner);
    if is_guest && *queue.user_method_count >= queue.environment.bundle_limits().methods {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("reachable method count limit"),
        ));
    }
    let class_index = match owner {
        ClassId::User(index) => usize::from(index)
            .checked_sub(queue.environment.guest_offset)
            .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?,
        _ => return Err(error(pc, PrepareErrorKind::UnresolvedMethod)),
    };
    let member = queue
        .class_files
        .get(class_index)
        .and_then(|class| class.methods.get(member_index))
        .ok_or_else(|| error(pc, PrepareErrorKind::UnresolvedMethod))?;
    if (member.code.is_none() && member.access_flags & 0x0100 == 0)
        || member.access_flags & 0x0400 != 0
    {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("abstract target has no executable body"),
        ));
    }
    let method_id = queue.methods.len();
    queue
        .methods
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    queue
        .queued
        .try_reserve(1)
        .map_err(|_| error(pc, PrepareErrorKind::AllocationFailed))?;
    queue.methods.push(None);
    queue.queued.push_back((owner, member_index));
    queue.method_ids.insert((owner, member_index), method_id);
    if let Some(declaration) = queue
        .environment
        .class_mut(owner)
        .and_then(|class| class.methods.get_mut(member_index))
    {
        declaration.program_method = Some(method_id);
    } else {
        return Err(error(pc, PrepareErrorKind::UnresolvedMethod));
    }
    if is_guest {
        *queue.user_method_count += 1;
    }
    Ok(method_id)
}

pub(in crate::execution) fn supported_method_arguments(
    class: &ClassFile<'_>,
    member: &Member<'_>,
) -> Result<usize, PrepareError> {
    // JVMS Second Edition Â§4.6: at most one method visibility flag.
    if (member.access_flags & 0x0007).count_ones() > 1 {
        return Err(error(0, PrepareErrorKind::InvalidMethodAccessFlags));
    }
    let arguments = match class.utf8_bytes(member.descriptor_index) {
        Some(signature) if signature == b"()I" => 0,
        Some(signature) if signature == b"(I)I" => 1,
        _ => {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("signature must be ()I or (I)I"),
            ))
        }
    };
    let method_name = class
        .utf8_bytes(member.name_index)
        .ok_or_else(|| error(0, PrepareErrorKind::InvalidMethodReference))?;
    require_ordinary_method_name(method_name, 0)?;
    if member.access_flags & 0x0008 == 0 || member.access_flags & (0x0020 | 0x0100 | 0x0400) != 0 {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("requires static unsynchronized concrete method"),
        ));
    }
    let code = member
        .code
        .as_ref()
        .ok_or_else(|| error(0, PrepareErrorKind::UnsupportedMethod("missing Code")))?;
    if !code.exceptions.is_empty() || !code.attributes.is_empty() {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("handlers and nested attributes unsupported"),
        ));
    }
    Ok(arguments)
}
