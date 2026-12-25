// SPDX-License-Identifier: MPL-2.0

mod controls;
mod exchange;
mod harness;

use super::*;
use std::ffi::{CStr, CString};
use std::fs;
use std::mem::MaybeUninit;
use std::path::PathBuf;
use std::ptr::null;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::options::{DpadMode, KeypadShiftMode, LeftAnalogMode, RightAnalogMode};
use crate::resolution::{
    LEGACY_CUSTOM_HEIGHT_VALUE, LEGACY_CUSTOM_WIDTH_VALUE, LEGACY_RESOLUTION_VALUE,
};
use crate::rotation::ScreenRotation;

use harness::*;

#[test]
#[allow(unsafe_code)]
fn abi_loads_fixture_runs_sixty_frames_and_releases_content() {
    let _serial = ABI_TEST.lock().unwrap_or_else(|poison| poison.into_inner());
    init_frontend(Frontend {
        exercise_input: true,
        ..Frontend::default()
    });
    assert_eq!(retro_api_version(), 1);
    assert_eq!(retro_serialize_size(), 0);
    let mut system = MaybeUninit::uninit();
    let mut content = FIXTURE.to_vec();
    let info = GameInfo {
        path: null(),
        data: content.as_ptr().cast(),
        size: content.len(),
        meta: null(),
    };
    // SAFETY: The core writes the structure and gives back static C strings.
    // The game info refers to readable content that is live during load.
    unsafe {
        retro_get_system_info(system.as_mut_ptr());
        let system = system.assume_init();
        assert_eq!(CStr::from_ptr(system.library_name), c"Kilox");
        assert_eq!(CStr::from_ptr(system.valid_extensions), c"jar");
        assert!(!system.need_fullpath);
        assert!(retro_load_game(&info));
    }
    content.fill(0);
    drop(content);

    let mut av = MaybeUninit::uninit();
    // SAFETY: The core initializes the frontend-owned AV structure.
    let av = unsafe {
        retro_get_system_av_info(av.as_mut_ptr());
        av.assume_init()
    };
    assert_eq!(
        (av.geometry.base_width, av.geometry.base_height),
        (240, 320)
    );
    assert_eq!((av.geometry.max_width, av.geometry.max_height), (240, 320));
    assert_eq!(av.geometry.aspect_ratio, 0.75);
    assert_eq!(av.timing.fps, 60.0);
    assert_eq!(av.timing.sample_rate, 44_100.0);

    for _ in 0..60 {
        retro_run();
    }
    FRONTEND.with_borrow(|frontend| {
        assert_eq!(frontend.format_requests, 1);
        assert_eq!(frontend.polls, 60);
        assert_eq!(frontend.frames, 60);
        assert_eq!(
            frontend.last_video,
            [0x193049, 0x41baf2, 0xeabe33, 0x43c780]
        );
        assert_eq!(frontend.audio_batches, 60);
        assert_eq!(frontend.audio_frames, 44_100);
        assert_eq!(frontend.scalar_samples, 0);
        assert!(frontend.heard_tone);
    });

    retro_reset();
    retro_run();
    FRONTEND.with_borrow(|frontend| {
        assert_eq!(
            frontend.last_video,
            [0x193049, 0x41baf2, 0x193049, 0x193049]
        );
    });
    retro_unload_game();
    retro_run();
    FRONTEND.with_borrow(|frontend| assert_eq!(frontend.frames, 61));

    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/android-embedding.jar");
    let path = CString::new(path.to_str().unwrap()).unwrap();
    let path_info = GameInfo {
        path: path.as_ptr(),
        data: null(),
        size: 0,
        meta: null(),
    };
    // SAFETY: The path is a live, NUL-terminated UTF-8 string and no data is supplied.
    unsafe { assert!(retro_load_game(&path_info)) };
    retro_run();
    FRONTEND.with_borrow(|frontend| assert_eq!(frontend.frames, 62));
    retro_unload_game();

    let invalid = GameInfo {
        path: null(),
        data: c"invalid".as_ptr().cast(),
        size: 7,
        meta: null(),
    };
    FRONTEND.with_borrow_mut(|frontend| frontend.reject_format = true);
    // SAFETY: Both frontend-owned input structures and their bytes are readable.
    unsafe {
        assert!(!retro_load_game(&path_info));
        FRONTEND.with_borrow_mut(|frontend| frontend.reject_format = false);
        assert!(!retro_load_game(&invalid));
    }
    assert!(with_core(false, |core| core.game.is_none()));
    retro_deinit();
    assert!(with_core(false, |core| core
        .callbacks
        .environment
        .is_none()));
}

