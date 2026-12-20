// SPDX-License-Identifier: MPL-2.0
use kilox_ffi::{DisplayableKind as Kind, EngineConfig, KiloxEngine};

#[test]
fn metadata_and_scoped_command_activation() {
    let mut engine = KiloxEngine::prepare_runtime(
        include_bytes!("../../../tests/fixtures/lcdui-form-command-48_0.jar"),
        None,
        1,
        96,
        96,
        EngineConfig::default(),
    )
    .unwrap();
    assert_eq!(engine.ui_snapshot().kind, Kind::None);
    assert!(!engine.has_text_input());
    engine.advance(0).unwrap();
    let ui = engine.ui_snapshot();
    assert_eq!(ui.kind, Kind::Form);
    let c = &ui.commands[0];
    assert_eq!(
        (c.slot, c.label.as_str(), c.command_type, c.priority),
        (0, "Apply", 4, 1)
    );
    let bytes = engine.save_state().unwrap();
    engine.load_state(&bytes).unwrap();
    assert!(!engine.activate_command(&ui.revision, 0).unwrap());
    let ui = engine.ui_snapshot();
    assert!(engine.activate_command(&ui.revision, 0).unwrap());
    engine.advance(0).unwrap();
    assert!(engine.ui_snapshot().commands.is_empty());
    assert!(!engine.activate_command(&ui.revision, 0).unwrap());
}
#[test]
fn displayable_kinds_follow_foreground_and_timeouts() {
    let mut e = KiloxEngine::create_runtime(
        include_bytes!("../../../tests/fixtures/lcdui-alert-48_0.jar"),
        None,
        144,
        128,
    )
    .unwrap();
    let ui = e.ui_snapshot();
    assert_eq!(ui.kind, Kind::Alert);
    e.advance(100_000_000).unwrap();
    assert_eq!(e.ui_snapshot().kind, Kind::Form);
    assert!(!e.activate_command(&ui.revision, 0).unwrap());
    let e = KiloxEngine::create_runtime_for_class(
        include_bytes!("../../../tests/fixtures/canvas-scene-45_3.jar"),
        b"CanvasSceneMidlet",
        120,
        160,
    )
    .unwrap();
    assert_eq!(e.ui_snapshot().kind, Kind::Canvas);
}
