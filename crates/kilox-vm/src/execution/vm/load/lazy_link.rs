// SPDX-License-Identifier: GPL-3.0-only
//! Deferred / lazy class linking helpers for `BundleMode::MidletSession`.
//!
//! Per JVMS §5.4 (Linking) and CLDC 1.1, commercial MIDlets frequently ship
//! optional vendor adapters (e.g., Motorola/Siemens `FileConnection`, Samsung
//! SMS, Nokia S40/Touch listeners) guarded behind `Class.forName(...)` or
//! `instanceof` checks. In `MidletSession` mode:
//! - Non-root guest classes whose superclass or implemented interfaces are
//!   absent from the runtime are excluded from eager bundle linking so loading
//!   them via `Class.forName` fails lazily instead of aborting startup.
//! - Field and method descriptors referencing unloaded types resolve as
//!   Object slots, retaining the outer array for reference arrays. Member
//!   lookup still uses the original descriptor bytes.
//! - Exception handlers catching unloaded exception classes are omitted since
//!   no runtime instance of an unloaded class can ever be thrown.

use std::collections::BTreeSet;

use super::*;

pub fn is_valid_internal_class_name(name: &[u8]) -> bool {
    !name.is_empty()
        && !name.contains(&b'.')
        && !name.contains(&b';')
        && !name.contains(&b'[')
        && !name.starts_with(b"/")
        && !name.ends_with(b"/")
        && !name.windows(2).any(|part| part == b"//")
}

/// Drops non-root guest classes whose superclass or implemented interfaces are
/// not available in the VM + classlib + guest class set (iterated to a fixed
/// point so subclasses of dropped adapters are also excluded).
pub fn filter_linkable_guest_classes<'a>(
    guest_classes: &[ClassFile<'a>],
    classlib_classes: &[ClassFile<'a>],
    roots: &[(&[u8], &[u8], &[u8])],
    classlibs: &[ClasslibBundle],
) -> Result<Vec<ClassFile<'a>>, PrepareError> {
    let mut known: BTreeSet<Vec<u8>> = supported_standard_classes(classlibs)?
        .into_iter()
        .map(String::into_bytes)
        .collect();
    for class in classlib_classes.iter().chain(guest_classes) {
        if let Some(name) = class.class_name_bytes() {
            known.insert(name.to_vec());
        }
    }
    let root_names: BTreeSet<&[u8]> = roots.iter().map(|(cls, _, _)| *cls).collect();

    let mut keep = vec![true; guest_classes.len()];
    loop {
        let mut dropped_any = false;
        for (idx, class) in guest_classes.iter().enumerate() {
            if !keep[idx] {
                continue;
            }
            let Some(name) = class.class_name_bytes() else {
                continue;
            };
            if root_names.contains(name) {
                continue;
            }
            let missing_super = class.super_class != 0
                && referenced_class_name(class, class.super_class, 0)
                    .is_ok_and(|parent| !known.contains(parent));
            let missing_iface = class.interfaces.iter().any(|&iface_idx| {
                referenced_class_name(class, iface_idx, 0).is_ok_and(|iface| !known.contains(iface))
            });
            if missing_super || missing_iface {
                keep[idx] = false;
                known.remove(name);
                dropped_any = true;
            }
        }
        if !dropped_any {
            break;
        }
    }

    Ok(guest_classes
        .iter()
        .zip(keep)
        .filter(|&(_, kept)| kept)
        .map(|(class, _)| class.clone())
        .collect())
}

pub fn parse_field_descriptor_in_mode(
    descriptor: &[u8],
    environment: &ClassEnvironment,
    allow_unresolved: bool,
) -> Option<ValueType> {
    if let Some(ty) = parse_field_descriptor(descriptor, environment) {
        return Some(ty);
    }
    if !allow_unresolved {
        return None;
    }
    if descriptor.starts_with(b"[") {
        return unresolved_array_type(descriptor);
    }
    if descriptor.first() == Some(&b'L') && descriptor.last() == Some(&b';') {
        let inner = &descriptor[1..descriptor.len() - 1];
        if is_valid_internal_class_name(inner) {
            return Some(ValueType::Reference(ClassId::Object));
        }
    }
    None
}

