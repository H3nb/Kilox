// SPDX-License-Identifier: MPL-2.0
#![cfg(feature = "workbench")]
use kilox::execution::{InspectedValue, PrimitiveScanQuery, PrimitiveValue, TraceMask};
use kilox_ffi::{EngineConfig, KiloxEngine};

#[test]
fn tracing_and_typed_edits_share_the_restore_boundary() {
    let mut engine = KiloxEngine::prepare_runtime(
        include_bytes!("../../../tests/fixtures/android-embedding.jar"),
        None,
        1,
        240,
        320,
        EngineConfig::default(),
    )
    .unwrap();
    engine.set_trace_mask(TraceMask::API, 256);
    engine.advance(0).unwrap();
    assert!(!engine.drain_trace_events().is_empty());
    assert!(engine.drain_trace_events().is_empty());
    let epoch = engine.watch_epoch();
    let addr = engine
        .inspection()
        .scan_primitives(PrimitiveScanQuery::default(), |v| {
            matches!(v, PrimitiveValue::Int(_))
        })[0]
        .address;
    let before = engine.inspection().read_watch_value(addr).unwrap();
    let saved = engine.save_state().unwrap();
    assert!(engine.load_state(&[]).is_err());
    assert!(engine
        .edit_watch(epoch, addr, PrimitiveValue::Int(999))
        .unwrap());
    assert_eq!(
        engine.inspection().read_watch_value(addr),
        Ok(InspectedValue::Primitive(PrimitiveValue::Int(999)))
    );
    engine.load_state(&saved).unwrap();
    assert!(!engine
        .edit_watch(epoch, addr, PrimitiveValue::Int(999))
        .unwrap());
    assert_eq!(engine.inspection().read_watch_value(addr).unwrap(), before);
}

#[test]
fn device_binding_and_ready_only_restore_preserve_engine() {
    use kilox::{session::MidletRuntime, surface::Surface};
    use kilox_ffi::SoundBank;
    let rt = MidletRuntime::new_from_package(
        include_bytes!("../../../tests/fixtures/live-midi-burst-48_0.jar"),
        None,
        1,
        Surface::new(8, 8, 0).unwrap(),
    )
    .unwrap();
    let mut engine = KiloxEngine::from_workbench_runtime(rt, false);
    assert!(engine.is_booting());
    engine.seed_workbench_clock(12345);
    let partial = engine.save_state().unwrap();
    engine.advance(0).unwrap();
    assert_eq!(
        engine.inspection().session().wall_clock_millis(),
        Some(12345)
    );
    let ready = engine.save_state().unwrap();
    assert!(engine.load_ready_state(&partial).is_err());
    assert_eq!(engine.save_state().unwrap(), ready);
    let bank = SoundBank::from_bytes(include_bytes!("../../../tests/fixtures/embedding-sine.sf2"))
        .unwrap();
    let mut callback = engine.open_workbench_device(44000, Some(bank)).unwrap();
    assert!(engine.open_workbench_device(48000, None).is_err());
    let mut pcm = [0i16; 8192];
    for expected in [256, 512, 608] {
        callback.render_interleaved_i16(&mut pcm, 2);
        if expected == 256 {
            assert!(pcm.iter().any(|v| v.unsigned_abs() > 100));
        }
        let handle = engine
            .inspection()
            .session()
            .playing_live_midi()
            .next()
            .unwrap()
            .player
            .logical_id();
        assert_eq!(engine.delivered_midi_sequence(handle), expected);
    }
    drop(callback);
    let mut reopened = engine.open_workbench_device(48000, None).unwrap();
    assert_eq!(engine.audio_sample_rate(), 48000);
    engine.load_ready_state(&ready).unwrap();
    let mut floats = [1.0; 64];
    reopened.render_interleaved_f32(&mut floats, 2);
    assert_eq!(floats, [0.0; 64]);
    let mut unsigned = [0; 64];
    reopened.render_interleaved_u16(&mut unsigned, 2);
    assert_eq!(unsigned, [32768; 64]);
}
