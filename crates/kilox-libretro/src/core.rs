// SPDX-License-Identifier: MPL-2.0
//! Libretro host boundary for the single-owner Kilox embedding facade.

use std::ffi::c_uint;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Mutex;

use crate::abi::{Callbacks, LOG_INFO};
use crate::analog::{
    AnalogInput, StickSample, ANALOG_LEFT, ANALOG_RIGHT, ANALOG_X, ANALOG_Y, DEVICE_ANALOG,
};
use crate::content::Game;
use crate::input::{
    DEVICE_JOYPAD, DEVICE_POINTER, MAX_TOUCH_POINTERS, POINTER_COUNT, POINTER_PRESSED, POINTER_X,
    POINTER_Y,
};

use super::{keyboard, options};

pub(super) struct Core {
    pub(super) callbacks: Callbacks,
    pub(super) game: Option<Game>,
    pub(super) device: u32,
}

impl Core {
    pub(super) const fn new() -> Self {
        Self {
            callbacks: Callbacks::new(),
            game: None,
            device: DEVICE_JOYPAD,
        }
    }

    #[allow(unsafe_code)]
    pub(super) fn frame(&mut self) {
        let callbacks = self.callbacks;
        if let Some(poll) = callbacks.input_poll {
            // SAFETY: Frontend supplied a live input_poll callback via retro_set_input_poll.
            unsafe { poll() };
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
                // SAFETY: Frontend supplied a live input_state callback via retro_set_input_state.
                let read = |port, device, index, id| unsafe { state(port, device, index, id) };
                if matches!(self.device, DEVICE_JOYPAD | DEVICE_ANALOG) {
                    for id in 0..16 {
                        if read(0, DEVICE_JOYPAD, 0, id) != 0 {
                            buttons |= 1 << id;
                        }
                    }
                    analog = AnalogInput {
                        left: StickSample {
                            x: read(0, DEVICE_ANALOG, ANALOG_LEFT, ANALOG_X),
                            y: read(0, DEVICE_ANALOG, ANALOG_LEFT, ANALOG_Y),
                        },
                        right: StickSample {
                            x: read(0, DEVICE_ANALOG, ANALOG_RIGHT, ANALOG_X),
                            y: read(0, DEVICE_ANALOG, ANALOG_RIGHT, ANALOG_Y),
                        },
                    };
                }
                if matches!(self.device, DEVICE_JOYPAD | DEVICE_ANALOG | DEVICE_POINTER) {
                    let count = usize::try_from(read(0, DEVICE_POINTER, 0, POINTER_COUNT))
                        .unwrap_or(0)
                        .min(MAX_TOUCH_POINTERS);
                    if count > 0 {
                        for (index, slot) in pointers.iter_mut().enumerate().take(count) {
                            let idx = index as c_uint;
                            if read(0, DEVICE_POINTER, idx, POINTER_PRESSED) != 0 {
                                *slot = Some((
                                    read(0, DEVICE_POINTER, idx, POINTER_X),
                                    read(0, DEVICE_POINTER, idx, POINTER_Y),
                                ));
                            }
                        }
                    } else if read(0, DEVICE_POINTER, 0, POINTER_PRESSED) != 0 {
                        pointers[0] = Some((
                            read(0, DEVICE_POINTER, 0, POINTER_X),
                            read(0, DEVICE_POINTER, 0, POINTER_Y),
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

pub(super) fn with_core<R>(fallback: R, action: impl FnOnce(&mut Core) -> R) -> R {
    // Serialize access to the Send engine. A frontend reentering during a
    // synchronous callback must not block or invalidate a borrowed frame.
    let Ok(mut core) = CORE.try_lock() else {
        return fallback;
    };
    match catch_unwind(AssertUnwindSafe(|| action(&mut core))) {
        Ok(value) => value,
        Err(payload) => {
            if let Err(secondary) = catch_unwind(AssertUnwindSafe(|| drop(payload))) {
                std::mem::forget(secondary);
            }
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
