// SPDX-License-Identifier: GPL-3.0-only
//! Explicit host-provided HTTP transport contracts (no ambient networking in VM core).

use std::time::Duration;

/// Bounded HTTP request issued by the VM to an explicitly attached host adapter.
///
/// The adapter must enforce the `timeout` from entry to `perform` and cap the
/// buffered response at `max_response_bytes`. It owns the clock and transport,
/// must release native resources before returning, and must not re-enter the VM.
#[derive(Debug)]
pub struct HttpRequest {
    pub method: &'static str,
    pub url: String,
    pub max_response_bytes: usize,
    pub timeout: Duration,
}

/// Fully buffered, native-resource-free HTTP response returned to the VM.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    /// `None` represents a response whose status line could not be parsed.
    pub status_code: Option<u16>,
    pub status_message: Option<String>,
    pub body: Vec<u8>,
}

/// Failure reported by an explicitly attached HTTP transport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum HttpTransportError {
    /// The host policy denied this request.
    Denied,
    /// The host transport reached its configured deadline.
    TimedOut,
    /// A transport or protocol error occurred.
    Failed,
}

/// Current host policy for the MIDP HTTP permission before making a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum HttpPermission {
    Allowed,
    Denied,
    Unknown,
}

/// Explicit host-provided HTTP transport. There is no ambient network fallback.
pub trait HttpTransport: Send {
    /// Defaults to unknown because an adapter may decide per request.
    fn permission(&self) -> HttpPermission {
        HttpPermission::Unknown
    }

    /// Perform the bounded request and return the complete response.
    fn perform(&mut self, request: &HttpRequest) -> Result<HttpResponse, HttpTransportError>;
}