#[test]
fn abi_options_control_geometry_and_locale_and_update_frame_budget_live() {
    let _serial = ABI_TEST.lock().unwrap_or_else(|poison| poison.into_inner());
    init_frontend(Frontend {
        options: [
            Some(c"Generic"),
            Some(c"320x240"),
            Some(c"id-ID"),
            Some(c"100000"),
            Some(c"keypad"),
            Some(c"keypad8"),
            Some(c"pointer"),
            Some(c"toggle"),
            Some(c"off"),
            None,
            None,
            Some(c"90"),
            Some(c"off"),
            Some(c"off"),
        ],
        ..Frontend::default()
    });
    FRONTEND.with_borrow(|frontend| {
        let definitions: Vec<_> = frontend
            .registered
            .iter()
            .map(|(key, value)| (key.as_c_str(), value.as_c_str()))
            .collect();
        assert_eq!(
            definitions,
            [
                (
                    c"kilox_device_profile",
                    c"Device profile; SonyEricssonK800i|Generic|NokiaS40|NokiaTouch|Siemens"
                ),
                (c"kilox_resolution", LEGACY_RESOLUTION_VALUE),
                (c"kilox_custom_width", LEGACY_CUSTOM_WIDTH_VALUE),
                (c"kilox_custom_height", LEGACY_CUSTOM_HEIGHT_VALUE),
                (c"kilox_rotation", c"Screen rotation; 0|90|180|270"),
                (
                    c"kilox_locale",
                    c"Locale (reload content); en-US|en-GB|id-ID|ja-JP|ru-RU|zh-CN"
                ),
                (c"kilox_dpad_mode", c"D-Pad mode; arrows|keypad|both"),
                (
                    c"kilox_left_analog",
                    c"Left analog stick; arrows|keypad8|keypad4|off"
                ),
                (
                    c"kilox_right_analog",
                    c"Right analog stick; radial_keypad|pointer|off"
                ),
                (c"kilox_keypad_shift", c"Keypad shift (R2); hold|toggle"),
                (c"kilox_key_repeat", c"Key repeat; on|off"),
                (
                    c"kilox_rotate_input",
                    c"Auto-rotate directional input; on|off"
                ),
                (c"kilox_rumble", c"Vibration / rumble; on|off"),
                (
                    c"kilox_frame_budget",
                    c"Frame instruction budget; 250000|100000|500000|1000000"
                ),
            ]
        );
    });

    assert!(load_bytes(LOCALE_FIXTURE));
    assert_eq!(
        active_options(),
        Options {
            device_profile: kilox_ffi::DeviceProfile::Generic,
            dimensions: (320, 240),
            rotation: ScreenRotation::Deg90Ccw,
            locale: "id-ID",
            dpad_mode: DpadMode::Keypad,
            left_analog: LeftAnalogMode::Keypad8,
            right_analog: RightAnalogMode::Pointer,
            keypad_shift: KeypadShiftMode::Toggle,
            key_repeat: false,
            rotate_input: false,
            rumble: false,
            frame_budget: 100_000,
        }
    );
    let av = av_info();
    assert_eq!(
        (av.geometry.base_width, av.geometry.base_height),
        (320, 240)
    );
    assert_eq!((av.geometry.max_width, av.geometry.max_height), (320, 240));
    assert_eq!(av.geometry.aspect_ratio, 4.0 / 3.0);
    retro_run();
    FRONTEND.with_borrow(|frontend| {
        assert_eq!(frontend.dimensions, Some((320, 240)));
        assert_eq!(frontend.first_row[2..8], [5, 105, 100, 45, 73, 68]); // id-ID
    });

    FRONTEND.with_borrow_mut(|frontend| {
        frontend.options = [Some(c"unknown"); 14];
        frontend.options[3] = Some(c"500000");
        frontend.options[4] = Some(c"both");
        frontend.options[8] = Some(c"on");
        frontend.updated = true;
    });
    retro_run();
    assert_eq!(active_options().frame_budget, 500_000);
    assert_eq!(active_options().dpad_mode, DpadMode::Both);
    assert!(active_options().key_repeat);
    assert_eq!(active_options().dimensions, (320, 240));
    assert_eq!(active_options().locale, "id-ID");
    assert_eq!(
        active_options().device_profile,
        kilox_ffi::DeviceProfile::Generic
    );
    FRONTEND.with_borrow_mut(|frontend| frontend.options[3] = Some(c"unknown"));
    retro_run();
    assert_eq!(active_options().frame_budget, 500_000);
    FRONTEND.with_borrow_mut(|frontend| {
        frontend.options[4] = Some(c"unknown");
        frontend.updated = true;
    });
    retro_run();
    assert_eq!(active_options().frame_budget, 250_000);
    assert_eq!(active_options().dpad_mode, DpadMode::Arrows);

    retro_unload_game();
    assert!(load_bytes(LOCALE_FIXTURE));
    assert_eq!(active_options(), Options::DEFAULT);
    retro_run();
    FRONTEND.with_borrow(|frontend| {
        assert_eq!(frontend.dimensions, Some((240, 320)));
        assert_eq!(frontend.first_row[2..8], [5, 101, 110, 45, 85, 83]); // en-US
    });
    retro_deinit();
}

