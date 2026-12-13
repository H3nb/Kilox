// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::replay::InitialState;
use crate::session::{open_runtime, OpenRuntimeParams};

#[test]
fn paused_replay_steps_use_completed_ticks_and_ignore_pending_keys() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/wall-clock-midlet.jar");
    let game = GameProfileConfig {
        no_save: true,
        ..Default::default()
    };
    let cfg = game.to_run_config(path.clone(), None, None, true);
    let params = OpenRuntimeParams {
        jar_bytes: &fs::read(&path).unwrap(),
        jad_bytes: None,
        jar_display_name: "wall-clock-midlet.jar",
        midlet_number: 1,
        main_class: None,
        width: cfg.width,
        height: cfg.height,
        limits: cfg.limits,
        device_profile: cfg.device_profile,
    };
    let new_player = || {
        let mut session = DesktopSession::from_runtime(open_runtime(&params).unwrap(), false);
        session.boot_detailed(cfg.step_budget, 12345).unwrap();
        let mut player = ActivePlayer::new(
            path.clone(),
            None,
            String::new(),
            game.clone(),
            String::new(),
            session,
            None,
            None,
        );
        player.toggle_pause();
        player
    };
    let mut player = new_player();
    let initial = InitialState::new(&params, None, 12345, cfg.step_budget);
    player.recorder = Some(InputRecorder::new(InputRecording::start(
        &cfg,
        player.session.runtime(),
        initial,
    )));
    player.send_key(KeyInput::Pressed(49));
    player.step_single_frame();
    player.send_key(KeyInput::Released(49));
    let hash = player
        .session
        .runtime()
        .session()
        .presented_surface()
        .map(crate::session::surface_frame_hash);
    let rec = player.recorder.take().unwrap().finish(hash);
    assert_eq!(rec.total_ticks, 1);
    assert_eq!(rec.events.len(), 1);
    assert_eq!(rec.events[0].tick, 0);
    let mut replay = new_player();
    replay.replayer = Some(InputReplayer::new(rec));
    replay.step_single_frame();
    assert!(replay.paused);
    assert!(replay.replayer.is_none());
    assert!(replay.status_toast.unwrap().contains("MATCHED"));
}
