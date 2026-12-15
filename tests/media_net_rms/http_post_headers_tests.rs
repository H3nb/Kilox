// SPDX-License-Identifier: GPL-3.0-only
//! Clean-room regression tests for host-neutral `HttpConnection` POST bodies,
//! request/response headers, JSR-118 state transitions, default-deny, and
//! mid-POST snapshot continuity.

use std::sync::{Arc, Mutex};

use kilox::{
    execution::{SchedulerRunStop, SchedulerStep, Value, MAX_RUN_STEPS},
    host::{HttpPermission, HttpRequest, HttpResponse, HttpTransport, HttpTransportError},
    session::{MidletLimits, MidletRuntime, MidletState},
    snapshot::crc32_ieee,
    surface::Surface,
};

const PROBE_CLASS: &[u8] = include_bytes!("../fixtures/compiled/HttpPostHeadersProbe.class");
const CLASS: &[u8] = b"net/HttpPostHeadersProbe";

fn build_stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for &(name, data) in entries {
        let offset = out.len() as u32;
        let crc = crc32_ieee(data);
        let len = data.len() as u32;
        let name_bytes = name.as_bytes();
        let name_len = name_bytes.len() as u16;
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }
    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn probe_jar(mode: &str) -> Vec<u8> {
    let manifest = format!(
        "Manifest-Version: 1.0\r\nMIDlet-1: HttpProbe, , net.HttpPostHeadersProbe\r\n\
         MicroEdition-Configuration: CLDC-1.1\r\nMicroEdition-Profile: MIDP-2.0\r\n\
         Probe-Mode: {mode}\r\n\r\n"
    );
    build_stored_zip(&[
        ("META-INF/MANIFEST.MF", manifest.as_bytes()),
        ("net/HttpPostHeadersProbe.class", PROBE_CLASS),
    ])
}

fn int_field(vm: &MidletRuntime, name: &[u8]) -> i32 {
    match vm
        .session()
        .scheduler()
        .static_field_for_class(CLASS, name, b"I")
    {
        Some(Value::Int(v)) => v,
        other => panic!("missing int field {name:?}: {other:?}"),
    }
}

fn run_to_complete(vm: &mut MidletRuntime) {
    for _ in 0..32 {
        match vm.run(MAX_RUN_STEPS).unwrap() {
            SchedulerRunStop::Complete | SchedulerRunStop::Quiescent => return,
            SchedulerRunStop::BudgetExhausted => {}
            other => panic!("unexpected stop: {other:?}"),
        }
    }
    panic!("probe did not complete");
}

#[derive(Clone, Default)]
struct RecordingHttpTransport {
    requests: Arc<Mutex<Vec<HttpRequest>>>,
}

impl HttpTransport for RecordingHttpTransport {
    fn permission(&self) -> HttpPermission {
        HttpPermission::Allowed
    }

    fn perform(&mut self, request: &HttpRequest) -> Result<HttpResponse, HttpTransportError> {
        self.requests.lock().unwrap().push(request.clone());
        match request.url.as_str() {
            "http://api.test/submit?v=2" => Ok(HttpResponse {
                status_code: Some(201),
                status_message: Some("Created".to_owned()),
                headers: vec![
                    (
                        "Content-Type".to_owned(),
                        "application/json; charset=utf-8".to_owned(),
                    ),
                    ("Content-Encoding".to_owned(), "gzip".to_owned()),
                    ("Content-Length".to_owned(), "9".to_owned()),
                    ("Set-Cookie".to_owned(), "a=1".to_owned()),
                    ("Set-Cookie".to_owned(), "b=2".to_owned()),
                    ("X-Rate-Limit".to_owned(), " 120 ".to_owned()),
                    ("X-Bad-Int".to_owned(), "not-a-num".to_owned()),
                    (
                        "Date".to_owned(),
                        "Sun, 06 Nov 1994 08:49:37 GMT".to_owned(),
                    ),
                    (
                        "Last-Modified".to_owned(),
                        "Sunday, 06-Nov-94 08:49:37 GMT".to_owned(),
                    ),
                    ("Expires".to_owned(), "Sun Nov  6 08:49:37 1994".to_owned()),
                    ("X-Bad-Date".to_owned(), "not-a-date".to_owned()),
                ],
                body: b"{\"ok\":1}\n".to_vec(),
                security: None,
            }),
            "http://api.test/head" => Ok(HttpResponse {
                status_code: Some(200),
                status_message: Some("OK".to_owned()),
                headers: vec![("Content-Length".to_owned(), "4096".to_owned())],
                body: Vec::new(),
                security: None,
            }),
            "http://api.test/head-nolen" => Ok(HttpResponse {
                status_code: Some(204),
                status_message: Some("No Content".to_owned()),
                headers: Vec::new(),
                body: Vec::new(),
                security: None,
            }),
            "http://api.test/snap-post" => Ok(HttpResponse {
                status_code: Some(200),
                status_message: Some("OK".to_owned()),
                headers: vec![("X-Echo".to_owned(), "ok".to_owned())],
                body: Vec::new(),
                security: None,
            }),
            _ => Ok(HttpResponse {
                status_code: Some(200),
                status_message: Some("OK".to_owned()),
                headers: Vec::new(),
                body: Vec::new(),
                security: None,
            }),
        }
    }
}

