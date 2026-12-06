// SPDX-License-Identifier: GPL-3.0-only
//! Human-readable preparation diagnostics for host UIs and compatibility scans.
//!
//! Records exact missing class, field, and method symbols on the current thread
//! only when preparation fails, keeping the happy path allocation-free and
//! `PrepareError` layout stable.

use std::cell::RefCell;

use crate::archive::ArchiveError;
use crate::classfile::{ClassFile, Constant, ParseError};

use super::Op;

thread_local! {
    static LAST_PREPARE_DETAIL: RefCell<Option<String>> = const { RefCell::new(None) };
    static LAST_RUNTIME_DETAIL: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Returns a human-readable detail string describing the most recent class or
/// method preparation failure on the current thread, if available.
pub fn last_prepare_error_detail() -> Option<String> {
    LAST_PREPARE_DETAIL.with(|cell| cell.borrow().clone())
}

/// Returns a human-readable detail string describing the most recent runtime
/// execution fault on the current thread, if available.
pub fn last_runtime_error_detail() -> Option<String> {
    LAST_RUNTIME_DETAIL.with(|cell| cell.borrow().clone())
}

pub(in crate::execution) fn clear_runtime_detail() {
    LAST_RUNTIME_DETAIL.with(|cell| {
        *cell.borrow_mut() = None;
    });
}

pub(in crate::execution) fn record_runtime_detail(detail: impl Into<String>) {
    LAST_RUNTIME_DETAIL.with(|cell| {
        *cell.borrow_mut() = Some(detail.into());
    });
}

pub(in crate::execution) fn clear_prepare_detail() {
    LAST_PREPARE_DETAIL.with(|cell| {
        *cell.borrow_mut() = None;
    });
}

pub(in crate::execution) fn has_prepare_detail() -> bool {
    LAST_PREPARE_DETAIL.with(|cell| cell.borrow().is_some())
}

pub(in crate::execution) fn record_prepare_detail(detail: impl Into<String>) {
    LAST_PREPARE_DETAIL.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            *slot = Some(detail.into());
        }
    });
}

pub(in crate::execution) fn fmt_name(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

pub(in crate::execution) fn record_class_read_error(path: &str, err: ArchiveError) {
    record_prepare_detail(format!("while reading class file '{path}': {err}"));
}

pub(in crate::execution) fn record_class_parse_error(
    expected_name: Option<&[u8]>,
    err: &ParseError,
) {
    if let Some(expected) = expected_name {
        record_prepare_detail(format!(
            "failed to parse class file '{}.class' at offset {}: {:?}",
            fmt_name(expected),
            err.offset,
            err.kind
        ));
    }
}

pub(in crate::execution) fn record_classlib_parse_error(entry_path: &str, err: &ParseError) {
    record_prepare_detail(format!(
        "failed to parse classlib file '{entry_path}' at offset {}: {:?}",
        err.offset, err.kind
    ));
}

pub(in crate::execution) fn record_class_name_error(
    expected_name: Option<&[u8]>,
    declared_name: Option<&[u8]>,
) {
    if let Some(expected) = expected_name {
        let detail = match declared_name {
            Some(declared) => format!(
                "class file '{}.class' declares mismatched internal name '{}'",
                fmt_name(expected),
                fmt_name(declared)
            ),
            None => format!(
                "class file '{}.class' has invalid this_class entry",
                fmt_name(expected)
            ),
        };
        record_prepare_detail(detail);
    }
}

/// Allocation-free RAII guard that captures the failing method and instruction
/// constant-pool reference if `prepare_bundle_program` returns early with `Err`.
pub(in crate::execution) struct MethodContextGuard<'a> {
    class: &'a ClassFile<'a>,
    member_name: &'a [u8],
    member_desc: &'a [u8],
    active_instruction: Option<(usize, Op)>,
    completed: bool,
}

impl<'a> MethodContextGuard<'a> {
    pub(in crate::execution) fn new(
        class: &'a ClassFile<'a>,
        member_name: &'a [u8],
        member_desc: &'a [u8],
    ) -> Self {
        Self {
            class,
            member_name,
            member_desc,
            active_instruction: None,
            completed: false,
        }
    }

