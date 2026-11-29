// SPDX-License-Identifier: GPL-3.0-only

use super::*;

impl IntProgram {
    pub(crate) fn uses_midlet_app_property(&self) -> bool {
        uses_midlet_app_property(self)
    }

    /// Prepare one static `()I` root from a closed set of exact class files.
    /// Class inputs are canonically ordered by internal name for image identity.
    pub fn prepare_class_bundle_from_bytes(
        class_files: &[&[u8]],
        entry_class: &[u8],
        entry_name: &[u8],
        entry_descriptor: &[u8],
    ) -> Result<Self, ReferenceProgramError> {
        let roots = [(entry_class, entry_name, entry_descriptor)];
        Self::prepare_class_bundle_inner(
            class_files.iter().map(|bytes| (*bytes, None)),
            &roots,
            &[],
            BundleMode::Singleton,
        )
    }

    /// Prepare ordered static `()I` roots from one shared closed class bundle.
    pub fn prepare_scheduler_bundle_from_bytes(
        class_files: &[&[u8]],
        entries: &[(&[u8], &[u8], &[u8])],
    ) -> Result<Self, ReferenceProgramError> {
        Self::prepare_class_bundle_inner(
            class_files.iter().map(|bytes| (*bytes, None)),
            entries,
            &[],
            BundleMode::Scheduler,
        )
    }

    /// Prepare an explicitly named root from the JAR's closed class bundle.
    ///
    /// Class paths must match their declared internal names byte for byte.
    /// Execution and checkpoint identity use the class bytes and qualified root.
    pub fn prepare_class_bundle_from_jar(
        jar: &[u8],
        entry_class: &[u8],
        entry_name: &[u8],
        entry_descriptor: &[u8],
    ) -> Result<Self, PackageProgramError> {
        let archive = PackageArchive::open(jar).map_err(PackageProgramError::Archive)?;
        Self::prepare_jar_bundle_inner(
            &archive,
            &[(entry_class, entry_name, entry_descriptor)],
            &[],
            BundleMode::Singleton,
        )
    }

    /// Prepare ordered, explicitly named roots sharing one JAR class bundle.
    pub fn prepare_scheduler_bundle_from_jar(
        jar: &[u8],
        entries: &[(&[u8], &[u8], &[u8])],
    ) -> Result<Self, PackageProgramError> {
        let archive = PackageArchive::open(jar).map_err(PackageProgramError::Archive)?;
        Self::prepare_jar_bundle_inner(&archive, entries, &[], BundleMode::Scheduler)
    }

