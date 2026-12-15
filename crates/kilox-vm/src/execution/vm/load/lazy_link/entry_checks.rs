// SPDX-License-Identifier: GPL-3.0-only
//! MIDlet-mode bundle verification, entry-prefix linkage/trap screening,
//! and legacy StackMap fallback helpers.

use std::collections::BTreeSet;

use super::super::*;

/// Rejects a MIDlet at prepare time if its `<clinit>`, `<init>`, or `startApp`
/// entry point unconditionally reaches an unguarded `Op::LinkageError` or
/// `Op::DeferredTrap` along its straight-line entry prefix (no prior branches,
/// virtual/native calls, or enclosing exception handlers).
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
        if let Some(err) = entry_unconditional_trap(methods, entry, &mut visited_methods) {
            return Err(err);
        }
    }
    Ok(())
}

pub fn entry_unconditionally_fails_linkage(
    methods: &[MethodProgram],
    method_index: usize,
    visited_methods: &mut BTreeSet<usize>,
) -> bool {
    entry_unconditional_trap(methods, method_index, visited_methods).is_some()
}

fn entry_unconditional_trap(
    methods: &[MethodProgram],
    method_index: usize,
    visited_methods: &mut BTreeSet<usize>,
) -> Option<PrepareError> {
    if !visited_methods.insert(method_index) {
        return None;
    }
    let method = methods.get(method_index)?;
    let mut pos = 0usize;
    let mut visited_pcs = BTreeSet::new();
    for _ in 0..64 {
        if !visited_pcs.insert(pos) {
            return None;
        }
        let inst = method.instructions.get(pos)?;
        if method
            .exception_handlers
            .iter()
            .any(|h| h.start_pc <= inst.pc && inst.pc < h.end_pc)
        {
            return None;
        }
        match inst.op {
            Op::LinkageError(_) | Op::DeferredTrap(DeferredTrap::LinkageOrVerify) => {
                return Some(error(inst.pc, PrepareErrorKind::InvalidClassReference));
            }
            Op::DeferredTrap(DeferredTrap::GuestMidletCreation) => {
                return Some(error(
                    inst.pc,
                    PrepareErrorKind::UnsupportedMethod("guest MIDlet creation unsupported"),
                ));
            }
            Op::Call(callee) => {
                return entry_unconditional_trap(methods, callee, visited_methods);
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
            _ => return None,
        }
    }
    None
}

fn is_midlet_entry_method(
    method_id: usize,
    method: &MethodProgram,
    root_ids: &[usize],
    root_owner: Option<ClassId>,
) -> bool {
    root_ids.contains(&method_id)
        || root_owner == Some(method.owner)
            && matches!(
                (method.name.as_slice(), method.descriptor.as_slice()),
                (b"<clinit>", b"()V")
                    | (b"startApp", b"()V")
                    | (b"pauseApp", b"()V")
                    | (b"destroyApp", b"(Z)V")
            )
}

/// Validates every prepared method. In `MidletSession` mode:
/// - If a legacy preverifier `StackMap` is stale/corrupt
///   (`StackMapTypeMismatch`), falls back to full JVMS dataflow verification
///   without the stale hint.
/// - If a non-entry guest method still fails with `TypeMismatch` (e.g. an
///   orphan/dead adapter whose missing-type descriptor was erased to `Object`),
///   replaces its body with a verified runtime `Error` trap rather than
///   aborting unrelated startup or ever running unverified bytecode.
pub fn validate_bundle_methods(
    methods: &mut [MethodProgram],
    root_ids: &[usize],
    fields: &[FieldProgram],
    environment: &ClassEnvironment,
    call_sites: &[CallSiteProgram],
    stack_maps: &BTreeMap<usize, Vec<stack_map::Frame>>,
    midlet: bool,
) -> Result<(), PrepareError> {
    let root_owner = root_ids
        .first()
        .and_then(|&id| methods.get(id))
        .map(|method| method.owner);
    let mut deferred_verify_ids = Vec::new();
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
        if midlet
            && err.kind == PrepareErrorKind::TypeMismatch
            && !environment.is_bootstrap_class(method.owner)
            && !is_midlet_entry_method(id, method, root_ids, root_owner)
        {
            deferred_verify_ids.push(id);
            continue;
        }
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
    for id in deferred_verify_ids {
        let method = &mut methods[id];
        method.instructions = vec![Instruction {
            pc: 0,
            op: Op::DeferredTrap(DeferredTrap::LinkageOrVerify),
        }];
        method.code_len = 1;
        method.exception_handlers.clear();
        method.switches.clear();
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
