// SPDX-License-Identifier: GPL-3.0-only

use std::cell::RefCell;
use std::ffi::{c_int, CStr, CString};
use std::mem::MaybeUninit;
use std::ptr::null;

use super::*;
use crate::content::AUDIO_FRAMES;

const FIXTURE: &[u8] = include_bytes!("../../../tests/fixtures/android-embedding.jar");

#[derive(Default)]
struct Frontend {
    polls: usize,
    format_requests: usize,
    reject_format: bool,
    frames: usize,
    last_video: [u32; 4],
    audio_batches: usize,
    audio_frames: usize,
    heard_tone: bool,
    scalar_samples: usize,
}

thread_local! {
    static FRONTEND: RefCell<Frontend> = RefCell::default();
}

#[allow(unsafe_code)]
unsafe extern "C" fn environment(command: c_uint, data: *mut c_void) -> bool {
    if command != 10 || data.is_null() {
        return false;
    }
    // SAFETY: SET_PIXEL_FORMAT supplies a readable enum represented by a C int.
    let format = unsafe { data.cast::<c_int>().read() };
    FRONTEND.with_borrow_mut(|frontend| {
        frontend.format_requests += 1;
        format == 1 && !frontend.reject_format
    })
}

#[allow(unsafe_code)]
unsafe extern "C" fn video(data: *const c_void, width: c_uint, height: c_uint, pitch: usize) {
    if data.is_null() || (width, height, pitch) != (240, 320, 960) {
        return;
    }
    // SAFETY: The callback borrows a full frame for the duration of this call.
    let pixels = unsafe { std::slice::from_raw_parts(data.cast::<u32>(), 240 * 320) };
    let rgb = |x: usize, y: usize| pixels[y * 240 + x] & 0x00ff_ffff;
    FRONTEND.with_borrow_mut(|frontend| {
        frontend.frames += 1;
        frontend.last_video = [rgb(0, 0), rgb(16, 16), rgb(16, 96), rgb(128, 96)];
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
        frontend.heard_tone |= samples.iter().any(|&sample| sample != 0);
    });
    frames
}

extern "C" fn audio_sample(_: i16, _: i16) {
    FRONTEND.with_borrow_mut(|frontend| frontend.scalar_samples += 1);
}

extern "C" fn input_poll() {
    FRONTEND.with_borrow_mut(|frontend| frontend.polls += 1);
}

extern "C" fn input_state(port: c_uint, device: c_uint, index: c_uint, id: c_uint) -> i16 {
    let polls = FRONTEND.with_borrow(|frontend| frontend.polls);
    match (port, device, index, id, polls) {
        (0, DEVICE_JOYPAD, 0, 9, 2) => 1, // X yields numeric 5.
        (0, DEVICE_POINTER, 0, POINTER_PRESSED, 4..=5) => 1,
        _ => 0, // The pointer coordinates stay at the screen center.
    }
}

#[test]
#[allow(unsafe_code)]
fn abi_loads_fixture_runs_sixty_frames_and_releases_content() {
    retro_deinit();
    FRONTEND.with_borrow_mut(|frontend| *frontend = Frontend::default());
    retro_set_environment(Some(environment));
    retro_set_video_refresh(Some(video));
    retro_set_audio_sample(Some(audio_sample));
    retro_set_audio_sample_batch(Some(audio));
    retro_set_input_poll(Some(input_poll));
    retro_set_input_state(Some(input_state));
    retro_init();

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
