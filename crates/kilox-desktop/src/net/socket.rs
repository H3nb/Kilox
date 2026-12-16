// SPDX-License-Identifier: GPL-3.0-only
//! Opt-in non-blocking desktop `SocketTransport` backed by background `std::net::TcpStream` workers.

use std::collections::{BTreeMap, VecDeque};
use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use kilox::host::{
    SocketHandle, SocketOpenRequest, SocketOption, SocketPermission, SocketTransport,
    SocketTransportError, TlsSecurityInfo,
};

const MAX_OPEN_SOCKETS: usize = 32;
const MAX_SOCKET_BUF_BYTES: usize = 64 * 1024;
const WORKER_CHUNK_BYTES: usize = 16 * 1024;
const WORKER_POLL_TIMEOUT: Duration = Duration::from_millis(2);
const DEFAULT_WRITE_TIMEOUT: Duration = Duration::from_secs(10);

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

    #[cfg(feature = "tls")]
    pub(super) fn is_tls(&self) -> bool {
        matches!(self, Self::Tls(_))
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

struct ConnectedMeta {
    peer_addr: SocketAddr,
    local_addr: SocketAddr,
    tls_info: Option<TlsSecurityInfo>,
    tcp_ctl: Option<TcpStream>,
}

enum OpenState {
    Connecting,
    Connected(ConnectedMeta),
    Failed(SocketTransportError),
}

struct SocketShared {
    open_state: OpenState,
    rx_buf: VecDeque<u8>,
    rx_eof: bool,
    rx_err: Option<SocketTransportError>,
    tx_buf: VecDeque<u8>,
    tx_err: Option<SocketTransportError>,
    flush_requested: bool,
    shutdown_rx: bool,
    shutdown_tx: bool,
    closed: bool,
}

impl SocketShared {
    fn new() -> Self {
        Self {
            open_state: OpenState::Connecting,
            rx_buf: VecDeque::new(),
            rx_eof: false,
            rx_err: None,
            tx_buf: VecDeque::new(),
            tx_err: None,
            flush_requested: false,
            shutdown_rx: false,
            shutdown_tx: false,
            closed: false,
        }
    }
}

struct SocketSlot {
    state: Mutex<SocketShared>,
    wake: Condvar,
}

impl SocketSlot {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(SocketShared::new()),
            wake: Condvar::new(),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, SocketShared> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn close_now(&self) {
        let mut guard = self.lock();
        guard.closed = true;
        if let OpenState::Connected(meta) = &guard.open_state {
            if let Some(tcp) = &meta.tcp_ctl {
                let _ = tcp.shutdown(Shutdown::Both);
            }
        }
        self.wake.notify_all();
    }
}

/// Bounded, non-blocking desktop client stream socket transport (`socket://` and `ssl://`).
pub struct DesktopSocketTransport {
    next_id: u64,
    sockets: BTreeMap<SocketHandle, Arc<SocketSlot>>,
}

impl Default for DesktopSocketTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for DesktopSocketTransport {
    fn drop(&mut self) {
        for slot in self.sockets.values() {
            slot.close_now();
        }
    }
}

impl DesktopSocketTransport {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            sockets: BTreeMap::new(),
        }
    }

    fn slot(&self, handle: SocketHandle) -> Result<&Arc<SocketSlot>, SocketTransportError> {
        self.sockets
            .get(&handle)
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
        let guard = self.slot(handle)?.lock();
        match &guard.open_state {
            OpenState::Connected(meta) => Ok(meta.tls_info.clone()),
            OpenState::Connecting => Err(SocketTransportError::WouldBlock),
            OpenState::Failed(err) => Err(*err),
        }
    }

    fn open(&mut self, request: &SocketOpenRequest) -> Result<SocketHandle, SocketTransportError> {
        if self.sockets.len() >= MAX_OPEN_SOCKETS {
            return Err(SocketTransportError::Failed);
        }
        if request.tls && !self.supports_tls() {
            return Err(SocketTransportError::Failed);
        }
        let handle = SocketHandle(self.next_id);
        self.next_id = self.next_id.saturating_add(1).max(1);
        let slot = SocketSlot::new();
        let worker_slot = Arc::clone(&slot);
        let owned_req = request.clone();
        std::thread::Builder::new()
            .name("kilox-sock".into())
            .spawn(move || run_socket_worker(worker_slot, owned_req))
            .map_err(|_| SocketTransportError::Failed)?;
        self.sockets.insert(handle, slot);
        Ok(handle)
    }

    fn poll_open(&mut self, handle: SocketHandle) -> Result<(), SocketTransportError> {
        let result = {
            let guard = self.slot(handle)?.lock();
            match &guard.open_state {
                OpenState::Connecting => Err(SocketTransportError::WouldBlock),
                OpenState::Connected(_) => Ok(()),
                OpenState::Failed(err) => Err(*err),
            }
        };
        if matches!(
            result,
            Err(err) if err != SocketTransportError::WouldBlock
        ) {
            let _ = self.sockets.remove(&handle);
        }
        result
    }

    fn read(
        &mut self,
        handle: SocketHandle,
        buf: &mut [u8],
    ) -> Result<usize, SocketTransportError> {
        let slot = self.slot(handle)?;
        let mut guard = slot.lock();
        match &guard.open_state {
            OpenState::Connecting => return Err(SocketTransportError::WouldBlock),
            OpenState::Failed(err) => return Err(*err),
            OpenState::Connected(_) => {}
        }
        if !guard.rx_buf.is_empty() {
            let n = buf.len().min(guard.rx_buf.len());
            for byte in buf.iter_mut().take(n) {
                if let Some(next) = guard.rx_buf.pop_front() {
                    *byte = next;
                }
            }
            slot.wake.notify_one();
            return Ok(n);
        }
        if guard.rx_eof || guard.shutdown_rx {
            return Ok(0);
        }
        if let Some(err) = guard.rx_err {
            return Err(err);
        }
        Err(SocketTransportError::WouldBlock)
    }

    fn write(&mut self, handle: SocketHandle, data: &[u8]) -> Result<usize, SocketTransportError> {
        let slot = self.slot(handle)?;
        let mut guard = slot.lock();
        match &guard.open_state {
            OpenState::Connecting => return Err(SocketTransportError::WouldBlock),
            OpenState::Failed(err) => return Err(*err),
            OpenState::Connected(_) => {}
        }
        if guard.shutdown_tx || guard.closed {
            return Err(SocketTransportError::Closed);
        }
        if let Some(err) = guard.tx_err {
            return Err(err);
        }
        let space = MAX_SOCKET_BUF_BYTES.saturating_sub(guard.tx_buf.len());
        if space == 0 {
            return Err(SocketTransportError::WouldBlock);
        }
        let n = data.len().min(space);
        guard.tx_buf.extend(&data[..n]);
        slot.wake.notify_one();
        Ok(n)
    }

    fn flush(&mut self, handle: SocketHandle) -> Result<(), SocketTransportError> {
        let slot = self.slot(handle)?;
        let mut guard = slot.lock();
        match &guard.open_state {
            OpenState::Connecting => return Err(SocketTransportError::WouldBlock),
            OpenState::Failed(err) => return Err(*err),
            OpenState::Connected(_) => {}
        }
        if let Some(err) = guard.tx_err {
            return Err(err);
        }
        if !guard.tx_buf.is_empty() || guard.flush_requested {
            guard.flush_requested = true;
            slot.wake.notify_one();
            return Err(SocketTransportError::WouldBlock);
        }
        Ok(())
    }

    fn available(&mut self, handle: SocketHandle) -> Result<usize, SocketTransportError> {
        let guard = self.slot(handle)?.lock();
        match &guard.open_state {
            OpenState::Connected(_) => Ok(guard.rx_buf.len()),
            OpenState::Connecting => Ok(0),
            OpenState::Failed(err) => Err(*err),
        }
    }

    fn shutdown_input(&mut self, handle: SocketHandle) -> Result<(), SocketTransportError> {
        let slot = self.slot(handle)?;
        let mut guard = slot.lock();
        guard.shutdown_rx = true;
        if let OpenState::Connected(meta) = &guard.open_state {
            if let Some(tcp) = &meta.tcp_ctl {
                let _ = tcp.shutdown(Shutdown::Read);
            }
        }
        slot.wake.notify_one();
        Ok(())
    }

    fn shutdown_output(&mut self, handle: SocketHandle) -> Result<(), SocketTransportError> {
        let slot = self.slot(handle)?;
        let mut guard = slot.lock();
        guard.shutdown_tx = true;
        slot.wake.notify_one();
        Ok(())
    }

    fn close(&mut self, handle: SocketHandle) -> Result<(), SocketTransportError> {
        if let Some(slot) = self.sockets.remove(&handle) {
            slot.close_now();
        }
        Ok(())
    }

    fn set_option(
        &mut self,
        handle: SocketHandle,
        option: SocketOption,
        value: i32,
    ) -> Result<(), SocketTransportError> {
        let guard = self.slot(handle)?.lock();
        let OpenState::Connected(meta) = &guard.open_state else {
            return Err(SocketTransportError::Closed);
        };
        let tcp = meta.tcp_ctl.as_ref().ok_or(SocketTransportError::Failed)?;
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
        let guard = self.slot(handle)?.lock();
        let OpenState::Connected(meta) = &guard.open_state else {
            return Err(SocketTransportError::Closed);
        };
        let tcp = meta.tcp_ctl.as_ref().ok_or(SocketTransportError::Failed)?;
        match option {
            SocketOption::Delay => {
                let nodelay = tcp.nodelay().map_err(map_io_error)?;
                Ok(Some(if nodelay { 0 } else { 1 }))
            }
            _ => Ok(None),
        }
    }

    fn remote_address(&self, handle: SocketHandle) -> Result<String, SocketTransportError> {
        let guard = self.slot(handle)?.lock();
        let OpenState::Connected(meta) = &guard.open_state else {
            return Err(SocketTransportError::Closed);
        };
        Ok(meta.peer_addr.ip().to_string())
    }

    fn remote_port(&self, handle: SocketHandle) -> Result<u16, SocketTransportError> {
        let guard = self.slot(handle)?.lock();
        let OpenState::Connected(meta) = &guard.open_state else {
            return Err(SocketTransportError::Closed);
        };
        Ok(meta.peer_addr.port())
    }

    fn local_address(&self, handle: SocketHandle) -> Result<String, SocketTransportError> {
        let guard = self.slot(handle)?.lock();
        let OpenState::Connected(meta) = &guard.open_state else {
            return Err(SocketTransportError::Closed);
        };
        Ok(meta.local_addr.ip().to_string())
    }

    fn local_port(&self, handle: SocketHandle) -> Result<u16, SocketTransportError> {
        let guard = self.slot(handle)?.lock();
        let OpenState::Connected(meta) = &guard.open_state else {
            return Err(SocketTransportError::Closed);
        };
        Ok(meta.local_addr.port())
    }
}