pub fn parse_reference_descriptor_in_mode(
    signature: &[u8],
    environment: &ClassEnvironment,
    allow_unresolved: bool,
) -> Option<(Vec<ValueType>, ReturnType)> {
    if !allow_unresolved {
        return parse_reference_descriptor_in(signature, environment);
    }
    if signature.first() != Some(&b'(') {
        return None;
    }
    let close = signature.iter().position(|byte| *byte == b')')?;
    let mut parameters = Vec::new();
    let mut slots = 0;
    let mut at = 1usize;
    while at < close {
        let parameter = parse_reference_type_lenient(signature, &mut at, close, environment)?;
        slots += parameter.local_slots();
        if slots > MAX_PARAMETER_SLOTS {
            return None;
        }
        parameters.push(parameter);
    }
    if at != close {
        return None;
    }
    let mut return_at = close + 1;
    let return_type = if signature.get(return_at) == Some(&b'V') {
        return_at += 1;
        ReturnType::Void
    } else {
        match parse_reference_type_lenient(signature, &mut return_at, signature.len(), environment)?
        {
            ValueType::Int => ReturnType::Int,
            ValueType::Long => ReturnType::Long,
            ValueType::Float => ReturnType::Float,
            ValueType::Double => ReturnType::Double,
            ValueType::Reference(class) => ReturnType::Reference(class),
        }
    };
    (return_at == signature.len()).then_some((parameters, return_type))
}

// An absent reference component does not erase the array itself. Object[]
// is a known supertype for verification, not a registration of the missing
// class. Allocating the unresolved array still takes the linkage-error path.
fn unresolved_array_type(descriptor: &[u8]) -> Option<ValueType> {
    let rank = multi_array::rank(descriptor);
    if rank == 0 || rank > usize::from(u8::MAX) {
        return None;
    }
    let name = descriptor[rank..].strip_prefix(b"L")?.strip_suffix(b";")?;
    is_valid_internal_class_name(name).then_some(ValueType::Reference(ClassId::ObjectArray))
}

fn parse_reference_type_lenient(
    signature: &[u8],
    at: &mut usize,
    end: usize,
    environment: &ClassEnvironment,
) -> Option<ValueType> {
    let saved = *at;
    if let Some(ty) = parse_reference_descriptor_type_in(signature, at, end, environment) {
        return Some(ty);
    }
    *at = saved;
    match *signature.get(*at)? {
        b'[' => {
            let remaining = signature.get(*at..end)?;
            let length = multi_array::descriptor_len(remaining)?;
            let ty = unresolved_array_type(&remaining[..length])?;
            *at += length;
            Some(ty)
        }
        b'L' => {
            let semicolon = signature[*at + 1..end]
                .iter()
                .position(|byte| *byte == b';')?
                + *at
                + 1;
            let class_name = &signature[*at + 1..semicolon];
            *at = semicolon + 1;
            if !is_valid_internal_class_name(class_name) {
                return None;
            }
            Some(ValueType::Reference(ClassId::Object))
        }
        _ => None,
    }
}

pub(super) type CatchClasses = Vec<Option<Option<ClassId>>>;

/// Resolves exception-table catch classes. Returns `Some(None)` for catch-any
/// (`catch_type == 0`), `Some(Some(id))` for a linked Throwable subclass, and
/// `None` when `allow_unresolved` is true and the catch class is absent.
pub fn resolve_catch_classes(
    class: &ClassFile<'_>,
    member: &Member<'_>,
    descriptor: &[u8],
    code: &Code<'_>,
    environment: &ClassEnvironment,
    owner: ClassId,
    allow_unresolved: bool,
) -> Result<CatchClasses, PrepareError> {
    let mut catch_classes = Vec::new();
    catch_classes
        .try_reserve_exact(code.exceptions.len())
        .map_err(|_| error(0, PrepareErrorKind::AllocationFailed))?;
    for handler in &code.exceptions {
        if handler.catch_type == 0 {
            catch_classes.push(Some(None));
            continue;
        }
        let name = referenced_class_name(class, handler.catch_type, handler.start_pc as usize)?;
        let Some(catch) = environment.id_for_name(name) else {
            if allow_unresolved {
                catch_classes.push(None);
                continue;
            }
            let owner_name = class.class_name_bytes().unwrap_or(b"<unknown>");
            let method_name = class.utf8_bytes(member.name_index).unwrap_or(b"<unknown>");
            diagnostics::record_prepare_detail(format!(
                "catch block in '{}.{}{}' references missing class '{}'",
                diagnostics::fmt_name(owner_name),
                diagnostics::fmt_name(method_name),
                diagnostics::fmt_name(descriptor),
                diagnostics::fmt_name(name)
            ));
            return Err(error(
                handler.start_pc as usize,
                PrepareErrorKind::UnsupportedExceptionHandler(
                    "catch class outside the closed bundle",
                ),
            ));
        };
        if !class_is_accessible_from(environment, catch, owner) {
            return Err(error(
                handler.start_pc as usize,
                PrepareErrorKind::InvalidClassReference,
            ));
        }
        if catch == ClassId::Object {
            return Err(error(
                handler.start_pc as usize,
                PrepareErrorKind::InvalidExceptionHandler,
            ));
        }
        if !environment.is_throwable(catch) {
            return Err(error(
                handler.start_pc as usize,
                PrepareErrorKind::UnsupportedExceptionHandler(
                    "catch class is not assignable to Throwable",
                ),
            ));
        }
        catch_classes.push(Some(Some(catch)));
    }
    Ok(catch_classes)
}

