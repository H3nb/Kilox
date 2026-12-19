// SPDX-License-Identifier: MPL-2.0
#![forbid(unsafe_code)]
use kilox_ffi::{EngineConfig, KiloxEngine, SoundBank};

const LIVE_MIDI: &[u8] = include_bytes!("../../../tests/fixtures/live-midi-burst-48_0.jar");
const SINE: &[u8] = include_bytes!("../../../tests/fixtures/embedding-sine.sf2");

fn peak(config: EngineConfig) -> u16 {
    let mut engine = KiloxEngine::prepare_runtime(LIVE_MIDI, None, 1, 8, 8, config).unwrap();
    engine.boot(0).unwrap();
    let mut samples = [i16::MAX; 8192];
    let mut peak = 0;
    for _ in 0..3 {
        assert!(engine.step_frame(0).unwrap().has_active_audio);
        assert_eq!(engine.pull_audio_pcm(&mut samples), 4096);
        peak = peak.max(samples.iter().map(|s| s.unsigned_abs()).max().unwrap());
    }
    peak
}

#[test]
fn live_midi_requires_a_host_selected_bank_for_pcm() {
    let silent = peak(EngineConfig::default());
    let mut config = EngineConfig::default();
    config.sound_bank = Some(SoundBank::from_bytes(SINE).unwrap());
    let explicit = peak(config);
    eprintln!("live MIDI peak without bank={silent}, explicit SF2={explicit}");
    assert_eq!(silent, 0);
    assert!(explicit > 0);
}

#[cfg(feature = "default-soundfont")]
#[test]
fn live_midi_uses_builtin_bank_when_selected() {
    let mut config = EngineConfig::default();
    config.sound_bank = Some(SoundBank::builtin().unwrap());
    let builtin = peak(config);
    eprintln!("live MIDI peak with built-in bank={builtin}");
    assert!(builtin > 0);
}

#[test]
fn soundfont_rejected_replacement_preserves_live_pcm() {
    fn render(replace: bool) -> Vec<i16> {
        let mut config = EngineConfig::default();
        config.sound_bank = Some(SoundBank::from_bytes(SINE).unwrap());
        let mut engine = KiloxEngine::prepare_runtime(LIVE_MIDI, None, 1, 8, 8, config).unwrap();
        engine.boot(0).unwrap();
        engine.step_frame(0).unwrap();
        let mut pcm = vec![0; 2048];
        assert_eq!(engine.pull_audio_pcm(&mut pcm), 1024);
        assert!(pcm.iter().any(|&v| v != 0));
        if replace {
            let mut bad = SINE.to_vec();
            bad[4..8].copy_from_slice(&4u32.to_le_bytes());
            assert!(matches!(
                engine.set_sound_bank_bytes(&bad),
                Err(kilox_ffi::FfiError::Audio(_))
            ));
        }
        assert_eq!(engine.pull_audio_pcm(&mut pcm), 1024);
        assert!(pcm.iter().any(|&v| v != 0));
        pcm
    }
    assert_eq!(render(true), render(false));
}
