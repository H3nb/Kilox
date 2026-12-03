// SPDX-License-Identifier: GPL-3.0-only
//! Android JNI boundary for the single-owner Kilox embedding facade.

#![deny(unsafe_code)]

mod bridge;
#[cfg(all(target_os = "android", feature = "wgpu"))]
mod gpu;
mod soundfont;
mod storage;
