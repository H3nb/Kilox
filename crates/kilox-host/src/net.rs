// SPDX-License-Identifier: GPL-3.0-only
//! Explicit host-provided HTTP and socket transport contracts (no ambient networking in VM core).

use std::time::Duration;

/// Bounded HTTP request issued by the VM to an explicitly attached host adapter.
///
/// The adapter must enforce the `timeout` from entry to `perform` and cap the
/// buffered response at `max_response_bytes`. It owns the clock and transport,
/// must release native resources before returning, and must not re-enter the VM.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpRequest {
    pub method: &'static str,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub max_response_bytes: usize,
    pub timeout: Duration,
}

/// Negotiated TLS/SSL connection metadata reported by an explicitly attached host transport
/// for `https://` (`HttpsConnection.getSecurityInfo`) and `ssl://` (`SecureConnection.getSecurityInfo`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TlsSecurityInfo {
    pub protocol_name: String,
    pub protocol_version: String,
    pub cipher_suite: String,
}

/// Fully buffered, native-resource-free HTTP response returned to the VM.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HttpResponse {
    /// `None` represents a response whose status line could not be parsed.
    pub status_code: Option<u16>,
    pub status_message: Option<String>,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Negotiated TLS metadata when the request used `https://`.
    pub security: Option<TlsSecurityInfo>,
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

/// Opaque handle identifying an in-flight asynchronous HTTP request managed by [`HttpTransport`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HttpRequestHandle(pub u64);

/// Non-blocking poll status for an asynchronous HTTP request started via [`HttpTransport::start`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum HttpPollResult {
    /// The request is still in flight on the host.
    Pending,
    /// The request completed with a response or transport error.
    Ready(Result<HttpResponse, HttpTransportError>),
}

/// Explicit host-provided HTTP transport. There is no ambient network fallback.
pub trait HttpTransport: Send {
    /// Defaults to unknown because an adapter may decide per request.
    fn permission(&self) -> HttpPermission {
        HttpPermission::Unknown
    }

    /// Reports whether this host transport can perform `https://` requests over TLS.
    fn supports_https(&self) -> bool {
        false
    }

    /// Reports whether this host transport supports non-blocking `start`/`poll`/`cancel`.
    fn supports_async(&self) -> bool {
        false
    }

    /// Perform the bounded request synchronously and return the complete response.
    fn perform(&mut self, request: &HttpRequest) -> Result<HttpResponse, HttpTransportError>;

    /// Starts a bounded request asynchronously without blocking the calling VM/UI thread.
    ///
    /// Hosts that return `true` from [`Self::supports_async`] must override this alongside
    /// [`Self::poll`] and [`Self::cancel`].
    fn start(&mut self, _request: &HttpRequest) -> Result<HttpRequestHandle, HttpTransportError> {
        Err(HttpTransportError::Failed)
    }

    /// Polls an in-flight asynchronous request without blocking.
    fn poll(&mut self, _handle: HttpRequestHandle) -> HttpPollResult {
        HttpPollResult::Ready(Err(HttpTransportError::Failed))
    }

    /// Cancels and releases an in-flight asynchronous request if it has not been collected yet.
    fn cancel(&mut self, _handle: HttpRequestHandle) {}
}

/// Opaque handle identifying a host-managed stream socket opened via [`SocketTransport`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SocketHandle(pub u64);

/// Bounded client socket connection request (`socket://host:port` or `ssl://host:port`) issued by the VM.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SocketOpenRequest {
    pub host: String,
    pub port: u16,
    pub timeout: Duration,
    /// When `true`, the host must establish a TLS/SSL session (`ssl://`).
    pub tls: bool,
}

/// MIDP 2.0 `SocketConnection` option identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SocketOption {
    /// `SocketConnection.DELAY` (0): disable (`0`) or enable (non-zero) Nagle's algorithm.
    Delay,
    /// `SocketConnection.LINGER` (1): linger time in seconds (`0` disables linger).
    Linger,
    /// `SocketConnection.KEEPALIVE` (2): disable (`0`) or enable (non-zero) keep-alive.
    KeepAlive,
    /// `SocketConnection.RCVBUF` (3): receive buffer size hint in bytes (`> 0`).
    RcvBuf,
    /// `SocketConnection.SNDBUF` (4): send buffer size hint in bytes (`> 0`).
    SndBuf,
}

/// Current host policy for the MIDP socket permission before opening a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SocketPermission {
    Allowed,
    Denied,
    Unknown,
}

