// SPDX-License-Identifier: GPL-3.0-only

use kilox_midp::{
    session::{DeviceProfile, MidletRuntime, MidletState, SessionError},
    surface::Surface,
};

const JAR: &[u8] = include_bytes!("../../../tests/fixtures/wall-clock-midlet.jar");
const BUDGET: usize = 20_000;

fn runtime() -> MidletRuntime {
    MidletRuntime::new(
        JAR,
        b"WallClockMidlet",
        Surface::new(32, 32, 0xff12_3456).unwrap(),
    )
    .unwrap()
}

fn start(runtime: &mut MidletRuntime) {
    runtime.run(BUDGET).unwrap();
    assert_eq!(runtime.state(), Some(MidletState::Paused));
    runtime.request_start().unwrap();
    runtime.run(BUDGET).unwrap();
    assert_eq!(runtime.state(), Some(MidletState::Active));
}

#[test]
fn wall_clock_uses_epoch_or_host_seed_and_unscaled_elapsed_time() {
    let mut default = runtime();
    start(&mut default);
    assert_eq!(default.session().wall_clock_millis(), Some(0));
    assert_eq!(
        default.read_presented_surface().unwrap().unwrap().pixels()[0],
        0xff00_0000
    );

    let mut seeded = runtime();
    seeded.set_wall_clock_millis(-10);
    seeded.set_speed_percent(200).unwrap();
    start(&mut seeded);
    assert_eq!(
        seeded.read_presented_surface().unwrap().unwrap().pixels()[0],
        0xffff_fff6
    );
    for (delta, expected) in [(0, -10), (600_000, -10), (400_000, -9), (2_500_000, -7)] {
        seeded.drive(delta, BUDGET).unwrap();
        assert_eq!(seeded.session().wall_clock_millis(), Some(expected));
    }
}

#[test]
fn constructor_reads_normalized_locale_independently_of_device_profile() {
    for (profile, input, expected) in [
        (DeviceProfile::Generic, None, "en-US"),
        (DeviceProfile::SonyEricssonK800i, Some(" \t"), "en-US"),
        (DeviceProfile::Generic, Some("id_ID"), "id-ID"),
        (DeviceProfile::Generic, Some(" \tFR\r\n"), "fr"),
        (DeviceProfile::Generic, Some("en_us_POSIX"), "en-US-POSIX"),
    ] {
        let mut runtime = runtime();
        runtime.set_device_profile(profile);
        runtime.set_locale(input).unwrap();
        for invalid in ["éN-US", "eng-US", "en-1A", "en-US-", "en- US"] {
            assert_eq!(
                runtime.set_locale(Some(invalid)),
                Err(SessionError::InvalidLocale)
            );
        }
        start(&mut runtime);
        let pixels = runtime.read_presented_surface().unwrap().unwrap().pixels();
        assert_eq!(pixels[2], 0xff00_0000 | expected.len() as u32);
        for (pixel, unit) in pixels[3..].iter().zip(expected.bytes()) {
            assert_eq!(*pixel, 0xff00_0000 | u32::from(unit));
        }
    }
}
