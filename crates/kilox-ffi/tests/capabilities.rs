// SPDX-License-Identifier: MPL-2.0
use kilox_ffi::{DeviceProfile, EngineConfig, HostClipboard, KiloxEngine, SoundBank};

const JAR: &[u8] = include_bytes!("../../../tests/fixtures/live-midi-burst-48_0.jar");
const BANK: &[u8] = include_bytes!("../../../tests/fixtures/embedding-sine.sf2");

struct Clipboard;
impl HostClipboard for Clipboard {
    fn copy_text(&self, _: &str) {}
}

#[test]
fn negotiated_rates_and_attached_services_are_live() {
    for (requested, expected) in [
        (0, 8000),
        (8000, 8000),
        (44_100, 44_100),
        (48_000, 48_000),
        (192_000, 192_000),
        (u32::MAX, 192_000),
    ] {
        let mut config = EngineConfig::default();
        config.audio_sample_rate_hz = requested;
        config.device_profile = DeviceProfile::NokiaTouch;
        config.vfs = Some(Box::new(config.device_profile.default_memory_vfs(1024)));
        let mut engine = KiloxEngine::prepare_runtime(JAR, None, 1, 16, 24, config).unwrap();
        assert_eq!(engine.audio_sample_rate(), expected);
        assert_eq!(engine.logical_size(), (16, 24));
        let caps = engine.capabilities();
        assert_eq!(caps.device_profile, DeviceProfile::NokiaTouch);
        assert!(caps.services.vfs && !caps.services.clipboard && !caps.services.record_storage);
        engine.set_clipboard(Clipboard);
        assert!(engine.capabilities().services.clipboard);
        engine.clear_clipboard();
        assert!(!engine.capabilities().services.clipboard);
    }
}

#[test]
fn midi_activity_is_not_a_bank_or_pcm_guarantee() {
    for selected in [false, true] {
        let mut config = EngineConfig::default();
        if selected {
            config.sound_bank = Some(SoundBank::from_bytes(BANK).unwrap());
        }
        let mut engine = KiloxEngine::prepare_runtime(JAR, None, 1, 8, 8, config).unwrap();
        assert_eq!(engine.audio_sample_rate(), 44_100);
        let caps = engine.capabilities();
        assert_eq!(caps.aac, cfg!(feature = "aac"));
        assert_eq!(caps.bundled_soundfont, cfg!(feature = "default-soundfont"));
        assert_eq!(caps.sound_bank_selected, selected);
        assert!(engine.advance(0).unwrap().has_active_audio);
        let mut pcm = [1; 8192];
        engine.pull_audio_pcm(&mut pcm);
        assert_eq!(pcm.iter().any(|&v| v != 0), selected);
        engine.set_sound_bank_bytes(BANK).unwrap();
        assert!(engine.capabilities().sound_bank_selected);
        assert!(engine.set_sound_bank_bytes(b"bad").is_err());
        assert!(engine.capabilities().sound_bank_selected);
    }
}
