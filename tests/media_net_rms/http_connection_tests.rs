// SPDX-License-Identifier: GPL-3.0-only

use kilox::{
    execution::{SchedulerRunStop, SchedulerStep, SchedulerTerminalOutcome, Value},
    session::{HeadlessSession, HttpRequest, HttpResponse, HttpTransport, HttpTransportError},
    surface::Surface,
};
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};

const CLASS: &[u8] = b"HttpGetProof";

const BODY: &[u8] = &[0x11, 0x22, 0x33, 0x44, 0x55];

fn roots(method: &[u8]) -> [(&'static [u8], &[u8], &'static [u8]); 2] {
    [(CLASS, method, b"()I"), (CLASS, b"observer", b"()I")]
}

fn session(method: &[u8]) -> HeadlessSession {
    HeadlessSession::new(
        include_bytes!("../fixtures/midp-http-get-45_3.jar"),
        &roots(method),
        Surface::new(1, 1, 0).unwrap(),
    )
    .unwrap()
}

struct TestTransport {
    calls: Arc<AtomicUsize>,
    response: Result<HttpResponse, HttpTransportError>,
    expected_url: Option<&'static str>,
}

impl HttpTransport for TestTransport {
    fn perform(&mut self, request: &HttpRequest) -> Result<HttpResponse, HttpTransportError> {
        assert_eq!(request.method, "GET");
        assert_eq!(request.max_response_bytes, 1024 * 1024);
        assert_eq!(request.timeout, Duration::from_secs(10));
        if let Some(expected) = self.expected_url {
            assert_eq!(request.url, expected);
        }
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.response.clone()
    }
}

fn response(body: &[u8]) -> HttpResponse {
    HttpResponse {
        status_code: Some(200),
        status_message: Some("OK".to_owned()),
        headers: Vec::new(),
        body: body.to_vec(),
        security: None,
    }
}

fn transport(body: &[u8], expected_url: Option<&'static str>) -> (TestTransport, Arc<AtomicUsize>) {
    let calls = Arc::new(AtomicUsize::new(0));
    (
        TestTransport {
            calls: Arc::clone(&calls),
            response: Ok(response(body)),
            expected_url,
        },
        calls,
    )
}

fn assert_returned(vm: &HeadlessSession, expected: i32) {
    assert_eq!(
        vm.scheduler().thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(expected))
    );
}

#[test]
fn guest_open_get_response_and_stream_use_explicit_transport() {
    let mut vm = session(b"readBody");
    let (transport, calls) = transport(BODY, Some("http://example.test/data?x=1"));
    vm.set_http_transport(transport);
    assert_eq!(vm.run(20_000), SchedulerRunStop::Complete);
    assert_returned(&vm, 42);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn http_data_input_reads_primitives_and_guest_eof() {
    let mut vm = session(b"readDataBody");
    let (transport, calls) = transport(BODY, Some("http://example.test/data"));
    vm.set_http_transport(transport);
    assert_eq!(vm.run(20_000), SchedulerRunStop::Complete);
    assert_returned(&vm, 42);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn opening_and_reading_url_parts_do_not_issue_a_request() {
    let mut vm = session(b"setupDoesNotRequest");
    let (transport, calls) = transport(BODY, None);
    vm.set_http_transport(transport);
    assert_eq!(vm.run(20_000), SchedulerRunStop::Complete);
    assert_returned(&vm, 1);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn absent_transport_denies_http_and_invalid_protocol_or_mode_fails_early() {
    let mut denied = session(b"deniedWithoutTransport");
    assert_eq!(denied.run(20_000), SchedulerRunStop::Complete);
    assert_returned(&denied, 1);

    let mut protocol = session(b"rejectsOtherProtocols");
    assert_eq!(protocol.run(20_000), SchedulerRunStop::Complete);
    assert_returned(&protocol, 1);

    let mut mode = session(b"rejectsWriteMode");
    assert_eq!(mode.run(20_000), SchedulerRunStop::Complete);
    assert_returned(&mode, 1);
}

#[test]
fn response_body_over_limit_is_rejected_as_guest_io_failure() {
    let (transport, calls) = transport(&vec![0; 1024 * 1024 + 1], None);
    assert_guest_io_failure(transport, &calls);
}

#[test]
fn transport_owned_timeout_surfaces_as_guest_io_failure() {
    let (mut transport, calls) = transport(BODY, None);
    transport.response = Err(HttpTransportError::TimedOut);
    assert_guest_io_failure(transport, &calls);
}

fn assert_guest_io_failure(transport: TestTransport, calls: &AtomicUsize) {
    let mut vm = session(b"readBody");
    vm.set_http_transport(transport);
    assert_eq!(vm.run(20_000), SchedulerRunStop::Complete);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(matches!(
        vm.scheduler().thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Uncaught(_))
    ));
    let exception = vm.scheduler().thread_uncaught_exception(1).unwrap();
    assert_eq!(
        vm.scheduler().exception_class_name(exception),
        Some("java.io.IOException")
    );
}

fn with_a_partially_read_response() -> HeadlessSession {
    let mut vm = session(b"checkpointedRead");
    let (transport, calls) = transport(BODY, Some("http://example.test/checkpoint"));
    vm.set_http_transport(transport);
    for _ in 0..20_000 {
        if vm.scheduler().static_field(b"phase", b"I") == Some(Value::Int(1)) {
            break;
        }
        assert!(matches!(
            vm.step(),
            SchedulerStep::Advanced { .. } | SchedulerStep::GarbageCollected { .. }
        ));
    }
    assert_eq!(
        vm.scheduler().static_field(b"phase", b"I"),
        Some(Value::Int(1))
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    vm
}

#[test]
fn buffered_body_completes_without_reissuing_the_request() {
    let mut vm = with_a_partially_read_response();
    let (poisoned, calls) = transport(&[0x99, 0x98, 0x97, 0x96, 0x95], None);
    vm.set_http_transport(poisoned);
    assert_eq!(vm.run(20_000), SchedulerRunStop::Complete);
    assert_returned(&vm, BODY.iter().map(|byte| i32::from(*byte)).sum());
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}
