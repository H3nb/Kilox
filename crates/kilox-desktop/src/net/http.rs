// SPDX-License-Identifier: GPL-3.0-only
//! Opt-in desktop `HttpTransport` implementation over `std::net::TcpStream` (HTTP/1.1).

use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use kilox::host::{
    HttpPermission, HttpPollResult, HttpRequest, HttpRequestHandle, HttpResponse, HttpTransport,
    HttpTransportError, TlsSecurityInfo,
};

#[cfg(feature = "tls")]
use super::socket::{connect_tls_with_deadline, os_tls_security_info};
use super::socket::{connect_with_deadline, DesktopStream};

const MAX_HEADER_BYTES: usize = 32 * 1024;
const MAX_RESPONSE_HEADERS: usize = 128;
const MAX_CHUNK_LINE_BYTES: usize = 128;
const MAX_IN_FLIGHT_HTTP: usize = 32;

/// Bounded desktop HTTP/1.1 transport (`http://` and `https://`) with non-blocking background execution.
#[derive(Debug)]
pub struct DesktopHttpTransport {
    next_id: u64,
    in_flight: BTreeMap<HttpRequestHandle, Receiver<Result<HttpResponse, HttpTransportError>>>,
}

impl Default for DesktopHttpTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl DesktopHttpTransport {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            in_flight: BTreeMap::new(),
        }
    }
}

impl HttpTransport for DesktopHttpTransport {
    fn permission(&self) -> HttpPermission {
        HttpPermission::Allowed
    }

    fn supports_https(&self) -> bool {
        cfg!(feature = "tls")
    }

    fn supports_async(&self) -> bool {
        true
    }

    fn perform(&mut self, request: &HttpRequest) -> Result<HttpResponse, HttpTransportError> {
        perform_blocking(request)
    }

    fn start(&mut self, request: &HttpRequest) -> Result<HttpRequestHandle, HttpTransportError> {
        if self.in_flight.len() >= MAX_IN_FLIGHT_HTTP {
            return Err(HttpTransportError::Failed);
        }
        let handle = HttpRequestHandle(self.next_id);
        self.next_id = self.next_id.saturating_add(1).max(1);
        let owned_request = request.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("kilox-http".into())
            .spawn(move || {
                let _ = tx.send(perform_blocking(&owned_request));
            })
            .map_err(|_| HttpTransportError::Failed)?;
        self.in_flight.insert(handle, rx);
        Ok(handle)
    }

    fn poll(&mut self, handle: HttpRequestHandle) -> HttpPollResult {
        let Some(rx) = self.in_flight.get(&handle) else {
            return HttpPollResult::Ready(Err(HttpTransportError::Failed));
        };
        match rx.try_recv() {
            Err(TryRecvError::Empty) => HttpPollResult::Pending,
            Ok(result) => {
                self.in_flight.remove(&handle);
                HttpPollResult::Ready(result)
            }
            Err(TryRecvError::Disconnected) => {
                self.in_flight.remove(&handle);
                HttpPollResult::Ready(Err(HttpTransportError::Failed))
            }
        }
    }

    fn cancel(&mut self, handle: HttpRequestHandle) {
        self.in_flight.remove(&handle);
    }
}

fn perform_blocking(request: &HttpRequest) -> Result<HttpResponse, HttpTransportError> {
    let target = parse_http_target(&request.url).ok_or(HttpTransportError::Failed)?;
    let deadline = Instant::now() + request.timeout;
    let (mut stream, security) = if target.is_https {
        #[cfg(feature = "tls")]
        {
            let tls = connect_tls_with_deadline(&target.host, target.port, deadline)
                .map_err(map_socket_open_error)?;
            (tls, Some(os_tls_security_info()))
        }
        #[cfg(not(feature = "tls"))]
        {
            let _ = deadline;
            return Err(HttpTransportError::Failed);
        }
    } else {
        let tcp = connect_with_deadline(&target.host, target.port, deadline)
            .map_err(map_socket_open_error)?;
        (DesktopStream::Plain(tcp), None)
    };
    let raw_req = build_http_request(request, &target)?;
    write_all_with_deadline(&mut stream, &raw_req, deadline)?;
    let mut reader = DeadlineReader::new(&mut stream, deadline);
    read_http_response(
        &mut reader,
        request.method,
        request.max_response_bytes,
        security,
    )
}

