// SPDX-License-Identifier: GPL-3.0-only
//! Core Java ME (CLDC 1.1 / MIDP 2.0-2.1) bytecode verifier, GC, interpreter,
//! cooperative thread scheduler, and in-memory RMS record store for Kilox.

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
pub mod records;
pub mod snapshot;
