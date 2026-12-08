// SPDX-License-Identifier: GPL-3.0-only
//! Libretro host boundary for the single-owner Kilox embedding facade.

#![deny(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

mod abi;
mod analog;
mod content;
mod descriptors;
mod input;
mod keyboard;
mod options;
mod resolution;
mod rotation;
mod rumble;
mod storage;

use std::ffi::{c_char, c_uint, c_void};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Mutex;

use abi::{
    AudioBatch, AudioSample, AvInfo, Callbacks, Environment, GameInfo, Geometry, InputPoll,
    InputState, SystemInfo, Timing, VideoRefresh, LOG_INFO,
};
use analog::{
    AnalogInput, StickSample, ANALOG_LEFT, ANALOG_RIGHT, ANALOG_X, ANALOG_Y, DEVICE_ANALOG,
};
use content::{Game, LoadError};
use input::{
    DEVICE_JOYPAD, DEVICE_MASK, DEVICE_POINTER, MAX_TOUCH_POINTERS, POINTER_COUNT, POINTER_PRESSED,
    POINTER_X, POINTER_Y,
};
use options::Options;

const FRAME_RATE: u32 = 60;
const SAMPLE_RATE: u32 = 44_100;
const FRAME_NANOS: u64 = 16_666_667;

struct Core {
    callbacks: Callbacks,
    game: Option<Game>,
    device: u32,
}

impl Core {
    const fn new() -> Self {
        Self {
            callbacks: Callbacks::new(),
            game: None,
            device: DEVICE_JOYPAD,
        }
    }

    fn frame(&mut self) {
        let callbacks = self.callbacks;
        if let Some(poll) = callbacks.input_poll {
            poll();
        }
        let Some(game) = &mut self.game else {
            return;
        };
        if !game.failed() {
            if let Some(live) = options::updated_live(callbacks) {
                game.apply_live_options(live, callbacks);
            }
            let mut buttons = 0u16;
            let mut analog = AnalogInput::default();
            let mut pointers = [None; MAX_TOUCH_POINTERS];
            if let Some(state) = callbacks.input_state {
                if matches!(self.device, DEVICE_JOYPAD | DEVICE_ANALOG) {
                    for id in 0..16 {
                        if state(0, DEVICE_JOYPAD, 0, id) != 0 {
                            buttons |= 1 << id;
                        }
                    }
                    analog = AnalogInput {
                        left: StickSample {
                            x: state(0, DEVICE_ANALOG, ANALOG_LEFT, ANALOG_X),
                            y: state(0, DEVICE_ANALOG, ANALOG_LEFT, ANALOG_Y),
                        },
                        right: StickSample {
                            x: state(0, DEVICE_ANALOG, ANALOG_RIGHT, ANALOG_X),
                            y: state(0, DEVICE_ANALOG, ANALOG_RIGHT, ANALOG_Y),
                        },
                    };
                }
                if matches!(self.device, DEVICE_JOYPAD | DEVICE_ANALOG | DEVICE_POINTER) {
                    let count = usize::try_from(state(0, DEVICE_POINTER, 0, POINTER_COUNT))
                        .unwrap_or(0)
                        .min(MAX_TOUCH_POINTERS);
                    if count > 0 {
                        for (index, slot) in pointers.iter_mut().enumerate().take(count) {
                            let idx = index as c_uint;
                            if state(0, DEVICE_POINTER, idx, POINTER_PRESSED) != 0 {
                                *slot = Some((
                                    state(0, DEVICE_POINTER, idx, POINTER_X),
                                    state(0, DEVICE_POINTER, idx, POINTER_Y),
                                ));
                            }
                        }
                    } else if state(0, DEVICE_POINTER, 0, POINTER_PRESSED) != 0 {
                        pointers[0] = Some((
                            state(0, DEVICE_POINTER, 0, POINTER_X),
                            state(0, DEVICE_POINTER, 0, POINTER_Y),
                        ));
                    }
                }
            }
            let mut virtual_pointer = None;
            let keyboard_mask = keyboard::held_key_mask();
            match game.controls(buttons, analog, keyboard_mask) {
                Ok(outcome) => {
                    if let Some(notice) = outcome.osd_notice {
                        callbacks.osd(notice, 1_500, LOG_INFO);
                    }
                    virtual_pointer = outcome.virtual_pointer;
                }
                Err(error) => callbacks.error(format_args!("Kilox key input: {error}")),
            }
            if pointers[0].is_none() {
                pointers[0] = virtual_pointer;
            }
            game.invalidate_serialize_cache();
            if let Err(error) =
                game.input
                    .pointers(pointers, game.options.dimensions, |id, x, y, action| {
                        game.engine.send_multi_pointer(id, x, y, action)
                    })
            {
                callbacks.error(format_args!("Kilox pointer input: {error}"));
            }
            if let Err(error) = game.advance() {
                callbacks.error(format_args!("Kilox frame: {error}"));
            }
            game.rumble.tick(callbacks.rumble, game.options.rumble);
        } else {
            game.rumble.stop(callbacks.rumble);
        }
        callbacks.video(game.video(), game.options.dimensions);
        let frames = game.pull_audio();
        callbacks.audio(&game.audio, frames);
    }
}