/// Lowers class-referencing opcodes (`checkcast`, `instanceof`, `new`,
/// `anewarray`, `multianewarray`). In `midlet` mode, references to absent
/// classes defer resolution to runtime (`Op::InstanceOfMissing` returns `false`
/// for `instanceof <missing>`; all other ops lower to `Op::LinkageError`).
pub fn rewrite_class_constant_op(
    op: Op,
    pc: usize,
    class: &ClassFile<'_>,
    owner: ClassId,
    environment: &mut ClassEnvironment,
    active_classes: &mut BTreeSet<ClassId>,
    midlet: bool,
) -> Result<Op, PrepareError> {
    match op {
        Op::CheckCastConstant(cp) | Op::InstanceOfConstant(cp) => {
            let name = referenced_class_name(class, cp, pc)?;
            let Some(target) = environment.id_for_name(name) else {
                if midlet {
                    return Ok(if matches!(op, Op::InstanceOfConstant(_)) {
                        Op::InstanceOfMissing
                    } else {
                        Op::LinkageError
                    });
                }
                return Err(error(pc, PrepareErrorKind::InvalidClassReference));
            };
            if !class_is_accessible_from(environment, target, owner) {
                return Err(error(pc, PrepareErrorKind::InvalidClassReference));
            }
            Ok(if matches!(op, Op::CheckCastConstant(_)) {
                Op::CheckCast(target)
            } else {
                Op::InstanceOf(target)
            })
        }
        Op::New(cp) => {
            let name = referenced_class_name(class, cp, pc)?;
            let Some(allocated) = environment.id_for_name(name) else {
                if midlet {
                    return Ok(Op::LinkageError);
                }
                return Err(error(pc, PrepareErrorKind::InvalidClassReference));
            };
            if !class_is_accessible_from(environment, allocated, owner) {
                return Err(error(pc, PrepareErrorKind::InvalidClassReference));
            }
            let Some(info) = environment.class(allocated) else {
                return Err(error(pc, PrepareErrorKind::InvalidClassReference));
            };
            if midlet
                && environment.is_class_assignable(
                    allocated,
                    environment
                        .application_base
                        .unwrap_or(ClassId::User(u16::MAX)),
                )
            {
                return Err(error(
                    pc,
                    PrepareErrorKind::UnsupportedMethod("guest MIDlet creation unsupported"),
                ));
            }
            if info.is_interface
                || info.is_abstract
                || matches!(allocated, ClassId::Class | ClassId::Math)
                || is_array_class(allocated)
                || !environment
                    .profile_factory
                    .bootstrap()
                    .permits_allocation(environment, allocated)
            {
                return Err(error(pc, PrepareErrorKind::InvalidClassReference));
            }
            active_classes.insert(allocated);
            Ok(Op::AllocateObject(allocated))
        }
        Op::NewReferenceArrayConstant(cp) => {
            let name = referenced_class_name(class, cp, pc)?;
            let Some(component) = environment.id_for_name(name) else {
                if midlet {
                    return Ok(Op::LinkageError);
                }
                return Err(error(pc, PrepareErrorKind::InvalidClassReference));
            };
            if !class_is_accessible_from(environment, component, owner) {
                return Err(error(pc, PrepareErrorKind::InvalidClassReference));
            }
            let array = environment
                .prepare_anewarray(component, name)?
                .ok_or_else(|| {
                    error(
                        pc,
                        PrepareErrorKind::UnsupportedMethod(
                            "anewarray component outside supported array dimensions",
                        ),
                    )
                })?;
            Ok(if array == ClassId::ObjectArray {
                Op::NewArray(ArrayKind::Reference)
            } else {
                Op::NewTypedArray(array)
            })
        }
        Op::NewMultiArrayConstant { index, dimensions } => {
            let name = referenced_class_name(class, index, pc)?;
            let Some(target) = environment.id_for_name(name) else {
                if midlet {
                    return Ok(Op::LinkageError);
                }
                return Err(error(pc, PrepareErrorKind::InvalidClassReference));
            };
            if !is_array_class(target) || !class_is_accessible_from(environment, target, owner) {
                return Err(error(pc, PrepareErrorKind::InvalidClassReference));
            }
            if dimensions == 0 || usize::from(dimensions) > multi_array::rank(name) {
                return Err(error(pc, PrepareErrorKind::InvalidClassReference));
            }
            Ok(Op::NewMultiArray {
                class: target,
                dimensions,
            })
        }
        other => Ok(other),
    }
}

