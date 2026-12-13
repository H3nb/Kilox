// SPDX-License-Identifier: GPL-3.0-only

use super::super::*;
use super::reference_rewrite::{compile_reference_method, ReferenceCompileState};

const OBJECT_NAME: &[u8] = b"java/lang/Object";
const INIT_NAME: &[u8] = b"<init>";
const VOID_DESCRIPTOR: &[u8] = b"()V";
const OBJECT_CONSTRUCTOR_ID: usize = 1;
const THROWABLE_CONSTRUCTOR_ID: usize = 2;

impl IntProgram {
    /// Prepare one static `()I` entry and its bounded same-class reference
    /// closure. Object and Throwable bootstrap frames are VM-authored and
    /// stepped by this interpreter; this is not general class loading or CLDC
    /// verification.
    pub fn prepare_reference_program(
        class: &ClassFile<'_>,
        entry_name: &[u8],
        entry_descriptor: &[u8],
    ) -> Result<Self, PrepareError> {
        Self::prepare_reference_program_multi(class, &[(entry_name, entry_descriptor)], false)
    }

    /// Prepare one shared method table and state layout for an ordered set of
    /// static `()I` scheduler roots. This backend does not expose Java threads.
    pub fn prepare_scheduler_program(
        class: &ClassFile<'_>,
        entries: &[(&[u8], &[u8])],
    ) -> Result<Self, PrepareError> {
        if !(2..=MAX_THREADS).contains(&entries.len()) {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("scheduler root count limit"),
            ));
        }
        Self::prepare_reference_program_multi(class, entries, true)
    }

    pub fn prepare_reference_program_multi(
        class: &ClassFile<'_>,
        entries: &[(&[u8], &[u8])],
        scheduler: bool,
    ) -> Result<Self, PrepareError> {
        check_class_admission(class)?;
        let guest_name = class
            .class_name_bytes()
            .ok_or_else(|| error(0, PrepareErrorKind::InvalidClassReference))?;
        if class.major_version != 48
            || class.minor_version != 0
            || class_id_for_name(guest_name, b"").is_some()
            || guest_name.starts_with(b"javax/microedition/")
            || guest_name == DOUBLE_CLASS_NAME
            || guest_name == FLOAT_CLASS_NAME
            || guest_name == SYSTEM_CLASS_NAME
            || !class.interfaces.is_empty()
            || referenced_class_name(class, class.super_class, 0)? != OBJECT_NAME
        {
            return Err(error(0, PrepareErrorKind::InvalidClassReference));
        }
        if entries.is_empty() {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("entry must be an ordinary static ()I method"),
            ));
        }
        if classlib::references_string_buffer(class) {
            let roots: Vec<_> = entries
                .iter()
                .map(|&(name, descriptor)| (guest_name, name, descriptor))
                .collect();
            let mode = if scheduler {
                BundleMode::Scheduler
            } else {
                BundleMode::Singleton
            };
            return prepare_bundle_program(std::slice::from_ref(class), &roots, &[], mode);
        }
        for (name, descriptor) in entries {
            if method_name_kind(name, 0)? != MethodNameKind::Ordinary || *descriptor != b"()I" {
                return Err(error(
                    0,
                    PrepareErrorKind::UnsupportedMethod(
                        "entry must be an ordinary static ()I method",
                    ),
                ));
            }
        }
        if class
            .methods
            .iter()
            .any(|member| class.utf8_bytes(member.name_index) == Some(b"<clinit>".as_slice()))
        {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("class initialization unsupported"),
            ));
        }

        let (fields, field_by_signature) = collect_reference_fields(class, guest_name, scheduler)?;
        let members_by_signature = index_reference_methods(class);
        let (root_ids, mut state) =
            bootstrap_reference_methods(class, entries, &members_by_signature)?;

        while let Some(member_index) = state.pending.pop_front() {
            compile_reference_method(
                class,
                guest_name,
                member_index,
                scheduler,
                entries.len(),
                &fields,
                &field_by_signature,
                &members_by_signature,
                &mut state,
            )?;
        }

        let methods: Vec<MethodProgram> = state
            .compiled
            .into_iter()
            .map(|method| {
                method.ok_or_else(|| {
                    prepare_invariant(0, "all bootstrap and reachable methods are present")
                })
            })
            .collect::<Result<_, _>>()?;
        let call_sites = Vec::new();
        let class_environment = finalize_reference_environment(
            class,
            guest_name,
            &fields,
            &state.member_to_id,
            &methods,
            &call_sites,
            entries.len(),
        )?;
        Ok(Self {
            methods,
            entry: 0,
            entries: root_ids,
            fields,
            call_sites,
            class_environment,
            string_literals: state.string_literals,
        })
    }

    /// Parse and prepare a bounded reference program from class bytes.
    pub fn prepare_reference_program_from_bytes(
        class_bytes: &[u8],
        entry_name: &[u8],
        entry_descriptor: &[u8],
    ) -> Result<Self, ReferenceProgramError> {
        if class_bytes.len() > MAX_CLASS_INPUT_BYTES
            || entry_name.len() > usize::from(u16::MAX)
            || entry_descriptor.len() > usize::from(u16::MAX)
        {
            return Err(ReferenceProgramError::InputTooLarge);
        }
        let class = parse_class(class_bytes).map_err(ReferenceProgramError::ClassFile)?;
        Self::prepare_reference_program(&class, entry_name, entry_descriptor)
            .map_err(ReferenceProgramError::Prepare)
    }

    /// Prepare a scheduler launch plan with ordered roots from class bytes.
    pub fn prepare_scheduler_program_from_bytes(
        class_bytes: &[u8],
        entries: &[(&[u8], &[u8])],
    ) -> Result<Self, ReferenceProgramError> {
        if class_bytes.len() > MAX_CLASS_INPUT_BYTES
            || !(2..=MAX_THREADS).contains(&entries.len())
            || entries.iter().any(|(name, descriptor)| {
                name.len() > usize::from(u16::MAX) || descriptor.len() > usize::from(u16::MAX)
            })
        {
            return Err(ReferenceProgramError::InputTooLarge);
        }
        let class = parse_class(class_bytes).map_err(ReferenceProgramError::ClassFile)?;
        Self::prepare_scheduler_program(&class, entries).map_err(ReferenceProgramError::Prepare)
    }
}

