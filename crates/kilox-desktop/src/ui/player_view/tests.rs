// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::replay::InitialState;
use crate::session::{open_runtime, OpenRuntimeParams};

fn test_player() -> (ActivePlayer, InputRecording) {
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
    let mut session = DesktopSession::from_runtime(open_runtime(&params).unwrap(), false);
    session.boot_detailed(cfg.step_budget, 12345).unwrap();
    let player = ActivePlayer::new(
        path.clone(),
        None,
        String::new(),
        game.clone(),
        String::new(),
        session,
        None,
        None,
    );
    let initial = InitialState::new(&params, None, 12345, cfg.step_budget);
    let recording = InputRecording::start(&cfg, player.session.runtime(), initial);

    (player, recording)
}
#[test]
fn paused_replay_steps_use_completed_ticks_and_ignore_pending_keys() {
    let (mut player, recording) = test_player();
    player.toggle_pause();
    player.recorder = Some(InputRecorder::new(recording));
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
    let (mut replay, _) = test_player();
    replay.toggle_pause();
    replay.replayer = Some(InputReplayer::new(rec));
    replay.step_single_frame();
    assert!(replay.paused);
    assert!(replay.replayer.is_none());
    assert!(replay.status_toast.unwrap().contains("MATCHED"));
}

#[test]
fn focus_loss_releases_keypad_and_pointer_once_without_raw_softkey_release() {
    let (mut player, recording) = test_player();
    player.recorder = Some(InputRecorder::new(recording));
    player.virtual_held_keys.insert(KEY_SOFT_LEFT, true);
    player.virtual_held_keys.insert(49, false);
    player.pointer_down = true;
    player.last_pointer = Some(Point { x: 5, y: 8 });
    player.release_virtual_inputs();
    player.release_virtual_inputs();
    player.recorder.as_mut().unwrap().advance_tick();
    let rec = player.recorder.take().unwrap().finish(None);
    assert_eq!(rec.events.len(), 2);
    assert_eq!(
        rec.events[0].kind,
        crate::replay::RecordedEventKind::KeyRelease { code: 49 }
    );
    assert_eq!(
        rec.events[1].kind,
        crate::replay::RecordedEventKind::PointerRelease { x: 5, y: 8 }
    );
    assert!(!player.pointer_down);
    assert!(player.virtual_held_keys.is_empty());
}

#[test]
fn toolbar_exposes_actions_at_normal_and_narrow_widths() {
    let (mut player, _) = test_player();
    let ctx = egui::Context::default();
    super::super::theme::apply(&ctx);
    let mut prefs = DesktopPrefs::default();
    for width in [1084., 644., 335.] {
        let output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 500.),
                )),
                ..Default::default()
            },
            |ui| {
                assert!(player.show_toolbar(ui, &mut prefs, width < 515.).is_none());
            },
        );
        let labels: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => {
                    assert!(
                        t.pos.x + t.galley.size().x <= width,
                        "{} at width {width}",
                        t.galley.text()
                    );
                    Some(t.galley.text())
                }
                _ => None,
            })
            .collect();
        for name in [
            "Pause",
            "Step",
            "Reload",
            "1x",
            "Mute",
            "Keypad",
            "Checkpoint",
            "Rewind",
            "Save slots",
            "Record",
            "Replay",
            "Screenshot",
            "Close",
            "Game settings",
            "CPU",
            "GPU",
            "3D scale",
            "Sharp pixels",
        ] {
            assert!(
                labels.contains(&name),
                "Missing {name} at width {width} in {labels:?}"
            );
        }
    }
}

#[test]
fn texture_upload_tracks_publication_and_filter_changes() {
    let (mut player, _) = test_player();
    let ctx = egui::Context::default();
    let upload = |player: &mut ActivePlayer, nearest| {
        let output = ctx.run_ui(Default::default(), |ui| {
            player.sync_screen_texture(ui.ctx(), nearest)
        });
        let texture = player.screen_texture.as_ref().unwrap().id();
        output
            .textures_delta
            .set
            .iter()
            .any(|(id, _)| *id == texture)
    };
    assert!(upload(&mut player, true));
    assert!(!upload(&mut player, true));
    assert!(upload(&mut player, false));
    player.session.save_quick_checkpoint().unwrap();
    player.session.restore_quick_checkpoint().unwrap();
    assert!(upload(&mut player, false));
    assert!(!upload(&mut player, false));
}