static CORE: Mutex<Core> = Mutex::new(Core::new());

fn with_core<R>(fallback: R, action: impl FnOnce(&mut Core) -> R) -> R {
    // Serialize access to the Send engine. A frontend reentering during a
    // synchronous callback must not block or invalidate a borrowed frame.
    let Ok(mut core) = CORE.try_lock() else {
        return fallback;
    };
    match catch_unwind(AssertUnwindSafe(|| action(&mut core))) {
        Ok(value) => value,
        Err(_) => {
            // A guest/host panic can leave the engine mid-operation.
            let _ = catch_unwind(AssertUnwindSafe(|| {
                core.game = None;
                core.callbacks.error(format_args!(
                    "Kilox aborted the current game after an internal panic"
                ));
            }));
            fallback
        }
    }
}

// SAFETY: Each export below has the matching Libretro API v1 name and C signature.
// The frontend must supply live callbacks and any documented readable/writable buffers.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn retro_api_version() -> c_uint {
    abi::API_VERSION
}

// SAFETY: Libretro environment callback registration.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn retro_set_environment(callback: Option<Environment>) {
    with_core((), |core| {
        core.callbacks.environment = callback;
        if let Some(environment) = callback {
            options::register(environment);
            descriptors::register(environment, Options::DEFAULT);
            keyboard::register(environment);
        }
    });
}

// SAFETY: Libretro video callback registration.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn retro_set_video_refresh(callback: Option<VideoRefresh>) {
    with_core((), |core| core.callbacks.video_refresh = callback);
}

// SAFETY: Required Libretro export. The core submits only batched audio.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn retro_set_audio_sample(_callback: Option<AudioSample>) {}

// SAFETY: Libretro batch audio callback registration.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn retro_set_audio_sample_batch(callback: Option<AudioBatch>) {
    with_core((), |core| core.callbacks.audio_batch = callback);
}

// SAFETY: Libretro input-poll callback registration.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn retro_set_input_poll(callback: Option<InputPoll>) {
    with_core((), |core| core.callbacks.input_poll = callback);
}

// SAFETY: Libretro input-state callback registration.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn retro_set_input_state(callback: Option<InputState>) {
    with_core((), |core| core.callbacks.input_state = callback);
}

// SAFETY: Libretro initialization export, called after environment registration.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn retro_init() {
    with_core((), |core| {
        keyboard::clear();
        core.game = None;
        core.device = DEVICE_JOYPAD;
        core.callbacks.init_log();
    });
}

// SAFETY: Libretro deinitialization export. No frontend pointer is retained.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn retro_deinit() {
    with_core((), |core| {
        keyboard::clear();
        if let Some(game) = &mut core.game {
            game.rumble.stop(core.callbacks.rumble);
        }
        *core = Core::new();
    });
}

// SAFETY: The frontend allocates writable storage for retro_system_info.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
unsafe extern "C" fn retro_get_system_info(info: *mut SystemInfo) {
    if !info.is_null() && info.is_aligned() {
        // SAFETY: By the callback contract, the pointer names a writable
        // structure. All three strings have static storage.
        unsafe {
            info.write(SystemInfo {
                library_name: c"Kilox".as_ptr(),
                library_version: concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr().cast(),
                valid_extensions: c"jar".as_ptr(),
                need_fullpath: false,
                block_extract: false,
            });
        }
    }
}

// SAFETY: The frontend allocates writable storage for retro_system_av_info.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
unsafe extern "C" fn retro_get_system_av_info(info: *mut AvInfo) {
    if !info.is_null() && info.is_aligned() {
        let (width, height) = with_core(Options::DEFAULT.dimensions, |core| {
            core.game
                .as_ref()
                .map_or(Options::DEFAULT.dimensions, |game| game.options.dimensions)
        });
        // SAFETY: By the callback contract, the pointer names a writable structure.
        unsafe {
            info.write(AvInfo {
                geometry: Geometry {
                    base_width: width,
                    base_height: height,
                    max_width: width,
                    max_height: height,
                    aspect_ratio: width as f32 / height as f32,
                },
                timing: Timing {
                    fps: f64::from(FRAME_RATE),
                    sample_rate: f64::from(SAMPLE_RATE),
                },
            });
        }
    }
}

