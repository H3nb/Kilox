// SPDX-License-Identifier: GPL-3.0-only
//! Host-neutral contracts shared between the Kilox VM runtime and platform frontends
//! (desktop, mobile, and CLI hosts).

#![forbid(unsafe_code)]

pub mod input;
pub mod net;
pub mod platform;
pub mod presentation;
pub mod surface;

pub use input::{KeyInput, PointerInput, TimedInput};
pub use net::{HttpRequest, HttpResponse, HttpTransport, HttpTransportError};
pub use platform::{
    PlatformRequest, PlatformRequestDisposition, PlatformRequestError, PlatformRequestPolicy,
};
pub use presentation::Presentation;
pub use surface::{ImageKey, Point, Rect, Surface, SurfaceError};
