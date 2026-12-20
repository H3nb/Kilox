// SPDX-License-Identifier: MPL-2.0
use kilox_ffi::{ErrorKind, FfiError};
pub const BUFFER_TOO_SMALL: u32 = 4;
pub const NO_FRAME: u32 = 6;
pub const AUDIO_IN_USE: u32 = 7;
pub const OK: u32 = 0;
pub const BAD_ARGUMENT: u32 = 1;
pub const ABI_MISMATCH: u32 = 2;
pub const STRUCT_TOO_SMALL: u32 = 3;
pub const UNSUPPORTED: u32 = 5;
pub const INVALID_INPUT: u32 = 16;
pub const INVALID_STATE: u32 = 17;
pub const STARTUP_PENDING: u32 = 18;
pub const GUEST_FAULT: u32 = 19;
pub const HOST: u32 = 20;
pub const LIMIT: u32 = 21;
pub const STORAGE: u32 = 22;
pub const SNAPSHOT: u32 = 23;
pub const AUDIO: u32 = 24;
pub const POISONED: u32 = 254;
pub const INTERNAL: u32 = 255;

#[derive(Debug, PartialEq, Eq)]
pub struct Failure {
    pub code: u32,
    pub detail: &'static str,
}
impl From<u32> for Failure {
    fn from(code: u32) -> Self {
        Self {
            code,
            detail: message(code),
        }
    }
}
pub type Result<T = ()> = std::result::Result<T, Failure>;
pub fn classify(e: FfiError) -> Failure {
    let code = match e.kind() {
        ErrorKind::InvalidInput => INVALID_INPUT,
        ErrorKind::InvalidState => INVALID_STATE,
        ErrorKind::StartupPending => STARTUP_PENDING,
        ErrorKind::GuestFault => GUEST_FAULT,
        ErrorKind::Host => HOST,
        ErrorKind::Limit => LIMIT,
        ErrorKind::Storage => STORAGE,
        ErrorKind::Snapshot => SNAPSHOT,
        ErrorKind::Audio => AUDIO,
        _ => INTERNAL,
    };
    Failure {
        code,
        detail: e.diagnostic(),
    }
}
pub fn message(code: u32) -> &'static str {
    match code {
        BAD_ARGUMENT => "Invalid argument, range or handle slot",
        ABI_MISMATCH => "Incompatible ABI version",
        STRUCT_TOO_SMALL => "Increase struct_size to the required prefix",
        UNSUPPORTED => "Requested feature unavailable",
        INVALID_INPUT => "Invalid UTF-8 or embedded NUL",
        INVALID_STATE => "Operation unavailable or request expired",
        STARTUP_PENDING => "Continue startup before retrying",
        GUEST_FAULT => "Guest execution failed",
        HOST => "Host service unavailable",
        LIMIT => "Resource limit exceeded",
        STORAGE => "RMS operation failed",
        SNAPSHOT => "Cannot process snapshot",
        AUDIO => "Audio configuration failed",
        POISONED => "Handle poisoned, destroy it",
        INTERNAL => "Internal engine failure",
        BUFFER_TOO_SMALL => "Output buffer too small",
        NO_FRAME => "No CPU frame available",
        AUDIO_IN_USE => "Audio device already bound",
        OK => "",
        _ => "Unknown adapter failure",
    }
}
