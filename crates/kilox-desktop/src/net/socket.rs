// SPDX-License-Identifier: GPL-3.0-only
//! Opt-in desktop `SocketTransport` implementation backed by `std::net::TcpStream`.

use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use kilox::host::{
    SocketHandle, SocketOpenRequest, SocketOption, SocketPermission, SocketTransport,
    SocketTransportError, TlsSecurityInfo,
};

const MAX_OPEN_SOCKETS: usize = 32;
const DEFAULT_IO_TIMEOUT: Duration = Duration::from_secs(10);
const PEEK_BUF_BYTES: usize = 4096;

pub(super) enum DesktopStream {
    Plain(TcpStream),
    #[cfg(feature = "tls")]
    Tls(Box<native_tls::TlsStream<TcpStream>>),
}

impl DesktopStream {
    pub(super) fn tcp_ref(&self) -> &TcpStream {
        match self {
            Self::Plain(s) => s,
            #[cfg(feature = "tls")]
            Self::Tls(s) => s.get_ref(),
        }
    }

    pub(super) fn is_tls(&self) -> bool {
        #[cfg(feature = "tls")]
        {
            matches!(self, Self::Tls(_))
        }
        #[cfg(not(feature = "tls"))]
        {
            false
        }
    }
}

impl Read for DesktopStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Plain(s) => s.read(buf),
            #[cfg(feature = "tls")]
            Self::Tls(s) => s.read(buf),
        }
    }
}

impl Write for DesktopStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::Plain(s) => s.write(buf),
            #[cfg(feature = "tls")]
            Self::Tls(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(s) => s.flush(),
            #[cfg(feature = "tls")]
            Self::Tls(s) => s.flush(),
        }
    }
}

#[cfg(feature = "tls")]
pub(super) fn connect_tls_with_deadline(
    host: &str,
    port: u16,
    deadline: Instant,
) -> Result<DesktopStream, SocketTransportError> {
    let tcp = connect_with_deadline(host, port, deadline)?;
    let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
        return Err(SocketTransportError::TimedOut);
    };
    if rem.is_zero() {
        return Err(SocketTransportError::TimedOut);
    }
    let _ = tcp.set_read_timeout(Some(rem));
    let _ = tcp.set_write_timeout(Some(rem));
    let connector = native_tls::TlsConnector::new().map_err(|_| SocketTransportError::Failed)?;
    let tls = connector
        .connect(host, tcp)
        .map_err(|_| SocketTransportError::Failed)?;
    Ok(DesktopStream::Tls(Box::new(tls)))
}

#[cfg(feature = "tls")]
pub(super) fn os_tls_security_info() -> TlsSecurityInfo {
    TlsSecurityInfo {
        protocol_name: "TLS".to_owned(),
        protocol_version: "1.2+".to_owned(),
        cipher_suite: "OS-NATIVE-TLS".to_owned(),
    }
}

/// Bounded desktop client stream socket transport (`socket://host:port` and `ssl://host:port`).
pub struct DesktopSocketTransport {
    next_id: u64,
    sockets: BTreeMap<SocketHandle, DesktopStream>,
}

impl Default for DesktopSocketTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl DesktopSocketTransport {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            sockets: BTreeMap::new(),
        }
    }

    fn stream(&self, handle: SocketHandle) -> Result<&DesktopStream, SocketTransportError> {
        self.sockets
            .get(&handle)
            .ok_or(SocketTransportError::Closed)
    }

    fn stream_mut(
        &mut self,
        handle: SocketHandle,
    ) -> Result<&mut DesktopStream, SocketTransportError> {
        self.sockets
            .get_mut(&handle)
            .ok_or(SocketTransportError::Closed)
    }
}

impl SocketTransport for DesktopSocketTransport {
    fn permission(&self) -> SocketPermission {
        SocketPermission::Allowed
    }

    fn supports_tls(&self) -> bool {
        cfg!(feature = "tls")
    }

    fn security_info(
        &self,
        handle: SocketHandle,
    ) -> Result<Option<TlsSecurityInfo>, SocketTransportError> {
        let stream = self.stream(handle)?;
        #[cfg(feature = "tls")]
        if stream.is_tls() {
            return Ok(Some(os_tls_security_info()));
        }
        let _ = stream;
        Ok(None)
    }

    fn open(&mut self, request: &SocketOpenRequest) -> Result<SocketHandle, SocketTransportError> {
        if self.sockets.len() >= MAX_OPEN_SOCKETS {
            return Err(SocketTransportError::Failed);
        }
        let deadline = Instant::now() + request.timeout;
        let stream = if request.tls {
            #[cfg(feature = "tls")]
            {
                connect_tls_with_deadline(&request.host, request.port, deadline)?
            }
            #[cfg(not(feature = "tls"))]
            {
                let _ = deadline;
                return Err(SocketTransportError::Failed);
            }
        } else {
            DesktopStream::Plain(connect_with_deadline(
                &request.host,
                request.port,
                deadline,
            )?)
        };
        let _ = stream.tcp_ref().set_read_timeout(Some(DEFAULT_IO_TIMEOUT));
        let _ = stream.tcp_ref().set_write_timeout(Some(DEFAULT_IO_TIMEOUT));
        let handle = SocketHandle(self.next_id);
        self.next_id = self.next_id.saturating_add(1).max(1);
        self.sockets.insert(handle, stream);
        Ok(handle)
    }

