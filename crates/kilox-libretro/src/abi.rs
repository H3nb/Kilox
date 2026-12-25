// SPDX-License-Identifier: MPL-2.0
//! Libretro API v1 declarations used by this core.

use std::ffi::{c_char, c_int, c_uint, c_void, CStr};
use std::fmt::{self, Write as _};
use std::path::PathBuf;
use std::ptr::null;

use crate::rumble::{self, SetRumbleState};

pub(crate) const API_VERSION: c_uint = 1;
pub(crate) const REGION_NTSC: c_uint = 0;
const SET_MESSAGE: c_uint = 6;
const SET_PIXEL_FORMAT: c_uint = 10;
const GET_LOG_INTERFACE: c_uint = 27;
const SET_SERIALIZATION_QUIRKS: c_uint = 44;
const GET_MESSAGE_INTERFACE_VERSION: c_uint = 59;
const SET_MESSAGE_EXT: c_uint = 60;
const SERIALIZATION_QUIRK_CORE_VARIABLE_SIZE: u64 = 1 << 2;
const XRGB8888: c_int = 1;
pub(crate) const LOG_INFO: c_int = 1;
pub(crate) const LOG_WARN: c_int = 2;
const LOG_ERROR: c_int = 3;
const MESSAGE_TARGET_OSD: c_int = 1;
const MESSAGE_TYPE_NOTIFICATION: c_int = 0;

pub(crate) type Environment = unsafe extern "C" fn(c_uint, *mut c_void) -> bool;
pub(crate) type VideoRefresh = unsafe extern "C" fn(*const c_void, c_uint, c_uint, usize);
pub(crate) type AudioSample = unsafe extern "C" fn(i16, i16);
pub(crate) type AudioBatch = unsafe extern "C" fn(*const i16, usize) -> usize;
pub(crate) type InputPoll = unsafe extern "C" fn();
pub(crate) type InputState = unsafe extern "C" fn(c_uint, c_uint, c_uint, c_uint) -> i16;
type Log = unsafe extern "C" fn(c_int, *const c_char, ...);

#[repr(C)]
pub(crate) struct SystemInfo {
    pub(crate) library_name: *const c_char,
    pub(crate) library_version: *const c_char,
    pub(crate) valid_extensions: *const c_char,
    pub(crate) need_fullpath: bool,
    pub(crate) block_extract: bool,
}

#[repr(C)]
pub(crate) struct Geometry {
    pub(crate) base_width: c_uint,
    pub(crate) base_height: c_uint,
    pub(crate) max_width: c_uint,
    pub(crate) max_height: c_uint,
    pub(crate) aspect_ratio: f32,
}

#[repr(C)]
pub(crate) struct Timing {
    pub(crate) fps: f64,
    pub(crate) sample_rate: f64,
}

#[repr(C)]
pub(crate) struct AvInfo {
    pub(crate) geometry: Geometry,
    pub(crate) timing: Timing,
}

#[repr(C)]
pub(crate) struct GameInfo {
    pub(crate) path: *const c_char,
    pub(crate) data: *const c_void,
    pub(crate) size: usize,
    pub(crate) meta: *const c_char,
}

#[repr(C)]
struct LogInterface {
    log: Option<Log>,
}

#[repr(C)]
struct LegacyMessage {
    msg: *const c_char,
    frames: c_uint,
}

#[repr(C)]
struct MessageExt {
    msg: *const c_char,
    duration: c_uint,
    priority: c_uint,
    level: c_int,
    target: c_int,
    kind: c_int,
    progress: i8,
}

#[derive(Clone, Copy)]
pub(crate) struct Callbacks {
    pub(crate) environment: Option<Environment>,
    pub(crate) video_refresh: Option<VideoRefresh>,
    pub(crate) audio_batch: Option<AudioBatch>,
    pub(crate) input_poll: Option<InputPoll>,
    pub(crate) input_state: Option<InputState>,
    pub(crate) rumble: Option<SetRumbleState>,
    log: Option<Log>,
    message_interface_version: c_uint,
}

impl Callbacks {
    pub(crate) const fn new() -> Self {
        Self {
            environment: None,
            video_refresh: None,
            audio_batch: None,
            input_poll: None,
            input_state: None,
            rumble: None,
            log: None,
            message_interface_version: 0,
        }
    }

    #[allow(unsafe_code)]
    pub(crate) fn init_log(&mut self) {
        self.log = None;
        self.rumble = None;
        self.message_interface_version = 0;
        if let Some(environment) = self.environment {
            let mut interface = LogInterface { log: None };
            // SAFETY: GET_LOG_INTERFACE writes a repr(C) retro_log_callback to
            // writable storage that stays live throughout this synchronous call.
            if unsafe { environment(GET_LOG_INTERFACE, (&raw mut interface).cast()) } {
                self.log = interface.log;
            }
            let mut version: c_uint = 0;
            // SAFETY: GET_MESSAGE_INTERFACE_VERSION writes one live unsigned int.
            if unsafe { environment(GET_MESSAGE_INTERFACE_VERSION, (&raw mut version).cast()) } {
                self.message_interface_version = version;
            }
            self.rumble = rumble::query_interface(environment);
        }
    }

