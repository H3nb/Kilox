// SPDX-License-Identifier: GPL-3.0-only
//! Deferred / lazy class filtering, descriptor fallback, and catch-class
//! resolution helpers for `BundleMode::MidletSession`.

use std::collections::{BTreeMap, BTreeSet};

use super::super::*;

pub fn is_valid_internal_class_name(name: &[u8]) -> bool {
    !name.is_empty()
        && !name.contains(&b'.')
        && !name.contains(&b';')
        && !name.contains(&b'[')
        && !name.starts_with(b"/")
        && !name.ends_with(b"/")
        && !name.windows(2).any(|part| part == b"//")
}

pub struct FilteredGuestClasses<'a> {
    pub kept: Vec<ClassFile<'a>>,
    pub dropped_reasons: BTreeMap<Vec<u8>, String>,
}

/// Drops non-root guest classes whose superclass or implemented interfaces are
/// not available in the VM + classlib + guest class set (iterated to a fixed
/// point so subclasses of dropped adapters are also excluded), returning the
/// linkable guest classes and a deterministic map of dropped class names to
/// concise root-cause reasons.
pub fn filter_linkable_guest_classes<'a>(
    guest_classes: &[ClassFile<'a>],
    classlib_classes: &[ClassFile<'a>],
    roots: &[(&[u8], &[u8], &[u8])],
    classlibs: &[ClasslibBundle],
) -> Result<FilteredGuestClasses<'a>, PrepareError> {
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
    let mut dropped_reasons: BTreeMap<Vec<u8>, String> = BTreeMap::new();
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
            let missing_super = (class.super_class != 0)
                .then(|| referenced_class_name(class, class.super_class, 0).ok())
                .flatten()
                .filter(|parent| !known.contains(*parent));
            let missing_iface = if missing_super.is_none() {
                class.interfaces.iter().find_map(|&iface_idx| {
                    referenced_class_name(class, iface_idx, 0)
                        .ok()
                        .filter(|iface| !known.contains(*iface))
                })
            } else {
                None
            };
            let reason = if let Some(parent) = missing_super {
                let class_str = String::from_utf8_lossy(name);
                if let Some(parent_reason) = dropped_reasons.get(parent) {
                    format!("{class_str} (extends dropped {parent_reason})")
                } else {
                    format!(
                        "{class_str} (missing superclass {})",
                        String::from_utf8_lossy(parent)
                    )
                }
            } else if let Some(iface) = missing_iface {
                let class_str = String::from_utf8_lossy(name);
                if let Some(iface_reason) = dropped_reasons.get(iface) {
                    format!("{class_str} (implements dropped {iface_reason})")
                } else {
                    format!(
                        "{class_str} (missing interface {})",
                        String::from_utf8_lossy(iface)
                    )
                }
            } else {
                continue;
            };
            keep[idx] = false;
            known.remove(name);
            dropped_reasons.insert(name.to_vec(), reason);
            dropped_any = true;
        }
        if !dropped_any {
            break;
        }
    }

    let kept = guest_classes
        .iter()
        .zip(keep)
        .filter(|&(_, kept)| kept)
        .map(|(class, _)| class.clone())
        .collect();
    Ok(FilteredGuestClasses {
        kept,
        dropped_reasons,
    })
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

pub type CatchClasses = Vec<Option<Option<ClassId>>>;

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
