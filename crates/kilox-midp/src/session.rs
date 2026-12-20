// SPDX-License-Identifier: MPL-2.0
//! Experimental session state for a closed package and deterministic host boundary.

mod boot_phase;
mod device;
mod headless;
mod headless_controls;
pub use headless_controls::HostServices;
mod inspect;
mod locale;
mod midlet;
mod suite;
pub use suite::{MidletEntry, SuiteInfo};
mod midlet_controls;
mod text_input;
pub use text_input::TextInput;
mod midlet_types;
mod pacing;
mod record_slot;
mod resource_streams;
mod services;
mod snapshot;
pub use boot_phase::BootPhase;
mod timeline;
mod trace;
mod vfs_slot;
mod wall_clock;

pub use crate::execution::{CallbackArgument, CallbackEntry};
pub use crate::execution::{MidletHeapLimits, MidletHeapProfile};
pub use crate::records::{RecordError, RecordLimits, SessionRecords};
pub use device::DeviceProfile;
pub use headless::{HeadlessSession, SessionError};
pub use kilox_host::InputEvent;
pub use kilox_host::{
    DeviceFeedback, HostClipboard, HttpRequest, HttpResponse, HttpTransport, HttpTransportError,
    MemoryVfs, PlatformRequest, PlatformRequestDisposition, PlatformRequestError,
    PlatformRequestPolicy, RecordStorage, RecordStorageError, SocketHandle, SocketOpenRequest,
    SocketOption, SocketPermission, SocketTransport, SocketTransportError, VfsAccess, VfsLimits,
    VfsRoot, VirtualFileSystem,
};
pub use midlet::{
    LifecycleException, MidletError, MidletFault, MidletLimits, MidletOperation,
    MidletPackageError, MidletRuntime, MidletState,
};
pub use pacing::SpeedError;
#[cfg(feature = "fs")]
pub use record_slot::RecordSlot;
pub use record_slot::RecordSlotError;
pub use resource_streams::ResourceStreamError;
pub use timeline::{
    KeyInput, MultiPointerInput, PointerInput, SessionTimeline, TimedInput, TimelineError,
};

/// Kind of foreground LCDUI displayable observed at a host boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DisplayableKind {
    None,
    Canvas,
    Form,
    List,
    Alert,
    TextBox,
    Other,
}
