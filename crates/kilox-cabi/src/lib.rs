// SPDX-License-Identifier: MPL-2.0
//! Native adapter. See include/kilox.h for the caller safety contract.
#![deny(unsafe_code, unsafe_op_in_unsafe_fn)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]
mod audio;
mod boundary;
mod events;
mod package;
mod status;
mod storage;
mod tick;
use boundary::*;
use kilox_ffi::{EngineConfig, KiloxEngine};
use status::*;
mod ui;
use std::sync::Arc;
type Engine = Handle<Session>;
struct Session {
    engine: KiloxEngine,
    identity: Arc<()>,
}
impl std::ops::Deref for Session {
    type Target = KiloxEngine;
    fn deref(&self) -> &KiloxEngine {
        &self.engine
    }
}
impl std::ops::DerefMut for Session {
    fn deref_mut(&mut self) -> &mut KiloxEngine {
        &mut self.engine
    }
}
const VERSION: u32 = (1 << 16) | 1;

#[repr(C)]
struct Config {
    size: u32,
    width: u32,
    height: u32,
    midlet_number: u32,
    audio_rate_hz: u32,
    flags: u32,
    initial_epoch_ms: i64,
    locale: *const u8,
    locale_len: usize,
}

// SAFETY: reserved kilox namespace, no caller memory accessed.
#[allow(unsafe_code)]
#[no_mangle]
extern "C" fn kilox_abi_version() -> u32 {
    VERSION
}

// SAFETY: all input buffers are immutable for this call, outputs exclusive.
#[allow(unsafe_code)]
#[no_mangle]
unsafe extern "C" fn kilox_engine_create(
    abi: u32,
    config: *const Config,
    jar: *const u8,
    len: usize,
    jad: *const u8,
    jad_len: usize,
    out: *mut *mut Engine,
    error: *mut Error,
) -> u32 {
    if abi >> 16 != VERSION >> 16 || abi > VERSION {
        return ABI_MISMATCH;
    }
    // SAFETY: each access validates its prefix/range before borrowing the
    // corresponding live allocation supplied by the caller. Nothing escapes.
    unsafe {
        report(error, || {
            let slot = empty(out)?;
            prefix(config)?;
            let c = &*config;
            if c.width == 0
                || c.height == 0
                || c.flags & !(if abi == VERSION { 0x73f } else { 3 }) != 0
                || c.flags & 48 == 48
                || c.midlet_number == 0
            {
                return Err(BAD_ARGUMENT.into());
            }
            let number = u16::try_from(c.midlet_number).map_err(|_| BAD_ARGUMENT)?;
            let jar = bytes(jar, len)?;
            let jad = if jad.is_null() && jad_len == 0 {
                None
            } else {
                Some(bytes(jad, jad_len)?)
            };
            let mut cfg = EngineConfig::default();
            use kilox_ffi::DeviceProfile::*;
            cfg.device_profile = match (c.flags >> 8) & 7 {
                0 => Generic,
                1 => SonyEricssonK800i,
                2 => NokiaS40,
                3 => NokiaTouch,
                4 => Siemens,
                _ => return Err(BAD_ARGUMENT.into()),
            };
            if c.audio_rate_hz != 0 {
                cfg.audio_sample_rate_hz = c.audio_rate_hz
            }
            if c.flags & 1 != 0 {
                cfg.initial_wall_clock_millis = Some(c.initial_epoch_ms)
            }
            if !c.locale.is_null() || c.locale_len != 0 {
                let locale = std::str::from_utf8(bytes(c.locale, c.locale_len)?)
                    .map_err(|_| INVALID_INPUT)?;
                if locale.contains('\0') {
                    return Err(INVALID_INPUT.into());
                }
                cfg.locale = Some(locale.to_owned());
            }
            if c.flags & 2 != 0 {
                #[cfg(feature = "default-soundfont")]
                {
                    cfg.sound_bank = Some(kilox_ffi::SoundBank::builtin().map_err(|_| AUDIO)?)
                }
                #[cfg(not(feature = "default-soundfont"))]
                return Err(UNSUPPORTED.into());
            }
            let mut engine = KiloxEngine::prepare_runtime(jar, jad, number, c.width, c.height, cfg)
                .map_err(classify)?;
            events::configure(&mut engine, c.flags);
            Engine::publish(
                slot,
                Session {
                    engine,
                    identity: Arc::new(()),
                },
            );
            Ok(())
        })
    }
}

// SAFETY: owner surrenders the handle after all engine calls finish.
#[allow(unsafe_code)]
#[no_mangle]
unsafe extern "C" fn kilox_engine_destroy(slot: *mut *mut Engine) -> u32 {
    // SAFETY: ownership and slot contract of destroy.
    unsafe { Engine::destroy(slot) }
}

// SAFETY: engine is exclusively held. All outputs are disjoint and writable.
#[allow(unsafe_code)]
#[no_mangle]
unsafe extern "C" fn kilox_engine_info(
    p: *mut Engine,
    rate: *mut u32,
    features: *mut u32,
    digest: *mut u8,
    capacity: usize,
) -> u32 {
    // SAFETY: check each range before writing the caller's live output buffers.
    unsafe {
        Engine::run(p, |e| {
            range(rate, 1)?;
            range(features, 1)?;
            range(digest, capacity)?;
            if capacity < 32 {
                return Err(BUFFER_TOO_SMALL.into());
            }
            let c = e.capabilities();
            rate.write(e.audio_sample_rate());
            features.write(
                c.aac as u32
                    | ((c.bundled_soundfont as u32) << 1)
                    | ((c.sound_bank_selected as u32) << 2),
            );
            digest.copy_from_nonoverlapping(e.package_digest().as_ptr(), 32);
            Ok(())
        })
    }
    .map_or_else(|failure| failure.code, |_| OK)
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod ui_tests;