/// Failure reported by an explicitly attached socket transport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SocketTransportError {
    /// The host policy denied opening or using this socket.
    Denied,
    /// The socket operation reached its configured deadline.
    TimedOut,
    /// The socket or stream side is already closed or invalid.
    Closed,
    /// The socket option or value was rejected as invalid.
    InvalidOption,
    /// The host transport does not support this socket option.
    UnsupportedOption,
    /// The socket operation would block; the VM should yield the calling thread and retry.
    WouldBlock,
    /// A transport or I/O error occurred.
    Failed,
}

/// Explicit host-provided client stream socket transport for `socket://host:port`.
///
/// There is no ambient network fallback. The host owns all underlying OS or
/// virtual socket resources, enforces timeouts and quotas, and releases
/// resources on `close` or `Drop`.
pub trait SocketTransport: Send {
    /// Defaults to unknown because an adapter may decide per destination.
    fn permission(&self) -> SocketPermission {
        SocketPermission::Unknown
    }

    /// Reports whether this host transport can open TLS-wrapped `ssl://` sockets.
    fn supports_tls(&self) -> bool {
        false
    }

    /// Returns negotiated TLS metadata for an open `ssl://` socket, if available.
    fn security_info(
        &self,
        _handle: SocketHandle,
    ) -> Result<Option<TlsSecurityInfo>, SocketTransportError> {
        Ok(None)
    }

    /// Opens a client stream socket to `request.host:request.port`.
    ///
    /// Asynchronous hosts may initiate connection/TLS handshake in the background and report
    /// [`SocketTransportError::WouldBlock`] from [`Self::poll_open`] until ready.
    fn open(&mut self, request: &SocketOpenRequest) -> Result<SocketHandle, SocketTransportError>;

    /// Polls an asynchronous socket open without blocking.
    ///
    /// Synchronous hosts inherit the default `Ok(())`. Asynchronous hosts return
    /// `Err(SocketTransportError::WouldBlock)` while DNS/TCP/TLS is still in progress,
    /// `Ok(())` once connected, or a terminal error on failure.
    fn poll_open(&mut self, _handle: SocketHandle) -> Result<(), SocketTransportError> {
        Ok(())
    }

    /// Reads up to `buf.len()` bytes from the socket. Returning `0` signals EOF.
    fn read(&mut self, handle: SocketHandle, buf: &mut [u8])
        -> Result<usize, SocketTransportError>;

    /// Writes up to `data.len()` bytes to the socket and returns the count written.
    fn write(&mut self, handle: SocketHandle, data: &[u8]) -> Result<usize, SocketTransportError>;

    /// Flushes any buffered outbound bytes on the socket.
    fn flush(&mut self, _handle: SocketHandle) -> Result<(), SocketTransportError> {
        Ok(())
    }

    /// Returns the number of bytes immediately readable without blocking.
    fn available(&mut self, _handle: SocketHandle) -> Result<usize, SocketTransportError> {
        Ok(0)
    }

    /// Shuts down the inbound half of a duplex socket when the input stream closes.
    fn shutdown_input(&mut self, _handle: SocketHandle) -> Result<(), SocketTransportError> {
        Ok(())
    }

    /// Shuts down the outbound half of a duplex socket when the output stream closes.
    fn shutdown_output(&mut self, _handle: SocketHandle) -> Result<(), SocketTransportError> {
        Ok(())
    }

    /// Closes the socket handle and releases any host-side resources.
    fn close(&mut self, handle: SocketHandle) -> Result<(), SocketTransportError>;

    /// Applies a MIDP `SocketConnection` option hint.
    fn set_option(
        &mut self,
        _handle: SocketHandle,
        _option: SocketOption,
        _value: i32,
    ) -> Result<(), SocketTransportError> {
        Err(SocketTransportError::UnsupportedOption)
    }

    /// Queries a MIDP `SocketConnection` option (`Ok(None)` reports `-1` to the guest).
    fn get_option(
        &mut self,
        _handle: SocketHandle,
        _option: SocketOption,
    ) -> Result<Option<i32>, SocketTransportError> {
        Ok(None)
    }

    /// Returns the remote address string (`SocketConnection.getAddress`).
    fn remote_address(&self, handle: SocketHandle) -> Result<String, SocketTransportError>;

    /// Returns the remote port (`SocketConnection.getPort`).
    fn remote_port(&self, handle: SocketHandle) -> Result<u16, SocketTransportError>;

    /// Returns the local address string (`SocketConnection.getLocalAddress`).
    fn local_address(&self, handle: SocketHandle) -> Result<String, SocketTransportError>;

    /// Returns the local port (`SocketConnection.getLocalPort`).
    fn local_port(&self, handle: SocketHandle) -> Result<u16, SocketTransportError>;
}