    pub(crate) fn prepare_session_bundle_from_archive(
        archive: &PackageArchive<'_>,
        entries: &[(&[u8], &[u8], &[u8])],
        callbacks: &[CallbackEntry<'_>],
    ) -> Result<Self, PackageProgramError> {
        Self::prepare_jar_bundle_inner(archive, entries, callbacks, BundleMode::Session)
    }

    pub(crate) fn prepare_constructor_bundle_from_archive(
        archive: &PackageArchive<'_>,
        receiver_class: &[u8],
        callbacks: &[CallbackEntry<'_>],
    ) -> Result<Self, PackageProgramError> {
        Self::prepare_jar_bundle_inner(
            archive,
            &[(receiver_class, b"<init>", b"()V")],
            callbacks,
            BundleMode::ConstructorSession,
        )
    }

    pub(crate) fn prepare_midlet_bundle_from_archive(
        archive: &PackageArchive<'_>,
        receiver_class: &[u8],
    ) -> Result<Self, PackageProgramError> {
        let callbacks = [
            (b"startApp".as_slice(), b"()V".as_slice()),
            (b"pauseApp", b"()V"),
            (b"destroyApp", b"(Z)V"),
        ]
        .map(|(name, descriptor)| CallbackEntry {
            receiver_class,
            name,
            descriptor,
        });
        Self::prepare_jar_bundle_inner(
            archive,
            &[(receiver_class, b"<init>", b"()V")],
            &callbacks,
            BundleMode::MidletSession,
        )
    }

    pub(super) fn prepare_jar_bundle_inner(
        archive: &PackageArchive<'_>,
        roots: &[(&[u8], &[u8], &[u8])],
        callbacks: &[CallbackEntry<'_>],
        mode: BundleMode,
    ) -> Result<Self, PackageProgramError> {
        let mut class_inputs = Vec::new();
        let limits = BundleLimits::for_midlet(mode == BundleMode::MidletSession);
        let mut remaining = limits.class_bytes;
        for path in archive.names() {
            let Some(name) = path.strip_suffix(".class") else {
                continue;
            };
            if class_inputs.len() == limits.classes {
                return Err(PackageProgramError::Program(
                    ReferenceProgramError::InputTooLarge,
                ));
            }
            let bytes = archive
                .read_bounded(path, remaining)
                .map_err(PackageProgramError::Archive)?
                .ok_or(PackageProgramError::Archive(ArchiveError::Malformed))?;
            remaining -= bytes.len();
            class_inputs.push((bytes, name.as_bytes()));
        }
        Self::prepare_class_bundle_inner(
            class_inputs
                .iter()
                .map(|(bytes, name)| (bytes.as_ref(), Some(*name))),
            roots,
            callbacks,
            mode,
        )
        .map_err(PackageProgramError::Program)
    }

    pub(super) fn prepare_class_bundle_inner<'a>(
        class_bytes: impl ExactSizeIterator<Item = (&'a [u8], Option<&'a [u8]>)> + Clone,
        roots: &[(&[u8], &[u8], &[u8])],
        callbacks: &[CallbackEntry<'_>],
        mode: BundleMode,
    ) -> Result<Self, ReferenceProgramError> {
        let scheduler = mode != BundleMode::Singleton;
        let limits = BundleLimits::for_midlet(mode == BundleMode::MidletSession);
        let root_count = match mode {
            BundleMode::Singleton | BundleMode::ConstructorSession | BundleMode::MidletSession => {
                1..=1
            }
            BundleMode::Scheduler | BundleMode::Session => 2..=MAX_THREADS,
        };
        if class_bytes.len() == 0
            || class_bytes.len() > limits.classes
            || !root_count.contains(&roots.len())
            || callbacks.len() > MAX_CALLBACK_ENTRIES
            || callbacks.iter().any(|callback| {
                callback.receiver_class.len() > usize::from(u16::MAX)
                    || callback.name.len() > usize::from(u16::MAX)
                    || callback.descriptor.len() > usize::from(u16::MAX)
            })
            || roots.iter().any(|(class, name, descriptor)| {
                class.len() > usize::from(u16::MAX)
                    || name.len() > usize::from(u16::MAX)
                    || descriptor.len() > usize::from(u16::MAX)
            })
        {
            return Err(ReferenceProgramError::InputTooLarge);
        }
        let total_source_bytes = class_bytes
            .clone()
            .try_fold(0usize, |total, (bytes, _)| total.checked_add(bytes.len()));
        if total_source_bytes.is_none_or(|total| total > limits.class_bytes) {
            return Err(ReferenceProgramError::InputTooLarge);
        }
        let mut parsed = Vec::new();
        parsed
            .try_reserve_exact(class_bytes.len())
            .map_err(|_| ReferenceProgramError::AllocationFailed)?;
        for (bytes, expected_name) in class_bytes {
            let class = parse_class(bytes).map_err(ReferenceProgramError::ClassFile)?;
            let name = class.class_name_bytes().ok_or_else(|| {
                ReferenceProgramError::Prepare(error(0, PrepareErrorKind::InvalidClassReference))
            })?;
            if expected_name.is_some_and(|expected| expected != name) {
                return Err(ReferenceProgramError::Prepare(error(
                    0,
                    PrepareErrorKind::InvalidClassReference,
                )));
            }
            parsed.push((name, bytes, class));
        }
        parsed.sort_by(|left, right| left.0.cmp(right.0));
        let mut classes = Vec::new();
        let mut canonical_bytes = Vec::new();
        classes
            .try_reserve_exact(parsed.len())
            .map_err(|_| ReferenceProgramError::AllocationFailed)?;
        canonical_bytes
            .try_reserve_exact(parsed.len())
            .map_err(|_| ReferenceProgramError::AllocationFailed)?;
        for (_, bytes, class) in parsed {
            let mut owned = Vec::new();
            owned
                .try_reserve_exact(bytes.len())
                .map_err(|_| ReferenceProgramError::AllocationFailed)?;
            owned.extend_from_slice(bytes);
            canonical_bytes.push(owned);
            classes.push(class);
        }
        let mut callback_order = callbacks.to_vec();
        callback_order.sort_unstable();
        if callback_order.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(ReferenceProgramError::Prepare(error(
                0,
                PrepareErrorKind::UnsupportedMethod("duplicate callback entry"),
            )));
        }
        let mut program = prepare_bundle_program(&classes, roots, &callback_order, mode)
            .map_err(ReferenceProgramError::Prepare)?;
        let mut launch_entries = Vec::new();
        launch_entries
            .try_reserve_exact(roots.len())
            .map_err(|_| ReferenceProgramError::AllocationFailed)?;
        for (class, name, descriptor) in roots {
            launch_entries.push((class.to_vec(), name.to_vec(), descriptor.to_vec()));
        }
        let (entry_class, entry_name, entry_descriptor) = launch_entries[0].clone();
        program.checkpoint_identity = Some(ProgramIdentity {
            preparation_mode: if mode == BundleMode::MidletSession {
                CHECKPOINT_MIDLET_PREPARATION_MODE
            } else if scheduler {
                CHECKPOINT_SCHEDULER_PREPARATION_MODE
            } else {
                CHECKPOINT_REFERENCE_PREPARATION_MODE
            },
            entry_class,
            entry_name,
            entry_descriptor,
            launch_entries,
            callback_entries: callback_order
                .iter()
                .map(|callback| {
                    (
                        callback.receiver_class.to_vec(),
                        callback.name.to_vec(),
                        callback.descriptor.to_vec(),
                    )
                })
                .collect(),
            class_files: canonical_bytes,
        });
        Ok(program)
    }

    pub(super) fn launch_constructor(&self) -> Option<&MethodProgram> {
        let [entry] = self.entries.as_slice() else {
            return None;
        };
        self.methods.get(*entry).filter(|method| method.constructor)
    }

    /// Prepare exactly one static int-return method with either zero or one
    /// int parameter. This checks only the explicitly supported opcode subset.
    pub fn prepare(class: &ClassFile<'_>, name: &[u8]) -> Result<Self, PrepareError> {
        check_class_admission(class)?;
        let mut selected = None;
        for member in &class.methods {
            if class.utf8_bytes(member.name_index) == Some(name)
                && selected.replace(member).is_some()
            {
                return Err(error(0, PrepareErrorKind::AmbiguousMethod));
            }
        }
        let member = selected.ok_or_else(|| error(0, PrepareErrorKind::MethodNotFound))?;
        let arguments = supported_method_arguments(class, member)?;
        let code = member.code.as_ref().expect("validated Code presence");
        let mut program = Self::verify(code, arguments)?;
        program.methods[0].name = class
            .utf8_bytes(member.name_index)
            .expect("validated method name")
            .to_vec();
        program.methods[0].descriptor = class
            .utf8_bytes(member.descriptor_index)
            .expect("validated method descriptor")
            .to_vec();
        Ok(program)
    }

    // Retain the original single-method admission path, including rejection of
    // invokestatic, so its callers and tests do not silently gain new semantics.
    pub(super) fn verify(code: &Code<'_>, arguments: usize) -> Result<Self, PrepareError> {
        let method = MethodProgram::decode(code, arguments, false)?;
        method.validate_with_environment(
            std::slice::from_ref(&method),
            &[],
            &ClassEnvironment::bootstrap(),
            &[],
            &[],
        )?;
        Ok(Self {
            methods: vec![method],
            entry: 0,
            entries: vec![0],
            fields: Vec::new(),
            call_sites: Vec::new(),
            class_environment: ClassEnvironment::bootstrap(),
            string_literals: Vec::new(),
            checkpoint_identity: None,
        })
    }

    /// Closed experimental proof: a class without <clinit>, with same-class
    /// static invocations and integer-only ()I or (I)I method descriptors.
    /// This is not general class loading, initialization, or CLDC verification.
    pub fn prepare_with_calls(
        class: &ClassFile<'_>,
        name: &[u8],
        descriptor: &[u8],
    ) -> Result<Self, PrepareError> {
        check_class_admission(class)?;
        // This proof admits only ordinary static methods as entrypoints.
        // Constructor/class-initializer names are not callable as ordinary methods.
        if method_name_kind(name, 0)? != MethodNameKind::Ordinary {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedMethod("special method entry unsupported"),
            ));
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
        // Build this temporary index once: hostile classes may contain many
        // unused methods and repeated calls. None retains duplicate ambiguity
        // without rejecting unrelated declarations outside the selected proof.
        let mut members_by_signature = BTreeMap::new();
        for (index, member) in class.methods.iter().enumerate() {
            let (Some(method_name), Some(signature)) = (
                class.utf8_bytes(member.name_index),
                class.utf8_bytes(member.descriptor_index),
            ) else {
                continue;
            };
            members_by_signature
                .entry((method_name, signature))
                .and_modify(|member| *member = None)
                .or_insert(Some(index));
        }
        let entry_member = match members_by_signature.get(&(name, descriptor)) {
            Some(Some(index)) => *index,
            Some(None) => return Err(error(0, PrepareErrorKind::AmbiguousMethod)),
            None => return Err(error(0, PrepareErrorKind::MethodNotFound)),
        };
        let mut member_to_id = vec![None; class.methods.len()];
        member_to_id[entry_member] = Some(0usize);
        let mut pending = VecDeque::from([entry_member]);
        let mut compiled: Vec<Option<MethodProgram>> = vec![None];

        while let Some(member_index) = pending.pop_front() {
            let method_id = member_to_id[member_index].expect("queued method id");
            let member = &class.methods[member_index];
            let arguments = supported_method_arguments(class, member)?;
            let code = member.code.as_ref().expect("validated Code presence");
            let mut method = MethodProgram::decode(code, arguments, true)?;
            method.name = class
                .utf8_bytes(member.name_index)
                .expect("validated method name")
                .to_vec();
            method.descriptor = class
                .utf8_bytes(member.descriptor_index)
                .expect("validated method descriptor")
                .to_vec();
            for instruction in &mut method.instructions {
                let Op::Invoke(cp_index) = instruction.op else {
                    continue;
                };
                let at = instruction.pc;
                let (class_index, name_and_type_index) =
                    match class.constant_pool.get(cp_index as usize) {
                        Some(Constant::Methodref {
                            class_index,
                            name_and_type_index,
                        }) => (*class_index, *name_and_type_index),
                        _ => return Err(error(at, PrepareErrorKind::InvalidMethodReference)),
                    };
                let Some(Constant::Class { name_index }) =
                    class.constant_pool.get(class_index as usize)
                else {
                    return Err(error(at, PrepareErrorKind::InvalidMethodReference));
                };
                if class.utf8_bytes(*name_index) != class.class_name_bytes() {
                    return Err(error(
                        at,
                        PrepareErrorKind::UnsupportedMethod("cross-class invocation unsupported"),
                    ));
                }
                let Some(Constant::NameAndType {
                    name_index,
                    descriptor_index,
                }) = class.constant_pool.get(name_and_type_index as usize)
                else {
                    return Err(error(at, PrepareErrorKind::InvalidMethodReference));
                };
                let method_name = class
                    .utf8_bytes(*name_index)
                    .ok_or_else(|| error(at, PrepareErrorKind::InvalidMethodReference))?;
                let signature = class
                    .utf8_bytes(*descriptor_index)
                    .ok_or_else(|| error(at, PrepareErrorKind::InvalidMethodReference))?;
                if method_reference_name_kind(method_name, at)? != MethodNameKind::Ordinary {
                    return Err(error(
                        at,
                        PrepareErrorKind::UnsupportedMethod(
                            "special method invocation unsupported",
                        ),
                    ));
                }
                let resolved = match members_by_signature.get(&(method_name, signature)) {
                    Some(Some(index)) => *index,
                    Some(None) => return Err(error(at, PrepareErrorKind::AmbiguousMethod)),
                    None => return Err(error(at, PrepareErrorKind::UnresolvedMethod)),
                };
                // Callee eligibility and its Code are checked when dequeued.
                let next_id = if let Some(existing) = member_to_id[resolved] {
                    existing
                } else {
                    if compiled.len() >= MAX_METHODS {
                        return Err(error(
                            at,
                            PrepareErrorKind::UnsupportedMethod("method count limit"),
                        ));
                    }
                    let id = compiled.len();
                    member_to_id[resolved] = Some(id);
                    compiled.push(None);
                    pending.push_back(resolved);
                    id
                };
                instruction.op = Op::Call(next_id);
            }
            compiled[method_id] = Some(method);
        }

        let methods: Vec<MethodProgram> = compiled
            .into_iter()
            .map(|method| method.expect("queued methods decoded"))
            .collect();
        for method in &methods {
            method.validate_with_environment(
                &methods,
                &[],
                &ClassEnvironment::bootstrap(),
                &[],
                &[],
            )?;
        }
        Ok(Self {
            methods,
            entry: 0,
            entries: vec![0],
            fields: Vec::new(),
            call_sites: Vec::new(),
            class_environment: ClassEnvironment::bootstrap(),
            string_literals: Vec::new(),
            checkpoint_identity: None,
        })
    }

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

    pub(super) fn prepare_reference_program_multi(
        class: &ClassFile<'_>,
        entries: &[(&[u8], &[u8])],
        scheduler: bool,
    ) -> Result<Self, PrepareError> {
        const OBJECT_NAME: &[u8] = b"java/lang/Object";
        const INIT_NAME: &[u8] = b"<init>";
        const VOID_DESCRIPTOR: &[u8] = b"()V";
        const OBJECT_CONSTRUCTOR_ID: usize = 1;
        const THROWABLE_CONSTRUCTOR_ID: usize = 2;
        const ACC_ABSTRACT: u16 = 0x0400;

        check_class_admission(class)?;
        let guest_name = class
            .class_name_bytes()
            .ok_or_else(|| error(0, PrepareErrorKind::InvalidClassReference))?;
        if class.major_version != 48
            || class.minor_version != 0
            || class_id_for_name(guest_name, b"").is_some()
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
            let value_type =
                parse_guest_field_descriptor(descriptor, guest_name).ok_or_else(|| {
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
        let mut call_sites = Vec::new();
        let mut member_to_id = vec![None; class.methods.len()];
        let mut pending_roots = VecDeque::new();
        pending_roots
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
            pending_roots.push_back(member_index);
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
        let mut string_literals = Vec::new();
        let mut pending = pending_roots;
        let mut guest_method_count = root_members.len();

        while let Some(member_index) = pending.pop_front() {
            let method_id = member_to_id[member_index].expect("queued method id");
            let member = &class.methods[member_index];
            let method_name = class
                .utf8_bytes(member.name_index)
                .ok_or_else(|| error(0, PrepareErrorKind::InvalidMethodReference))?;
            let descriptor = class
                .utf8_bytes(member.descriptor_index)
                .ok_or_else(|| error(0, PrepareErrorKind::InvalidMethodReference))?;
            let constructor = method_name == INIT_NAME;
            if member.access_flags & 0x0100 != 0 {
                if scheduler {
                    return Err(error(
                        0,
                        PrepareErrorKind::UnsupportedMethod(
                            "native hooks are unsupported in scheduler closures",
                        ),
                    ));
                }
                let operation = check_native_hook(member, method_name, descriptor)?;
                compiled[method_id] = Some(MethodProgram {
                    instructions: Vec::new(),
                    code_len: 0,
                    max_stack: 0,
                    max_locals: 1,
                    parameters: vec![ValueType::Int],
                    return_type: ReturnType::Int,
                    owner: ClassId::User(0),
                    access_flags: member.access_flags,
                    is_static: true,
                    constructor: false,
                    name: method_name.to_vec(),
                    descriptor: descriptor.to_vec(),
                    exception_handlers: Vec::new(),
                    native_hook: Some(operation),
                    switches: Vec::new(),
                });
                continue;
            }
            let (parameters, return_type, catch_classes) = if constructor {
                check_guest_constructor(class, member)?;
                (Vec::new(), ReturnType::Void, Vec::new())
            } else {
                check_reference_method(class, member, guest_name)?
            };
            let code = member.code.as_ref().expect("validated Code presence");
            let mut method = MethodProgram::decode_typed_with_admission(
                code,
                parameters,
                return_type,
                ClassId::User(0),
                constructor,
                OpcodeAdmission {
                    calls: true,
                    references: true,
                    monitors: scheduler,
                    large_methods: false,
                },
                !constructor,
            )?;
            method.name = method_name.to_vec();
            method.descriptor = descriptor.to_vec();
            if method.exception_handlers.len() != catch_classes.len() {
                return Err(error(0, PrepareErrorKind::InvalidExceptionHandler));
            }
            for (handler, catch_class) in method.exception_handlers.iter_mut().zip(catch_classes) {
                handler.catch_class = catch_class;
            }
            if constructor
                && method
                    .instructions
                    .iter()
                    .any(|i| matches!(i.op, Op::Throw))
            {
                return Err(error(
                    method
                        .instructions
                        .iter()
                        .find(|i| matches!(i.op, Op::Throw))
                        .expect("throwing constructor instruction exists")
                        .pc,
                    PrepareErrorKind::UnsupportedMethod(
                        "direct athrow in guest constructor unsupported",
                    ),
                ));
            }
            for instruction in &mut method.instructions {
                match instruction.op {
                    Op::LoadConstant(cp_index) => {
                        instruction.op = match class.constant_pool.get(cp_index as usize) {
                            Some(Constant::Integer(value)) => Op::Push(*value),
                            Some(Constant::String { .. }) => strings::literal(
                                class,
                                cp_index,
                                &mut string_literals,
                                instruction.pc,
                            )?,
                            Some(Constant::Float(bits)) => Op::PushFloat(*bits),
                            _ => {
                                return Err(error(
                                    instruction.pc,
                                    PrepareErrorKind::InvalidConstantReference,
                                ))
                            }
                        };
                    }
                    Op::WideConstant(cp_index) => {
                        instruction.op = match class.constant_pool.get(cp_index as usize) {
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
                    Op::CheckCastConstant(cp) | Op::InstanceOfConstant(cp) => {
                        let name = referenced_class_name(class, cp, instruction.pc)?;
                        let target = class_id_for_name(name, guest_name).ok_or_else(|| {
                            error(instruction.pc, PrepareErrorKind::InvalidClassReference)
                        })?;
                        instruction.op = if matches!(instruction.op, Op::CheckCastConstant(_)) {
                            Op::CheckCast(target)
                        } else {
                            Op::InstanceOf(target)
                        };
                    }
                    Op::New(cp_index) => {
                        let class_name = referenced_class_name(class, cp_index, instruction.pc)?;
                        let allocated_class = class_id_for_name(class_name, guest_name)
                            .ok_or_else(|| {
                                error(
                                    instruction.pc,
                                    PrepareErrorKind::UnsupportedMethod(
                                        "allocation outside bootstrap/guest subset",
                                    ),
                                )
                            })?;
                        if allocated_class == ClassId::User(0)
                            && class.access_flags & ACC_ABSTRACT != 0
                        {
                            return Err(error(
                                instruction.pc,
                                PrepareErrorKind::UnsupportedMethod(
                                    "abstract guest allocation unsupported",
                                ),
                            ));
                        }
                        if is_array_class(allocated_class)
                            || is_lcdui_object_class(allocated_class)
                            || allocated_class == ClassId::Math
                        {
                            return Err(error(
                                instruction.pc,
                                PrepareErrorKind::InvalidClassReference,
                            ));
                        }
                        instruction.op = Op::AllocateObject(allocated_class);
                    }
                    Op::NewReferenceArrayConstant(cp_index) => {
                        let component = referenced_class_name(class, cp_index, instruction.pc)?;
                        if component != b"java/lang/Object" {
                            return Err(error(
                                instruction.pc,
                                PrepareErrorKind::UnsupportedMethod(
                                    "anewarray supports only Object components",
                                ),
                            ));
                        }
                        instruction.op = Op::NewArray(ArrayKind::Reference);
                    }
                    Op::GetField(cp_index, _)
                    | Op::PutField(cp_index, _)
                    | Op::GetStatic(cp_index)
                    | Op::PutStatic(cp_index) => {
                        let at = instruction.pc;
                        let (owner, name, field_descriptor) =
                            field_reference(class, cp_index as u16, at)?;
                        if owner == math::CLASS_NAME {
                            instruction.op =
                                math::read_constant(instruction.op, name, field_descriptor, at)?;
                            continue;
                        }
                        if owner != guest_name {
                            return Err(error(at, PrepareErrorKind::InvalidFieldReference));
                        }
                        let field_id =
                            field_by_signature
                                .get(&(name, field_descriptor))
                                .copied()
                                .ok_or_else(|| error(at, PrepareErrorKind::UnresolvedField))?;
                        let field = &fields[field_id];
                        let expects_static =
                            matches!(instruction.op, Op::GetStatic(_) | Op::PutStatic(_));
                        if field.is_static != expects_static {
                            return Err(error(at, PrepareErrorKind::InvalidFieldReference));
                        }
                        instruction.op = match instruction.op {
                            Op::GetField(..) => Op::GetField(field_id, field.owner),
                            Op::PutField(..) => Op::PutField(field_id, field.owner),
                            Op::GetStatic(_) => Op::GetStatic(field_id),
                            Op::PutStatic(_) => Op::PutStatic(field_id),
                            _ => unreachable!(),
                        };
                    }
                    Op::InvokeVirtual(cp) => {
                        let (owner, name, descriptor) =
                            method_reference(class, cp, instruction.pc)?;
                        if let Some(call) = string_buffer::Call::resolve(owner, name, descriptor) {
                            instruction.op = Op::CallInstance(string_buffer::legacy_call_site(
                                call,
                                &mut compiled,
                                &mut call_sites,
                                instruction.pc,
                            )?);
                        } else {
                            let call =
                                StringCall::resolve(owner, name, descriptor).ok_or_else(|| {
                                    error(
                                        instruction.pc,
                                        PrepareErrorKind::UnsupportedMethod(
                                            "virtual call outside String subset",
                                        ),
                                    )
                                })?;
                            instruction.op = Op::StringCall(call);
                        }
                    }
                    Op::Invoke(cp_index) => {
                        let (owner, target_name, descriptor) =
                            method_reference(class, cp_index, instruction.pc)?;
                        if let Some(call) = MathCall::resolve(owner, target_name, descriptor) {
                            instruction.op = Op::Math(call);
                            continue;
                        }
                        if let Some(call) = DoubleTextCall::resolve(owner, target_name, descriptor)
                        {
                            instruction.op = Op::DoubleText(call);
                            continue;
                        }
                        if let Some(call) = FloatTextCall::resolve(owner, target_name, descriptor) {
                            instruction.op = Op::FloatText(call);
                            continue;
                        }
                        if let Some(call) =
                            StringCall::resolve_static(owner, target_name, descriptor)
                        {
                            instruction.op = Op::StringCall(call);
                            continue;
                        }
                        if let Some(call) = ScalarBitsCall::resolve(owner, target_name, descriptor)
                        {
                            instruction.op = Op::ScalarBits(call);
                            continue;
                        }
                        if is_system_arraycopy(owner, target_name, descriptor) {
                            instruction.op = Op::ArrayCopy;
                            continue;
                        }
                        if owner != guest_name && is_system_gc(owner, target_name, descriptor) {
                            instruction.op = Op::SystemGc;
                            continue;
                        }
                        if let Some(call) = SystemCall::resolve(owner, target_name, descriptor) {
                            instruction.op = Op::SystemCall(call);
                            continue;
                        }
                        if owner != guest_name {
                            return Err(error(
                                instruction.pc,
                                PrepareErrorKind::UnsupportedMethod(
                                    "only same-class static calls are supported",
                                ),
                            ));
                        }
                        if method_reference_name_kind(target_name, instruction.pc)?
                            != MethodNameKind::Ordinary
                        {
                            return Err(error(
                                instruction.pc,
                                PrepareErrorKind::UnsupportedMethod(
                                    "only ordinary same-class static calls are supported",
                                ),
                            ));
                        }
                        let target_index =
                            match members_by_signature.get(&(target_name, descriptor)) {
                                Some(Some(index)) => *index,
                                Some(None) => {
                                    return Err(error(
                                        instruction.pc,
                                        PrepareErrorKind::AmbiguousMethod,
                                    ))
                                }
                                None => {
                                    return Err(error(
                                        instruction.pc,
                                        PrepareErrorKind::UnresolvedMethod,
                                    ))
                                }
                            };
                        let target_id = if let Some(existing) = member_to_id[target_index] {
                            existing
                        } else {
                            if guest_method_count >= MAX_METHODS {
                                return Err(error(
                                    instruction.pc,
                                    PrepareErrorKind::UnsupportedMethod("method count limit"),
                                ));
                            }
                            let id = compiled.len();
                            member_to_id[target_index] = Some(id);
                            compiled.push(None);
                            pending.push_back(target_index);
                            guest_method_count += 1;
                            id
                        };
                        instruction.op = Op::Call(target_id);
                    }
                    Op::InvokeSpecial(cp_index) => {
                        let (owner, target_name, descriptor) =
                            method_reference(class, cp_index, instruction.pc)?;
                        let name_kind = method_reference_name_kind(target_name, instruction.pc)?;
                        if name_kind != MethodNameKind::Constructor {
                            return Err(error(
                                instruction.pc,
                                PrepareErrorKind::UnsupportedMethod(
                                    "only bootstrap constructor invocation is supported",
                                ),
                            ));
                        }
                        if owner == b"java/lang/String" {
                            instruction.op = Op::Call(strings::constructor_target(
                                descriptor,
                                &mut compiled,
                                instruction.pc,
                            )?);
                            continue;
                        }
                        if owner == b"java/lang/StringBuffer" {
                            instruction.op = Op::Call(string_buffer::constructor_target(
                                descriptor,
                                &mut compiled,
                                instruction.pc,
                            )?);
                            continue;
                        }
                        if descriptor != VOID_DESCRIPTOR {
                            return Err(error(
                                instruction.pc,
                                PrepareErrorKind::UnsupportedMethod(
                                    "only zero-argument bootstrap constructors are supported",
                                ),
                            ));
                        }
                        let owner_class =
                            class_id_for_name(owner, guest_name).ok_or_else(|| {
                                error(
                                    instruction.pc,
                                    PrepareErrorKind::UnsupportedMethod(
                                        "constructor target outside bounded subset",
                                    ),
                                )
                            })?;
                        let target_id = if owner_class == ClassId::User(0) {
                            let target_index =
                                match members_by_signature.get(&(target_name, descriptor)) {
                                    Some(Some(index)) => *index,
                                    Some(None) => {
                                        return Err(error(
                                            instruction.pc,
                                            PrepareErrorKind::AmbiguousMethod,
                                        ))
                                    }
                                    None => {
                                        return Err(error(
                                            instruction.pc,
                                            PrepareErrorKind::UnresolvedMethod,
                                        ))
                                    }
                                };
                            if let Some(existing) = member_to_id[target_index] {
                                existing
                            } else {
                                if guest_method_count >= MAX_METHODS {
                                    return Err(error(
                                        instruction.pc,
                                        PrepareErrorKind::UnsupportedMethod("method count limit"),
                                    ));
                                }
                                let id = compiled.len();
                                member_to_id[target_index] = Some(id);
                                compiled.push(None);
                                pending.push_back(target_index);
                                guest_method_count += 1;
                                id
                            }
                        } else {
                            exception_constructor_id(owner_class, entries.len()).ok_or_else(
                                || {
                                    error(
                                        instruction.pc,
                                        PrepareErrorKind::UnsupportedMethod(
                                            "constructor target outside bounded subset",
                                        ),
                                    )
                                },
                            )?
                        };
                        instruction.op = Op::Call(target_id);
                    }
                    _ => {}
                }
            }
            compiled[method_id] = Some(method);
        }

        let methods: Vec<MethodProgram> = compiled
            .into_iter()
            .map(|method| method.expect("all bootstrap and reachable methods are present"))
            .collect();
        let mut class_environment = ClassEnvironment::one_user_class(guest_name);
        register_bootstrap_constructors(&mut class_environment, entries.len());
        {
            let guest = class_environment
                .class_mut(ClassId::User(0))
                .expect("single guest class exists");
            guest.declared_fields = (0..fields.len()).collect();
            guest.instance_layout = fields
                .iter()
                .enumerate()
                .filter_map(|(field_id, field)| (!field.is_static).then_some(field_id))
                .collect();
            guest.instance_field_count = guest.instance_layout.len();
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
        for method in &methods {
            if method.native_hook.is_none() {
                method.validate_with_environment(
                    &methods,
                    &fields,
                    &class_environment,
                    &call_sites,
                    &[],
                )?;
            }
        }
        Ok(Self {
            methods,
            entry: 0,
            entries: root_ids,
            fields,
            call_sites,
            class_environment,
            string_literals,
            checkpoint_identity: None,
        })
    }

    /// Parse and prepare a bounded reference program while retaining the exact
    /// input bytes and selected entry identity required by checkpoint binding.
    pub fn prepare_reference_program_from_bytes(
        class_bytes: &[u8],
        entry_name: &[u8],
        entry_descriptor: &[u8],
    ) -> Result<Self, ReferenceProgramError> {
        if class_bytes.len() > MAX_CHECKPOINT_CLASS_BYTES
            || entry_name.len() > usize::from(u16::MAX)
            || entry_descriptor.len() > usize::from(u16::MAX)
        {
            return Err(ReferenceProgramError::InputTooLarge);
        }
        let class = parse_class(class_bytes).map_err(ReferenceProgramError::ClassFile)?;
        let mut program = Self::prepare_reference_program(&class, entry_name, entry_descriptor)
            .map_err(ReferenceProgramError::Prepare)?;
        let mut owned_name = Vec::new();
        owned_name
            .try_reserve_exact(entry_name.len())
            .map_err(|_| ReferenceProgramError::AllocationFailed)?;
        owned_name.extend_from_slice(entry_name);
        let mut owned_descriptor = Vec::new();
        owned_descriptor
            .try_reserve_exact(entry_descriptor.len())
            .map_err(|_| ReferenceProgramError::AllocationFailed)?;
        owned_descriptor.extend_from_slice(entry_descriptor);
        let mut owned_class = Vec::new();
        owned_class
            .try_reserve_exact(class_bytes.len())
            .map_err(|_| ReferenceProgramError::AllocationFailed)?;
        owned_class.extend_from_slice(class_bytes);
        let entry_class = class
            .class_name_bytes()
            .ok_or_else(|| {
                ReferenceProgramError::Prepare(error(0, PrepareErrorKind::InvalidClassReference))
            })?
            .to_vec();
        program.checkpoint_identity = Some(ProgramIdentity {
            preparation_mode: CHECKPOINT_REFERENCE_PREPARATION_MODE,
            entry_class: entry_class.clone(),
            entry_name: owned_name,
            entry_descriptor: owned_descriptor,
            launch_entries: vec![(entry_class, entry_name.to_vec(), entry_descriptor.to_vec())],
            callback_entries: Vec::new(),
            class_files: vec![owned_class],
        });
        Ok(program)
    }

    /// Prepare a scheduler launch plan and bind it to the exact class bytes and
    /// ordered roots for version-6 scheduler checkpoints.
    pub fn prepare_scheduler_program_from_bytes(
        class_bytes: &[u8],
        entries: &[(&[u8], &[u8])],
    ) -> Result<Self, ReferenceProgramError> {
        if class_bytes.len() > MAX_CHECKPOINT_CLASS_BYTES
            || !(2..=MAX_THREADS).contains(&entries.len())
            || entries.iter().any(|(name, descriptor)| {
                name.len() > usize::from(u16::MAX) || descriptor.len() > usize::from(u16::MAX)
            })
        {
            return Err(ReferenceProgramError::InputTooLarge);
        }
        let class = parse_class(class_bytes).map_err(ReferenceProgramError::ClassFile)?;
        let mut program = Self::prepare_scheduler_program(&class, entries)
            .map_err(ReferenceProgramError::Prepare)?;
        let mut launch_entries = Vec::new();
        launch_entries
            .try_reserve_exact(entries.len())
            .map_err(|_| ReferenceProgramError::AllocationFailed)?;
        let class_name = class.class_name_bytes().ok_or_else(|| {
            ReferenceProgramError::Prepare(error(0, PrepareErrorKind::InvalidClassReference))
        })?;
        for (name, descriptor) in entries {
            let mut owned_name = Vec::new();
            owned_name
                .try_reserve_exact(name.len())
                .map_err(|_| ReferenceProgramError::AllocationFailed)?;
            owned_name.extend_from_slice(name);
            let mut owned_descriptor = Vec::new();
            owned_descriptor
                .try_reserve_exact(descriptor.len())
                .map_err(|_| ReferenceProgramError::AllocationFailed)?;
            owned_descriptor.extend_from_slice(descriptor);
            launch_entries.push((class_name.to_vec(), owned_name, owned_descriptor));
        }
        let (_, entry_name, entry_descriptor) = launch_entries
            .first()
            .expect("root count validated")
            .clone();
        let mut owned_class = Vec::new();
        owned_class
            .try_reserve_exact(class_bytes.len())
            .map_err(|_| ReferenceProgramError::AllocationFailed)?;
        owned_class.extend_from_slice(class_bytes);
        program.checkpoint_identity = Some(ProgramIdentity {
            preparation_mode: CHECKPOINT_SCHEDULER_PREPARATION_MODE,
            entry_class: class_name.to_vec(),
            entry_name,
            entry_descriptor,
            launch_entries,
            callback_entries: Vec::new(),
            class_files: vec![owned_class],
        });
        Ok(program)
    }

    pub fn code_len(&self) -> usize {
        self.methods[self.entry].code_len
    }
}

pub(super) fn check_reference_method(
    class: &ClassFile<'_>,
    member: &Member<'_>,
    guest_name: &[u8],
) -> Result<ReferenceMethodShape, PrepareError> {
    const ACC_STATIC: u16 = 0x0008;
    const ACC_SYNCHRONIZED_NATIVE_ABSTRACT: u16 = 0x0020 | 0x0100 | 0x0400;
    if (member.access_flags & 0x0007).count_ones() > 1 {
        return Err(error(0, PrepareErrorKind::InvalidMethodAccessFlags));
    }
    let name = class
        .utf8_bytes(member.name_index)
        .ok_or_else(|| error(0, PrepareErrorKind::InvalidMethodReference))?;
    require_ordinary_method_name(name, 0)?;
    if member.access_flags & ACC_STATIC == 0
        || member.access_flags & ACC_SYNCHRONIZED_NATIVE_ABSTRACT != 0
    {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("requires the selected static method shape"),
        ));
    }
    let descriptor = class.utf8_bytes(member.descriptor_index).ok_or_else(|| {
        error(
            0,
            PrepareErrorKind::UnsupportedMethod("invalid method descriptor"),
        )
    })?;
    let signature = parse_reference_descriptor(descriptor, guest_name).ok_or_else(|| {
        error(
            0,
            PrepareErrorKind::UnsupportedMethod("descriptor outside reference subset"),
        )
    })?;
    let code = member
        .code
        .as_ref()
        .ok_or_else(|| error(0, PrepareErrorKind::UnsupportedMethod("missing Code")))?;
    if code.exceptions.len() > MAX_EXCEPTION_HANDLERS {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedExceptionHandler("handler count limit"),
        ));
    }
    let mut catch_classes = Vec::new();
    catch_classes
        .try_reserve_exact(code.exceptions.len())
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    for handler in &code.exceptions {
        if handler.catch_type == 0 {
            catch_classes.push(None);
            continue;
        }
        let catch_name =
            referenced_class_name(class, handler.catch_type, handler.start_pc as usize)?;
        let catch_class = class_id_for_name(catch_name, guest_name).ok_or_else(|| {
            error(
                handler.start_pc as usize,
                PrepareErrorKind::UnsupportedExceptionHandler(
                    "catch class outside the supported hierarchy",
                ),
            )
        })?;
        if catch_class == ClassId::Object {
            return Err(error(
                handler.start_pc as usize,
                PrepareErrorKind::InvalidExceptionHandler,
            ));
        }
        if !is_throwable_class(catch_class) {
            return Err(error(
                handler.start_pc as usize,
                PrepareErrorKind::UnsupportedExceptionHandler(
                    "catch class outside the supported hierarchy",
                ),
            ));
        }
        catch_classes.push(Some(catch_class));
    }
    if !code.attributes.is_empty() {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("nested Code attributes unsupported"),
        ));
    }
    Ok((signature.0, signature.1, catch_classes))
}
pub(super) fn check_native_hook(
    member: &Member<'_>,
    name: &[u8],
    descriptor: &[u8],
) -> Result<HostOperation, PrepareError> {
    const ACC_PUBLIC: u16 = 0x0001;
    const ACC_PRIVATE: u16 = 0x0002;
    const ACC_PROTECTED: u16 = 0x0004;
    const ACC_STATIC: u16 = 0x0008;
    const ACC_FINAL: u16 = 0x0010;
    const ACC_SYNCHRONIZED: u16 = 0x0020;
    const ACC_NATIVE: u16 = 0x0100;
    const ACC_ABSTRACT: u16 = 0x0400;
    const ACC_STRICT: u16 = 0x0800;
    const VISIBILITY: u16 = ACC_PUBLIC | ACC_PRIVATE | ACC_PROTECTED;

    if (member.access_flags & VISIBILITY).count_ones() > 1
        || (member.access_flags & ACC_ABSTRACT != 0
            && member.access_flags
                & (ACC_PRIVATE
                    | ACC_STATIC
                    | ACC_FINAL
                    | ACC_SYNCHRONIZED
                    | ACC_NATIVE
                    | ACC_STRICT)
                != 0)
    {
        return Err(error(0, PrepareErrorKind::InvalidMethodAccessFlags));
    }
    if member.code.is_some() {
        return Err(error(0, PrepareErrorKind::InvalidNativeMethod));
    }
    let operation = match name {
        b"hostEcho" => HostOperation::Echo,
        b"unsupportedResource" => HostOperation::UnsupportedResource,
        _ => {
            return Err(error(
                0,
                PrepareErrorKind::UnsupportedNativeMethod("native symbol outside host subset"),
            ));
        }
    };
    if descriptor != b"(I)I" {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedNativeMethod("native descriptor outside host subset"),
        ));
    }
    let required = ACC_STATIC | ACC_NATIVE;
    let assigned = VISIBILITY
        | ACC_STATIC
        | ACC_FINAL
        | ACC_SYNCHRONIZED
        | ACC_NATIVE
        | ACC_ABSTRACT
        | ACC_STRICT;
    if member.access_flags & assigned != required {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedNativeMethod("flags outside host-hook subset"),
        ));
    }
    Ok(operation)
}

