// SPDX-License-Identifier: GPL-3.0-only
//! Kilox: clean-room, host-neutral Java ME (CLDC 1.1 / MIDP 2.0-2.1) VM facade.
//!
//! Re-exports the modular workspace crates (`kilox-classfile`, `kilox-host`,
//! `kilox-graphics`, `kilox-vm`, and `kilox-midp`) behind a single embedding entry point.
//!
//! # Callback receivers
//!
//! [`session::HeadlessSession::activate_callback`] requires a handle scoped to
//! the session's VM timeline.
//!
//! ```
//! use kilox::{execution::HostObjectHandle, session::HeadlessSession};
//!
//! fn activate(session: &mut HeadlessSession, receiver: HostObjectHandle) {
//!     let _ = session.activate_callback(0, receiver, b"tick", None);
//! }
//! ```
//!
//! A raw guest object ID lacks the scope required for activation.
//!
//! ```compile_fail,E0308
//! use kilox::{execution::ObjectId, session::HeadlessSession};
//!
//! fn activate(session: &mut HeadlessSession, receiver: ObjectId) {
//!     let _ = session.activate_callback(0, receiver, b"tick", None);
//! }
//! ```

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

pub use kilox_classfile::{archive, classfile, descriptor};
pub use kilox_graphics::graphics;
pub use kilox_host as host;
pub use kilox_host::{presentation, surface};
#[doc(hidden)]
pub use kilox_midp::execution;
pub use kilox_midp::session;
pub use kilox_midp::{midp_classlib_bundles, midp_profile_bundle};
#[doc(hidden)]
pub use kilox_vm::class_library;
pub use kilox_vm::snapshot;