fn run_socket_worker(slot: Arc<SocketSlot>, request: SocketOpenRequest) {
    let deadline = Instant::now() + request.timeout;
    let stream_res = if request.tls {
        #[cfg(feature = "tls")]
        {
            connect_tls_with_deadline(&request.host, request.port, deadline)
        }
        #[cfg(not(feature = "tls"))]
        {
            let _ = deadline;
            Err(SocketTransportError::Failed)
        }
    } else {
        connect_with_deadline(&request.host, request.port, deadline).map(DesktopStream::Plain)
    };

    let mut stream = match stream_res {
        Ok(stream) => stream,
        Err(err) => {
            let mut guard = slot.lock();
            guard.open_state = OpenState::Failed(err);
            return;
        }
    };

    let (Ok(peer_addr), Ok(local_addr)) =
        (stream.tcp_ref().peer_addr(), stream.tcp_ref().local_addr())
    else {
        let mut guard = slot.lock();
        guard.open_state = OpenState::Failed(SocketTransportError::Failed);
        return;
    };

    let _ = stream.tcp_ref().set_read_timeout(Some(WORKER_POLL_TIMEOUT));
    let _ = stream
        .tcp_ref()
        .set_write_timeout(Some(DEFAULT_WRITE_TIMEOUT));

    #[cfg(feature = "tls")]
    let tls_info = stream.is_tls().then(os_tls_security_info);
    #[cfg(not(feature = "tls"))]
    let tls_info = None;

    let tcp_ctl = stream.tcp_ref().try_clone().ok();
    {
        let mut guard = slot.lock();
        if guard.closed {
            return;
        }
        guard.open_state = OpenState::Connected(ConnectedMeta {
            peer_addr,
            local_addr,
            tls_info,
            tcp_ctl,
        });
    }

    let mut read_tmp = [0u8; WORKER_CHUNK_BYTES];
    let mut write_tmp = Vec::with_capacity(WORKER_CHUNK_BYTES);
    let mut tx_shutdown_done = false;

    loop {
        write_tmp.clear();
        let (do_flush, do_shutdown_tx, can_read) = {
            let mut guard = slot.lock();
            if guard.closed {
                break;
            }
            if guard.tx_err.is_none() && !guard.tx_buf.is_empty() {
                let take = guard.tx_buf.len().min(WORKER_CHUNK_BYTES);
                for _ in 0..take {
                    if let Some(b) = guard.tx_buf.pop_front() {
                        write_tmp.push(b);
                    }
                }
            }
            let do_flush = guard.flush_requested && guard.tx_buf.is_empty();
            let do_shutdown_tx = guard.shutdown_tx && !tx_shutdown_done && guard.tx_buf.is_empty();
            let can_read = !guard.shutdown_rx
                && !guard.rx_eof
                && guard.rx_err.is_none()
                && guard.rx_buf.len() < MAX_SOCKET_BUF_BYTES;
            if write_tmp.is_empty() && !do_flush && !do_shutdown_tx && !can_read {
                let _ = slot.wake.wait_timeout(guard, WORKER_POLL_TIMEOUT);
                continue;
            }
            (do_flush, do_shutdown_tx, can_read)
        };

        if !write_tmp.is_empty() {
            if let Err(err) = stream.write_all(&write_tmp) {
                let mut guard = slot.lock();
                guard.tx_err = Some(map_io_error(err));
                guard.flush_requested = false;
            }
        }
        if do_flush {
            let res = stream.flush();
            let mut guard = slot.lock();
            if let Err(err) = res {
                guard.tx_err = Some(map_io_error(err));
            }
            guard.flush_requested = false;
        }
        if do_shutdown_tx {
            let _ = stream.tcp_ref().shutdown(Shutdown::Write);
            tx_shutdown_done = true;
        }
        if can_read {
            let max_read = {
                let guard = slot.lock();
                MAX_SOCKET_BUF_BYTES
                    .saturating_sub(guard.rx_buf.len())
                    .min(read_tmp.len())
            };
            if max_read > 0 {
                match stream.read(&mut read_tmp[..max_read]) {
                    Ok(0) => {
                        let mut guard = slot.lock();
                        guard.rx_eof = true;
                    }
                    Ok(n) => {
                        let mut guard = slot.lock();
                        guard.rx_buf.extend(&read_tmp[..n]);
                    }
                    Err(err)
                        if matches!(
                            err.kind(),
                            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                        ) => {}
                    Err(err) => {
                        let mut guard = slot.lock();
                        if !guard.closed && !guard.shutdown_rx {
                            guard.rx_err = Some(map_io_error(err));
                        }
                    }
                }
            }
        }
    }
}

pub(super) fn connect_with_deadline(
    host: &str,
    port: u16,
    deadline: Instant,
) -> Result<TcpStream, SocketTransportError> {
    let mut addrs: Vec<SocketAddr> = (host, port)
        .to_socket_addrs()
        .map_err(|_| SocketTransportError::Failed)?
        .collect();
    if addrs.is_empty() {
        return Err(SocketTransportError::Failed);
    }
    // Prefer IPv4 before IPv6 so broken/blackholed IPv6 networks do not stall
    // every connection for several seconds before falling back.
    addrs.sort_by_key(|addr| addr.is_ipv6());
    let per_addr_cap = if addrs.len() > 1 {
        Duration::from_secs(2)
    } else {
        Duration::from_secs(10)
    };
    let mut last_err = SocketTransportError::Failed;
    for addr in addrs {
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            return Err(SocketTransportError::TimedOut);
        };
        if remaining.is_zero() {
            return Err(SocketTransportError::TimedOut);
        }
        let attempt_timeout = remaining.min(per_addr_cap);
        match TcpStream::connect_timeout(&addr, attempt_timeout) {
            Ok(stream) => {
                let _ = stream.set_nodelay(true);
                return Ok(stream);
            }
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
