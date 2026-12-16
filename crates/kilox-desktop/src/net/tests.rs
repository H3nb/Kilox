// SPDX-License-Identifier: GPL-3.0-only
//! Loopback integration tests for desktop opt-in HTTP and socket transports.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;
use std::time::Duration;

use kilox::host::{
    HttpPermission, HttpPollResult, HttpRequest, HttpTransport, HttpTransportError,
    SocketOpenRequest, SocketOption, SocketPermission, SocketTransport, SocketTransportError,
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
    let open_deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        match transport.poll_open(handle) {
            Ok(()) => break,
            Err(SocketTransportError::WouldBlock) => {
                assert!(std::time::Instant::now() < open_deadline);
                thread::sleep(Duration::from_millis(2));
            }
            Err(other) => panic!("unexpected poll_open error: {other:?}"),
        }
    }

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
    while matches!(
        transport.flush(handle),
        Err(SocketTransportError::WouldBlock)
    ) {
        thread::sleep(Duration::from_millis(2));
    }

    let mut reply = [0u8; 32];
    let read = loop {
        match transport.read(handle, &mut reply) {
            Ok(n) => break n,
            Err(SocketTransportError::WouldBlock) => {
                assert!(std::time::Instant::now() < open_deadline);
                thread::sleep(Duration::from_millis(2));
            }
            Err(other) => panic!("unexpected read error: {other:?}"),
        }
    };
    assert_eq!(&reply[..read], b"kilox-tcp");

    transport.close(handle).expect("close");
    server.join().expect("server thread");
}

#[test]
fn desktop_http_transport_async_poll_and_forces_connection_close() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept");
        let mut req_buf = [0u8; 1024];
        let n = stream.read(&mut req_buf).expect("read request");
        let req_text = String::from_utf8_lossy(&req_buf[..n]).to_ascii_lowercase();
        assert!(req_text.contains("connection: close\r\n"));
        assert!(!req_text.contains("connection: keep-alive"));
        thread::sleep(Duration::from_millis(40));
        stream
            .write_all(b"HTTP/1.1 200 OK\r\n\r\nasync-ok")
            .expect("write response");
    });

    let mut transport = DesktopHttpTransport::new();
    assert!(transport.supports_async());
    let req = HttpRequest {
        method: "GET",
        url: format!("http://127.0.0.1:{}/async", addr.port()),
        headers: vec![("Connection".into(), "Keep-Alive".into())],
        body: Vec::new(),
        max_response_bytes: 1024,
        timeout: Duration::from_secs(5),
    };
    let start_time = std::time::Instant::now();
    let handle = transport.start(&req).expect("start async http");
    assert!(start_time.elapsed() < Duration::from_millis(25));
    assert_eq!(transport.poll(handle), HttpPollResult::Pending);

    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let response = loop {
        match transport.poll(handle) {
            HttpPollResult::Pending => {
                assert!(std::time::Instant::now() < deadline);
                thread::sleep(Duration::from_millis(5));
            }
            HttpPollResult::Ready(res) => break res.expect("async http response"),
            _ => panic!("unexpected poll variant"),
        }
    };
    assert_eq!(response.status_code, Some(200));
    assert_eq!(response.body, b"async-ok");
    server.join().expect("server thread");
}

#[test]
fn desktop_socket_transport_read_returns_would_block_without_blocking_idle_socket() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept");
        thread::sleep(Duration::from_millis(60));
        stream.write_all(b"late-packet").expect("write delayed");
    });

    let mut transport = DesktopSocketTransport::new();
    let handle = transport
        .open(&SocketOpenRequest {
            host: "127.0.0.1".to_owned(),
            port: addr.port(),
            timeout: Duration::from_secs(5),
            tls: false,
        })
        .expect("open socket");
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while matches!(
        transport.poll_open(handle),
        Err(SocketTransportError::WouldBlock)
    ) {
        assert!(std::time::Instant::now() < deadline);
        thread::sleep(Duration::from_millis(2));
    }

    let mut buf = [0u8; 32];
    let probe_start = std::time::Instant::now();
    assert_eq!(
        transport.read(handle, &mut buf),
        Err(SocketTransportError::WouldBlock)
    );
    assert!(probe_start.elapsed() < Duration::from_millis(25));

    let read = loop {
        match transport.read(handle, &mut buf) {
            Ok(n) => break n,
            Err(SocketTransportError::WouldBlock) => {
                assert!(std::time::Instant::now() < deadline);
                thread::sleep(Duration::from_millis(5));
            }
            Err(other) => panic!("unexpected read error: {other:?}"),
        }
    };
    assert_eq!(&buf[..read], b"late-packet");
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