pub(super) fn parse_reference_descriptor(
    signature: &[u8],
    guest_name: &[u8],
) -> Option<(Vec<ValueType>, ReturnType)> {
    if signature.first() != Some(&b'(') {
        return None;
    }
    let close = signature.iter().position(|byte| *byte == b')')?;
    let mut parameters = Vec::new();
    let mut at = 1usize;
    while at < close {
        parameters.push(parse_reference_descriptor_type(
            signature, &mut at, close, guest_name,
        )?);
        if parameter_local_slots(&parameters, false) > MAX_ARGUMENT_SLOTS {
            return None;
        }
    }
    if at != close {
        return None;
    }
    let mut return_at = close + 1;
    let return_type = if signature.get(return_at) == Some(&b'V') {
        return_at += 1;
        ReturnType::Void
    } else {
        match parse_reference_descriptor_type(
            signature,
            &mut return_at,
            signature.len(),
            guest_name,
        )? {
            ValueType::Int => ReturnType::Int,
            ValueType::Long => ReturnType::Long,
            ValueType::Float => ReturnType::Float,
            ValueType::Double => ReturnType::Double,
            ValueType::Reference(class) => ReturnType::Reference(class),
        }
    };
    (return_at == signature.len()).then_some((parameters, return_type))
}

pub(super) fn parse_reference_descriptor_in(
    signature: &[u8],
    environment: &ClassEnvironment,
) -> Option<(Vec<ValueType>, ReturnType)> {
    if signature.first() != Some(&b'(') {
        return None;
    }
    let close = signature.iter().position(|byte| *byte == b')')?;
    let mut parameters = Vec::new();
    let mut at = 1usize;
    while at < close {
        if signature[at] == b'Z' {
            at += 1;
            parameters.push(ValueType::Int);
        } else {
            parameters.push(parse_reference_descriptor_type_in(
                signature,
                &mut at,
                close,
                environment,
            )?);
        }
        if parameter_local_slots(&parameters, false) > MAX_ARGUMENT_SLOTS {
            return None;
        }
    }
    if at != close {
        return None;
    }
    let mut return_at = close + 1;
    let return_type = if signature.get(return_at) == Some(&b'V') {
        return_at += 1;
        ReturnType::Void
    } else {
        match parse_reference_descriptor_type_in(
            signature,
            &mut return_at,
            signature.len(),
            environment,
        )? {
            ValueType::Int => ReturnType::Int,
            ValueType::Long => ReturnType::Long,
            ValueType::Float => ReturnType::Float,
            ValueType::Double => ReturnType::Double,
            ValueType::Reference(class) => ReturnType::Reference(class),
        }
    };
    (return_at == signature.len()).then_some((parameters, return_type))
}