#[test]
fn abi_restores_per_package_rms_on_reload_and_reset() {
    let _serial = ABI_TEST.lock().unwrap_or_else(|poison| poison.into_inner());
    let save = TempDirectory::new();
    init_frontend(Frontend {
        save_dir: Some(save.c_path()),
        ..Frontend::default()
    });
    assert!(load_bytes(FIXTURE));
    let digest = with_core(None, |core| {
        core.game.as_ref().map(|game| *game.engine.package_digest())
    })
    .unwrap();
    let name = digest
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let slot = save.0.join("kilox").join(format!("{name}.rms"));

    for _ in 0..60 {
        retro_run();
    }
    FRONTEND.with_borrow(|frontend| {
        assert_eq!(frontend.frames, 60);
        assert_eq!(frontend.last_video[0], 0x193049);
        assert_eq!(frontend.launch_color, 0x902001);
        assert_eq!(frontend.audio_frames, 44_100);
        assert!(frontend.heard_tone);
    });
    let first = fs::read(&slot).unwrap();
    assert!(!first.is_empty());

    retro_unload_game();
    assert!(load_bytes(FIXTURE));
    retro_run();
    FRONTEND.with_borrow(|frontend| assert_eq!(frontend.launch_color, 0x902002));
    let second = fs::read(&slot).unwrap();
    assert_ne!(first, second);

    retro_reset();
    retro_run();
    FRONTEND.with_borrow(|frontend| assert_eq!(frontend.launch_color, 0x902003));
    assert_ne!(second, fs::read(&slot).unwrap());
    retro_unload_game();
    retro_deinit();
}

#[test]
fn abi_plays_midi_with_external_soundfont_and_falls_back_to_builtin() {
    let _serial = ABI_TEST.lock().unwrap_or_else(|poison| poison.into_inner());
    let system = TempDirectory::new();
    fs::create_dir(system.0.join("kilox")).unwrap();
    let primary = system.0.join("kilox/soundfont.sf2");
    let fallback = system.0.join("default.sf2");
    let play = |expect_builtin_osd| {
        init_frontend(Frontend {
            system_dir: Some(system.c_path()),
            message_interface_version: 1,
            ..Frontend::default()
        });
        assert!(load_bytes(MIDI_FIXTURE));
        for _ in 0..60 {
            retro_run();
        }
        FRONTEND.with_borrow(|frontend| {
            assert_eq!(frontend.audio_frames, 44_100);
            assert!(frontend.heard_tone); // Manager.playTone in the first 250 ms.
            assert!(frontend.heard_late_audio); // Looping SMF stays audible via external or built-in SoundFont.
            let used_builtin = frontend
                .osd_messages
                .iter()
                .any(|msg| msg.to_str().unwrap().contains("built-in SoundFont"));
            assert_eq!(used_builtin, expect_builtin_osd);
        });
        retro_unload_game();
        retro_deinit();
    };

    fs::write(&primary, SOUNDFONT).unwrap();
    play(false);
    // Keep RIFF sizes valid but point the terminal instrument past the zone table.
    let mut invalid = SOUNDFONT.to_vec();
    let header = invalid
        .windows(4)
        .position(|bytes| bytes == b"inst")
        .unwrap();
    let terminal_zone = header + 8 + 22 + 20;
    invalid[terminal_zone..terminal_zone + 2].copy_from_slice(&100u16.to_le_bytes());
    fs::write(&primary, invalid).unwrap();
    // Corrupt primary is rejected cleanly and falls back to the built-in SoundFont.
    play(true);
    // Valid external fallback overrides the built-in SoundFont.
    fs::write(&fallback, SOUNDFONT).unwrap();
    play(false);
    // With no external SoundFonts present, built-in SoundFont keeps MIDI audible.
    fs::remove_file(&primary).unwrap();
    fs::remove_file(&fallback).unwrap();
    play(true);
}