struct HttpTarget {
    is_https: bool,
    host: String,
    port: u16,
    host_header: String,
    path_and_query: String,
}

fn parse_http_target(url: &str) -> Option<HttpTarget> {
    let url = url.split('#').next().unwrap_or(url);
    let (is_https, default_port, rest) = if let Some(rest) = strip_prefix_ascii_ci(url, "http://") {
        (false, 80u16, rest)
    } else {
        let rest = strip_prefix_ascii_ci(url, "https://")?;
        (true, 443u16, rest)
    };
    let authority_end = rest.find(['/', '?']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let (host, port, host_header) = if let Some(bracketed) = authority.strip_prefix('[') {
        let end = bracketed.find(']')?;
        let host = bracketed[..end].to_owned();
        let suffix = &bracketed[end + 1..];
        let port = if suffix.is_empty() {
            default_port
        } else {
            suffix.strip_prefix(':')?.parse::<u16>().ok()?
        };
        let header = if port == default_port {
            format!("[{host}]")
        } else {
            format!("[{host}]:{port}")
        };
        (host, port, header)
    } else if let Some((host, port_str)) = authority.rsplit_once(':') {
        let port = port_str.parse::<u16>().ok()?;
        let header = if port == default_port {
            host.to_owned()
        } else {
            format!("{host}:{port}")
        };
        (host.to_owned(), port, header)
    } else {
        (authority.to_owned(), default_port, authority.to_owned())
    };
    if host.is_empty() || port == 0 {
        return None;
    }
    let tail = &rest[authority_end..];
    let path_and_query = if tail.is_empty() {
        "/".to_owned()
    } else if tail.starts_with('?') {
        format!("/{tail}")
    } else {
        tail.to_owned()
    };
    Some(HttpTarget {
        is_https,
        host,
        port,
        host_header,
        path_and_query,
    })
}

fn strip_prefix_ascii_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &s[prefix.len()..])
}

fn build_http_request(
    request: &HttpRequest,
    target: &HttpTarget,
) -> Result<Vec<u8>, HttpTransportError> {
    if request.method.contains(['\r', '\n']) || target.path_and_query.contains(['\r', '\n']) {
        return Err(HttpTransportError::Failed);
    }
    let mut has_host = false;
    let mut has_content_length = false;
    for (name, value) in &request.headers {
        if name.contains(['\r', '\n', ':']) || value.contains(['\r', '\n']) {
            return Err(HttpTransportError::Failed);
        }
        if name.eq_ignore_ascii_case("host") {
            has_host = true;
        } else if name.eq_ignore_ascii_case("content-length") {
            has_content_length = true;
        }
    }
    let mut out = Vec::with_capacity(256 + request.body.len());
    let _ = write!(
        out,
        "{} {} HTTP/1.1\r\n",
        request.method, target.path_and_query
    );
    if !has_host {
        let _ = write!(out, "Host: {}\r\n", target.host_header);
    }
    // One-shot connections must always close so servers without Content-Length do not stall keep-alive.
    out.extend_from_slice(b"Connection: close\r\n");
    if (!request.body.is_empty() || request.method.eq_ignore_ascii_case("POST"))
        && !has_content_length
    {
        let _ = write!(out, "Content-Length: {}\r\n", request.body.len());
    }
    for (name, value) in &request.headers {
        if name.eq_ignore_ascii_case("connection") {
            continue;
        }
        let _ = write!(out, "{name}: {value}\r\n");
    }
    out.extend_from_slice(b"\r\n");
    out.extend_from_slice(&request.body);
    Ok(out)
}

