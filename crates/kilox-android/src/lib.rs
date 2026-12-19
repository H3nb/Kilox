// SPDX-License-Identifier: MPL-2.0
//! Android JNI boundary for the single-owner Kilox embedding facade.

#![deny(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

mod bridge;
#[cfg(all(target_os = "android", feature = "wgpu"))]
mod gpu;
mod soundfont;
mod storage;
