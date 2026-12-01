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
