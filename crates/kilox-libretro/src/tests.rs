// SPDX-License-Identifier: GPL-3.0-only

mod controls;

use std::cell::RefCell;
use std::ffi::{c_int, CStr, CString};
use std::fs;
use std::mem::MaybeUninit;
use std::path::PathBuf;
use std::ptr::null;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::content::AUDIO_FRAMES;
use crate::keyboard::{KeyboardCallback, KeyboardEvent};
use crate::options::{
    CoreOptionsV2, DpadMode, KeypadShiftMode, LeftAnalogMode, RightAnalogMode, Variable,
};
use crate::resolution::{
    LEGACY_CUSTOM_HEIGHT_VALUE, LEGACY_CUSTOM_WIDTH_VALUE, LEGACY_RESOLUTION_VALUE,
};
use crate::rotation::ScreenRotation;
use crate::rumble::RumbleInterface;

const FIXTURE: &[u8] = include_bytes!("../../../tests/fixtures/android-embedding.jar");
const LOCALE_FIXTURE: &[u8] = include_bytes!("../../../tests/fixtures/wall-clock-midlet.jar");
const MIDI_FIXTURE: &[u8] = include_bytes!("../../../tests/fixtures/midi-rms-48_0.jar");
const SOUNDFONT: &[u8] = include_bytes!("../../../tests/fixtures/embedding-sine.sf2");
static ABI_TEST: Mutex<()> = Mutex::new(());

