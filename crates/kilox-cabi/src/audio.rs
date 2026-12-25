// SPDX-License-Identifier: MPL-2.0
use super::*;
type Puller = Handle<kilox_ffi::AudioPuller>;

// SAFETY: owner provides an exclusive engine and initialized NULL slot.
#[allow(unsafe_code)]
#[no_mangle]
pub(super) unsafe extern "C" fn kilox_engine_take_audio(
    p: *mut Engine,
    out: *mut *mut Puller,
) -> u32 {
    // SAFETY: the checked slot owns the unique device lease after publication.
    unsafe {
        Engine::run(p, |e| {
            let slot = empty(out)?;
            let puller = e.take_audio_puller().ok_or(AUDIO_IN_USE)?;
            Puller::publish(slot, puller);
            Ok(())
        })
    }
    .map_or_else(|failure| failure.code, |_| OK)
}

// SAFETY: one device consumer, initialized PCM storage disjoint from the handle.
#[allow(unsafe_code)]
#[no_mangle]
pub(super) unsafe extern "C" fn kilox_audio_pull(
    p: *mut Puller,
    pcm: *mut i16,
    frames: usize,
) -> u32 {
    let Some(samples) = frames.checked_mul(2) else {
        return BAD_ARGUMENT;
    };
    let buffer = if samples == 0 {
        &mut [][..]
    } else {
        if let Err(code) = range(pcm, samples) {
            return code.code;
        }
        // SAFETY: caller lends `samples` writable (possibly uninitialized on native OS
        // audio callbacks) i16 elements; zero-initializing first guarantees valid `&mut [i16]`.
        unsafe {
            std::ptr::write_bytes(pcm, 0, samples);
            std::slice::from_raw_parts_mut(pcm, samples)
        }
    };
    // SAFETY: the device owns this live handle for the duration of the callback.
    let result = unsafe {
        Puller::run(p, |a| {
            if a.pull_pcm(buffer) == frames {
                Ok(())
            } else {
                Err(INTERNAL.into())
            }
        })
    };
    if result.is_err() {
        buffer.fill(0)
    }
    result.map_or_else(|failure| failure.code, |_| OK)
}

// SAFETY: device callbacks stopped, exclusive ownership returned to host.
#[allow(unsafe_code)]
#[no_mangle]
pub(super) unsafe extern "C" fn kilox_audio_destroy(slot: *mut *mut Puller) -> u32 {
    // SAFETY: the caller surrenders the sole owning slot.
    unsafe { Puller::destroy(slot) }
}