    #[allow(unsafe_code)]
    pub(crate) fn negotiate_video(self) -> bool {
        self.environment.is_some_and(|environment| {
            let mut format = XRGB8888;
            // SAFETY: SET_PIXEL_FORMAT reads a C enum during the call. Its
            // XRGB8888 discriminant fits the ABI's C int representation.
            unsafe { environment(SET_PIXEL_FORMAT, (&raw mut format).cast()) }
        })
    }

    #[allow(unsafe_code)]
    pub(crate) fn advertise_serialization_quirks(self) {
        if let Some(environment) = self.environment {
            let mut quirks = SERIALIZATION_QUIRK_CORE_VARIABLE_SIZE;
            // SAFETY: SET_SERIALIZATION_QUIRKS reads/updates one live uint64_t
            // bitmask for the duration of this synchronous callback.
            let _ = unsafe { environment(SET_SERIALIZATION_QUIRKS, (&raw mut quirks).cast()) };
        }
    }

    #[allow(unsafe_code)]
    pub(crate) fn directory(self, command: c_uint, name: &str) -> Option<PathBuf> {
        let environment = self.environment?;
        let mut path = null::<c_char>();
        // SAFETY: GET_SYSTEM_DIRECTORY and GET_SAVE_DIRECTORY write a frontend-owned C string pointer.
        if !unsafe { environment(command, (&raw mut path).cast()) } || path.is_null() {
            return None;
        }
        // SAFETY: Consume the frontend's NUL-terminated string before any further environment call.
        match unsafe { CStr::from_ptr(path) }.to_str() {
            Ok("") => None,
            Ok(path) => Some(PathBuf::from(path)),
            Err(_) => {
                self.warn(format_args!("Kilox ignored a non-UTF-8 {name} directory"));
                None
            }
        }
    }

    #[allow(unsafe_code)]
    pub(crate) fn video(self, pixels: &[u32], (width, height): (u32, u32)) {
        if let Some(callback) = self.video_refresh {
            let Some(expected) = (width as usize).checked_mul(height as usize) else {
                return;
            };
            let Some(pitch) = (width as usize).checked_mul(size_of::<u32>()) else {
                return;
            };
            if pixels.len() == expected {
                // SAFETY: The slice has `height` complete rows of native-endian
                // XRGB8888 words and remains live during the synchronous callback.
                unsafe {
                    callback(pixels.as_ptr().cast(), width, height, pitch);
                }
            }
        }
    }

    #[allow(unsafe_code)]
    pub(crate) fn audio(self, samples: &[i16], frames: usize) {
        if let Some(callback) = self.audio_batch {
            let frames = frames.min(samples.len() / 2);
            // SAFETY: The callback receives at most the supplied number of
            // interleaved stereo frames. The slice stays live during the call.
            unsafe { callback(samples.as_ptr(), frames) };
        }
    }

    pub(crate) fn error(self, message: fmt::Arguments<'_>) {
        self.log(LOG_ERROR, message);
    }

    pub(crate) fn warn(self, message: fmt::Arguments<'_>) {
        self.log(LOG_WARN, message);
    }

    /// Sends a user-facing OSD toast via SET_MESSAGE_EXT (or legacy SET_MESSAGE).
    #[allow(unsafe_code)]
    pub(crate) fn osd(self, message: &CStr, duration_ms: u32, level: c_int) {
        let Some(environment) = self.environment else {
            return;
        };
        if self.message_interface_version >= 1 {
            let ext = MessageExt {
                msg: message.as_ptr(),
                duration: duration_ms,
                priority: 1,
                level,
                target: MESSAGE_TARGET_OSD,
                kind: MESSAGE_TYPE_NOTIFICATION,
                progress: -1,
            };
            // SAFETY: SET_MESSAGE_EXT reads a live repr(C) retro_message_ext and
            // its NUL-terminated message string for the duration of this call.
            unsafe { environment(SET_MESSAGE_EXT, (&raw const ext).cast_mut().cast()) };
        } else {
            let frames = ((u64::from(duration_ms) * u64::from(crate::FRAME_RATE)) / 1000).max(1);
            let legacy = LegacyMessage {
                msg: message.as_ptr(),
                frames: frames.min(u64::from(c_uint::MAX)) as c_uint,
            };
            // SAFETY: SET_MESSAGE reads a live repr(C) retro_message and its
            // NUL-terminated string for the duration of this call.
            unsafe { environment(SET_MESSAGE, (&raw const legacy).cast_mut().cast()) };
        }
    }

    #[allow(unsafe_code)]
    fn log(self, level: c_int, message: fmt::Arguments<'_>) {
        if let Some(log) = self.log {
            let mut buffer = LogBuffer {
                bytes: [0; 512],
                len: 0,
            };
            let _ = buffer.write_fmt(message);
            // SAFETY: The static format treats the message as data. The
            // precision limits C's read to the initialized bytes of the buffer.
            unsafe {
                log(
                    level,
                    c"%.*s\n".as_ptr(),
                    buffer.len as c_int,
                    buffer.bytes.as_ptr().cast::<c_char>(),
                );
            }
        } else {
            use std::io::Write as _;
            let _ = writeln!(std::io::stderr(), "{message}");
        }
    }
}

struct LogBuffer {
    bytes: [u8; 512],
    len: usize,
}

impl fmt::Write for LogBuffer {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let end = self.len.checked_add(text.len()).ok_or(fmt::Error)?;
        self.bytes
            .get_mut(self.len..end)
            .ok_or(fmt::Error)?
            .copy_from_slice(text.as_bytes());
        self.len = end;
        Ok(())
    }
}