#[derive(Default)]
struct Frontend {
    polls: usize,
    exercise_input: bool,
    format_requests: usize,
    reject_format: bool,
    frames: usize,
    last_video: [u32; 4],
    launch_color: u32,
    first_row: [u32; 8],
    dimensions: Option<(u32, u32)>,
    audio_batches: usize,
    audio_frames: usize,
    heard_tone: bool,
    heard_late_audio: bool,
    scalar_samples: usize,
    options: [Option<&'static CStr>; 14],
    registered: Vec<(CString, CString)>,
    core_options_version: c_uint,
    v2_categories: Vec<CString>,
    v2_definitions: Vec<CString>,
    input_descriptors: Vec<(c_uint, c_uint, c_uint, CString)>,
    keyboard_callback: Option<KeyboardEvent>,
    rotations: Vec<c_uint>,
    rumble_queried: bool,
    rumble_events: Vec<(c_int, u16)>,
    message_interface_version: c_uint,
    osd_messages: Vec<CString>,
    updated: bool,
    save_dir: Option<CString>,
    system_dir: Option<CString>,
    serialization_quirks: Option<u64>,
    right_stick_r3_mode: bool,
    toggle_r2_polls: bool,
    multitouch_mode: bool,
}

thread_local! {
    static FRONTEND: RefCell<Frontend> = RefCell::default();
}

#[allow(unsafe_code)]
unsafe extern "C" fn environment(command: c_uint, data: *mut c_void) -> bool {
    if data.is_null() {
        return false;
    }
    FRONTEND.with_borrow_mut(|frontend| match command {
        1 => {
            // SAFETY: SET_ROTATION supplies one readable unsigned rotation value.
            let rot = unsafe { data.cast::<c_uint>().read() };
            frontend.rotations.push(rot);
            true
        }
        6 => {
            #[repr(C)]
            struct LegacyMsg {
                msg: *const c_char,
                _frames: c_uint,
            }
            // SAFETY: SET_MESSAGE supplies a readable legacy retro_message.
            let msg = unsafe { &*data.cast::<LegacyMsg>() };
            if !msg.msg.is_null() {
                frontend
                    .osd_messages
                    .push(unsafe { CStr::from_ptr(msg.msg) }.to_owned());
            }
            true
        }
        9 | 31 => {
            let path = if command == 9 {
                &frontend.system_dir
            } else {
                &frontend.save_dir
            };
            // SAFETY: The directory commands supply a writable C string pointer slot.
            unsafe {
                data.cast::<*const c_char>()
                    .write(path.as_ref().map_or(null(), |path| path.as_ptr()))
            };
            true
        }
        10 => {
            // SAFETY: SET_PIXEL_FORMAT supplies a readable enum represented by a C int.
            let format = unsafe { data.cast::<c_int>().read() };
            frontend.format_requests += 1;
            format == 1 && !frontend.reject_format
        }
        11 => {
            #[repr(C)]
            struct Desc {
                _port: c_uint,
                device: c_uint,
                index: c_uint,
                id: c_uint,
                description: *const c_char,
            }
            frontend.input_descriptors.clear();
            let mut next = data.cast::<Desc>();
            // SAFETY: SET_INPUT_DESCRIPTORS passes a NULL-terminated array.
            while !unsafe { (*next).description.is_null() } {
                unsafe {
                    frontend.input_descriptors.push((
                        (*next).device,
                        (*next).index,
                        (*next).id,
                        CStr::from_ptr((*next).description).to_owned(),
                    ));
                    next = next.add(1);
                }
            }
            true
        }
        12 => {
            // SAFETY: SET_KEYBOARD_CALLBACK supplies a readable KeyboardCallback.
            let cb = unsafe { &*data.cast::<KeyboardCallback>() };
            frontend.keyboard_callback = Some(cb.callback);
            true
        }
        15 => {
            // SAFETY: GET_VARIABLE supplies one writable Variable and a valid key.
            let option = unsafe { &mut *data.cast::<Variable>() };
            let key = unsafe { CStr::from_ptr(option.key) };
            let value = match key.to_bytes() {
                b"kilox_device_profile" => frontend.options[0],
                b"kilox_resolution" => frontend.options[1],
                b"kilox_locale" => frontend.options[2],
                b"kilox_frame_budget" => frontend.options[3],
                b"kilox_dpad_mode" => frontend.options[4],
                b"kilox_left_analog" => frontend.options[5],
                b"kilox_right_analog" => frontend.options[6],
                b"kilox_keypad_shift" => frontend.options[7],
                b"kilox_key_repeat" => frontend.options[8],
                b"kilox_custom_width" => frontend.options[9],
                b"kilox_custom_height" => frontend.options[10],
                b"kilox_rotation" => frontend.options[11],
                b"kilox_rotate_input" => frontend.options[12],
                b"kilox_rumble" => frontend.options[13],
                _ => None,
            };
            option.value = value.map_or(null(), CStr::as_ptr);
            true
        }
        16 => {
            // SAFETY: SET_VARIABLES supplies an array terminated by an entry with a null key.
            let mut next = data.cast::<Variable>();
            while !unsafe { (*next).key.is_null() } {
                unsafe {
                    frontend.registered.push((
                        CStr::from_ptr((*next).key).to_owned(),
                        CStr::from_ptr((*next).value).to_owned(),
                    ));
                    next = next.add(1);
                }
            }
            true
        }
        17 => {
            // SAFETY: GET_VARIABLE_UPDATE supplies a writable C bool.
            unsafe {
                data.cast::<bool>()
                    .write(std::mem::take(&mut frontend.updated))
            };
            true
        }
        23 => {
            frontend.rumble_queried = true;
            // SAFETY: GET_RUMBLE_INTERFACE supplies one writable RumbleInterface.
            unsafe {
                data.cast::<RumbleInterface>().write(RumbleInterface {
                    set_rumble_state: Some(mock_rumble_state),
                });
            }
            true
        }
        44 => {
            // SAFETY: SET_SERIALIZATION_QUIRKS supplies a readable/writable uint64_t bitmask.
            let quirks = unsafe { data.cast::<u64>().read() };
            frontend.serialization_quirks = Some(quirks);
            true
        }
        52 => {
            if frontend.core_options_version == 0 {
                return false;
            }
            // SAFETY: GET_CORE_OPTIONS_VERSION writes one unsigned int.
            unsafe { data.cast::<c_uint>().write(frontend.core_options_version) };
            true
        }
        59 => {
            if frontend.message_interface_version == 0 {
                return false;
            }
            // SAFETY: GET_MESSAGE_INTERFACE_VERSION writes one unsigned int.
            unsafe {
                data.cast::<c_uint>()
                    .write(frontend.message_interface_version)
            };
            true
        }
        60 => {
            #[repr(C)]
            struct MsgExt {
                msg: *const c_char,
                _duration: c_uint,
                _priority: c_uint,
                _level: c_int,
                _target: c_int,
                _kind: c_int,
                _progress: i8,
            }
            // SAFETY: SET_MESSAGE_EXT supplies a readable retro_message_ext.
            let msg = unsafe { &*data.cast::<MsgExt>() };
            if !msg.msg.is_null() {
                frontend
                    .osd_messages
                    .push(unsafe { CStr::from_ptr(msg.msg) }.to_owned());
            }
            true
        }
        67 => {
            // SAFETY: SET_CORE_OPTIONS_V2 supplies NULL-terminated category & definition arrays.
            let payload = unsafe { &*data.cast::<CoreOptionsV2>() };
            frontend.v2_categories.clear();
            frontend.v2_definitions.clear();
            let mut cat = payload.categories;
            while !cat.is_null() && !unsafe { (*cat).key.is_null() } {
                unsafe {
                    frontend
                        .v2_categories
                        .push(CStr::from_ptr((*cat).key).to_owned());
                    cat = cat.add(1);
                }
            }
            let mut def = payload.definitions;
            while !def.is_null() && !unsafe { (*def).key.is_null() } {
                unsafe {
                    frontend
                        .v2_definitions
                        .push(CStr::from_ptr((*def).key).to_owned());
                    def = def.add(1);
                }
            }
            true
        }
        _ => false,
    })
}

#[allow(unsafe_code)]
unsafe extern "C" fn video(data: *const c_void, width: c_uint, height: c_uint, pitch: usize) {
    if data.is_null() || width < 129 || height < 97 || pitch != width as usize * size_of::<u32>() {
        return;
    }
    // SAFETY: The callback borrows a full frame for the duration of this call.
    let pixels =
        unsafe { std::slice::from_raw_parts(data.cast::<u32>(), width as usize * height as usize) };
    let rgb = |x: usize, y: usize| pixels[y * width as usize + x] & 0x00ff_ffff;
    FRONTEND.with_borrow_mut(|frontend| {
        frontend.frames += 1;
        frontend.dimensions = Some((width, height));
        frontend.last_video = [rgb(0, 0), rgb(16, 16), rgb(16, 96), rgb(128, 96)];
        frontend.launch_color = rgb(128, 16);
        frontend.first_row = std::array::from_fn(|x| rgb(x, 0));
    });
}

#[allow(unsafe_code)]
unsafe extern "C" fn audio(data: *const i16, frames: usize) -> usize {
    if data.is_null() || frames != AUDIO_FRAMES {
        return 0;
    }
    // SAFETY: Libretro audio batches provide two i16 samples per frame.
    let samples = unsafe { std::slice::from_raw_parts(data, 2 * frames) };
    FRONTEND.with_borrow_mut(|frontend| {
        frontend.audio_batches += 1;
        frontend.audio_frames += frames;
        let nonzero = samples.iter().any(|&sample| sample != 0);
        frontend.heard_tone |= nonzero;
        frontend.heard_late_audio |= frontend.audio_batches > 45 && nonzero;
    });
    frames
}

extern "C" fn audio_sample(_: i16, _: i16) {
    FRONTEND.with_borrow_mut(|frontend| frontend.scalar_samples += 1);
}

extern "C" fn mock_rumble_state(_port: c_uint, effect: c_int, strength: u16) -> bool {
    FRONTEND.with_borrow_mut(|frontend| frontend.rumble_events.push((effect, strength)));
    true
}

extern "C" fn input_poll() {
    FRONTEND.with_borrow_mut(|frontend| frontend.polls += 1);
}

extern "C" fn input_state(port: c_uint, device: c_uint, index: c_uint, id: c_uint) -> i16 {
    let (exercise_input, right_stick_r3_mode, toggle_r2_polls, multitouch_mode, polls) = FRONTEND
        .with_borrow(|frontend| {
            (
                frontend.exercise_input,
                frontend.right_stick_r3_mode,
                frontend.toggle_r2_polls,
                frontend.multitouch_mode,
                frontend.polls,
            )
        });
    if toggle_r2_polls && (port, device, index, id) == (0, DEVICE_JOYPAD, 0, 13) {
        return i16::from(matches!(polls, 1 | 3));
    }
    if multitouch_mode && port == 0 && device == DEVICE_POINTER {
        return match (index, id, polls) {
            (0, POINTER_COUNT, 4..=5) => 2,
            (0, POINTER_PRESSED, 4..=5) => 1,
            (1, POINTER_PRESSED, 4..=5) => 1,
            (1, POINTER_X, 4..=5) => 0x4000,
            (1, POINTER_Y, 4..=5) => -0x4000,
            _ => 0,
        };
    }
    if right_stick_r3_mode && port == 0 {
        return match (device, index, id, polls) {
            (DEVICE_JOYPAD, 0, 15, 2) => 1, // R3 yields '5' in RadialKeypad mode.
            (DEVICE_POINTER, 0, POINTER_PRESSED, 4..=5) => 1,
            _ => 0,
        };
    }
    if !exercise_input {
        return 0;
    }
    match (port, device, index, id, polls) {
        (0, DEVICE_JOYPAD, 0, 9, 2) => 1, // X yields numeric 5.
        (0, DEVICE_POINTER, 0, POINTER_PRESSED, 4..=5) => 1,
        _ => 0, // The pointer coordinates stay at the screen center.
    }
}

fn init_frontend(frontend: Frontend) {
    retro_deinit();
    FRONTEND.with_borrow_mut(|state| *state = frontend);
    retro_set_environment(Some(environment));
    retro_set_video_refresh(Some(video));
    retro_set_audio_sample(Some(audio_sample));
    retro_set_audio_sample_batch(Some(audio));
    retro_set_input_poll(Some(input_poll));
    retro_set_input_state(Some(input_state));
    retro_init();
}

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
    unsafe {
        assert!(!retro_serialize(std::ptr::null_mut(), size));
        let mut too_small = vec![0u8; size - 1];
        assert!(!retro_serialize(
            too_small.as_mut_ptr().cast(),
            too_small.len()
        ));
    }

    // Exact-size save and oversized (padded) save must both succeed.
    let mut exact = vec![0xAAu8; size];
    let mut padded = vec![0xBBu8; size + 128];
    unsafe {
        assert!(retro_serialize(exact.as_mut_ptr().cast(), exact.len()));
        assert!(retro_serialize(padded.as_mut_ptr().cast(), padded.len()));
    }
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
    unsafe {
        assert!(!retro_unserialize(std::ptr::null(), size));
        assert!(!retro_unserialize(corrupt.as_ptr().cast(), corrupt.len()));
    }
    FRONTEND.with_borrow_mut(|frontend| frontend.exercise_input = false);
    retro_run();
    FRONTEND.with_borrow(|frontend| assert_eq!(frontend.last_video, mutated_video));

    // Unserialize from padded buffer and verify screen reverts to early_video!
    unsafe {
        assert!(retro_unserialize(padded.as_ptr().cast(), padded.len()));
    }
    retro_run();
    FRONTEND.with_borrow(|frontend| assert_eq!(frontend.last_video, early_video));

    // Also unserialize from exact buffer and verify identical behavior.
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