    fn read(
        &mut self,
        handle: SocketHandle,
        buf: &mut [u8],
    ) -> Result<usize, SocketTransportError> {
        let stream = self.stream_mut(handle)?;
        stream.read(buf).map_err(map_io_error)
    }

    fn write(&mut self, handle: SocketHandle, data: &[u8]) -> Result<usize, SocketTransportError> {
        let stream = self.stream_mut(handle)?;
        stream.write(data).map_err(map_io_error)
    }

    fn flush(&mut self, handle: SocketHandle) -> Result<(), SocketTransportError> {
        let stream = self.stream_mut(handle)?;
        stream.flush().map_err(map_io_error)
    }

    fn available(&mut self, handle: SocketHandle) -> Result<usize, SocketTransportError> {
        let stream = self.stream_mut(handle)?;
        if stream.is_tls() {
            return Ok(0);
        }
        let tcp = stream.tcp_ref();
        if tcp.set_nonblocking(true).is_err() {
            return Ok(0);
        }
        let mut probe = [0u8; PEEK_BUF_BYTES];
        let result = tcp.peek(&mut probe);
        let _ = tcp.set_nonblocking(false);
        match result {
            Ok(n) => Ok(n),
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => Ok(0),
            Err(err) => Err(map_io_error(err)),
        }
    }

    fn shutdown_input(&mut self, handle: SocketHandle) -> Result<(), SocketTransportError> {
        let tcp = self.stream_mut(handle)?.tcp_ref();
        match tcp.shutdown(Shutdown::Read) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == io::ErrorKind::NotConnected => Ok(()),
            Err(err) => Err(map_io_error(err)),
        }
    }

    fn shutdown_output(&mut self, handle: SocketHandle) -> Result<(), SocketTransportError> {
        let tcp = self.stream_mut(handle)?.tcp_ref();
        match tcp.shutdown(Shutdown::Write) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == io::ErrorKind::NotConnected => Ok(()),
            Err(err) => Err(map_io_error(err)),
        }
    }

    fn close(&mut self, handle: SocketHandle) -> Result<(), SocketTransportError> {
        let _ = self.sockets.remove(&handle);
        Ok(())
    }

    fn set_option(
        &mut self,
        handle: SocketHandle,
        option: SocketOption,
        value: i32,
    ) -> Result<(), SocketTransportError> {
        let tcp = self.stream_mut(handle)?.tcp_ref();
        match option {
            SocketOption::Delay => tcp.set_nodelay(value == 0).map_err(map_io_error),
            _ => Err(SocketTransportError::UnsupportedOption),
        }
    }

    fn get_option(
        &mut self,
        handle: SocketHandle,
        option: SocketOption,
    ) -> Result<Option<i32>, SocketTransportError> {
        let tcp = self.stream_mut(handle)?.tcp_ref();
        match option {
            SocketOption::Delay => {
                let nodelay = tcp.nodelay().map_err(map_io_error)?;
                Ok(Some(if nodelay { 0 } else { 1 }))
            }
            _ => Ok(None),
        }
    }

    fn remote_address(&self, handle: SocketHandle) -> Result<String, SocketTransportError> {
        let addr = self
            .stream(handle)?
            .tcp_ref()
            .peer_addr()
            .map_err(map_io_error)?;
        Ok(addr.ip().to_string())
    }

    fn remote_port(&self, handle: SocketHandle) -> Result<u16, SocketTransportError> {
        let addr = self
            .stream(handle)?
            .tcp_ref()
            .peer_addr()
            .map_err(map_io_error)?;
        Ok(addr.port())
    }

    fn local_address(&self, handle: SocketHandle) -> Result<String, SocketTransportError> {
        let addr = self
            .stream(handle)?
            .tcp_ref()
            .local_addr()
            .map_err(map_io_error)?;
        Ok(addr.ip().to_string())
    }

    fn local_port(&self, handle: SocketHandle) -> Result<u16, SocketTransportError> {
        let addr = self
            .stream(handle)?
            .tcp_ref()
            .local_addr()
            .map_err(map_io_error)?;
        Ok(addr.port())
    }
}

pub(super) fn connect_with_deadline(
    host: &str,
    port: u16,
    deadline: Instant,
) -> Result<TcpStream, SocketTransportError> {
    let addrs: Vec<SocketAddr> = (host, port)
        .to_socket_addrs()
        .map_err(|_| SocketTransportError::Failed)?
        .collect();
    if addrs.is_empty() {
        return Err(SocketTransportError::Failed);
    }
    let mut last_err = SocketTransportError::Failed;
    for addr in addrs {
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            return Err(SocketTransportError::TimedOut);
        };
        if remaining.is_zero() {
            return Err(SocketTransportError::TimedOut);
        }
        match TcpStream::connect_timeout(&addr, remaining) {
            Ok(stream) => return Ok(stream),
            Err(err) => last_err = map_io_error(err),
        }
    }
    Err(last_err)
}

fn map_io_error(err: io::Error) -> SocketTransportError {
    match err.kind() {
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => SocketTransportError::TimedOut,
        io::ErrorKind::BrokenPipe
        | io::ErrorKind::ConnectionReset
        | io::ErrorKind::ConnectionAborted
        | io::ErrorKind::NotConnected => SocketTransportError::Closed,
        _ => SocketTransportError::Failed,
    }
}