#[test]
fn http_post_and_get_type_are_default_deny_without_transport() {
    let jar = probe_jar("default-deny");
    let mut vm = MidletRuntime::new_from_package_with_limits(
        &jar,
        None,
        1,
        Surface::new(16, 16, 0).unwrap(),
        MidletLimits::frontend_defaults(),
    )
    .unwrap();
    run_to_complete(&mut vm);
    vm.request_start().unwrap();
    run_to_complete(&mut vm);
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(int_field(&vm, b"defaultDenyOk"), 1);
}

#[test]
fn http_post_headers_head_shorthands_and_state_guards_end_to_end() {
    let jar = probe_jar("full");
    let transport = RecordingHttpTransport::default();
    let recorded = Arc::clone(&transport.requests);
    let mut vm = MidletRuntime::new_from_package_with_limits(
        &jar,
        None,
        1,
        Surface::new(16, 16, 0).unwrap(),
        MidletLimits::frontend_defaults(),
    )
    .unwrap();
    vm.set_http_transport(transport);
    run_to_complete(&mut vm);
    vm.request_start().unwrap();
    run_to_complete(&mut vm);
    assert_eq!(vm.state(), Some(MidletState::Active));
    assert_eq!(int_field(&vm, b"postAndHeadersOk"), 1);
    assert_eq!(int_field(&vm, b"headAndShorthandOk"), 1);
    assert_eq!(int_field(&vm, b"stateGuardsOk"), 1);

    let reqs = recorded.lock().unwrap();
    // 1: submit POST, 2: head, 3: head-nolen, 4: direct-post, 5: direct-data, 6: guards POST
    assert_eq!(reqs.len(), 6);

    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].url, "http://api.test/submit?v=2");
    assert_eq!(
        reqs[0].headers,
        vec![
            ("X-Token".to_owned(), "second".to_owned()),
            (
                "Content-Type".to_owned(),
                "application/octet-stream".to_owned(),
            ),
        ]
    );
    // DataOutputStream.writeUTF("hi") => [0x00, 0x02, 'h', 'i'] + writeInt(0x01020304)
    assert_eq!(reqs[0].body, vec![0x00, 0x02, b'h', b'i', 1, 2, 3, 4]);

    assert_eq!(reqs[1].method, "HEAD");
    assert_eq!(reqs[2].method, "HEAD");

    assert_eq!(reqs[3].method, "POST");
    assert_eq!(reqs[3].url, "http://api.test/direct-post");
    assert_eq!(reqs[3].body, vec![10, 20, 30]);

    assert_eq!(reqs[4].method, "POST");
    assert_eq!(reqs[4].url, "http://api.test/direct-data");
    assert_eq!(reqs[4].body, vec![0x12, 0x34]);

    assert_eq!(reqs[5].method, "POST");
    assert_eq!(reqs[5].url, "http://api.test/guards");
    assert!(reqs[5].body.is_empty());
}

#[test]
fn http_post_buffered_body_and_headers_survive_snapshot_restore() {
    let jar = probe_jar("snapshot-post");
    let mut vm1 = MidletRuntime::new_from_package_with_limits(
        &jar,
        None,
        1,
        Surface::new(16, 16, 0).unwrap(),
        MidletLimits::frontend_defaults(),
    )
    .unwrap();
    run_to_complete(&mut vm1);
    vm1.request_start().unwrap();
    for _ in 0..50_000 {
        if int_field(&vm1, b"phase") == 1 {
            break;
        }
        assert!(matches!(
            vm1.step().unwrap(),
            SchedulerStep::Advanced { .. } | SchedulerStep::GarbageCollected { .. }
        ));
    }
    assert_eq!(int_field(&vm1, b"phase"), 1);
    let snap = vm1.save_snapshot().unwrap();

    let transport = RecordingHttpTransport::default();
    let recorded = Arc::clone(&transport.requests);
    let mut vm2 = MidletRuntime::new_from_package_with_limits(
        &jar,
        None,
        1,
        Surface::new(16, 16, 0).unwrap(),
        MidletLimits::frontend_defaults(),
    )
    .unwrap();
    vm2.set_http_transport(transport);
    vm2.restore_snapshot(&snap).unwrap();
    run_to_complete(&mut vm2);

    assert_eq!(int_field(&vm2, b"snapshotPostOk"), 1);
    let reqs = recorded.lock().unwrap();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].url, "http://api.test/snap-post");
    assert_eq!(
        reqs[0].headers,
        vec![("X-Snap".to_owned(), "yes".to_owned())]
    );
    assert_eq!(reqs[0].body, vec![1, 2, 3, 4, 5]);
}