type ReferenceFieldMap<'a> = BTreeMap<(&'a [u8], &'a [u8]), usize>;

fn collect_reference_fields<'a>(
    class: &'a ClassFile<'a>,
    guest_name: &[u8],
    scheduler: bool,
) -> Result<(Vec<FieldProgram>, ReferenceFieldMap<'a>), PrepareError> {
    if class.fields.len() > MAX_FIELDS {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("field count limit"),
        ));
    }
    let mut fields = Vec::with_capacity(class.fields.len());
    let mut field_by_signature = BTreeMap::new();
    let mut next_static_slot = 0usize;
    let mut next_instance_slot = 0usize;
    for member in &class.fields {
        const ACC_PRIVATE: u16 = 0x0002;
        const ACC_STATIC: u16 = 0x0008;
        const ACC_VOLATILE: u16 = 0x0040;
        let name = class
            .utf8_bytes(member.name_index)
            .ok_or_else(|| error(0, PrepareErrorKind::InvalidFieldName))?;
        validate_field_name(name, 0)?;
        let descriptor = class
            .utf8_bytes(member.descriptor_index)
            .ok_or_else(|| error(0, PrepareErrorKind::InvalidFieldReference))?;
        let value_type = parse_guest_field_descriptor(descriptor, guest_name).ok_or_else(|| {
            error(
                0,
                PrepareErrorKind::UnsupportedMethod("field descriptor outside subset"),
            )
        })?;
        let permitted_field_flags =
            ACC_PRIVATE | ACC_STATIC | if scheduler { ACC_VOLATILE } else { 0 };
        if member.access_flags & !permitted_field_flags != 0
            || member.access_flags & ACC_PRIVATE == 0
        {
            return Err(error(0, PrepareErrorKind::InvalidFieldAccessFlags));
        }
        if member.attributes.iter().any(|attribute| {
            class.utf8_bytes(attribute.name_index) == Some(b"ConstantValue".as_slice())
        }) {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("ConstantValue unsupported"),
            ));
        }
        let signature = (name, descriptor);
        if field_by_signature.contains_key(&signature) {
            return Err(error(0, PrepareErrorKind::DuplicateField));
        }
        let is_static = member.access_flags & ACC_STATIC != 0;
        let slot = if is_static {
            let slot = next_static_slot;
            next_static_slot += 1;
            slot
        } else {
            let slot = next_instance_slot;
            next_instance_slot += 1;
            slot
        };
        let field_id = fields.len();
        fields.push(FieldProgram {
            owner: ClassId::User(0),
            name: name.to_vec(),
            descriptor: descriptor.to_vec(),
            value_type,
            constant_value: None,
            access_flags: member.access_flags,
            is_static,
            slot,
        });
        field_by_signature.insert(signature, field_id);
    }
    Ok((fields, field_by_signature))
}

fn index_reference_methods<'a>(
    class: &'a ClassFile<'a>,
) -> BTreeMap<(&'a [u8], &'a [u8]), Option<usize>> {
    // Index all declared signatures once. Duplicate signatures remain
    // ambiguous, while unrelated unreachable methods are not admitted.
    let mut members_by_signature = BTreeMap::new();
    for (index, member) in class.methods.iter().enumerate() {
        let (Some(name), Some(descriptor)) = (
            class.utf8_bytes(member.name_index),
            class.utf8_bytes(member.descriptor_index),
        ) else {
            continue;
        };
        members_by_signature
            .entry((name, descriptor))
            .and_modify(|member| *member = None)
            .or_insert(Some(index));
    }
    members_by_signature
}

