// SPDX-License-Identifier: MPL-2.0
use kilox_ffi::{
    DeviceProfile, EngineConfig, FfiError, HostClipboard, KiloxEngine, MidletHeapProfile,
    MidletLimits, RecordSlotError, RecordStorage, RecordStorageError,
};

struct Busy;
impl RecordStorage for Busy {
    fn load(&self) -> Result<Option<Vec<u8>>, RecordStorageError> {
        Err(RecordStorageError::Busy)
    }
    fn save(&mut self, _: &[u8]) -> Result<(), RecordStorageError> {
        Err(RecordStorageError::Busy)
    }
}

struct Clipboard(String);
impl HostClipboard for Clipboard {
    fn copy_text(&self, text: &str) {
        assert_eq!(text, self.0);
    }
}

#[test]
fn public_config_reaches_the_host_before_guest_execution() {
    fn owned<T: Send + 'static>() {}
    owned::<EngineConfig>();
    owned::<KiloxEngine>();
    owned::<FfiError>();
    let mut config = EngineConfig::default();
    config.device_profile = DeviceProfile::NokiaTouch;
    config.limits = MidletLimits::frontend_defaults();
    config.limits.heap = MidletHeapProfile::Large.into();
    config.record_storage = Some(Box::new(Busy));
    config.clipboard = Some(Box::new(Clipboard(String::new())));
    let jar = include_bytes!("../../../tests/fixtures/android-embedding.jar");
    assert!(matches!(
        KiloxEngine::prepare_runtime(jar, None, 1, 240, 320, config),
        Err(FfiError::Storage(RecordSlotError::Busy))
    ));
}
