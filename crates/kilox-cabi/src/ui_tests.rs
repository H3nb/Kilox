// SPDX-License-Identifier: MPL-2.0
use super::events::*;
use super::{tick::*, ui::*, *};
use std::{
    mem::size_of,
    ptr::{null, null_mut},
};

#[allow(unsafe_code)]
fn start(jar: &[u8], flags: u32) -> *mut Engine {
    let c = Config {
        size: size_of::<Config>() as u32,
        width: 120,
        height: 120,
        midlet_number: 1,
        audio_rate_hz: 0,
        flags,
        initial_epoch_ms: 0,
        locale: null(),
        locale_len: 0,
    };
    let mut p = null_mut();
    // SAFETY: owner passes initialized storage and live fixture bytes.
    unsafe {
        assert_eq!(
            kilox_engine_create(
                VERSION,
                &c,
                jar.as_ptr(),
                jar.len(),
                null(),
                0,
                &mut p,
                null_mut()
            ),
            OK
        );
        assert_eq!(
            Engine::run(p, |e| e.advance(0).map(|_| ()).map_err(classify)),
            Ok(())
        );
    }
    p
}
#[test]
#[allow(unsafe_code)]
fn screen_owner_revision_and_touch() {
    let jar = include_bytes!("../../../tests/fixtures/lcdui-form-command-48_0.jar");
    let mut a = start(jar, 0x300);
    let mut b = start(jar, 0x300);
    let mut screen = Screen {
        size: size_of::<Screen>() as u32,
        ..Default::default()
    };
    let mut view = null_mut();
    let mut cmd = Command {
        size: size_of::<Command>() as u32,
        ..Default::default()
    };
    // SAFETY: unique handle slots and disjoint outputs. Borrow only while view lives.
    unsafe {
        assert_eq!(kilox_engine_ui(a, &mut view, &mut screen), OK);
        assert_eq!(screen.kind, 2);
        assert_eq!(kilox_ui_command(view, 0, &mut cmd), OK);
        assert_eq!(
            std::slice::from_raw_parts(cmd.label, cmd.label_len),
            b"Apply"
        );
        assert_eq!(kilox_engine_activate(b, view, 0, null_mut()), INVALID_STATE);
        assert_eq!(kilox_engine_activate(a, view, 0, null_mut()), OK);
        (*a).value.advance(0).unwrap();
        assert_eq!(kilox_engine_activate(a, view, 0, null_mut()), INVALID_STATE);
        assert_eq!(kilox_engine_pointer(b, 1, 5, 6, 1), OK);
        assert_eq!(kilox_engine_pointer(b, 1, 6, 7, 2), OK);
        assert_eq!(kilox_engine_pointer(b, 1, 6, 7, 3), OK);
        assert_eq!(kilox_engine_destroy(&mut a), OK);
        assert_eq!(kilox_engine_destroy(&mut b), OK);
        assert_eq!(kilox_ui_destroy(&mut view), OK);
    }
}
#[test]
#[allow(unsafe_code)]
fn text_request_validates_utf8_length_and_identity() {
    let mut p = start(
        include_bytes!("../../../tests/fixtures/lcdui-widgets-48_0.jar"),
        0,
    );
    let mut view = null_mut();
    let mut screen = Screen {
        size: size_of::<Screen>() as u32,
        ..Default::default()
    };
    let mut field = Field {
        size: size_of::<Field>() as u32,
        ..Default::default()
    };
    let mut id = 0;
    // SAFETY: exclusive owner, separate initialized outputs. All buffers live for calls.
    unsafe {
        assert_eq!(kilox_engine_ui(p, &mut view, &mut screen), OK);
        assert!(screen.fields > 0);
        assert_eq!(kilox_ui_field(view, 0, &mut field), OK);
        assert_eq!(
            std::slice::from_raw_parts(field.initial, field.initial_len),
            b"A"
        );
        assert_eq!(kilox_engine_open_text(p, view, 0, &mut id), OK);
        assert_eq!(kilox_ui_destroy(&mut view), OK);
        let mut other = start(
            include_bytes!("../../../tests/fixtures/lcdui-widgets-48_0.jar"),
            0,
        );
        let mut foreign = 0;
        assert_eq!(kilox_engine_ui(other, &mut view, &mut screen), OK);
        assert_eq!(kilox_engine_open_text(other, view, 0, &mut foreign), OK);
        assert_eq!(kilox_ui_destroy(&mut view), OK);
        assert_eq!(kilox_engine_destroy(&mut other), OK);
        assert_eq!(
            kilox_engine_submit_text(p, foreign, null(), 0, null_mut()),
            INVALID_STATE
        );
        let mut batch = null_mut();
        let mut count = 0;
        let mut event = Event {
            size: size_of::<Event>() as u32,
            ..Default::default()
        };
        assert_eq!(kilox_engine_drain_events(p, &mut batch, &mut count), OK);
        assert_eq!(count, 1);
        assert_eq!(kilox_events_get(batch, 0, &mut event), OK);
        assert_eq!((event.kind, event.request_id), (1, id));
        assert_eq!(
            kilox_engine_submit_text(p, id + 1, null(), 0, null_mut()),
            INVALID_STATE
        );
        assert_eq!(
            kilox_engine_submit_text(p, id, [255].as_ptr(), 1, null_mut()),
            INVALID_INPUT
        );
        assert_ne!(
            kilox_engine_submit_text(p, id, b"1234567".as_ptr(), 7, null_mut()),
            OK
        );
        assert_eq!(
            kilox_engine_submit_text(p, id, b"123".as_ptr(), 3, null_mut()),
            OK
        );
        assert_eq!(
            kilox_engine_submit_text(p, id, null(), 0, null_mut()),
            INVALID_STATE
        );
        assert_eq!(
            (*p).value.text_input(0).unwrap().initial_text.as_deref(),
            Some("123")
        );
        assert_eq!(kilox_engine_drain_events(p, &mut batch, &mut count), OK);
        assert_eq!(kilox_events_get(batch, 0, &mut event), OK);
        assert_eq!((event.kind, event.request_id), (2, id));
        assert_eq!(kilox_engine_drain_events(p, &mut batch, &mut count), OK);
        assert_eq!(count, 0);
        assert_eq!(kilox_events_get(batch, 0, &mut event), BAD_ARGUMENT);
        assert_eq!(kilox_events_destroy(&mut batch), OK);
        assert_eq!(kilox_engine_destroy(&mut p), OK);
    }
}

