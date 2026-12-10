// SPDX-License-Identifier: GPL-3.0-only

use super::compile::{compile_queued_methods, BundleCompileState};
use super::*;

pub(super) fn prepare_bundle_program_inner(
    profile: ProfileFactory,
    class_files: &[ClassFile<'_>],
    guest_class_count: usize,
    roots: &[(&[u8], &[u8], &[u8])],
    callbacks: &[CallbackEntry<'_>],
    mode: BundleMode,
) -> Result<IntProgram, PrepareError> {
    const ACC_PUBLIC: u16 = 0x0001;
    const ACC_STATIC: u16 = 0x0008;
    const ACC_SYNCHRONIZED: u16 = 0x0020;
    const ACC_NATIVE: u16 = 0x0100;
    const ACC_ABSTRACT: u16 = 0x0400;

    if roots.is_empty() || guest_class_count == 0 {
        return Err(error(0, PrepareErrorKind::MethodNotFound));
    }
    diagnostics::clear_prepare_detail();
    let midlet = mode == BundleMode::MidletSession;
    let constructor_launch = matches!(
        mode,
        BundleMode::ConstructorSession | BundleMode::MidletSession
    );
    let allow_session_services = matches!(
        mode,
        BundleMode::Session | BundleMode::ConstructorSession | BundleMode::MidletSession
    );
    let mut string_literals = Vec::new();
    let (mut environment, mut fields) = MidpLinker.build_environment(
        profile,
        class_files,
        guest_class_count,
        allow_session_services,
        midlet,
        &mut string_literals,
    )?;
    let thread_referenced = java_thread::thread_class_referenced_in_bundle(class_files)
        || environment
            .users
            .iter()
            .any(|class| environment.is_class_assignable(class.id, ClassId::Thread));
    let mut root_members = Vec::new();
    let mut root_ids = Vec::new();
    let mut seen_roots = BTreeMap::new();
    root_members
        .try_reserve_exact(roots.len())
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    for (class_name, name, descriptor) in roots {
        if !constructor_launch
            && (*descriptor != b"()I"
                || method_name_kind(name, 0)? != MethodNameKind::Ordinary
                || seen_roots
                    .insert((*class_name, *name, *descriptor), ())
                    .is_some())
        {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod(
                    "root must be a unique public static ()I method",
                ),
            ));
        }
        let owner = environment
            .id_for_name(class_name)
            .ok_or_else(|| error(0, PrepareErrorKind::InvalidClassReference))?;
        let info = environment
            .class(owner)
            .ok_or_else(|| error(0, PrepareErrorKind::InvalidClassReference))?;
        if info.access_flags & ACC_PUBLIC == 0 {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("entry class must be public"),
            ));
        }
        if midlet && !environment.is_class_assignable(owner, environment.midp_id(MidpClass::Midlet))
        {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("launch requires a MIDlet subclass"),
            ));
        }
        if constructor_launch
            && (!environment.is_bundle_class(owner)
                || info.is_abstract
                || info.is_interface
                || environment.is_throwable(owner))
        {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("launch requires a concrete application class"),
            ));
        }
        let member_index = info
            .methods
            .iter()
            .position(|method| method.name == *name && method.descriptor == *descriptor)
            .ok_or_else(|| error(0, PrepareErrorKind::MethodNotFound))?;
        let declaration = &info.methods[member_index];
        let required_access = if constructor_launch {
            ACC_PUBLIC
        } else {
            ACC_PUBLIC | ACC_STATIC
        };
        if declaration.access_flags
            & (ACC_PUBLIC | ACC_STATIC | ACC_ABSTRACT | ACC_SYNCHRONIZED | ACC_NATIVE)
            != required_access
            || info.is_interface
        {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("launch method has unsupported access flags"),
            ));
        }
        root_members.push((owner, member_index));
    }

    let object_constructor = MethodProgram {
        instructions: vec![Instruction {
            pc: 0,
            op: Op::ReturnVoid,
        }],
        code_len: 1,
        max_stack: 0,
        max_locals: 1,
        parameters: Vec::new(),
        return_type: ReturnType::Void,
        owner: ClassId::Object,
        access_flags: ACC_PUBLIC,
        is_static: false,
        constructor: true,
        name: b"<init>".to_vec(),
        descriptor: b"()V".to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    };
    let throwable_constructor = MethodProgram {
        instructions: vec![
            Instruction {
                pc: 0,
                op: Op::LoadReference(0),
            },
            Instruction {
                pc: 1,
                op: Op::Call(1),
            },
            Instruction {
                pc: 4,
                op: Op::ReturnVoid,
            },
        ],
        code_len: 5,
        max_stack: 1,
        max_locals: 1,
        parameters: Vec::new(),
        return_type: ReturnType::Void,
        owner: ClassId::Throwable,
        access_flags: ACC_PUBLIC,
        is_static: false,
        constructor: true,
        name: b"<init>".to_vec(),
        descriptor: b"()V".to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    };
    let mut methods = vec![None, Some(object_constructor), Some(throwable_constructor)];
    let mut method_ids = BTreeMap::<(ClassId, usize), usize>::new();
    let mut pending = VecDeque::new();
    for (position, (owner, member_index)) in root_members.iter().copied().enumerate() {
        let method_id = if position == 0 {
            0
        } else {
            methods.push(None);
            methods.len() - 1
        };
        method_ids.insert((owner, member_index), method_id);
        pending.push_back((owner, member_index));
        root_ids.push(method_id);
    }
    register_bootstrap_constructors(&mut environment, roots.len());
    methods.push(Some(bootstrap_super_constructor(ClassId::Exception, 2)));
    methods.push(Some(bootstrap_super_constructor(
        ClassId::RuntimeException,
        roots.len() + 2,
    )));
    methods.push(Some(bootstrap_super_constructor(
        ClassId::NullPointerException,
        roots.len() + 3,
    )));
    methods.push(Some(bootstrap_super_constructor(
        ClassId::IllegalMonitorStateException,
        roots.len() + 3,
    )));
    if midlet {
        let method_id = methods.len();
        let mut constructor =
            bootstrap_super_constructor(environment.midp_id(MidpClass::Midlet), 1);
        constructor.access_flags = 0x0004;
        methods.push(Some(constructor));
        environment
            .class_mut(environment.midp_id(MidpClass::Midlet))
            .expect("MIDlet bootstrap class")
            .methods
            .push(MethodDeclaration {
                name: b"<init>".to_vec(),
                descriptor: b"()V".to_vec(),
                access_flags: 0x0004,
                program_method: Some(method_id),
            });
        let permission = MethodDeclaration {
            name: b"checkPermission".to_vec(),
            descriptor: b"(Ljava/lang/String;)I".to_vec(),
            access_flags: 0x0011,
            program_method: Some(methods.len()),
        };
        methods.push(Some(natives::build_method_program(
            natives::NativeId::MidletCheckPermission,
            environment.midp_id(MidpClass::Midlet),
            &permission,
            vec![ValueType::Reference(ClassId::String)],
            ReturnType::Int,
            false,
        )));
        environment
            .class_mut(environment.midp_id(MidpClass::Midlet))
            .ok_or_else(|| error(0, PrepareErrorKind::InvalidClassReference))?
            .methods
            .push(permission);
    }
    if environment
        .class(environment.midp_id(MidpClass::MidletStateChangeException))
        .is_some()
    {
        let method_id = methods.len();
        methods.push(Some(bootstrap_super_constructor(
            environment.midp_id(MidpClass::MidletStateChangeException),
            roots.len() + 2,
        )));
        environment
            .class_mut(environment.midp_id(MidpClass::MidletStateChangeException))
            .expect("MIDletStateChangeException bootstrap class")
            .methods
            .push(MethodDeclaration {
                name: b"<init>".to_vec(),
                descriptor: b"()V".to_vec(),
                access_flags: 0x0001,
                program_method: Some(method_id),
            });
    }

    ui::register_methods(&mut environment)?;
    if environment
        .class(environment.midp_id(MidpClass::Form))
        .is_some()
    {
        form_binding::register_methods(&mut environment)?;
    }

    for ((owner, member_index), method_id) in &method_ids {
        let declaration = environment
            .class_mut(*owner)
            .and_then(|class| class.methods.get_mut(*member_index))
            .ok_or_else(|| error(0, PrepareErrorKind::InvalidMethodReference))?;
        declaration.program_method = Some(*method_id);
    }

    let mut call_sites = Vec::new();
    let mut stack_maps = BTreeMap::new();
    let mut user_method_count = root_members.len();
    let mut reflection_callers = std::collections::BTreeSet::new();
    let mut queue = BundleMethodQueue {
        class_files,
        environment: &mut environment,
        methods: &mut methods,
        queued: &mut pending,
        method_ids: &mut method_ids,
        user_method_count: &mut user_method_count,
        fields: &mut fields,
        call_sites: &mut call_sites,
    };
    if thread_referenced {
        java_thread::prepare_run_methods(&mut queue, 0)?;
    }
    for &(owner, _) in &root_members {
        class_init::enqueue(owner, &mut queue)?;
    }
    for callback in callbacks {
        let (owner, member_index) = callback_member(queue.environment, callback)?;
        enqueue_bundle_method(owner, member_index, &mut queue, 0)?;
    }
    let canvas_classes = queue
        .environment
        .users
        .iter()
        .filter(|c| {
            !c.is_abstract
                && !c.is_interface
                && queue
                    .environment
                    .is_assignable(c.id, queue.environment.midp_id(MidpClass::Canvas))
        })
        .map(|c| c.id)
        .collect::<Vec<_>>();
    for &class in &canvas_classes {
        for &(name, descriptor) in ui::CALLBACKS {
            let (owner, index) =
                select_class_implementation(queue.environment, class, name, descriptor)
                    .ok_or_else(|| error(0, PrepareErrorKind::UnresolvedMethod))?;
            enqueue_bundle_method(owner, index, &mut queue, 0)?;
        }
    }
    let command_listener = queue.environment.midp_id(MidpClass::CommandListener);
    let item_listener = queue.environment.midp_id(MidpClass::ItemStateListener);
    ui::prepare_listeners(&mut queue, command_listener, command::ACTION)?;
    ui::prepare_listeners(&mut queue, item_listener, form_binding::ITEM_STATE_CHANGED)?;
    form_items::prepare_custom_item_callbacks(&mut queue)?;
    if ui::references_call_serially(class_files) {
        ui::prepare_listeners(&mut queue, ClassId::Runnable, (b"run", b"()V"))?;
    }
    let pointer_canvases = allow_session_services.then_some(canvas_classes);
    let media_listeners = media::uses_listeners(&environment);
    let media_cleanup = environment
        .class(environment.midp_id(MidpClass::MediaManager))
        .is_some();
    let nokia_touch_prepared = false;
    let prepare_reflective_initializers = false;
    let reflective_initializers_prepared = false;
    {
        let mut state = BundleCompileState {
            class_files,
            mode,
            midlet,
            allow_session_services,
            entry_count: root_ids.len(),
            environment: &mut environment,
            fields: &mut fields,
            methods: &mut methods,
            pending: &mut pending,
            method_ids: &mut method_ids,
            user_method_count: &mut user_method_count,
            call_sites: &mut call_sites,
            stack_maps: &mut stack_maps,
            string_literals: &mut string_literals,
            reflection_callers: &mut reflection_callers,
            pointer_canvases,
            media_listeners,
            media_cleanup,
            nokia_touch_prepared,
            prepare_reflective_initializers,
            reflective_initializers_prepared,
        };
        compile_queued_methods(&mut state)?;
    }
    let methods = methods
        .into_iter()
        .map(|method| method.ok_or_else(|| error(0, PrepareErrorKind::UnresolvedMethod)))
        .collect::<Result<Vec<_>, _>>()?;
    lazy_link::validate_bundle_methods(
        &methods,
        &fields,
        &environment,
        &call_sites,
        &stack_maps,
        midlet,
    )?;
    if midlet {
        lazy_link::check_midlet_entry_linkage(&methods, &root_ids, &environment)?;
    }
    Ok(IntProgram {
        methods,
        entry: root_ids[0],
        entries: root_ids,
        fields,
        call_sites,
        class_environment: environment,
        string_literals,
    })
}