impl IntMachine {
    pub fn step_type_check(
        &mut self,
        current: usize,
        op: Op,
        pc: usize,
        owns_monitor: bool,
    ) -> Step {
        if op == Op::InstanceOfMissing {
            let Some(slot) = self.frames[current].stack.last_mut() else {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Step::Failed(ExecutionError::UnsupportedClassOperation);
            };
            *slot = Value::Int(0);
            self.frames[current].position += 1;
            return Step::Advanced { next_pc: self.pc() };
        }
        let (target, is_checkcast) = match op {
            Op::CheckCast(target) => (target, true),
            Op::InstanceOf(target) => (target, false),
            _ => {
                self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
                return Step::Failed(ExecutionError::UnsupportedClassOperation);
            }
        };
        let Some(&value) = self.frames[current].stack.last() else {
            self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
            return Step::Failed(ExecutionError::UnsupportedClassOperation);
        };
        let is_instance = match value {
            Value::Null => Some(false),
            Value::Object(id) => heap_object(&self.objects, id).map(|object| {
                self.program
                    .class_environment
                    .is_assignable(object.class, target)
            }),
            _ => None,
        };
        let Some(is_instance) = is_instance else {
            self.outcome = MachineOutcome::Failed(ExecutionError::UnsupportedClassOperation);
            return Step::Failed(ExecutionError::UnsupportedClassOperation);
        };
        if is_checkcast {
            if value != Value::Null && !is_instance {
                return self.throw_implicit_exception(
                    ClassId::ClassCastException,
                    pc,
                    owns_monitor,
                );
            }
        } else if let Some(slot) = self.frames[current].stack.last_mut() {
            *slot = Value::Int(i32::from(is_instance));
        }
        self.frames[current].position += 1;
        Step::Advanced { next_pc: self.pc() }
    }
}

/// Rejects a MIDlet at prepare time if its `<clinit>`, `<init>`, or `startApp`
/// entry point unconditionally reaches an unguarded `Op::LinkageError` along
/// its straight-line entry prefix (no prior branches, virtual/native calls, or
/// enclosing exception handlers).
pub fn check_midlet_entry_linkage(
    methods: &[MethodProgram],
    root_ids: &[usize],
    environment: &ClassEnvironment,
) -> Result<(), PrepareError> {
    let Some(&root_init) = root_ids.first() else {
        return Ok(());
    };
    let Some(owner) = methods.get(root_init).map(|method| method.owner) else {
        return Ok(());
    };
    let mut entries = vec![root_init];
    if let Some(info) = environment.class(owner) {
        for decl in &info.methods {
            if (decl.name == b"<clinit>" && decl.descriptor == b"()V")
                || (decl.name == b"startApp" && decl.descriptor == b"()V")
            {
                if let Some(id) = decl.program_method {
                    entries.push(id);
                }
            }
        }
    }
    for entry in entries {
        let mut visited_methods = BTreeSet::new();
        if entry_unconditionally_fails_linkage(methods, entry, &mut visited_methods) {
            return Err(error(0, PrepareErrorKind::InvalidClassReference));
        }
    }
    Ok(())
}