pub(super) fn parse_reference_descriptor_type_in(
    signature: &[u8],
    at: &mut usize,
    end: usize,
    environment: &ClassEnvironment,
) -> Option<ValueType> {
    match *signature.get(*at)? {
        b'I' | b'Z' | b'B' | b'C' | b'S' => {
            *at += 1;
            Some(ValueType::Int)
        }
        b'J' => {
            *at += 1;
            Some(ValueType::Long)
        }
        b'F' => {
            *at += 1;
            Some(ValueType::Float)
        }
        b'D' => {
            *at += 1;
            Some(ValueType::Double)
        }
        b'[' => {
            let remaining = signature.get(*at..end)?;
            let length = multi_array::descriptor_len(remaining)?;
            let class = environment.id_for_name(remaining.get(..length)?)?;
            *at += length;
            Some(ValueType::Reference(class))
        }
        b'L' => {
            let semicolon = signature[*at + 1..end]
                .iter()
                .position(|byte| *byte == b';')?
                + *at
                + 1;
            let class_name = &signature[*at + 1..semicolon];
            *at = semicolon + 1;
            if class_name.contains(&b'[') {
                return None;
            }
            environment
                .id_for_name(class_name)
                .map(ValueType::Reference)
        }
        _ => None,
    }
}

pub(super) fn parse_field_descriptor(
    descriptor: &[u8],
    environment: &ClassEnvironment,
) -> Option<ValueType> {
    match descriptor {
        b"I" | b"Z" | b"B" | b"C" | b"S" => Some(ValueType::Int),
        b"J" => Some(ValueType::Long),
        b"F" => Some(ValueType::Float),
        b"D" => Some(ValueType::Double),
        _ if descriptor.starts_with(b"[") => environment
            .id_for_name(descriptor)
            .map(ValueType::Reference),
        _ if !descriptor.contains(&b'[')
            && descriptor.first() == Some(&b'L')
            && descriptor.last() == Some(&b';') =>
        {
            environment
                .id_for_name(&descriptor[1..descriptor.len() - 1])
                .map(ValueType::Reference)
        }
        _ => None,
    }
}

