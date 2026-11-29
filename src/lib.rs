// SPDX-License-Identifier: GPL-3.0-only
//! Kilox: bounded, host-independent Java ME VM research in Rust.
//!
//! The integrated core includes partial execution, scheduling, session,
//! graphics and cross-process recovery support. It is not a complete CLDC
//! verifier, Java ME runtime, or general save-state system.

#![forbid(unsafe_code)]

pub use kilox_classfile::{archive, classfile, descriptor};
pub use kilox_graphics::graphics;
pub use kilox_host::{presentation, surface};
pub mod class_library;
pub mod execution;
pub mod session;
