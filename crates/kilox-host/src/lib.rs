// SPDX-License-Identifier: GPL-3.0-only
//! Host-neutral contracts shared between the Kilox VM runtime and platform frontends
//! (desktop, mobile, and CLI hosts).

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

pub mod audio;
pub mod draw2d;
pub mod input;
pub mod net;
pub mod platform;
pub mod presentation;
pub mod render3d;
pub mod storage;
pub mod surface;
pub mod vfs;

pub use audio::{LiveMidiEvent, MAX_LIVE_MIDI_BACKLOG};
pub use draw2d::{DrawCommand2d, FontFace2d, FontSpec, ImageTransform2d, Shape2d};
pub use input::{InputEvent, KeyInput, MultiPointerInput, PointerInput, TimedInput};
pub use net::{
    HttpPermission, HttpPollResult, HttpRequest, HttpRequestHandle, HttpResponse, HttpTransport,
    HttpTransportError, SocketHandle, SocketOpenRequest, SocketOption, SocketPermission,
    SocketTransport, SocketTransportError, TlsSecurityInfo,
};
pub use platform::{
    DeviceFeedback, HostClipboard, PlatformRequest, PlatformRequestDisposition,
    PlatformRequestError, PlatformRequestPolicy,
};
pub use presentation::Presentation;
pub use render3d::{
    BackgroundBlit, BackgroundRepeat, BlendEquation, BlendFactor, BlendFunc, Clear3d, CompareFunc,
    CullMode, DrawBatch3d, FilterMode, FogMode, FogState, Light3d, LightKind, Material3d,
    PipelineState3d, PrimitiveKind, RenderError3d, RenderTarget3d, RenderTargetId, Renderer3d,
    ShadingMode, TexEnvMode, TexGenMode, TextureCoords3d, TextureFormat3d, TextureId, TextureKey,
    TextureUnitState, TextureUpload, Viewport3d, Winding, WrapMode, IDENTITY_MATRIX, MAX_LIGHTS,
    MAX_TEX_UNITS,
};
pub use storage::{RecordStorage, RecordStorageError};
pub use surface::{Point, Rect, Surface, SurfaceAlpha, SurfaceError, MAX_PIXELS};
pub use vfs::{
    MemoryVfs, VfsAccess, VfsAttributePatch, VfsDirEntry, VfsEntryKind, VfsError, VfsLimits,
    VfsMetadata, VfsPath, VfsRoot, VfsVolumeStats, VirtualFileSystem, DEFAULT_ROOT_QUOTA_BYTES,
};
