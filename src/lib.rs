// SPDX-License-Identifier: GPL-3.0-only
//! Kilox: clean-room, host-neutral Java ME (CLDC 1.1 / MIDP 2.0-2.1) VM facade.
//!
//! Re-exports the modular workspace crates (`kilox-classfile`, `kilox-host`,
//! `kilox-graphics`, `kilox-vm`, and `kilox-midp`) behind a single embedding entry point.

#![forbid(unsafe_code)]

pub use kilox_classfile::{archive, classfile, descriptor};
pub use kilox_graphics::graphics;
pub use kilox_host as host;
pub use kilox_host::{presentation, surface};
pub use kilox_midp::midp_classlib_bundles;
pub use kilox_midp::session;
#[doc(hidden)]
pub use kilox_vm::class_library;
#[doc(hidden)]
pub use kilox_vm::execution;
pub use kilox_vm::snapshot;
