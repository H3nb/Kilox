// SPDX-License-Identifier: MIT
#![forbid(unsafe_code)]

use kilox_ffi::{
    DeviceProfile, EngineConfig, EngineState, ErrorKind, KiloxEngine, KiloxPackage, MidletLimits,
    RecordStorage, RecordStorageError, RunStatus,
};

#[derive(Default)]
struct Slot(Option<Vec<u8>>);
impl RecordStorage for Slot {
    fn load(&self) -> Result<Option<Vec<u8>>, RecordStorageError> {
        Ok(self.0.clone())
    }
    fn save(&mut self, bytes: &[u8]) -> Result<(), RecordStorageError> {
        self.0 = Some(bytes.to_vec());
        Ok(())
    }
}

#[test]
fn independent_host_uses_only_the_public_sdk() {
    let jar = include_bytes!("../../../tests/fixtures/embedding-budget-48_0.jar");
    let suite = KiloxPackage::inspect(jar, None).unwrap();
    let mut config = EngineConfig::default();
    config.device_profile = DeviceProfile::NokiaTouch;
    config.limits = MidletLimits::frontend_defaults();
    config.record_storage = Some(Box::new(Slot::default()));
    config.vfs = Some(Box::new(config.device_profile.default_memory_vfs(1024)));
    let mut engine =
        KiloxEngine::prepare_runtime(jar, None, suite.entries()[0].number, 16, 24, config).unwrap();
    let caps = engine.capabilities();
    assert_eq!(caps.aac, cfg!(feature = "default"));
    assert_eq!(caps.bundled_soundfont, cfg!(feature = "default"));
    assert!(!caps.sound_bank_selected);
    assert!(caps.services.record_storage && caps.services.vfs);
    assert_eq!(engine.package_digest(), suite.package_digest());
    assert_eq!(engine.advance(0).unwrap().execution, RunStatus::Quiescent);
    assert!(engine.is_booting());
    assert_eq!(
        engine.advance(10_000_000).unwrap().state,
        EngineState::Active
    );
    assert!(!engine.is_booting());
    assert!(engine.advance(0).unwrap().has_active_audio);
    let mut pcm = [0; 2048];
    assert_eq!(engine.pull_audio_pcm(&mut pcm), 1024);
    assert!(pcm.iter().any(|&v| v != 0));
    assert_eq!(engine.framebuffer_argb(), &[0xff11_2233; 16 * 24]);
    let saved = engine.save_state().unwrap();
    engine.send_key(i32::from(b'1'), true).unwrap();
    engine.advance(16_666_667).unwrap();
    assert_eq!(engine.framebuffer_argb(), &[0xff44_5566; 16 * 24]);
    assert_eq!(
        engine.load_state(b"broken").unwrap_err().kind(),
        ErrorKind::Snapshot
    );
    assert_eq!(engine.framebuffer_argb()[0], 0xff44_5566);
    engine.load_state(&saved).unwrap();
    assert!(engine.take_restore_audio_warning().is_none());
    assert_eq!(engine.framebuffer_argb()[0], 0xff11_2233);
    engine.request_midlet_destroy(true).unwrap();
    engine.advance(0).unwrap();
    assert!(engine.is_finished());
}