pub fn entry_unconditionally_fails_linkage(
    methods: &[MethodProgram],
    method_index: usize,
    visited_methods: &mut BTreeSet<usize>,
) -> bool {
    if !visited_methods.insert(method_index) {
        return false;
    }
    let Some(method) = methods.get(method_index) else {
        return false;
    };
    let mut pos = 0usize;
    let mut visited_pcs = BTreeSet::new();
    for _ in 0..64 {
        if !visited_pcs.insert(pos) {
            return false;
        }
        let Some(inst) = method.instructions.get(pos) else {
            return false;
        };
        if method
            .exception_handlers
            .iter()
            .any(|h| h.start_pc <= inst.pc && inst.pc < h.end_pc)
        {
            return false;
        }
        match inst.op {
            Op::LinkageError => return true,
            Op::Call(callee) => {
                return entry_unconditionally_fails_linkage(methods, callee, visited_methods);
            }
            Op::Goto(target) => pos = target,
            Op::Nop
            | Op::Push(_)
            | Op::PushLong(_)
            | Op::PushFloat(_)
            | Op::PushDouble(_)
            | Op::PushNull
            | Op::StringLiteral(_)
            | Op::LoadInt(_)
            | Op::StoreInt(_)
            | Op::LoadLong(_)
            | Op::StoreLong(_)
            | Op::LoadFloat(_)
            | Op::StoreFloat(_)
            | Op::LoadDouble(_)
            | Op::StoreDouble(_)
            | Op::LoadReference(_)
            | Op::StoreReference(_)
            | Op::Duplicate
            | Op::Pop
            | Op::Swap
            | Op::AllocateObject(_)
            | Op::GetStatic(_)
            | Op::PutStatic(_) => pos += 1,
            _ => return false,
        }
    }
    false
}

/// Decodes a JVMS `goto_w` (0xC8) 32-bit signed branch offset relative to `at`.
pub fn wide_branch_target(bytes: &[u8], at: usize) -> Result<usize, PrepareError> {
    let b0 = operand(bytes, at, at + 1)?;
    let b1 = operand(bytes, at, at + 2)?;
    let b2 = operand(bytes, at, at + 3)?;
    let b3 = operand(bytes, at, at + 4)?;
    let offset = i64::from(i32::from_be_bytes([b0, b1, b2, b3]));
    let target = (at as i64).saturating_add(offset);
    if target < 0 || target >= bytes.len() as i64 {
        return Err(error(at, PrepareErrorKind::InvalidBranchTarget));
    }
    Ok(target as usize)
}

/// Parses and orders bundle class files. In `MidletSession` mode, accepts
/// mismatched `.class` archive paths (e.g. case-insensitive Windows repacking
/// like `A.class` -> `a`) while preferring exact path matches on duplicates.
pub fn collect_parsed_classes<'a>(
    class_bytes: impl ExactSizeIterator<Item = (&'a [u8], Option<&'a [u8]>)>,
    midlet: bool,
) -> Result<Vec<ClassFile<'a>>, ReferenceProgramError> {
    let mut parsed: Vec<(&'a [u8], bool, ClassFile<'a>)> = Vec::new();
    parsed
        .try_reserve_exact(class_bytes.len())
        .map_err(|_| ReferenceProgramError::AllocationFailed)?;
    for (bytes, expected_name) in class_bytes {
        let class = parse_class(bytes).map_err(|err| {
            diagnostics::record_class_parse_error(expected_name, &err);
            ReferenceProgramError::ClassFile(err)
        })?;
        let name = class.class_name_bytes().ok_or_else(|| {
            diagnostics::record_class_name_error(expected_name, None);
            ReferenceProgramError::Prepare(error(0, PrepareErrorKind::InvalidClassReference))
        })?;
        let exact = expected_name.is_none_or(|expected| expected == name);
        if !exact && !midlet {
            diagnostics::record_class_name_error(expected_name, Some(name));
            return Err(ReferenceProgramError::Prepare(error(
                0,
                PrepareErrorKind::InvalidClassReference,
            )));
        }
        parsed.push((name, exact, class));
    }
    parsed.sort_by(|a, b| a.0.cmp(b.0).then_with(|| b.1.cmp(&a.1)));
    let mut classes = Vec::new();
    classes
        .try_reserve_exact(parsed.len())
        .map_err(|_| ReferenceProgramError::AllocationFailed)?;
    let mut last_name: Option<&[u8]> = None;
    for (name, exact, class) in parsed {
        if midlet && last_name == Some(name) && !exact {
            continue;
        }
        last_name = Some(name);
        classes.push(class);
    }
    Ok(classes)
}

