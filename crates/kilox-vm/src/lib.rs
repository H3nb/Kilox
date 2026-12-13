// SPDX-License-Identifier: GPL-3.0-only
//! Core Java ME (CLDC 1.0/1.1) bytecode verifier, GC, interpreter, cooperative
//! thread scheduler, and pluggable profile integration hooks for Kilox.
//!
//! Profile-specific APIs (such as MIDP UI, media, networking, and RMS storage)
//! live in profile crates such as `kilox-midp`.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

pub use kilox_classfile::{archive, classfile, descriptor};
pub use kilox_host::{presentation, surface};

#[doc(hidden)]
pub mod class_library;
#[doc(hidden)]
pub mod execution;
pub mod snapshot;