fn bootstrap_reference_methods(
    class: &ClassFile<'_>,
    entries: &[(&[u8], &[u8])],
    members_by_signature: &BTreeMap<(&[u8], &[u8]), Option<usize>>,
) -> Result<(Vec<usize>, ReferenceCompileState), PrepareError> {
    let mut root_members = Vec::new();
    let mut seen_entries = BTreeMap::new();
    root_members
        .try_reserve_exact(entries.len())
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    for (name, descriptor) in entries {
        if seen_entries.insert((*name, *descriptor), ()).is_some() {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("duplicate scheduler entry"),
            ));
        }
        let member = match members_by_signature.get(&(*name, *descriptor)) {
            Some(Some(index)) => *index,
            Some(None) => return Err(error(0, PrepareErrorKind::AmbiguousMethod)),
            None => return Err(error(0, PrepareErrorKind::MethodNotFound)),
        };
        root_members.push(member);
    }

    // Bootstrap constructor IDs stay fixed. Every root receives its ID
    // before helper discovery, so all roots share one deterministic table.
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
        access_flags: 0x0001,
        is_static: false,
        constructor: true,
        name: INIT_NAME.to_vec(),
        descriptor: VOID_DESCRIPTOR.to_vec(),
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
                op: Op::Call(OBJECT_CONSTRUCTOR_ID),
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
        access_flags: 0x0001,
        is_static: false,
        constructor: true,
        name: INIT_NAME.to_vec(),
        descriptor: VOID_DESCRIPTOR.to_vec(),
        exception_handlers: Vec::new(),
        native_hook: None,
        switches: Vec::new(),
    };
    let mut compiled = vec![None, Some(object_constructor), Some(throwable_constructor)];
    let mut member_to_id = vec![None; class.methods.len()];
    let mut pending = VecDeque::new();
    pending
        .try_reserve(root_members.len())
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    let mut root_ids = Vec::new();
    root_ids
        .try_reserve_exact(root_members.len())
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    for (root_position, member_index) in root_members.iter().copied().enumerate() {
        let method_id = if root_position == 0 {
            0
        } else {
            compiled.push(None);
            compiled.len() - 1
        };
        member_to_id[member_index] = Some(method_id);
        pending.push_back(member_index);
        root_ids.push(method_id);
    }
    let exception_constructor = compiled.len();
    compiled.push(Some(bootstrap_super_constructor(
        ClassId::Exception,
        THROWABLE_CONSTRUCTOR_ID,
    )));
    compiled.push(Some(bootstrap_super_constructor(
        ClassId::RuntimeException,
        exception_constructor,
    )));
    compiled.push(Some(bootstrap_super_constructor(
        ClassId::NullPointerException,
        exception_constructor + 1,
    )));
    compiled.push(Some(bootstrap_super_constructor(
        ClassId::IllegalMonitorStateException,
        exception_constructor + 1,
    )));
    Ok((
        root_ids,
        ReferenceCompileState {
            compiled,
            member_to_id,
            pending,
            string_literals: Vec::new(),
            guest_method_count: root_members.len(),
        },
    ))
}

fn finalize_reference_environment(
    class: &ClassFile<'_>,
    guest_name: &[u8],
    fields: &[FieldProgram],
    member_to_id: &[Option<usize>],
    methods: &[MethodProgram],
    call_sites: &[CallSiteProgram],
    entry_count: usize,
) -> Result<ClassEnvironment, PrepareError> {
    let mut class_environment = ClassEnvironment::one_user_class(guest_name);
    register_bootstrap_constructors(&mut class_environment, entry_count)?;
    {
        let guest = class_environment
            .class_mut(ClassId::User(0))
            .ok_or(prepare_invariant(0, "single guest class exists"))?;
        guest.declared_fields = (0..fields.len()).collect();
        guest.instance_layout = fields
            .iter()
            .enumerate()
            .filter_map(|(field_id, field)| (!field.is_static).then_some(field_id))
            .collect();
        guest.instance_field_count = guest.instance_layout.len();
        guest.ref_slots = compute_ref_slots(&guest.instance_layout, fields)?;
        for (member_index, member) in class.methods.iter().enumerate() {
            let (Some(name), Some(descriptor)) = (
                class.utf8_bytes(member.name_index),
                class.utf8_bytes(member.descriptor_index),
            ) else {
                return Err(error(0, PrepareErrorKind::InvalidMethodReference));
            };
            guest.methods.push(MethodDeclaration {
                name: name.to_vec(),
                descriptor: descriptor.to_vec(),
                access_flags: member.access_flags,
                program_method: member_to_id[member_index],
            });
        }
    }
    for method in methods {
        if method.native_hook.is_none() {
            method.validate_with_environment(
                methods,
                fields,
                &class_environment,
                call_sites,
                &[],
            )?;
        }
    }
    Ok(class_environment)
}