    pub(in crate::execution) fn set_instruction(&mut self, pc: usize, op: Op) {
        self.active_instruction = Some((pc, op));
    }

    pub(in crate::execution) fn clear_instruction(&mut self) {
        self.active_instruction = None;
    }

    pub(in crate::execution) fn finish(mut self) {
        self.completed = true;
    }
}

impl Drop for MethodContextGuard<'_> {
    fn drop(&mut self) {
        if self.completed || has_prepare_detail() {
            return;
        }
        let owner = self
            .class
            .class_name_bytes()
            .map(fmt_name)
            .unwrap_or_else(|| "<unknown>".to_string());
        let caller = format!(
            "{owner}.{}{}",
            fmt_name(self.member_name),
            fmt_name(self.member_desc)
        );
        let detail = match self.active_instruction {
            Some((pc, op)) => describe_instruction(self.class, op, &caller, pc),
            None => format!("in {caller}"),
        };
        record_prepare_detail(detail);
    }
}

fn describe_instruction(class: &ClassFile<'_>, op: Op, caller: &str, pc: usize) -> String {
    match op {
        Op::Invoke(cp)
        | Op::InvokeSpecial(cp)
        | Op::InvokeVirtual(cp)
        | Op::InvokeInterface { index: cp, .. } => {
            if let Some(target) = format_member_ref(class, cp) {
                return format!("method {target} referenced by {caller} (pc={pc})");
            }
        }
        Op::GetField(cp, _) | Op::PutField(cp, _) | Op::GetStatic(cp) | Op::PutStatic(cp) => {
            if let Some(target) = format_field_ref(class, cp as u16) {
                return format!("field {target} referenced by {caller} (pc={pc})");
            }
        }
        Op::New(cp)
        | Op::CheckCastConstant(cp)
        | Op::InstanceOfConstant(cp)
        | Op::NewReferenceArrayConstant(cp)
        | Op::NewMultiArrayConstant { index: cp, .. } => {
            if let Some(target) = format_class_ref(class, cp) {
                return format!("class '{target}' referenced by {caller} (pc={pc})");
            }
        }
        _ => {}
    }
    format!("in {caller} (pc={pc})")
}

fn format_class_ref(class: &ClassFile<'_>, cp: u16) -> Option<String> {
    let Constant::Class { name_index } = class.constant_pool.get(cp as usize)? else {
        return None;
    };
    class.utf8_bytes(*name_index).map(fmt_name)
}

fn format_member_ref(class: &ClassFile<'_>, cp: u16) -> Option<String> {
    let (class_index, nat_index) = match class.constant_pool.get(cp as usize)? {
        Constant::Methodref {
            class_index,
            name_and_type_index,
        }
        | Constant::InterfaceMethodref {
            class_index,
            name_and_type_index,
        } => (*class_index, *name_and_type_index),
        _ => return None,
    };
    let owner = format_class_ref(class, class_index)?;
    let Constant::NameAndType {
        name_index,
        descriptor_index,
    } = class.constant_pool.get(nat_index as usize)?
    else {
        return None;
    };
    let name = class.utf8_bytes(*name_index).map(fmt_name)?;
    let desc = class.utf8_bytes(*descriptor_index).map(fmt_name)?;
    Some(format!("{owner}.{name}{desc}"))
}

fn format_field_ref(class: &ClassFile<'_>, cp: u16) -> Option<String> {
    let Constant::Fieldref {
        class_index,
        name_and_type_index,
    } = class.constant_pool.get(cp as usize)?
    else {
        return None;
    };
    let owner = format_class_ref(class, *class_index)?;
    let Constant::NameAndType {
        name_index,
        descriptor_index,
    } = class.constant_pool.get(*name_and_type_index as usize)?
    else {
        return None;
    };
    let name = class.utf8_bytes(*name_index).map(fmt_name)?;
    let desc = class.utf8_bytes(*descriptor_index).map(fmt_name)?;
    Some(format!("{owner}.{name}:{desc}"))
}
