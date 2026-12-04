// SPDX-License-Identifier: GPL-3.0-only

use kilox_ffi::{EngineConfig, FfiError, KiloxEngine, RunStatus};

const JAR: &[u8] = include_bytes!("../../../tests/fixtures/wall-clock-midlet.jar");

fn prepare(config: EngineConfig) -> Result<KiloxEngine, FfiError> {
    KiloxEngine::prepare_runtime_for_class(JAR, b"WallClockMidlet", 32, 32, config)
}

#[test]
fn default_clock_and_locale_are_visible_in_the_constructor() {
    let mut engine = prepare(EngineConfig::default()).unwrap();
    assert_eq!(engine.boot(0).unwrap(), RunStatus::Complete);
    engine.step_frame(0).unwrap();
    assert_eq!(
        &engine.framebuffer_argb()[..8],
        &[
            0xff00_0000,
            0xff00_0000,
            0xff00_0005,
            0xff00_0065,
            0xff00_006e,
            0xff00_002d,
            0xff00_0055,
            0xff00_0053
        ]
    );
}

#[test]
fn host_clock_and_locale_are_installed_before_boot_and_only_delta_advances_time() {
    let mut config = EngineConfig::default();
    config.initial_wall_clock_millis = Some(1234);
    config.locale = Some("id_ID".into());
    let mut engine = prepare(config).unwrap();
    assert_eq!(engine.boot(1_250_000).unwrap(), RunStatus::Complete);
    engine.step_frame(0).unwrap();
    assert_eq!(
        &engine.framebuffer_argb()[..8],
        &[
            0xff00_04d3,
            0xff00_04d3,
            0xff00_0005,
            0xff00_0069,
            0xff00_0064,
            0xff00_002d,
            0xff00_0049,
            0xff00_0044
        ]
    );
    for (key, delta, expected) in [(1, 500_000, 1235), (2, 250_000, 1236), (3, 2_500_000, 1238)] {
        engine.send_key(key + 48, true).unwrap();
        engine.step_frame(delta).unwrap();
        assert_eq!(engine.framebuffer_argb()[1], 0xff00_0000 | expected);
        engine.send_key(key + 48, false).unwrap();
    }
}

#[test]
fn rejects_malformed_locale_as_a_configuration_error() {
    let mut config = EngineConfig::default();
    config.locale = Some("id_日本".into());
    assert!(matches!(prepare(config), Err(FfiError::InvalidLocale)));
}
