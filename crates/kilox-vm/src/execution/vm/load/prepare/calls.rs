// SPDX-License-Identifier: GPL-3.0-only

use super::super::*;

impl IntProgram {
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
        let code = member
            .code
            .as_ref()
            .ok_or(prepare_invariant(0, "validated Code presence"))?;
        let mut program = Self::verify(code, arguments)?;
        program.methods[0].name = class
            .utf8_bytes(member.name_index)
            .ok_or(prepare_invariant(0, "validated method name"))?
            .to_vec();
        program.methods[0].descriptor = class
            .utf8_bytes(member.descriptor_index)
            .ok_or(prepare_invariant(0, "validated method descriptor"))?
            .to_vec();
        Ok(program)
    }

    // Retain the original single-method admission path, including rejection of
    // invokestatic, so its callers and tests do not silently gain new semantics.
    pub fn verify(code: &Code<'_>, arguments: usize) -> Result<Self, PrepareError> {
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
            let method_id =
                member_to_id[member_index].ok_or(prepare_invariant(0, "queued method id"))?;
            let member = &class.methods[member_index];
            let arguments = supported_method_arguments(class, member)?;
            let code = member
                .code
                .as_ref()
                .ok_or(prepare_invariant(0, "validated Code presence"))?;
            let mut method = MethodProgram::decode(code, arguments, true)?;
            method.name = class
                .utf8_bytes(member.name_index)
                .ok_or(prepare_invariant(0, "validated method name"))?
                .to_vec();
            method.descriptor = class
                .utf8_bytes(member.descriptor_index)
                .ok_or(prepare_invariant(0, "validated method descriptor"))?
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
            .map(|method| method.ok_or_else(|| prepare_invariant(0, "queued methods decoded")))
            .collect::<Result<_, _>>()?;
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
        })
    }
}
