// SPDX-License-Identifier: MPL-2.0
use super::*;

#[test]
fn restore_reports_audio_failure_after_commit_and_recovers() {
    let storage = MemoryStorage::default();
    let resets = Arc::new(AtomicUsize::new(0));
    let config = EngineConfig {
        renderer_3d: Some(Box::new(BootRenderer(Arc::default(), resets.clone()))),
        record_storage: Some(Box::new(storage.clone())),
        sound_bank: Some(SoundBank::from_bytes(SOUNDFONT).unwrap()),
        ..EngineConfig::default()
    };
    let jar = include_bytes!("../../../../tests/fixtures/live-midi-burst-48_0.jar");
    let mut engine = KiloxEngine::prepare_runtime(jar, None, 1, 8, 8, config).unwrap();
    engine.boot(0).unwrap();
    let saved = engine.save_state().unwrap();
    engine.step_frame(20_000_000).unwrap();
    let live = engine.save_state().unwrap();
    assert_ne!(live, saved);
    let before = resets.load(Ordering::Relaxed);
    assert!(engine.load_state(&saved[..saved.len() - 1]).is_err());
    assert_eq!(engine.save_state().unwrap(), live);
    assert_eq!(resets.load(Ordering::Relaxed), before);
    assert!(storage.load().unwrap().is_none());
    engine
        .restore_with_audio(&saved, |engine| {
            assert_eq!(resets.load(Ordering::Relaxed), before + 1);
            assert!(storage.load().unwrap().is_some());
            assert_eq!(engine.save_state().unwrap(), saved);
            Err(FfiError::PlaybackReport(ExecutionError::CallDepthExceeded))
        })
        .unwrap();
    assert!(matches!(
        engine.take_restore_audio_warning(),
        Some(FfiError::PlaybackReport(_))
    ));
    assert!(engine.take_restore_audio_warning().is_none());
    engine.step_frame(0).unwrap();
    let mut pcm = [0; 2048];
    engine.pull_audio_pcm(&mut pcm);
    assert!(pcm.iter().any(|&s| s != 0));
    engine.load_state(&saved).unwrap();
    assert!(engine.take_restore_audio_warning().is_none());
}