#[test]
#[allow(unsafe_code)]
fn deferred_ticket_requires_exit_and_survives_separate_drains() {
    let mut engine = KiloxEngine::prepare_runtime_for_class(
        include_bytes!("../../../tests/fixtures/platform-request-48_0.jar"),
        b"PlatformRequestMidlet",
        16,
        24,
        EngineConfig::default(),
    )
    .unwrap();
    events::configure(&mut engine, 32);
    let mut p = null_mut();
    Engine::publish(
        &mut p,
        Session {
            engine,
            identity: Arc::new(()),
        },
    );
    let mut batch = null_mut();
    let mut count = 0;
    let mut event = Event {
        size: size_of::<Event>() as u32,
        ..Default::default()
    };
    // SAFETY: separate live outputs and handles. Retain batch until final response.
    unsafe {
        (*p).value.advance(0).unwrap();
        assert_eq!(kilox_engine_drain_events(p, &mut batch, &mut count), OK);
        let index = (0..count)
            .find(|&i| {
                assert_eq!(kilox_events_get(batch, i, &mut event), OK);
                event.kind == 9
            })
            .unwrap();
        assert_eq!(
            String::from_utf16(std::slice::from_raw_parts(event.url, event.url_units)).unwrap(),
            "https://fixture.invalid/latest"
        );
        assert_eq!(kilox_engine_respond(p, batch, index, 1), INVALID_STATE);
        (*p).value.request_midlet_destroy(true).unwrap();
        (*p).value.advance(0).unwrap();
        let mut next = null_mut();
        assert_eq!(kilox_engine_drain_events(p, &mut next, &mut count), OK);
        assert_eq!(kilox_engine_respond(p, batch, index, 1), OK);
        assert_eq!(kilox_engine_respond(p, batch, index, 1), INVALID_STATE);
        assert_eq!(kilox_events_destroy(&mut next), OK);
        assert_eq!(kilox_events_destroy(&mut batch), OK);
        assert_eq!(kilox_engine_destroy(&mut p), OK);
    }
}

#[test]
#[allow(unsafe_code)]
fn restored_ui_is_stale_and_password_never_crosses_the_abi() {
    let mut p = start(
        include_bytes!("../../../tests/fixtures/lcdui-widgets-48_0.jar"),
        0,
    );
    let mut ui = null_mut();
    let mut screen = Screen {
        size: size_of::<Screen>() as u32,
        ..Default::default()
    };
    let mut field = Field {
        size: size_of::<Field>() as u32,
        ..Default::default()
    };
    // SAFETY: the live owner retains each distinct handle until all views expire.
    unsafe {
        assert_eq!(kilox_engine_ui(p, &mut ui, &mut screen), OK);
        let slot = (*p)
            .value
            .ui_snapshot()
            .commands
            .iter()
            .find(|c| c.label == "Mask")
            .unwrap()
            .slot;
        let bytes = (*p).value.save_state().unwrap();
        let mut warnings = 0;
        assert_eq!(
            storage::kilox_engine_load_state(
                p,
                bytes.as_ptr(),
                bytes.len(),
                &mut warnings,
                null_mut()
            ),
            OK
        );
        assert_eq!(
            kilox_engine_activate(p, ui, slot, null_mut()),
            INVALID_STATE
        );
        assert_eq!(kilox_ui_destroy(&mut ui), OK);
        assert_eq!(kilox_engine_ui(p, &mut ui, &mut screen), OK);
        assert_eq!(kilox_engine_activate(p, ui, slot, null_mut()), OK);
        (*p).value.advance(16_000_000).unwrap();
        assert_eq!(kilox_ui_destroy(&mut ui), OK);
        assert_eq!(kilox_engine_ui(p, &mut ui, &mut screen), OK);
        assert_eq!(kilox_ui_field(ui, 0, &mut field), OK);
        assert_ne!(field.constraints & 0x50000, 0);
        assert!(field.initial.is_null() && field.initial_len == 0);
        assert_eq!(kilox_ui_destroy(&mut ui), OK);
        assert_eq!(kilox_engine_destroy(&mut p), OK);
    }
}
