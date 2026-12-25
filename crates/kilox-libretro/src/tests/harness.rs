// SPDX-License-Identifier: MPL-2.0

use std::cell::RefCell;
use std::ffi::{c_int, CStr, CString};
use std::ptr::null;

use super::super::*;
use crate::content::AUDIO_FRAMES;
use crate::keyboard::{KeyboardCallback, KeyboardEvent};
use crate::options::{CoreOptionsV2, Variable};
use crate::rumble::RumbleInterface;

pub(super) const FIXTURE: &[u8] =
    include_bytes!("../../../../tests/fixtures/android-embedding.jar");
pub(super) const LOCALE_FIXTURE: &[u8] =
    include_bytes!("../../../../tests/fixtures/wall-clock-midlet.jar");
pub(super) const MIDI_FIXTURE: &[u8] =
    include_bytes!("../../../../tests/fixtures/midi-rms-48_0.jar");
pub(super) const SOUNDFONT: &[u8] = include_bytes!("../../../../tests/fixtures/embedding-sine.sf2");
pub(super) static ABI_TEST: Mutex<()> = Mutex::new(());

#[derive(Default)]
pub(super) struct Frontend {
    pub(super) polls: usize,
    pub(super) exercise_input: bool,
    pub(super) format_requests: usize,
    pub(super) reject_format: bool,
    pub(super) frames: usize,
    pub(super) last_video: [u32; 4],
    pub(super) launch_color: u32,
    pub(super) first_row: [u32; 8],
    pub(super) dimensions: Option<(u32, u32)>,
    pub(super) audio_batches: usize,
    pub(super) audio_frames: usize,
    pub(super) heard_tone: bool,
    pub(super) heard_late_audio: bool,
    pub(super) scalar_samples: usize,
    pub(super) options: [Option<&'static CStr>; 14],
    pub(super) registered: Vec<(CString, CString)>,
    pub(super) core_options_version: c_uint,
    pub(super) v2_categories: Vec<CString>,
    pub(super) v2_definitions: Vec<CString>,
    pub(super) input_descriptors: Vec<(c_uint, c_uint, c_uint, CString)>,
    pub(super) keyboard_callback: Option<KeyboardEvent>,
    pub(super) rotations: Vec<c_uint>,
    pub(super) rumble_queried: bool,
    pub(super) rumble_events: Vec<(c_int, u16)>,
    pub(super) message_interface_version: c_uint,
    pub(super) osd_messages: Vec<CString>,
    pub(super) updated: bool,
    pub(super) save_dir: Option<CString>,
    pub(super) system_dir: Option<CString>,
    pub(super) serialization_quirks: Option<u64>,
    pub(super) right_stick_r3_mode: bool,
    pub(super) toggle_r2_polls: bool,
    pub(super) multitouch_mode: bool,
}

thread_local! {
    pub(super) static FRONTEND: RefCell<Frontend> = RefCell::default();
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
                // SAFETY: `msg.msg` was verified non-null and comes from `Callbacks::osd`
                // as a live NUL-terminated `&CStr` for the duration of this synchronous call.
                let text = unsafe { CStr::from_ptr(msg.msg) }.to_owned();
                frontend.osd_messages.push(text);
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
            // SAFETY: `descriptors::register` passes a live `InputDescriptor` array
            // terminated by a sentinel with `description.is_null()`.
            while !unsafe { (*next).description.is_null() } {
                // SAFETY: `next` points to a non-sentinel element within the live array,
                // its `description` is a static NUL-terminated C string, and `next.add(1)`
                // advances to the next element or the terminating sentinel.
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
            // SAFETY: GET_VARIABLE supplies one live, writable `Variable`.
            let option = unsafe { &mut *data.cast::<Variable>() };
            if option.key.is_null() {
                return false;
            }
            // SAFETY: `option.key` was verified non-null and points to a static
            // NUL-terminated option key C string from `options.rs`.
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
            let mut next = data.cast::<Variable>();
            // SAFETY: `options::register_legacy` passes a live `Variable` array
            // terminated by a sentinel with `key.is_null()`.
            while !unsafe { (*next).key.is_null() } {
                // SAFETY: `next` points to a non-sentinel `Variable` within the live array,
                // both `key` and `value` are static NUL-terminated C strings, and `next.add(1)`
                // advances to the next entry or the terminating sentinel.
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
                // SAFETY: `msg.msg` was verified non-null and comes from `Callbacks::osd`
                // as a live NUL-terminated `&CStr` for the duration of this synchronous call.
                let text = unsafe { CStr::from_ptr(msg.msg) }.to_owned();
                frontend.osd_messages.push(text);
            }
            true
        }
        67 => {
            // SAFETY: SET_CORE_OPTIONS_V2 supplies NULL-terminated category & definition arrays.
            let payload = unsafe { &*data.cast::<CoreOptionsV2>() };
            frontend.v2_categories.clear();
            frontend.v2_definitions.clear();
            let mut cat = payload.categories;
            // SAFETY: When non-null, `payload.categories` points to a live
            // `CoreOptionV2Category` array terminated by a `key.is_null()` sentinel.
            while !cat.is_null() && !unsafe { (*cat).key.is_null() } {
                // SAFETY: `cat` points to a non-sentinel category in the live array,
                // its `key` is a static NUL-terminated C string, and `cat.add(1)` stays in bounds.
                unsafe {
                    frontend
                        .v2_categories
                        .push(CStr::from_ptr((*cat).key).to_owned());
                    cat = cat.add(1);
                }
            }
            let mut def = payload.definitions;
            // SAFETY: When non-null, `payload.definitions` points to a live
            // `CoreOptionV2Definition` array terminated by a `key.is_null()` sentinel.
            while !def.is_null() && !unsafe { (*def).key.is_null() } {
                // SAFETY: `def` points to a non-sentinel definition in the live array,
                // its `key` is a static NUL-terminated C string, and `def.add(1)` stays in bounds.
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

#[allow(unsafe_code)]
unsafe extern "C" fn audio_sample(_: i16, _: i16) {
    FRONTEND.with_borrow_mut(|frontend| frontend.scalar_samples += 1);
}

#[allow(unsafe_code)]
unsafe extern "C" fn mock_rumble_state(_port: c_uint, effect: c_int, strength: u16) -> bool {
    FRONTEND.with_borrow_mut(|frontend| frontend.rumble_events.push((effect, strength)));
    true
}

#[allow(unsafe_code)]
unsafe extern "C" fn input_poll() {
    FRONTEND.with_borrow_mut(|frontend| frontend.polls += 1);
}

#[allow(unsafe_code)]
unsafe extern "C" fn input_state(port: c_uint, device: c_uint, index: c_uint, id: c_uint) -> i16 {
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

pub(super) fn init_frontend(frontend: Frontend) {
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