// SAFETY: The frontend's content pointers are valid throughout retro_load_game.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
unsafe extern "C" fn retro_load_game(info: *const GameInfo) -> bool {
    with_core(false, |core| {
        let load = || {
            if info.is_null() || !info.is_aligned() {
                return Err(LoadError::MissingContent);
            }
            if !core.callbacks.negotiate_video() {
                return Err(LoadError::PixelFormatRejected);
            }
            core.callbacks.advertise_serialization_quirks();
            // SAFETY: The frontend supplies a readable GameInfo and readable
            // content data/path for the duration of this export.
            let jar = unsafe { content::read(&*info) }?;
            let options = Options::read(core.callbacks);
            if let Some(environment) = core.callbacks.environment {
                descriptors::register(environment, options);
            }
            Game::new(jar, options, core.callbacks)
        };
        match load() {
            Ok(game) => {
                core.game = Some(game);
                true
            }
            Err(error) => {
                core.callbacks.error(format_args!("Kilox load: {error}"));
                false
            }
        }
    })
}

// SAFETY: Libretro unload export, which releases the engine and content buffers.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn retro_unload_game() {
    with_core((), |core| {
        keyboard::clear();
        if let Some(game) = &mut core.game {
            game.rumble.stop(core.callbacks.rumble);
        }
        core.game = None;
    });
}

// SAFETY: Libretro frame export. AV buffers are borrowed only during callbacks.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn retro_run() {
    with_core((), Core::frame);
}

// SAFETY: Libretro reset export, which reboots the currently owned JAR.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn retro_reset() {
    with_core((), |core| {
        keyboard::clear();
        if let Some(game) = core.game.take() {
            match game.restart(core.callbacks) {
                Ok(game) => core.game = Some(game),
                Err(error) => core.callbacks.error(format_args!("Kilox reset: {error}")),
            }
        }
    });
}

// SAFETY: Libretro controller selection export. Only port zero has guest input.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn retro_set_controller_port_device(port: c_uint, device: c_uint) {
    if port == 0 {
        with_core((), |core| core.device = device & DEVICE_MASK);
    }
}

// SAFETY: Libretro region export. Handheld cores report RETRO_REGION_NTSC.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn retro_get_region() -> c_uint {
    abi::REGION_NTSC
}

// SAFETY: Libretro serialization size query. Returns 0 when no game is loaded or serialization is unavailable.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn retro_serialize_size() -> usize {
    with_core(0, |core| {
        let Some(game) = &mut core.game else {
            return 0;
        };
        match game.serialize_size() {
            Ok(size) => size,
            Err(error) => {
                core.callbacks
                    .error(format_args!("Kilox serialize size: {error}"));
                0
            }
        }
    })
}

// SAFETY: The frontend supplies a writable buffer of `size` bytes for the duration of this call.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
unsafe extern "C" fn retro_serialize(data: *mut c_void, size: usize) -> bool {
    if data.is_null() || size == 0 || size > isize::MAX as usize {
        return false;
    }
    with_core(false, |core| {
        let Some(game) = &mut core.game else {
            return false;
        };
        // SAFETY: By Libretro ABI v1, `data` points to `size` writable bytes for this call,
        // and `u8` has alignment 1.
        let dst = unsafe { std::slice::from_raw_parts_mut(data.cast::<u8>(), size) };
        match game.serialize_into(dst) {
            Ok(ok) => ok,
            Err(error) => {
                core.callbacks
                    .error(format_args!("Kilox serialize: {error}"));
                false
            }
        }
    })
}

// SAFETY: The frontend supplies a readable buffer of `size` bytes for the duration of this call.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
unsafe extern "C" fn retro_unserialize(data: *const c_void, size: usize) -> bool {
    if data.is_null() || size == 0 || size > isize::MAX as usize {
        return false;
    }
    with_core(false, |core| {
        let Some(game) = &mut core.game else {
            return false;
        };
        // SAFETY: By Libretro ABI v1, `data` points to `size` readable bytes for this call,
        // and `u8` has alignment 1.
        let src = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), size) };
        match game.unserialize(src) {
            Ok(()) => {
                keyboard::clear();
                game.rumble.stop(core.callbacks.rumble);
                true
            }
            Err(error) => {
                core.callbacks
                    .error(format_args!("Kilox unserialize: {error}"));
                false
            }
        }
    })
}

// SAFETY: No cheat state is exposed at this ABI entry point.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn retro_cheat_reset() {}

// SAFETY: Unsupported cheats do not access the frontend string.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn retro_cheat_set(_index: c_uint, _enabled: bool, _code: *const c_char) {}

// SAFETY: Unsupported subsystems do not access the frontend game array.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn retro_load_game_special(
    _kind: c_uint,
    _games: *const GameInfo,
    _count: usize,
) -> bool {
    false
}

// SAFETY: Guest memory is not exported as a raw pointer.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn retro_get_memory_data(_id: c_uint) -> *mut c_void {
    std::ptr::null_mut()
}

// SAFETY: Libretro represents unavailable memory regions with size zero.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn retro_get_memory_size(_id: c_uint) -> usize {
    0
}

#[cfg(test)]
mod tests;