fn write_all_with_deadline(
    stream: &mut DesktopStream,
    data: &[u8],
    deadline: Instant,
) -> Result<(), HttpTransportError> {
    let mut offset = 0;
    while offset < data.len() {
        let rem = remaining_timeout(deadline)?;
        stream
            .tcp_ref()
            .set_write_timeout(Some(rem))
            .map_err(|_| HttpTransportError::Failed)?;
        match stream.write(&data[offset..]) {
            Ok(0) => return Err(HttpTransportError::Failed),
            Ok(n) => offset += n,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(map_io_err(err)),
        }
    }
    let _ = stream.flush();
    Ok(())
}

struct DeadlineReader<'a> {
    stream: &'a mut DesktopStream,
    deadline: Instant,
    buf: Vec<u8>,
    pos: usize,
}

impl<'a> DeadlineReader<'a> {
    fn new(stream: &'a mut DesktopStream, deadline: Instant) -> Self {
        Self {
            stream,
            deadline,
            buf: Vec::new(),
            pos: 0,
        }
    }

    fn fill_more(&mut self) -> Result<usize, HttpTransportError> {
        let rem = remaining_timeout(self.deadline)?;
        self.stream
            .tcp_ref()
            .set_read_timeout(Some(rem))
            .map_err(|_| HttpTransportError::Failed)?;
        let mut chunk = [0u8; 4096];
        loop {
            match self.stream.read(&mut chunk) {
                Ok(n) => {
                    self.buf.extend_from_slice(&chunk[..n]);
                    return Ok(n);
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(err) => return Err(map_io_err(err)),
            }
        }
    }

    fn read_header_block(&mut self) -> Result<Vec<u8>, HttpTransportError> {
        loop {
            if let Some(idx) = find_subslice(&self.buf[self.pos..], b"\r\n\r\n") {
                let end = self.pos + idx;
                let block = self.buf[self.pos..end].to_vec();
                self.pos = end + 4;
                return Ok(block);
            }
            if self.buf.len().saturating_sub(self.pos) > MAX_HEADER_BYTES {
                return Err(HttpTransportError::Failed);
            }
            if self.fill_more()? == 0 {
                return Err(HttpTransportError::Failed);
            }
        }
    }

    fn read_exact_bounded(
        &mut self,
        len: usize,
        out: &mut Vec<u8>,
    ) -> Result<(), HttpTransportError> {
        while self.buf.len().saturating_sub(self.pos) < len {
            if self.fill_more()? == 0 {
                return Err(HttpTransportError::Failed);
            }
        }
        out.extend_from_slice(&self.buf[self.pos..self.pos + len]);
        self.pos += len;
        self.compact();
        Ok(())
    }

    fn read_to_end_bounded(&mut self, max_bytes: usize) -> Result<Vec<u8>, HttpTransportError> {
        let mut out = Vec::new();
        loop {
            let avail = &self.buf[self.pos..];
            if out.len().saturating_add(avail.len()) > max_bytes {
                return Err(HttpTransportError::Failed);
            }
            out.extend_from_slice(avail);
            self.buf.clear();
            self.pos = 0;
            if self.fill_more()? == 0 {
                return Ok(out);
            }
        }
    }

    fn read_line_crlf(&mut self, max_len: usize) -> Result<Vec<u8>, HttpTransportError> {
        loop {
            if let Some(idx) = find_subslice(&self.buf[self.pos..], b"\r\n") {
                if idx > max_len {
                    return Err(HttpTransportError::Failed);
                }
                let line = self.buf[self.pos..self.pos + idx].to_vec();
                self.pos += idx + 2;
                self.compact();
                return Ok(line);
            }
            if self.buf.len().saturating_sub(self.pos) > max_len + 2 {
                return Err(HttpTransportError::Failed);
            }
            if self.fill_more()? == 0 {
                return Err(HttpTransportError::Failed);
            }
        }
    }

    fn compact(&mut self) {
        if self.pos > 0 && self.pos >= self.buf.len() / 2 {
            self.buf.drain(..self.pos);
            self.pos = 0;
        }
    }
}

fn read_http_response(
    reader: &mut DeadlineReader<'_>,
    method: &str,
    max_response_bytes: usize,
    security: Option<TlsSecurityInfo>,
) -> Result<HttpResponse, HttpTransportError> {
    let header_block = reader.read_header_block()?;
    let header_text = String::from_utf8_lossy(&header_block);
    let mut lines = header_text.split("\r\n");
    let status_line = lines.next().ok_or(HttpTransportError::Failed)?;
    let (status_code, status_message) = parse_status_line(status_line);
    let mut headers = Vec::new();
    let mut is_chunked = false;
    let mut content_length: Option<usize> = None;

    for line in lines {
        if line.is_empty() {
            continue;
        }
        if headers.len() >= MAX_RESPONSE_HEADERS {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            let name = name.trim().to_owned();
            let value = value.trim().to_owned();
            if name.eq_ignore_ascii_case("transfer-encoding")
                && value.to_ascii_lowercase().contains("chunked")
            {
                is_chunked = true;
            } else if name.eq_ignore_ascii_case("content-length") {
                if let Ok(len) = value.parse::<usize>() {
                    content_length = Some(len);
                }
            }
            headers.push((name, value));
        }
    }

    let no_body =
        method.eq_ignore_ascii_case("HEAD") || matches!(status_code, Some(100..=199 | 204 | 304));
    let body = if no_body {
        Vec::new()
    } else if is_chunked {
        read_chunked_body(reader, max_response_bytes)?
    } else if let Some(len) = content_length {
        if len > max_response_bytes {
            return Err(HttpTransportError::Failed);
        }
        let mut out = Vec::with_capacity(len.min(64 * 1024));
        reader.read_exact_bounded(len, &mut out)?;
        out
    } else {
        reader.read_to_end_bounded(max_response_bytes)?
    };

    Ok(HttpResponse {
        status_code,
        status_message,
        headers,
        body,
        security,
    })
}

fn read_chunked_body(
    reader: &mut DeadlineReader<'_>,
    max_bytes: usize,
) -> Result<Vec<u8>, HttpTransportError> {
    let mut out = Vec::new();
    loop {
        let line = reader.read_line_crlf(MAX_CHUNK_LINE_BYTES)?;
        let line_str = std::str::from_utf8(&line).map_err(|_| HttpTransportError::Failed)?;
        let size_hex = line_str.split(';').next().unwrap_or("").trim();
        let chunk_len =
            usize::from_str_radix(size_hex, 16).map_err(|_| HttpTransportError::Failed)?;
        if chunk_len == 0 {
            // Drain optional trailing headers until empty line.
            loop {
                let trailer = reader.read_line_crlf(MAX_HEADER_BYTES)?;
                if trailer.is_empty() {
                    break;
                }
            }
            return Ok(out);
        }
        if out.len().saturating_add(chunk_len) > max_bytes {
            return Err(HttpTransportError::Failed);
        }
        reader.read_exact_bounded(chunk_len, &mut out)?;
        let crlf = reader.read_line_crlf(0)?;
        if !crlf.is_empty() {
            return Err(HttpTransportError::Failed);
        }
    }
}

fn parse_status_line(line: &str) -> (Option<u16>, Option<String>) {
    let Some(rest) = line.strip_prefix("HTTP/") else {
        return (None, None);
    };
    let mut parts = rest.splitn(3, ' ');
    let _version = parts.next();
    let code = parts.next().and_then(|s| s.parse::<u16>().ok());
    let msg = parts
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    (code, msg)
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn remaining_timeout(deadline: Instant) -> Result<Duration, HttpTransportError> {
    match deadline.checked_duration_since(Instant::now()) {
        Some(rem) if !rem.is_zero() => Ok(rem),
        _ => Err(HttpTransportError::TimedOut),
    }
}

fn map_io_err(err: io::Error) -> HttpTransportError {
    match err.kind() {
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => HttpTransportError::TimedOut,
        _ => HttpTransportError::Failed,
    }
}

fn map_socket_open_error(err: kilox::host::SocketTransportError) -> HttpTransportError {
    match err {
        kilox::host::SocketTransportError::Denied => HttpTransportError::Denied,
        kilox::host::SocketTransportError::TimedOut => HttpTransportError::TimedOut,
        _ => HttpTransportError::Failed,
    }
}
