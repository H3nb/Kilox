// SPDX-License-Identifier: GPL-3.0-only
//! Loopback integration tests for desktop opt-in HTTP and socket transports.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;
use std::time::Duration;

use kilox::host::{
    HttpPermission, HttpRequest, HttpTransport, HttpTransportError, SocketOpenRequest,
    SocketOption, SocketPermission, SocketTransport,
};

use super::{DesktopHttpTransport, DesktopSocketTransport};

#[test]
fn http_get_and_post_roundtrip_over_loopback() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");
    let server = thread::spawn(move || {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut buf = [0u8; 2048];
            let n = stream.read(&mut buf).expect("read req");
            let req = String::from_utf8_lossy(&buf[..n]);
            let body = if req.starts_with("POST ") {
                let payload = req.split("\r\n\r\n").nth(1).unwrap_or("");
                format!("echo:{payload}")
            } else {
                "hello-get".to_owned()
            };
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\r\n{}",
                body.len(),
                body
            );
            stream.write_all(resp.as_bytes()).expect("write resp");
        }
    });

    let mut transport = DesktopHttpTransport::new();
    assert_eq!(transport.permission(), HttpPermission::Allowed);

    let get_resp = transport
        .perform(&HttpRequest {
            method: "GET",
            url: format!("http://{addr}/test?a=1"),
            headers: vec![("X-Client".to_owned(), "Kilox".to_owned())],
            body: Vec::new(),
            max_response_bytes: 1024,
            timeout: Duration::from_secs(5),
        })
        .expect("GET succeeds");
    assert_eq!(get_resp.status_code, Some(200));
    assert_eq!(get_resp.status_message.as_deref(), Some("OK"));
    assert_eq!(get_resp.body, b"hello-get");

    let post_resp = transport
        .perform(&HttpRequest {
            method: "POST",
            url: format!("http://{addr}/submit"),
            headers: Vec::new(),
            body: b"ping=1".to_vec(),
            max_response_bytes: 1024,
            timeout: Duration::from_secs(5),
        })
        .expect("POST succeeds");
    assert_eq!(post_resp.status_code, Some(200));
    assert_eq!(post_resp.body, b"echo:ping=1");

    server.join().expect("server thread");
}

#[test]
fn http_chunked_response_and_size_cap_enforced() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");
    let server = thread::spawn(move || {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf);
            let resp = concat!(
                "HTTP/1.1 200 OK\r\n",
                "Transfer-Encoding: chunked\r\n\r\n",
                "5\r\nhello\r\n",
                "6\r\n world\r\n",
                "0\r\n\r\n"
            );
            stream.write_all(resp.as_bytes()).expect("write chunked");
        }
    });

    let mut transport = DesktopHttpTransport::new();
    let ok = transport
        .perform(&HttpRequest {
            method: "GET",
            url: format!("http://{addr}/chunked"),
            headers: Vec::new(),
            body: Vec::new(),
            max_response_bytes: 64,
            timeout: Duration::from_secs(5),
        })
        .expect("chunked succeeds");
    assert_eq!(ok.body, b"hello world");

    let capped = transport.perform(&HttpRequest {
        method: "GET",
        url: format!("http://{addr}/chunked"),
        headers: Vec::new(),
        body: Vec::new(),
        max_response_bytes: 8,
        timeout: Duration::from_secs(5),
    });
    assert_eq!(capped, Err(HttpTransportError::Failed));

    server.join().expect("server thread");
}

#[test]
fn socket_roundtrip_options_and_addresses_over_loopback() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept");
        let mut buf = [0u8; 64];
        let n = stream.read(&mut buf).expect("read");
        stream.write_all(&buf[..n]).expect("echo");
    });

    let mut transport = DesktopSocketTransport::new();
    assert_eq!(transport.permission(), SocketPermission::Allowed);

    let handle = transport
        .open(&SocketOpenRequest {
            host: "127.0.0.1".to_owned(),
            port: addr.port(),
            timeout: Duration::from_secs(5),
            tls: false,
        })
        .expect("open socket");

    assert_eq!(transport.remote_address(handle).as_deref(), Ok("127.0.0.1"));
    assert_eq!(transport.remote_port(handle), Ok(addr.port()));
    assert_eq!(transport.local_address(handle).as_deref(), Ok("127.0.0.1"));
    assert!(transport.local_port(handle).expect("local port") > 0);

    transport
        .set_option(handle, SocketOption::Delay, 0)
        .expect("set nodelay");
    assert_eq!(
        transport.get_option(handle, SocketOption::Delay),
        Ok(Some(0))
    );

    let written = transport.write(handle, b"kilox-tcp").expect("write");
    assert_eq!(written, 9);
    transport.flush(handle).expect("flush");

    let mut reply = [0u8; 32];
    let read = transport.read(handle, &mut reply).expect("read");
    assert_eq!(&reply[..read], b"kilox-tcp");

    transport.close(handle).expect("close");
    server.join().expect("server thread");
}

#[test]
fn tls_capability_flags_match_feature_configuration() {
    let http = DesktopHttpTransport::new();
    let sock = DesktopSocketTransport::new();
    assert_eq!(http.supports_https(), cfg!(feature = "tls"));
    assert_eq!(sock.supports_tls(), cfg!(feature = "tls"));
}
