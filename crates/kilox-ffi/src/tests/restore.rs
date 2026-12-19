// SPDX-License-Identifier: MPL-2.0
use super::*;

#[test]
fn restore_reports_audio_failure_after_commit_and_recovers() {
    let storage = MemoryStorage::default();
    let resets = Arc::new(AtomicUsize::new(0));
    let config = EngineConfig {
        renderer_3d: Some(Box::new(BootRenderer(
            Arc::default(),
            resets.clone(),
            false,
        ))),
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

#[test]
fn impossible_lifecycle_preserves_live_engine_and_durable_records() {
    let storage = MemoryStorage::default();
    let resets = Arc::new(AtomicUsize::new(0));
    let config = EngineConfig {
        renderer_3d: Some(Box::new(BootRenderer(
            Arc::default(),
            resets.clone(),
            false,
        ))),
        record_storage: Some(Box::new(storage.clone())),
        ..EngineConfig::default()
    };
    let jar = include_bytes!("../../../../tests/fixtures/android-embedding.jar");
    let mut engine = KiloxEngine::prepare_runtime(jar, None, 1, 240, 320, config).unwrap();
    let fresh = engine.save_state().unwrap();
    let n = fresh.len() - 4;
    assert_eq!(&fresh[n - 6..n], &[0, 1, 0, 0, 0, 0]);
    engine.boot(0).unwrap();
    engine.step_frame(20_000_000).unwrap();
    let live = engine.save_state().unwrap();
    let records = engine.export_rms_bytes().unwrap();
    assert_eq!(storage.load().unwrap().unwrap(), records);
    let pixels = engine.framebuffer_argb().to_vec();
    let clock = engine.runtime.session().timeline().now_nanos();
    let before = resets.load(Ordering::Relaxed);
    let mut candidates = Vec::new();
    for fault in [
        vec![2, 1],
        vec![3, 6],
        vec![1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    ] {
        for source in [&fresh, &live] {
            let mut bad = source.clone();
            let pos = bad.len() - 6;
            bad.splice(pos..pos + 1, fault.iter().copied());
            candidates.push(bad);
        }
    }
    for (source, tail) in [
        (&fresh, [0, 1, 0, 0, 4, 0]),
        (&live, [2, 0, 0, 0, 4, 2]),
        (&fresh, [2, 1, 0, 0, 0, 0]),
        (&fresh, [2, 2, 0, 0, 0, 1]),
        (&fresh, [2, 0, 0, 0, 0, 2]),
        (&fresh, [3, 5, 0, 0, 0, 1]),
        (&live, [1, 0, 0, 0, 0, 2]),
        (&live, [3, 0, 0, 0, 0, 2]),
        (&live, [2, 2, 0, 0, 0, 1]),
        (&live, [2, 0, 1, 0, 0, 2]),
        (&live, [3, 0, 3, 1, 0, 2]),
        (&live, [2, 0, 2, 0, 0, 2]),
    ] {
        let mut bad = source.clone();
        let n = bad.len() - 4;
        bad[n - 6..n].copy_from_slice(&tail);
        candidates.push(bad);
    }
    for mut bad in candidates {
        let n = bad.len() - 4;
        let crc = kilox::snapshot::crc32_ieee(&bad[..n]);
        bad[n..].copy_from_slice(&crc.to_le_bytes());
        assert!(engine
            .restore_with_audio(&bad, |_| panic!("audio reset for rejected lifecycle"))
            .is_err());
        assert_eq!(engine.save_state().unwrap(), live);
        assert_eq!(engine.runtime.session().timeline().now_nanos(), clock);
        assert_eq!(engine.framebuffer_argb(), pixels);
        assert_eq!(engine.export_rms_bytes().unwrap(), records);
        assert_eq!(storage.load().unwrap().unwrap(), records);
        assert_eq!(resets.load(Ordering::Relaxed), before);
    }
}

#[test]
fn destroy_runtime_exception_cannot_restore_as_a_refusal() {
    let storage = MemoryStorage::default();
    let prepare = || {
        KiloxEngine::prepare_runtime_for_class(
            include_bytes!("../../../../tests/fixtures/midlet-faults.jar"),
            b"MidletDestroyFaultProof",
            16,
            24,
            EngineConfig::default(),
        )
        .unwrap()
    };
    let mut source = prepare();
    source.boot(0).unwrap();
    source.request_midlet_destroy(true).unwrap();
    assert_eq!(source.step_frame(0).unwrap().state, EngineState::Destroyed);
    let saved = source.save_state().unwrap();
    let mut target = prepare();
    target
        .set_record_storage(Box::new(storage.clone()))
        .unwrap();
    let before = target.save_state().unwrap();
    let n = saved.len() - 4;
    assert_eq!(&saved[n - 6..n], &[3, 0, 0, 0, 0, 2]);
    for state in [1, 2] {
        let mut bad = saved.clone();
        bad[n - 6] = state;
        let crc = kilox::snapshot::crc32_ieee(&bad[..n]);
        bad[n..].copy_from_slice(&crc.to_le_bytes());
        assert!(target.load_state(&bad).is_err());
        assert_eq!(target.save_state().unwrap(), before);
        assert!(storage.load().unwrap().is_none());
    }
    target.load_state(&saved).unwrap();
    assert_eq!(target.step_frame(0).unwrap().state, EngineState::Destroyed);
    assert!(target.request_midlet_pause().is_err());
}

#[test]
fn execution_fault_must_match_the_staged_scheduler_exactly() {
    let prepare = || {
        KiloxEngine::prepare_runtime(
            include_bytes!("../../../../tests/fixtures/embedding-budget-48_0.jar"),
            None,
            2,
            16,
            24,
            EngineConfig::default(),
        )
        .unwrap()
    };
    let mut source = prepare();
    let Err(FfiError::Midlet(MidletError::Fault(MidletFault::Execution(failure)))) = source.boot(0)
    else {
        panic!("expected guest failure")
    };
    assert_eq!(failure.reason, ExecutionError::CallDepthExceeded);
    let bytes = source.save_state().unwrap();
    let mut wire = vec![1];
    kilox::execution::write_scheduler_failure(
        &mut kilox::snapshot::Encoder::new(&mut wire),
        failure,
    )
    .unwrap();
    let end = bytes.len() - 5;
    let start = end - wire.len();
    assert_eq!(&bytes[start..end], wire);
    let mut target = prepare();
    let before = target.save_state().unwrap();
    let mut wrong_thread = wire.clone();
    wrong_thread[1] ^= 1;
    let mut wrong_reason = wire;
    *wrong_reason.last_mut().unwrap() = 1;
    for fault in [vec![0], vec![4], wrong_thread, wrong_reason] {
        let mut bad = bytes.clone();
        bad.splice(start..end, fault);
        let n = bad.len() - 4;
        let crc = kilox::snapshot::crc32_ieee(&bad[..n]);
        bad[n..].copy_from_slice(&crc.to_le_bytes());
        assert!(target.load_state(&bad).is_err());
        assert_eq!(target.save_state().unwrap(), before);
    }
    target.load_state(&bytes).unwrap();
    assert_eq!(
        target.runtime.fault(),
        Some(MidletFault::Execution(failure))
    );
    assert!(
        matches!(target.boot(0), Err(FfiError::Midlet(MidletError::Fault(MidletFault::Execution(actual)))) if actual == failure)
    );
}
