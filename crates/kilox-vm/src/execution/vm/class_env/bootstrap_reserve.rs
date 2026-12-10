// SPDX-License-Identifier: GPL-3.0-only
//! Slot reservation for dynamically registered profile classes.
//!
//! MIDP classes occupy stable `ClassId::User(idx)` indices (their legacy
//! snapshot wire tags). Registration grows `users` with placeholder
//! `ClassInfo` entries up to the requested index and replaces the
//! placeholder with the real declaration, so indices never shift
//! regardless of registration order. Placeholder names use a NUL-prefixed
//! internal form that can never collide with a guest class name.

use super::super::*;
use super::ClassInfo;

pub(in crate::execution) fn midp_class(tag: u16) -> ClassId {
    ClassId::User(tag)
}

pub(in crate::execution) fn placeholder_class(tag: u16) -> ClassInfo {
    ClassInfo {
        id: ClassId::User(tag),
        name: placeholder_name(tag),
        access_flags: 0x0401,
        superclass: Some(ClassId::Object),
        interfaces: Vec::new(),
        is_interface: false,
        is_abstract: true,
        instance_field_count: 0,
        instance_layout: Vec::new(),
        declared_fields: Vec::new(),
        methods: Vec::new(),
    }
}

fn placeholder_name(tag: u16) -> Vec<u8> {
    let mut name = b"\0kilox-profile/".to_vec();
    name.extend_from_slice(tag.to_string().as_bytes());
    name
}

pub(in crate::execution) fn is_placeholder_name(name: &[u8]) -> bool {
    name.starts_with(b"\0")
}

fn is_placeholder(env: &ClassEnvironment, tag: u16) -> bool {
    env.users
        .get(tag as usize)
        .is_some_and(|info| info.name.starts_with(b"\0"))
}

/// Installs `info` at its stable tag, replacing any placeholder.
/// Panics never: on a genuine double registration the existing entry wins.
pub(in crate::execution) fn ensure_midp_slot(env: &mut ClassEnvironment, info: ClassInfo) {
    let ClassId::User(tag) = info.id else {
        env.bootstrap.push(info);
        return;
    };
    let index = tag as usize;
    while env.users.len() <= index {
        let next = env.users.len() as u16;
        env.users.push(placeholder_class(next));
    }
    if is_placeholder(env, tag) {
        env.users[index] = info;
    }
}
