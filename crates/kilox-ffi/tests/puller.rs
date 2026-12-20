// SPDX-License-Identifier: MPL-2.0
use kilox_ffi::{EngineConfig, KiloxEngine, MidiSynthConfig, SoundBank};
const BANK: &[u8] = include_bytes!("../../../tests/fixtures/embedding-sine.sf2");
fn open() -> KiloxEngine {
    let mut config = EngineConfig::default();
    config.sound_bank = Some(SoundBank::from_bytes(BANK).unwrap());
    config.midi_config = MidiSynthConfig::low_spec();
    let mut e = KiloxEngine::prepare_runtime(
        include_bytes!("../../../tests/fixtures/live-midi-burst-48_0.jar"),
        None,
        1,
        8,
        8,
        config,
    )
    .unwrap();
    e.advance(0).unwrap();
    e
}
#[test]
fn exclusive_consumer_tracks_restore_pause_bank_and_shutdown() {
    let mut e = open();
    let saved = e.save_state().unwrap();
    let mut r = e.take_audio_puller().unwrap();
    assert!(e.take_audio_puller().is_none());
    let mut pcm = [1; 4097];
    assert_eq!(e.pull_audio_pcm(&mut pcm), 0);
    assert_eq!(pcm, [0; 4097]);
    assert_eq!(r.pull_pcm(&mut pcm), 2048);
    assert_eq!(pcm[4096], 0);
    let first = pcm;
    assert!(first.iter().any(|&x| x != 0));
    let mut control = open();
    control.pull_audio_pcm(&mut pcm);
    assert!(first == pcm);
    assert!(e.set_sound_bank_bytes(b"bad").is_err());
    control.pull_audio_pcm(&mut pcm);
    let mut next = [0; 4097];
    r.pull_pcm(&mut next);
    assert!(next == pcm);
    e.load_state(&saved).unwrap();
    e.pause();
    r.pull_pcm(&mut pcm);
    assert!(pcm.iter().all(|&x| x == 0));
    e.resume();
    e.advance(0).unwrap();
    e.set_sound_bank_bytes(BANK).unwrap();
    r.pull_pcm(&mut pcm);
    assert!(pcm.iter().any(|&x| x != 0));
    e.set_sound_bank(None).unwrap();
    r.pull_pcm(&mut pcm);
    assert!(pcm.iter().all(|&x| x == 0));
    e.set_sound_bank_bytes(BANK).unwrap();
    e.load_state(&saved).unwrap();
    r.pull_pcm(&mut pcm);
    assert!(first == pcm);
    drop(r);
    let mut r = e.take_audio_puller().unwrap();
    drop(e);
    r.pull_pcm(&mut pcm);
    assert!(pcm.iter().all(|&x| x == 0));
}

#[test]
fn device_can_run_during_ticks_and_return_ownership() {
    let mut e = open();
    let mut r = e.take_audio_puller().unwrap();
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
    let start = barrier.clone();
    let device = std::thread::spawn(move || {
        let mut pcm = [0; 257];
        for _ in 0..64 {
            start.wait();
            assert_eq!(r.pull_pcm(&mut pcm), 128);
            assert_eq!(pcm[256], 0);
        }
    });
    for _ in 0..64 {
        barrier.wait();
        e.advance(1_000_000).unwrap();
    }
    device.join().unwrap();
    assert_eq!(e.pull_audio_pcm(&mut [0; 64]), 32);
    assert!(e.take_audio_puller().is_some());
}

#[test]
fn portable_reopen_preserves_exclusivity_pause_and_native_formats() {
    let mut e = open();
    let old = e.take_audio_puller().unwrap();
    assert!(e.open_audio_device(48000, None).is_err());
    assert_eq!(e.audio_sample_rate(), 44100);
    assert!(e.capabilities().sound_bank_selected);
    drop(old);
    assert!(e.open_audio_device(7999, None).is_err());
    e.pause();
    let mut r = e
        .open_audio_device(48000, Some(SoundBank::from_bytes(BANK).unwrap()))
        .unwrap();
    assert_eq!(e.audio_sample_rate(), 48000);
    let mut u = [0; 65];
    r.render_interleaved_u16(&mut u, 2);
    assert_eq!(u, [32768; 65]);
    e.resume();
    e.advance(0).unwrap();
    let mut floats = [0.0; 4097];
    r.render_interleaved_f32(&mut floats, 2);
    assert!(floats.iter().any(|v| v.abs() > 0.001));
    assert_eq!(floats[4096], 0.0);
    drop(r);
    let mut r = e.open_audio_device(44100, None).unwrap();
    let mut pcm = [1; 1024];
    r.render_interleaved_i16(&mut pcm, 1);
    assert_eq!(pcm, [0; 1024]);
}