pub(super) fn parse_reference_descriptor_type(
    signature: &[u8],
    at: &mut usize,
    end: usize,
    guest_name: &[u8],
) -> Option<ValueType> {
    match *signature.get(*at)? {
        b'I' | b'Z' => {
            *at += 1;
            Some(ValueType::Int)
        }
        b'J' => {
            *at += 1;
            Some(ValueType::Long)
        }
        b'F' => {
            *at += 1;
            Some(ValueType::Float)
        }
        b'D' => {
            *at += 1;
            Some(ValueType::Double)
        }
        b'[' => {
            let remaining = signature.get(*at..end)?;
            let (class, length) = if remaining.starts_with(b"[Ljava/lang/Object;") {
                (ClassId::ObjectArray, b"[Ljava/lang/Object;".len())
            } else {
                let class = match remaining.get(1)? {
                    b'I' => ClassId::IntArray,
                    b'B' => ClassId::ByteArray,
                    b'Z' => ClassId::BooleanArray,
                    b'C' => ClassId::CharArray,
                    b'S' => ClassId::ShortArray,
                    b'J' => ClassId::LongArray,
                    b'F' => ClassId::FloatArray,
                    b'D' => ClassId::DoubleArray,
                    _ => return None,
                };
                (class, 2)
            };
            *at += length;
            Some(ValueType::Reference(class))
        }
        b'L' => {
            let semicolon = signature[*at + 1..end]
                .iter()
                .position(|byte| *byte == b';')?
                + *at
                + 1;
            let class_name = &signature[*at + 1..semicolon];
            *at = semicolon + 1;
            if class_name.contains(&b'[') {
                return None;
            }
            class_id_for_name(class_name, guest_name).map(ValueType::Reference)
        }
        _ => None,
    }
}

