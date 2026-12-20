// SPDX-License-Identifier: MPL-2.0
use super::*;
use kilox_ffi::{EngineState, PointerAction, RunStatus};

#[repr(C)]
#[derive(Default)]
pub(super) struct Step {
    pub size: u32,
    pub state: u32,
    pub execution: u32,
    pub flags: u32,
    pub width: u32,
    pub height: u32,
    pub generation: u64,
}
#[repr(C)]
#[derive(Default)]
pub(super) struct Frame {
    pub size: u32,
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub generation: u64,
    pub pixels: *const u32,
    pub count: usize,
}

// SAFETY: single owner, disjoint initialized step and optional error.
#[allow(unsafe_code)]
#[no_mangle]
pub(super) unsafe extern "C" fn kilox_engine_advance(
    p: *mut Engine,
    ns: u64,
    out: *mut Step,
    err: *mut Error,
) -> u32 {
    // SAFETY: validate v1 prefix before advancing. Preserve caller size and tail.
    unsafe {
        report(err, || {
            Engine::run(p, |e| {
                prefix(out)?;
                let step = e.advance(ns).map_err(classify)?;
                let state = match step.state {
                    EngineState::Booting => 1,
                    EngineState::Active => 2,
                    EngineState::Paused => 3,
                    EngineState::Destroyed => 4,
                    _ => return Err(INTERNAL.into()),
                };
                let execution = match step.execution {
                    RunStatus::Complete => 1,
                    RunStatus::Quiescent => 2,
                    RunStatus::BudgetExhausted => 3,
                    RunStatus::Paused => 4,
                    _ => return Err(INTERNAL.into()),
                };
                let flags = e.is_booting() as u32
                    | ((e.is_finished() as u32) << 1)
                    | ((step.has_active_audio as u32) << 2);
                out.write(Step {
                    size: (*out).size,
                    state,
                    execution,
                    flags,
                    width: step.width,
                    height: step.height,
                    generation: e.frame_generation(),
                });
                Ok(())
            })
        })
    }
}

// SAFETY: owner holds engine exclusively and error is separate writable storage.
#[allow(unsafe_code)]
#[no_mangle]
pub(super) unsafe extern "C" fn kilox_engine_control(
    p: *mut Engine,
    action: u32,
    err: *mut Error,
) -> u32 {
    // SAFETY: validated through report and run, no borrowed data retained.
    unsafe {
        report(err, || {
            Engine::run(p, |e| {
                match action {
                    1 => e.pause(),
                    2 => e.resume(),
                    3 => e.request_midlet_pause().map_err(classify)?,
                    4 => e.request_midlet_start().map_err(classify)?,
                    5 | 6 => e.request_midlet_destroy(action == 6).map_err(classify)?,
                    7 => e.invalidate_presentation(),
                    _ => return Err(BAD_ARGUMENT.into()),
                }
                Ok(())
            })
        })
    }
}

// SAFETY: exclusive engine access until return.
#[allow(unsafe_code)]
#[no_mangle]
pub(super) unsafe extern "C" fn kilox_engine_key(p: *mut Engine, code: i32, action: u32) -> u32 {
    // SAFETY: run checks the owner's live handle.
    unsafe {
        Engine::run(p, |e| match action {
            1 | 2 => e.send_key(code, action == 1).map_err(classify),
            3 => e.send_key_repeat(code).map_err(classify),
            _ => Err(BAD_ARGUMENT.into()),
        })
    }
    .map_or_else(|failure| failure.code, |_| OK)
}

// SAFETY: exclusive engine access until return.
#[allow(unsafe_code)]
#[no_mangle]
pub(super) unsafe extern "C" fn kilox_engine_pointer(
    p: *mut Engine,
    id: i32,
    x: i32,
    y: i32,
    action: u32,
) -> u32 {
    // SAFETY: run checks the owner's live handle.
    unsafe {
        Engine::run(p, |e| {
            let touch = e.capabilities().device_profile == kilox_ffi::DeviceProfile::NokiaTouch;
            if id < 0 {
                return Err(BAD_ARGUMENT.into());
            }
            if id != 0 && !touch {
                return Err(UNSUPPORTED.into());
            }
            let a = match action {
                1 => PointerAction::Pressed,
                2 => PointerAction::Dragged,
                3 => PointerAction::Released,
                _ => return Err(BAD_ARGUMENT.into()),
            };
            if touch {
                e.send_multi_pointer(id, x, y, a)
            } else {
                e.send_pointer(x, y, a)
            }
            .map_err(classify)
        })
    }
    .map_or_else(|failure| failure.code, |_| OK)
}

// SAFETY: owner stops using all pixels before the next engine call.
#[allow(unsafe_code)]
#[no_mangle]
pub(super) unsafe extern "C" fn kilox_engine_frame(p: *mut Engine, out: *mut Frame) -> u32 {
    // SAFETY: caller lends a disjoint initialized output. Pixel storage remains
    // engine-owned and is not touched by the independent audio consumer.
    unsafe {
        Engine::run(p, |e| {
            prefix(out)?;
            let (width, height) = e.logical_size();
            let mut frame = Frame {
                size: (*out).size,
                width,
                height,
                stride: width,
                generation: e.frame_generation(),
                ..Frame::default()
            };
            let Some(pixels) = e.cpu_frame() else {
                out.write(frame);
                return Err(NO_FRAME.into());
            };
            if u64::from(width) * u64::from(height) != pixels.len() as u64 {
                return Err(INTERNAL.into());
            }
            frame.pixels = pixels.as_ptr();
            frame.count = pixels.len();
            out.write(frame);
            Ok(())
        })
    }
    .map_or_else(|failure| failure.code, |_| OK)
}
