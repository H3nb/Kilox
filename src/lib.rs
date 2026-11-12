// SPDX-License-Identifier: GPL-3.0-only
//! Kilox: experimental independent Java ME VM research core.
//!
//! G1 includes a structural parser. WP02 adds bounded integer/reference/guest
//! execution experiments; WP03/WP04 locally exercise versioned checkpoint
//! restore and one synthetic host-request boundary across processes. This is
//! not a CLDC verifier, class loader, general VM, or accepted G3/G3H result.

#![forbid(unsafe_code)]

pub mod archive;
pub mod class_library;
pub mod classfile;
pub mod descriptor;
pub mod execution;
pub mod graphics;
pub mod presentation;
pub mod session;
pub mod surface;