/// Validates a method; in `MidletSession` mode, if a legacy preverifier
/// `StackMap` is stale/corrupt (`StackMapTypeMismatch`), falls back to full
/// JVMS dataflow verification without the stale hint.
pub fn validate_bundle_methods(
    methods: &[MethodProgram],
    fields: &[FieldProgram],
    environment: &ClassEnvironment,
    call_sites: &[CallSiteProgram],
    stack_maps: &BTreeMap<usize, Vec<stack_map::Frame>>,
    midlet: bool,
) -> Result<(), PrepareError> {
    for (id, method) in methods.iter().enumerate() {
        let stack_map = stack_maps.get(&id).map_or(&[][..], Vec::as_slice);
        let res = method.validate_with_environment_mode(
            methods,
            fields,
            environment,
            call_sites,
            stack_map,
            midlet,
        );
        let err = match res {
            Ok(()) => continue,
            Err(err)
                if midlet
                    && !stack_map.is_empty()
                    && err.kind == PrepareErrorKind::StackMapTypeMismatch =>
            {
                match method.validate_with_environment_mode(
                    methods,
                    fields,
                    environment,
                    call_sites,
                    &[],
                    true,
                ) {
                    Ok(()) => continue,
                    Err(err) => err,
                }
            }
            Err(err) => err,
        };
        let owner_name = environment
            .class_name(method.owner)
            .map_or_else(|| "<unknown>".to_string(), diagnostics::fmt_name);
        diagnostics::record_prepare_detail(format!(
            "verification failed in {owner_name}.{}{} (pc={})",
            diagnostics::fmt_name(&method.name),
            diagnostics::fmt_name(&method.descriptor),
            err.pc
        ));
        return Err(err);
    }
    Ok(())
}

pub fn record_stack_map_in_mode(
    stack_maps: &mut BTreeMap<usize, Vec<stack_map::Frame>>,
    method_id: usize,
    info: Option<&[u8]>,
    method: &MethodProgram,
    class: &ClassFile<'_>,
    environment: &ClassEnvironment,
    midlet: bool,
) -> Result<(), PrepareError> {
    let Some(info) = info else {
        return Ok(());
    };
    match stack_map::decode(info, method, class, environment, midlet) {
        Ok(frames) => {
            stack_maps.insert(method_id, frames);
            Ok(())
        }
        Err(err) if midlet && err.kind == PrepareErrorKind::InvalidStackMap => Ok(()),
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classfile::Code;

    #[test]
    fn missing_array_components_only_use_the_midlet_fallback_for_valid_names() {
        let env = ClassEnvironment::test_environment();
        let field = |d: &[u8], lazy| parse_field_descriptor_in_mode(d, &env, lazy);
        assert_eq!(field(b"[Loptional/Clip;", false), None);
        assert_eq!(
            field(b"[Loptional/Clip;", true),
            Some(ValueType::Reference(ClassId::ObjectArray))
        );
        assert_eq!(
            field(b"[I", true),
            Some(ValueType::Reference(ClassId::IntArray))
        );
        for bad in [
            b"[L;".as_slice(),
            b"[Lbad.name;",
            b"[Lbad//name;",
            b"[Lx;I",
            b"[V",
        ] {
            assert_eq!(field(bad, true), None);
        }
        assert!(parse_reference_descriptor_in_mode(b"([Lbad.name;)V", &env, true).is_none());
    }

    #[test]
    fn goto_w_decodes_and_executes_forward_branch() {
        let code = Code {
            max_stack: 1,
            max_locals: 0,
            instructions: &[0xc8, 0, 0, 0, 6, 0x04, 0x10, 42, 0xac],
            exceptions: Vec::new(),
            attributes: Vec::new(),
        };
        let method = MethodProgram::decode_typed(
            &code,
            Vec::new(),
            ReturnType::Int,
            ClassId::User(0),
            false,
            false,
            true,
        )
        .expect("goto_w decodes");
        let env = ClassEnvironment::test_environment();
        assert_eq!(
            method.validate_with_environment_mode(&[], &[], &env, &[], &[], true),
            Ok(())
        );
        let mut vm = IntMachine::new(IntProgram {
            methods: vec![method],
            entry: 0,
            entries: vec![0],
            fields: Vec::new(),
            call_sites: Vec::new(),
            class_environment: env,
            string_literals: Vec::new(),
        });
        assert_eq!(vm.run(16), Some(42));
    }
}
