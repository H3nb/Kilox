// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn abi_registers_core_options_v2_descriptors_and_osd_messages() {
    let _serial = ABI_TEST.lock().unwrap_or_else(|poison| poison.into_inner());
    let mut opts = [None; 14];
    opts[7] = Some(c"toggle");
    init_frontend(Frontend {
        options: opts,
        core_options_version: 2,
        message_interface_version: 1,
        toggle_r2_polls: true,
        ..Frontend::default()
    });
    FRONTEND.with_borrow(|frontend| {
        assert!(frontend.registered.is_empty());
        let cats: Vec<_> = frontend
            .v2_categories
            .iter()
            .map(CString::as_c_str)
            .collect();
        assert_eq!(cats, [c"system", c"controls", c"performance"]);
        let defs: Vec<_> = frontend
            .v2_definitions
            .iter()
            .map(CString::as_c_str)
            .collect();
        assert_eq!(defs.len(), 14);
        assert_eq!(frontend.input_descriptors.len(), 20);
        assert!(frontend.keyboard_callback.is_some());
        assert!(frontend.rumble_queried);
    });

    assert!(load_bytes(FIXTURE));
    // Missing SoundFont emitted an OSD toast, and descriptors reflect Toggle shift.
    FRONTEND.with_borrow(|frontend| {
        assert!(frontend
            .osd_messages
            .iter()
            .any(|msg| msg.to_str().unwrap().contains("SoundFont")));
        assert!(frontend
            .input_descriptors
            .iter()
            .any(|&(_, _, id, ref d)| id == 13 && d.as_c_str() == c"Keypad Shift (Toggle)"));
    });

    // Polls 1 and 3 tap R2 in Toggle mode -> OSD ON then OSD OFF.
    for _ in 0..4 {
        retro_run();
    }
    FRONTEND.with_borrow(|frontend| {
        let messages: Vec<_> = frontend
            .osd_messages
            .iter()
            .map(CString::as_c_str)
            .collect();
        assert!(messages.contains(&c"Kilox: Keypad Mode ON"));
        assert!(messages.contains(&c"Kilox: Keypad Mode OFF"));
    });

    // Live control option update re-registers descriptors.
    FRONTEND.with_borrow_mut(|frontend| {
        frontend.options[4] = Some(c"keypad");
        frontend.updated = true;
    });
    retro_run();
    FRONTEND.with_borrow(|frontend| {
        assert!(frontend
            .input_descriptors
            .iter()
            .any(|&(_, _, id, ref d)| id == 4 && d.as_c_str() == c"Keypad 2 (Up)"));
    });
    retro_unload_game();
    retro_deinit();
}

#[test]
fn abi_radial_keypad_r3_drives_numeric_five_on_guest_canvas() {
    let _serial = ABI_TEST.lock().unwrap_or_else(|poison| poison.into_inner());
    init_frontend(Frontend {
        right_stick_r3_mode: true,
        ..Frontend::default()
    });
    assert!(load_bytes(FIXTURE));
    for _ in 0..10 {
        retro_run();
    }
    FRONTEND.with_borrow(|frontend| {
        assert_eq!(
            frontend.last_video,
            [0x193049, 0x41baf2, 0xeabe33, 0x43c780]
        );
    });
    retro_unload_game();
    retro_deinit();
}

#[test]
fn abi_supports_expanded_presets_and_custom_resolutions() {
    let _serial = ABI_TEST.lock().unwrap_or_else(|poison| poison.into_inner());
    let cases = [
        (
            {
                let mut o = [None; 14];
                o[1] = Some(c"480x800");
                o
            },
            (480, 800),
        ),
        (
            {
                let mut o = [None; 14];
                o[1] = Some(c"custom");
                o[9] = Some(c"176");
                o[10] = Some(c"208");
                o
            },
            (176, 208),
        ),
        (
            {
                let mut o = [None; 14];
                o[1] = Some(c"132x176");
                o
            },
            (132, 176),
        ),
    ];

    for (opts, expected) in cases {
        init_frontend(Frontend {
            options: opts,
            ..Frontend::default()
        });
        assert!(load_bytes(LOCALE_FIXTURE));
        let av = av_info();
        assert_eq!((av.geometry.base_width, av.geometry.base_height), expected);
        retro_run();
        FRONTEND.with_borrow(|frontend| {
            assert_eq!(frontend.dimensions, Some(expected));
        });
        retro_unload_game();
        retro_deinit();
    }
}

#[test]
fn abi_keyboard_callback_and_multitouch_drive_guest_canvas() {
    let _serial = ABI_TEST.lock().unwrap_or_else(|poison| poison.into_inner());
    init_frontend(Frontend {
        multitouch_mode: true,
        ..Frontend::default()
    });
    let kb = FRONTEND
        .with_borrow(|frontend| frontend.keyboard_callback)
        .expect("keyboard callback must be registered");
    assert!(load_bytes(FIXTURE));

    // Poll 1: idle.
    retro_run();
    // Poll 2: press RETROK_KP5 (261) via keyboard callback (matches custom mobile overlay).
    kb(true, 261, 0, 0);
    retro_run();
    kb(false, 261, 0, 0);
    // Polls 3..=10: multitouch POINTER_COUNT=2 fires at polls 4..=5.
    for _ in 0..8 {
        retro_run();
    }
    FRONTEND.with_borrow(|frontend| {
        assert_eq!(
            frontend.last_video,
            [0x193049, 0x41baf2, 0xeabe33, 0x43c780]
        );
    });
    retro_unload_game();
    retro_deinit();
}

#[test]
fn abi_rotation_updates_live_and_rumble_interface_is_wired() {
    let _serial = ABI_TEST.lock().unwrap_or_else(|poison| poison.into_inner());
    let mut opts = [None; 14];
    opts[11] = Some(c"90");
    init_frontend(Frontend {
        options: opts,
        ..Frontend::default()
    });
    assert!(load_bytes(FIXTURE));
    FRONTEND.with_borrow(|frontend| {
        assert!(frontend.rumble_queried);
        assert_eq!(frontend.rotations.as_slice(), &[1]);
    });

    // Change rotation live to 270 deg CCW (90 deg CW).
    FRONTEND.with_borrow_mut(|frontend| {
        frontend.options[11] = Some(c"270");
        frontend.updated = true;
    });
    retro_run();
    FRONTEND.with_borrow(|frontend| {
        assert_eq!(frontend.rotations.as_slice(), &[1, 3]);
    });

    // Change back to 0 deg live.
    FRONTEND.with_borrow_mut(|frontend| {
        frontend.options[11] = Some(c"0");
        frontend.updated = true;
    });
    retro_run();
    FRONTEND.with_borrow(|frontend| {
        assert_eq!(frontend.rotations.as_slice(), &[1, 3, 0]);
    });
    retro_unload_game();
    retro_deinit();
}
