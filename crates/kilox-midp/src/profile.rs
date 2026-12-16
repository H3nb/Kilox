// SPDX-License-Identifier: GPL-3.0-only
//! MIDP profile for Kilox VM.

mod codec;
pub(crate) mod extensions;
mod midp_arena;
pub(crate) mod midp_media;
mod midp_net_rms;
pub(crate) mod midp_profile;
pub(crate) mod midp_ui;
mod native_api;
mod natives;
pub(crate) mod records;
mod render_target;
#[cfg(test)]
mod tests;

use kilox_vm::execution::*;

#[allow(unused_imports)]
use extensions::*;

pub(crate) fn factory() -> kilox_vm::execution::ProfileFactory {
    kilox_vm::execution::ProfileFactory::new(
        "midp",
        midp_profile::access::create_midp_profile,
        || &midp_profile::linker::MidpLinker,
    )
    .with_native_bindings(natives::BINDINGS)
}

mod vm {
    pub(crate) use super::midp_arena::*;
    pub(crate) use super::midp_profile::calls::MidpCall;
    pub(crate) use super::midp_profile::MidpClass;
    pub(crate) use crate::execution::MidletNotification;
    pub(crate) use kilox_classfile::classfile::{ClassFile, Constant};
    pub(crate) use kilox_vm::execution::vm::*;
    pub(crate) use kilox_vm::execution::*;
}
