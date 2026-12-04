// SPDX-License-Identifier: GPL-3.0-only
//! Clean-room Java ME classfile, ZIP/JAR package archive, manifest, and JAD parser.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

pub mod archive;
pub mod classfile;
pub mod descriptor;