pub(super) fn parse_guest_field_descriptor(
    descriptor: &[u8],
    guest_name: &[u8],
) -> Option<ValueType> {
    match descriptor {
        b"I" | b"Z" | b"B" | b"C" | b"S" => Some(ValueType::Int),
        b"J" => Some(ValueType::Long),
        b"F" => Some(ValueType::Float),
        b"D" => Some(ValueType::Double),
        b"[I" => Some(ValueType::Reference(ClassId::IntArray)),
        b"[B" => Some(ValueType::Reference(ClassId::ByteArray)),
        b"[Z" => Some(ValueType::Reference(ClassId::BooleanArray)),
        b"[C" => Some(ValueType::Reference(ClassId::CharArray)),
        b"[S" => Some(ValueType::Reference(ClassId::ShortArray)),
        b"[J" => Some(ValueType::Reference(ClassId::LongArray)),
        b"[F" => Some(ValueType::Reference(ClassId::FloatArray)),
        b"[D" => Some(ValueType::Reference(ClassId::DoubleArray)),
        b"[Ljava/lang/Object;" => Some(ValueType::Reference(ClassId::ObjectArray)),
        _ if !descriptor.contains(&b'[')
            && descriptor.first() == Some(&b'L')
            && descriptor.last() == Some(&b';') =>
        {
            class_id_for_name(&descriptor[1..descriptor.len() - 1], guest_name)
                .map(ValueType::Reference)
        }
        _ => None,
    }
}

