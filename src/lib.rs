// SPDX-License-Identifier: GPL-3.0-only
//! Experimental independent Java ME VM research core.
//!
//! G1 includes a structural parser. WP02 adds bounded integer/reference/guest
//! execution experiments; WP03 locally exercises one checkpoint envelope and
//! process-separated restore. This is not a CLDC verifier, class loader,
//! general VM, or accepted G3 result.

#![forbid(unsafe_code)]

pub mod classfile;
pub mod execution;
