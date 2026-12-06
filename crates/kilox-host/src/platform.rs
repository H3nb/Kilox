// SPDX-License-Identifier: GPL-3.0-only
//! Host ingress and authorization contracts for MIDlet platform requests.

/// Whether the platform may handle a request while the MIDlet suite remains active.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PlatformRequestDisposition {
    Concurrent,
    AfterMidletExit,
}

/// A guest request awaiting an explicit host decision.
///
/// `url` contains the exact Java UTF-16 code units. A host adapter can convert
/// well-formed values to its native URL representation after authorization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatformRequest {
    pub sequence: u64,
    pub url: Box<[u16]>,
    pub disposition: PlatformRequestDisposition,
}

/// A nonblocking host ingress for guest platform requests.
pub trait PlatformRequestPolicy: Send {
    /// Return `None` when no attached platform adapter can handle these URL units.
    fn classify(&self, url: &[u16]) -> Option<PlatformRequestDisposition>;

    /// Delivers one supported concurrent request to host-owned permission handling.
    fn submit_concurrent_request(&self, request: &PlatformRequest) -> bool;

    /// Cancels outstanding host-side permission prompts that have not been accepted.
    fn cancel_pending_requests(&self);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PlatformRequestError {
    NoPendingRequest,
    StaleRequest,
    MidletNotExited,
}

/// Optional host callback for guest light and vibration feedback (e.g., Nokia `DeviceControl`).
pub trait DeviceFeedback: Send {
    /// Sets device light `light` (0 = display backlight, 1 = cover light) to `level` (0..=100).
    fn set_lights(&self, _light: u8, _level: u8) {}

    /// Requests a non-blocking light flash lasting `duration_ms` milliseconds.
    fn flash_lights(&self, _duration_ms: u64) {}

    /// Requests non-blocking vibration at `frequency` (0..=100) for `duration_ms` milliseconds.
    ///
    /// Returning `false` signals that the host explicitly lacks or disallows vibration
    /// (causing `DeviceControl.startVibra` to throw `IllegalStateException`).
    fn start_vibra(&self, _frequency: u8, _duration_ms: u64) -> bool {
        true
    }

    /// Stops any active vibration started via [`Self::start_vibra`].
    fn stop_vibra(&self) {}
}

/// Optional host callback for guest clipboard writes (e.g., Nokia `Clipboard.copyToClipboard`).
pub trait HostClipboard: Send {
    /// Copies `text` to the host system clipboard.
    fn copy_text(&self, text: &str);
}
