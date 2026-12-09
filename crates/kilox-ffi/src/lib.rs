// SPDX-License-Identifier: GPL-3.0-only
//! Safe, host-neutral embedding facade for Kilox.
//!
//! Designed as a thin, `'static + Send`, zero-filesystem boundary ready to be
//! exposed through UniFFI (Kotlin/Swift), `wasm-bindgen`, or C-ABI shims.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

mod engine;
mod types;

pub use engine::KiloxEngine;
pub use kilox::session::DeviceProfile;
pub use kilox::snapshot::{SnapshotError, SNAPSHOT_SCHEMA_VERSION};
pub use kilox_audio::SoundBank;
pub use kilox_host::{
    DeviceFeedback, HostClipboard, MemoryVfs, MultiPointerInput, VfsAccess, VfsLimits, VfsRoot,
    VirtualFileSystem, DEFAULT_ROOT_QUOTA_BYTES,
};
pub use types::{EngineConfig, EngineState, FfiError, FrameStep, PointerAction, RunStatus};

#[cfg(test)]
mod tests;
