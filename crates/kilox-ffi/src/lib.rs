// SPDX-License-Identifier: MPL-2.0
//! Safe, host-neutral embedding facade for Kilox.
//!
//! Designed as a thin, `'static + Send`, zero-filesystem boundary ready to be
//! exposed through UniFFI (Kotlin/Swift), `wasm-bindgen`, or C-ABI shims.

//! # Embedding path
//! Inspect with [KiloxPackage::inspect], configure [EngineConfig], then call
//! [KiloxEngine::prepare_runtime] and [KiloxEngine::advance] once per tick.
//! Prefer [KiloxEngine::cpu_frame] for borrowed pixels, [KiloxEngine::read_cpu_frame]
//! for explicit GPU readback and [KiloxEngine::logical_size] for layout.
//! Use [KiloxEngine::ui_snapshot] with [KiloxEngine::activate_command].
//! Drain [HostEvent] after boot and each tick. Pair queued platform requests
//! with [KiloxEngine::respond_platform_request]. Synchronous policies have
//! their own acknowledgement path. Avoid mixing these models.
//!
//! # MIDI output
//!
//! Prepare the bank on the host before boot. With the default-soundfont feature,
//! SoundBank::builtin()? can replace SoundBank::from_bytes(sf2)? below.
//! Step the guest regularly and pull stereo frames at the configured sample rate.
//!
//! ```
//! use kilox_ffi::{EngineConfig, KiloxEngine, SoundBank};
//! # fn play(jar: &[u8], sf2: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
//! let mut config = EngineConfig::default();
//! config.sound_bank = Some(SoundBank::from_bytes(sf2)?);
//! config.audio_sample_rate_hz = 48_000;
//! let mut engine = KiloxEngine::prepare_runtime(jar, None, 1, 240, 320, config)?;
//! let mut stereo = [0i16; 1600];
//! // Call once per host tick, including while startup is waiting.
//! let mut tick = |elapsed_ns| -> Result<(), kilox_ffi::FfiError> {
//!     let _step = engine.advance(elapsed_ns)?;
//!     let _frames = engine.pull_audio_pcm(&mut stereo);
//!     // Deliver stereo[.._frames * 2] and present available pixels.
//!     Ok(())
//! };
//! tick(0)?;
//! tick(16_666_667)?;
//! # Ok(()) }
//! ```
//!
//! FrameStep::has_active_audio reflects guest activity. Without a selected bank,
//! MIDI voices can be active while the PCM buffer contains silence.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

mod engine;
mod error;
pub use error::ErrorKind;
mod package;
mod types;
pub use package::KiloxPackage;

pub use engine::{
    AudioPuller, CommandInfo, HostEvent, KiloxEngine, PlatformTicket, ScreenRevision, UiSnapshot,
};
/// Typed low-level causes for diagnostics. Use [crate::ErrorKind] for host decisions.
/// These types track the underlying VM and may evolve during SDK previews.
pub mod diagnostics {
    pub use kilox::archive::{ArchiveError, ManifestError};
    pub use kilox::descriptor::{DescriptorError, PackageMatchError};
    pub use kilox::execution::{
        ExecutionError, HostPreconditionFailure, PackageProgramError, PrepareError,
        PrepareErrorKind, ReferenceProgramError, SchedulerActivationError, SchedulerFailure,
        SchedulerHostPrecondition,
    };
    pub use kilox::session::{
        MidletError, MidletFault, MidletPackageError, RecordError, RecordSlotError, SessionError,
        TimelineError,
    };
    pub use kilox::snapshot::SnapshotError;
    pub use kilox_audio::AudioError;
    pub use kilox_host::{PlatformRequestError, RecordStorageError, SurfaceError};
}
// Preserve existing import paths throughout the preview.
#[doc(hidden)]
pub use diagnostics::*;
pub use kilox::archive::ArchiveLimits;
pub use kilox::session::{
    DeviceProfile, DisplayableKind, HostServices, MidletEntry, MidletHeapLimits, MidletHeapProfile,
    MidletLimits, MidletState, RecordLimits, TextInput,
};
pub use kilox::snapshot::SNAPSHOT_SCHEMA_VERSION;
pub use kilox_audio::{MidiSynthConfig, SoundBank};
pub use kilox_host::{
    draw2d, net, render3d, vfs, DeviceFeedback, HostClipboard, HttpTransport, MemoryVfs,
    MultiPointerInput, PlatformRequest, PlatformRequestDisposition, PlatformRequestPolicy, Point,
    RecordStorage, Rect, Renderer3d, SocketTransport, Surface, VfsAccess, VfsLimits, VfsRoot,
    VirtualFileSystem, DEFAULT_ROOT_QUOTA_BYTES,
};
pub use types::{
    Capabilities, EngineConfig, EngineState, FfiError, FrameStep, PointerAction, RunStatus,
};

#[cfg(test)]
mod tests;
