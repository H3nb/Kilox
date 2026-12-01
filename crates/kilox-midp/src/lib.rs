// SPDX-License-Identifier: GPL-3.0-only
//! MIDP 2.0-2.1 session, lifecycle (`MidletRuntime`), input timeline, pacing,
//! resource streams, and durable RMS storage boundary for Kilox.

#![forbid(unsafe_code)]

pub use kilox_classfile::{archive, classfile, descriptor};
pub use kilox_graphics::graphics;
pub use kilox_host::{presentation, surface};
pub use kilox_vm::execution;

pub mod session;
