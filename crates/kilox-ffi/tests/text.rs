// SPDX-License-Identifier: MPL-2.0
use kilox_ffi::{HostEvent, KiloxEngine};

#[test]
fn native_editor_identity_order_and_utf16() {
    let mut e = KiloxEngine::create_runtime(
        include_bytes!("../../../tests/fixtures/lcdui-widgets-48_0.jar"),
        None,
        120,
        120,
    )
    .unwrap();
    let target = e.text_input(0).unwrap();
    let id = e.open_text_input(&target).unwrap();
    let mut events = Vec::new();
    e.drain_events(&mut events);
    assert!(
        matches!(&events[..],[HostEvent::TextInputOpened{request_id,input}] if *request_id==id && input.initial_text.as_deref()==Some("A"))
    );
    assert!(!e.submit_text_input(id + 1, None).unwrap());
    e.pause();
    assert!(e.submit_text_input(id, Some("abc")).is_err());
    e.resume();
    assert!(e.submit_text_input(id, Some("12345🚀")).is_err());
    assert!(e.submit_text_input(id, Some("1234🚀")).unwrap());
    e.drain_events(&mut events);
    assert!(
        matches!(events.last(), Some(HostEvent::TextInputClosed{request_id}) if *request_id==id)
    );
    let updated = e.text_input(0).unwrap();
    assert_eq!(updated.initial_text.as_deref(), Some("1234🚀"));
    assert!(e.open_text_input(&target).is_none());
    let id = e.open_text_input(&updated).unwrap();
    assert!(e.submit_text_input(id, None).unwrap());
    assert!(e.text_input(0).unwrap() == updated);
    e.drain_events(&mut events);
    let id = e.open_text_input(&updated).unwrap();
    e.send_key(8, true).unwrap();
    assert!(e.submit_text_input(id, Some("x")).is_err());
    e.advance(16_000_000).unwrap();
    assert!(!e.submit_text_input(id, None).unwrap());
    e.drain_events(&mut events);
    let bytes = e.save_state().unwrap();
    let id = e.open_text_input(&e.text_input(0).unwrap()).unwrap();
    e.load_state(&bytes).unwrap();
    assert!(!e.submit_text_input(id, Some("late")).unwrap());
    let next = e.open_text_input(&e.text_input(0).unwrap()).unwrap();
    assert_ne!(next, id);
}

#[test]
fn numeric_form_field_rejects_invalid_input() {
    let mut e = KiloxEngine::create_runtime_for_class(
        include_bytes!("../../../tests/fixtures/lcdui-text-field-48_0.jar"),
        b"TextFieldStateMidlet",
        128,
        155,
    )
    .unwrap();
    assert!(e.has_text_input());
    let fields: Vec<_> = e.text_inputs().collect();
    assert!(!fields.is_empty());
    for (slot, item) in fields.iter().enumerate() {
        assert_eq!(item.slot, slot);
        assert!(e.text_input(slot).as_ref() == Some(item));
        assert!(!item.sensitive() || item.initial_text.is_none());
    }
    assert!(e.text_input(fields.len()).is_none());
    let field = (0..8)
        .filter_map(|slot| e.text_input(slot))
        .find(|t| t.label.as_deref() == Some("Digits"))
        .unwrap();
    let id = e.open_text_input(&field).unwrap();
    assert!(e.submit_text_input(id, Some("ab")).is_err());
    assert!(e.submit_text_input(id, Some("51")).unwrap());
    assert_eq!(
        e.text_input(field.slot).unwrap().initial_text.as_deref(),
        Some("51")
    );
}