pub(super) fn referenced_class_name<'bytes>(
    class: &ClassFile<'bytes>,
    cp_index: u16,
    pc: usize,
) -> Result<&'bytes [u8], PrepareError> {
    let Some(Constant::Class { name_index }) = class.constant_pool.get(cp_index as usize) else {
        return Err(error(pc, PrepareErrorKind::InvalidClassReference));
    };
    class
        .utf8_bytes(*name_index)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidClassReference))
}

pub(super) type MethodReference<'a> = (&'a [u8], &'a [u8], &'a [u8]);
pub(super) type FieldReference<'a> = (&'a [u8], &'a [u8], &'a [u8]);

pub(super) fn method_reference<'bytes>(
    class: &ClassFile<'bytes>,
    cp_index: u16,
    pc: usize,
) -> Result<MethodReference<'bytes>, PrepareError> {
    let Some(Constant::Methodref {
        class_index,
        name_and_type_index,
    }) = class.constant_pool.get(cp_index as usize)
    else {
        return Err(error(pc, PrepareErrorKind::InvalidMethodReference));
    };
    let owner = referenced_class_name(class, *class_index, pc)?;
    let Some(Constant::NameAndType {
        name_index,
        descriptor_index,
    }) = class.constant_pool.get(*name_and_type_index as usize)
    else {
        return Err(error(pc, PrepareErrorKind::InvalidMethodReference));
    };
    let name = class
        .utf8_bytes(*name_index)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidMethodReference))?;
    let descriptor = class
        .utf8_bytes(*descriptor_index)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidMethodReference))?;
    Ok((owner, name, descriptor))
}

pub(super) fn field_reference<'bytes>(
    class: &ClassFile<'bytes>,
    cp_index: u16,
    pc: usize,
) -> Result<FieldReference<'bytes>, PrepareError> {
    let Some(Constant::Fieldref {
        class_index,
        name_and_type_index,
    }) = class.constant_pool.get(cp_index as usize)
    else {
        return Err(error(pc, PrepareErrorKind::InvalidFieldReference));
    };
    let owner = referenced_class_name(class, *class_index, pc)
        .map_err(|_| error(pc, PrepareErrorKind::InvalidFieldReference))?;
    let Some(Constant::NameAndType {
        name_index,
        descriptor_index,
    }) = class.constant_pool.get(*name_and_type_index as usize)
    else {
        return Err(error(pc, PrepareErrorKind::InvalidFieldReference));
    };
    let name = class
        .utf8_bytes(*name_index)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidFieldReference))?;
    let descriptor = class
        .utf8_bytes(*descriptor_index)
        .ok_or_else(|| error(pc, PrepareErrorKind::InvalidFieldReference))?;
    Ok((owner, name, descriptor))
}