#[test]
#[allow(unsafe_code)]
fn abi_serializes_and_unserializes_state_including_padded_buffers_and_rejects_corruption() {
    let _serial = ABI_TEST.lock().unwrap_or_else(|poison| poison.into_inner());
    init_frontend(Frontend {
        exercise_input: true,
        ..Frontend::default()
    });
    assert_eq!(retro_serialize_size(), 0);
    assert!(load_bytes(FIXTURE));

    // Verify core advertised RETRO_SERIALIZATION_QUIRK_CORE_VARIABLE_SIZE (1 << 2).
    FRONTEND.with_borrow(|frontend| {
        assert_eq!(frontend.serialization_quirks, Some(1 << 2));
    });

    // Run 1 frame (before key press at poll 2 and pointer at poll 4..=5).
    retro_run();
    let early_video = FRONTEND.with_borrow(|frontend| frontend.last_video);
    assert_eq!(early_video, [0x193049, 0x41baf2, 0x193049, 0x193049]);

    let size = retro_serialize_size();
    assert!(size > 64);

    // Null and undersized buffers must fail cleanly.
    // SAFETY: `retro_serialize` rejects null pointers before forming any slice.
    assert!(!unsafe { retro_serialize(std::ptr::null_mut(), size) });
    let mut too_small = vec![0u8; size - 1];
    // SAFETY: `too_small` is an exclusively owned, writable buffer of `too_small.len()` bytes
    // with no aliasing for the duration of this synchronous call.
    assert!(!unsafe { retro_serialize(too_small.as_mut_ptr().cast(), too_small.len()) });

    // Exact-size save into genuinely uninitialized memory (matching C malloc())
    // and oversized (padded) save must both succeed.
    let mut exact_uninit: Vec<MaybeUninit<u8>> = vec![MaybeUninit::uninit(); size];
    let mut padded = vec![0xBBu8; size + 128];
    // SAFETY: `exact_uninit` and `padded` are exclusively owned, writable buffers passed
    // sequentially with their exact byte lengths and no aliasing.
    let exact: Vec<u8> = unsafe {
        assert!(retro_serialize(
            exact_uninit.as_mut_ptr().cast(),
            exact_uninit.len()
        ));
        assert!(retro_serialize(padded.as_mut_ptr().cast(), padded.len()));
        exact_uninit.into_iter().map(|b| b.assume_init()).collect()
    };
    assert!(padded[size..].iter().all(|&b| b == 0));

    // Advance past key + pointer input so visible screen changes.
    for _ in 0..10 {
        retro_run();
    }
    let mutated_video = FRONTEND.with_borrow(|frontend| frontend.last_video);
    assert_eq!(mutated_video, [0x193049, 0x41baf2, 0xeabe33, 0x43c780]);

    // Corrupt snapshot must fail without altering live state.
    let mut corrupt = exact.clone();
    corrupt[size / 2] ^= 0x55;
    // SAFETY: `retro_unserialize` rejects null pointers before forming any slice.
    assert!(!unsafe { retro_unserialize(std::ptr::null(), size) });
    // SAFETY: `corrupt` is a live, readable buffer of `corrupt.len()` bytes with no mutable aliasing.
    assert!(!unsafe { retro_unserialize(corrupt.as_ptr().cast(), corrupt.len()) });
    FRONTEND.with_borrow_mut(|frontend| frontend.exercise_input = false);
    retro_run();
    FRONTEND.with_borrow(|frontend| assert_eq!(frontend.last_video, mutated_video));

    // Unserialize from padded buffer and verify screen reverts to early_video!
    // SAFETY: `padded` is a live, readable buffer of `padded.len()` bytes with no mutable aliasing.
    unsafe {
        assert!(retro_unserialize(padded.as_ptr().cast(), padded.len()));
    }
    retro_run();
    FRONTEND.with_borrow(|frontend| assert_eq!(frontend.last_video, early_video));

    // Also unserialize from exact buffer and verify identical behavior.
    // SAFETY: `exact` is a live, readable buffer of `exact.len()` bytes with no mutable aliasing.
    unsafe {
        assert!(retro_unserialize(exact.as_ptr().cast(), exact.len()));
    }
    retro_run();
    FRONTEND.with_borrow(|frontend| assert_eq!(frontend.last_video, early_video));

    retro_unload_game();
    assert_eq!(retro_serialize_size(), 0);
    retro_deinit();
}

#[allow(unsafe_code)]
fn load_bytes(bytes: &[u8]) -> bool {
    let info = GameInfo {
        path: null(),
        data: bytes.as_ptr().cast(),
        size: bytes.len(),
        meta: null(),
    };
    // SAFETY: The info and JAR data are live throughout load.
    unsafe { retro_load_game(&info) }
}

#[allow(unsafe_code)]
fn av_info() -> AvInfo {
    let mut info = MaybeUninit::uninit();
    // SAFETY: The core initializes a writable frontend-owned AV structure.
    unsafe {
        retro_get_system_av_info(info.as_mut_ptr());
        info.assume_init()
    }
}

fn active_options() -> Options {
    with_core(None, |core| core.game.as_ref().map(|game| game.options)).unwrap()
}

struct TempDirectory(PathBuf);

impl TempDirectory {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "kilox-libretro-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn c_path(&self) -> CString {
        CString::new(self.0.to_str().unwrap()).unwrap()
    }
}

impl Drop for TempDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
