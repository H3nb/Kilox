// SPDX-License-Identifier: MPL-2.0
use kilox_ffi::{
    EngineConfig, HostEvent, KiloxEngine, PlatformRequestDisposition::*, PlatformRequestError,
};

#[test]
fn platform_events_preserve_decisions_cancel_and_reissue_after_restore() {
    let mut e = KiloxEngine::prepare_runtime_for_class(
        include_bytes!("../../../tests/fixtures/platform-request-48_0.jar"),
        b"PlatformRequestMidlet",
        16,
        24,
        EngineConfig::default(),
    )
    .unwrap();
    e.queue_platform_requests(|url| {
        let url = String::from_utf16_lossy(url);
        if url.starts_with("http:") {
            Some(Concurrent)
        } else if url.starts_with("unsupported:") {
            None
        } else {
            Some(AfterMidletExit)
        }
    });
    let mut out = Vec::new();
    e.set_boot_budget(1);
    for _ in 0..1000 {
        e.advance(0).unwrap();
        e.drain_events(&mut out);
        if !e.is_booting() {
            break;
        }
    }
    assert!(!e.is_booting());
    assert!(out
        .iter()
        .any(|e| matches!(e, HostEvent::CancelPlatformRequests)));
    let requests: Vec<_> = out
        .iter()
        .filter_map(|e| {
            if let HostEvent::PlatformRequest { ticket, request } = e {
                Some((*ticket, request.disposition))
            } else {
                None
            }
        })
        .collect();
    assert_eq!(
        requests.iter().map(|x| x.1).collect::<Vec<_>>(),
        [
            Concurrent,
            AfterMidletExit,
            AfterMidletExit,
            Concurrent,
            Concurrent
        ]
    );
    assert_eq!(
        e.respond_platform_request(requests[1].0, false),
        Err(PlatformRequestError::StaleRequest)
    );
    let ticket = requests[2].0;
    assert_eq!(
        e.respond_platform_request(ticket, true),
        Err(PlatformRequestError::MidletNotExited)
    );
    let saved = e.save_state().unwrap();
    out.clear();
    e.drain_events(&mut out);
    assert!(out.is_empty());
    e.load_state(&saved).unwrap();
    assert_eq!(
        e.respond_platform_request(ticket, false),
        Err(PlatformRequestError::StaleRequest)
    );
    e.drain_events(&mut out);
    assert!(matches!(out[0], HostEvent::Restored));
    let HostEvent::PlatformRequest { ticket, .. } = out[1] else {
        panic!()
    };
    e.request_midlet_destroy(true).unwrap();
    e.advance(0).unwrap();
    let request = e.respond_platform_request(ticket, true).unwrap().unwrap();
    assert_eq!(
        String::from_utf16_lossy(&request.url),
        "https://fixture.invalid/latest"
    );
    assert!(e.pending_platform_request().is_none());
}

fn pending() -> (KiloxEngine, kilox_ffi::PlatformTicket) {
    let mut e = KiloxEngine::prepare_runtime_for_class(
        include_bytes!("../../../tests/fixtures/platform-request-48_0.jar"),
        b"PlatformRequestMidlet",
        16,
        24,
        EngineConfig::default(),
    )
    .unwrap();
    e.queue_platform_requests(|_| Some(AfterMidletExit));
    e.advance(0).unwrap();
    let mut events = Vec::new();
    e.drain_events(&mut events);
    let ticket = events
        .into_iter()
        .find_map(|event| match event {
            HostEvent::PlatformRequest { ticket, .. } => Some(ticket),
            _ => None,
        })
        .unwrap();
    (e, ticket)
}

#[test]
fn cross_owner_platform_responses_preserve_pending_request() {
    let (mut a, old) = pending();
    let (mut b, current) = pending();
    assert_eq!(a.save_state().unwrap(), b.save_state().unwrap());
    let saved = b.save_state().unwrap();
    let request = b.pending_platform_request().unwrap().clone();
    drop(a);
    assert_eq!(
        b.respond_platform_request(old, false),
        Err(PlatformRequestError::StaleRequest)
    );
    assert_eq!(b.pending_platform_request(), Some(&request));
    assert!(b.load_state(&[0]).is_err());
    assert_eq!(b.respond_platform_request(current, false), Ok(None));
    assert!(b.pending_platform_request().is_none());
    b.load_state(&saved).unwrap();
    assert_eq!(
        b.acknowledge_platform_request(request.sequence, false),
        Err(PlatformRequestError::StaleRequest)
    );
    assert_eq!(b.pending_platform_request(), Some(&request));
    let fresh = b.pending_platform_ticket().unwrap();
    assert_eq!(b.respond_platform_request(fresh, false), Ok(None));
    assert!(b.respond_platform_request(fresh, false).is_err());
}

#[test]
fn cross_owner_text_never_edits_or_cancels_another_prompt() {
    let open = || {
        let mut e = KiloxEngine::create_runtime(
            include_bytes!("../../../tests/fixtures/lcdui-widgets-48_0.jar"),
            None,
            120,
            120,
        )
        .unwrap();
        let id = e.open_text_input(&e.text_input(0).unwrap()).unwrap();
        (e, id)
    };
    let (a, old) = open();
    let (mut b, current) = open();
    assert!(!b.submit_text_input(old, Some("456")).unwrap());
    drop(a);
    let (mut c, replacement) = open();
    assert!(!c.submit_text_input(old, None).unwrap());
    assert!(c.submit_text_input(replacement, None).unwrap());
    assert_eq!(b.text_input(0).unwrap().initial_text.as_deref(), Some("A"));
    assert!(b.load_state(&[0]).is_err());
    assert!(b.submit_text_input(current, Some("123")).unwrap());
    assert_eq!(
        b.text_input(0).unwrap().initial_text.as_deref(),
        Some("123")
    );
}
