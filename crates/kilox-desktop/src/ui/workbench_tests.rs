// SPDX-License-Identifier: GPL-3.0-only
use super::{
    app::{ActiveTab, KiloxGuiApp},
    player_view::ActivePlayer,
    renderer::GuiController,
};
use crate::{library::GameProfileConfig, session::DesktopSession};
use kilox::{
    execution::{PrimitiveValue, TraceMask, WatchAddress},
    session::MidletRuntime,
    surface::Surface,
};
use std::path::PathBuf;
use winit::keyboard::KeyCode;

// F11 persists preferences. Exercise the actual controller with an isolated
// preferences directory without changing any other test thread's environment.
#[test]
fn f11_preserves_the_live_player_and_invalidates_rewound_objects() {
    const CHILD: &str = "KILOX_F11_TEST_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let dir = std::env::temp_dir().join(format!(
            "kilox-f11-{}-{}",
            std::process::id(),
            crate::session::host_clock_ms()
        ));
        std::fs::create_dir(&dir).unwrap();
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        for key in ["LOCALAPPDATA", "APPDATA", "HOME", "XDG_DATA_HOME"] {
            command.env(key, &dir);
        }
        let result = command
            .env(CHILD, "1")
            .args(["f11_preserves_the_live_player", "--nocapture"])
            .output()
            .unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        let log = String::from_utf8_lossy(&result.stderr);
        eprintln!("{log}");
        assert!(
            result.status.success() && log.contains("F11 verified"),
            "{result:?}"
        );
        return;
    }
    run_player(None);
    if let Some(renderer) = crate::gpu_3d::tests::renderer_at_scale(1) {
        run_player(Some(renderer));
        eprintln!("F11 verified with resident GPU");
    }
    eprintln!("F11 verified");
}

fn run_player(mut renderer: Option<kilox_wgpu::WgpuRenderer3d>) {
    let mut app = KiloxGuiApp::new(None);
    app.prefs.dev_mode = false;
    app.tab = ActiveTab::Player;
    let mut runtime = MidletRuntime::new_from_package(
        include_bytes!("../../../../tests/fixtures/android-embedding.jar"),
        None,
        1,
        Surface::new(240, 320, 0xff00_0000).unwrap(),
    )
    .unwrap();
    let resident = renderer
        .as_mut()
        .map(|gpu| gpu.enable_resident_screen().unwrap());
    let gpu = renderer.is_some();
    if let Some(renderer) = renderer {
        runtime.set_renderer_3d(Box::new(renderer));
    }
    let mut session = DesktopSession::from_runtime_with_renderer(runtime, false, gpu);
    session.set_trace_mask(TraceMask::API, 256);
    session.boot_detailed(250000, 1234).unwrap();
    assert!(session
        .diagnostics()
        .entries()
        .iter()
        .any(|e| e.message.starts_with("[trace:")));
    assert!(session.engine.drain_trace_events().is_empty());
    assert!(session.telemetry().object_count > 0);
    assert_eq!(session.engine.capabilities().custom_renderer_3d, gpu);
    app.player = Some(ActivePlayer::new(
        PathBuf::from("test.jar"),
        None,
        "test".into(),
        GameProfileConfig::default(),
        "test".into(),
        session,
        None,
        resident,
    ));
    app.tick(std::time::Instant::now());
    let player = app.player.as_mut().unwrap();
    assert!(player.fault_banner.is_none());
    let saved = player.session.save_snapshot_bytes().unwrap();
    let epoch = player.session.engine.watch_epoch();
    app.on_key_event(KeyCode::F11, true, false);
    assert!(app.prefs.dev_mode);
    let ctx = egui::Context::default();
    super::theme::apply(&ctx);
    let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
        app.dev_panels
            .show_docks(ui, app.player.as_mut().unwrap(), 60.)
    });
    if gpu {
        assert!(app
            .resident_screen_source()
            .unwrap()
            .0
            .texture()
            .unwrap()
            .is_some());
        assert!(app
            .player
            .as_ref()
            .unwrap()
            .session
            .engine
            .cpu_frame()
            .is_none());
    }
    app.on_key_event(KeyCode::F11, true, false);
    assert!(!app.prefs.dev_mode);
    let player = app.player.as_mut().unwrap();
    assert_eq!(player.session.engine.watch_epoch(), epoch);
    assert!(player.session.save_snapshot_bytes().unwrap() == saved);
    app.on_key_event(KeyCode::F5, true, false);
    let player = app.player.as_mut().unwrap();
    player.watch_manager.add_watch(
        WatchAddress::InstanceField {
            object_id: 1,
            slot: 0,
        },
        "old".into(),
        None,
        Some(PrimitiveValue::Int(42)),
    );
    player.session.drive_scaled(16_666_667, 250000).unwrap();
    app.on_key_event(KeyCode::F8, true, false);
    let player = app.player.as_mut().unwrap();
    assert!(player.watch_manager.entries.is_empty());
    assert_ne!(player.session.engine.watch_epoch(), epoch);
    assert!(player.session.save_snapshot_bytes().unwrap() == saved);
}