pub(super) fn validate_field_name(name: &[u8], pc: usize) -> Result<(), PrepareError> {
    match method_name_kind(name, pc) {
        Ok(MethodNameKind::Ordinary) => Ok(()),
        Ok(MethodNameKind::Constructor | MethodNameKind::ClassInitializer) => {
            Err(error(pc, PrepareErrorKind::InvalidFieldName))
        }
        Err(failure) => Err(match failure.kind {
            PrepareErrorKind::InvalidMethodName => error(pc, PrepareErrorKind::InvalidFieldName),
            PrepareErrorKind::UnsupportedMethod(_) => error(
                pc,
                PrepareErrorKind::UnsupportedMethod("field name outside executable subset"),
            ),
            kind => error(pc, kind),
        }),
    }
}

pub(super) fn check_guest_constructor(
    class: &ClassFile<'_>,
    member: &Member<'_>,
) -> Result<(), PrepareError> {
    if class.utf8_bytes(member.name_index) != Some(b"<init>".as_slice())
        || class.utf8_bytes(member.descriptor_index) != Some(b"()V".as_slice())
    {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("only guest <init>()V is supported"),
        ));
    }
    if member.access_flags != 0x0001 {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("guest constructor must be public and concrete"),
        ));
    }
    let code = member
        .code
        .as_ref()
        .ok_or_else(|| error(0, PrepareErrorKind::UnsupportedMethod("missing Code")))?;
    if !code.exceptions.is_empty() {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedExceptionHandler("guest constructor handlers unsupported"),
        ));
    }
    if !code.attributes.is_empty() {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("nested Code attributes unsupported"),
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MethodNameKind {
    Ordinary,
    Constructor,
    ClassInitializer,
}

// JVMS Second Edition Â§Â§4.4.6 and 4.6 refer method names to Java-language
// identifiers, with <init> and <clinit> as separate method_info special names.
// Keep this execution subset ASCII-only: classfile parsing has already checked
// MUTF-8, and identifier bytes are compared without decoding or normalization.
// Java 2 also ignores certain control chars inside identifiers; this subset
// reports those valid historical names as unsupported rather than malformed.
pub(super) fn method_name_kind(name: &[u8], pc: usize) -> Result<MethodNameKind, PrepareError> {
    if name == b"<init>" {
        return Ok(MethodNameKind::Constructor);
    }
    if name == b"<clinit>" {
        return Ok(MethodNameKind::ClassInitializer);
    }
    if !name.is_ascii() {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("non-ASCII method names are outside this subset"),
        ));
    }

    let mut bytes = name.iter().copied();
    let Some(first) = bytes.next() else {
        return Err(error(pc, PrepareErrorKind::InvalidMethodName));
    };
    let is_start = |byte: u8| byte.is_ascii_alphabetic() || byte == b'_' || byte == b'$';
    let is_ignorable = is_identifier_ignorable_ascii;
    if !is_start(first)
        || bytes.any(|byte| !is_start(byte) && !byte.is_ascii_digit() && !is_ignorable(byte))
    {
        return Err(error(pc, PrepareErrorKind::InvalidMethodName));
    }
    if name[1..].iter().copied().any(is_ignorable) {
        return Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod(
                "identifier-ignorable method names are outside this subset",
            ),
        ));
    }
    if is_java2_keyword_or_literal(name) {
        return Err(error(pc, PrepareErrorKind::InvalidMethodName));
    }
    Ok(MethodNameKind::Ordinary)
}

pub(super) fn is_identifier_ignorable_ascii(byte: u8) -> bool {
    matches!(byte, 0x01..=0x08 | 0x0e..=0x1b | 0x7f)
}

pub(super) fn is_java2_keyword_or_literal(name: &[u8]) -> bool {
    const KEYWORDS_AND_LITERALS: &[&[u8]] = &[
        b"abstract",
        b"boolean",
        b"break",
        b"byte",
        b"case",
        b"catch",
        b"char",
        b"class",
        b"const",
        b"continue",
        b"default",
        b"do",
        b"double",
        b"else",
        b"extends",
        b"final",
        b"finally",
        b"float",
        b"for",
        b"goto",
        b"if",
        b"implements",
        b"import",
        b"instanceof",
        b"int",
        b"interface",
        b"long",
        b"native",
        b"new",
        b"null",
        b"package",
        b"private",
        b"protected",
        b"public",
        b"return",
        b"short",
        b"static",
        b"strictfp",
        b"super",
        b"switch",
        b"synchronized",
        b"this",
        b"throw",
        b"throws",
        b"transient",
        b"try",
        b"true",
        b"false",
        b"void",
        b"volatile",
        b"while",
    ];
    KEYWORDS_AND_LITERALS.contains(&name)
}

pub(super) fn require_ordinary_method_name(name: &[u8], pc: usize) -> Result<(), PrepareError> {
    match method_name_kind(name, pc)? {
        MethodNameKind::Ordinary => Ok(()),
        MethodNameKind::Constructor | MethodNameKind::ClassInitializer => Err(error(
            pc,
            PrepareErrorKind::UnsupportedMethod("special method is not an executable helper"),
        )),
    }
}

pub(super) fn method_reference_name_kind(
    name: &[u8],
    pc: usize,
) -> Result<MethodNameKind, PrepareError> {
    match method_name_kind(name, pc)? {
        MethodNameKind::ClassInitializer => Err(error(pc, PrepareErrorKind::InvalidMethodName)),
        kind => Ok(kind),
    }
}

// This is a deliberately narrow executable-admission boundary, not a
// substitute for the class-file verifier or CLDC preverification.
pub(super) fn check_class_admission(class: &ClassFile<'_>) -> Result<(), PrepareError> {
    const ACC_FINAL: u16 = 0x0010;
    const ACC_INTERFACE: u16 = 0x0200;
    const ACC_ABSTRACT: u16 = 0x0400;
    if class.access_flags & (ACC_FINAL | ACC_ABSTRACT) == (ACC_FINAL | ACC_ABSTRACT) {
        return Err(error(0, PrepareErrorKind::InvalidClassAccessFlags));
    }
    if class.access_flags & ACC_INTERFACE != 0 {
        return Err(error(
            0,
            PrepareErrorKind::UnsupportedMethod("interface class unsupported"),
        ));
    }
    Ok(())
}

pub(super) fn field_constant_value(
    class: &ClassFile<'_>,
    member: &Member<'_>,
    descriptor: &[u8],
    is_static: bool,
    string_literals: &mut Vec<JavaString>,
) -> Result<Option<FieldConstantValue>, PrepareError> {
    let mut attributes = member
        .attributes
        .iter()
        .filter(|attribute| class.utf8_bytes(attribute.name_index) == Some(b"ConstantValue"));
    let Some(attribute) = attributes.next() else {
        return Ok(None);
    };
    let invalid = || error(0, PrepareErrorKind::InvalidConstantReference);
    let index = <[u8; 2]>::try_from(attribute.info).map_err(|_| invalid())?;
    if attributes.next().is_some() {
        return Err(invalid());
    }
    if !is_static {
        return Ok(None);
    }
    let constant = class
        .constant_pool
        .get(usize::from(u16::from_be_bytes(index)));
    let value = match (descriptor, constant) {
        (b"I" | b"Z" | b"B" | b"C" | b"S", Some(Constant::Integer(value))) => {
            FieldConstantValue::Primitive(Value::Int(*value))
        }
        (b"J", Some(Constant::Long(value))) => FieldConstantValue::Primitive(Value::Long(*value)),
        (b"F", Some(Constant::Float(bits))) => FieldConstantValue::Primitive(Value::Float(*bits)),
        (b"D", Some(Constant::Double(bits))) => FieldConstantValue::Primitive(Value::Double(*bits)),
        (b"Ljava/lang/String;", Some(Constant::String { .. })) => {
            let Op::StringLiteral(index) =
                strings::literal(class, u16::from_be_bytes(index), string_literals, 0)?
            else {
                unreachable!("String ConstantValue yields a literal operation")
            };
            FieldConstantValue::StringLiteral(index)
        }
        _ => return Err(invalid()),
    };
    Ok(Some(value))
}
