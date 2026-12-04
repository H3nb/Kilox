// SPDX-License-Identifier: GPL-3.0-only

use std::ffi::CStr;
use std::fmt;
use std::fs::File;
use std::io::Read;
use std::time::{SystemTime, UNIX_EPOCH};

use kilox_ffi::{EngineConfig, FfiError, KiloxEngine, RunStatus};

use crate::{
    abi::GameInfo, input::InputState, FRAME_NANOS, FRAME_RATE, HEIGHT, SAMPLE_RATE, WIDTH,
};

pub(crate) const AUDIO_FRAMES: usize = (SAMPLE_RATE / FRAME_RATE) as usize;
static BLACK_FRAME: [u32; WIDTH as usize * HEIGHT as usize] = [0; WIDTH as usize * HEIGHT as usize];

#[derive(Debug)]
pub(crate) enum LoadError {
    MissingContent,
    ContentTooLarge,
    InvalidPath,
    Io(std::io::Error),
    Allocation,
    PixelFormatRejected,
    Engine(FfiError),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingContent => f.write_str("no JAR content supplied"),
            Self::ContentTooLarge => f.write_str("JAR exceeds the Kilox archive limit"),
            Self::InvalidPath => f.write_str("JAR path is not UTF-8"),
            Self::Io(error) => write!(f, "cannot read JAR: {error}"),
            Self::Allocation => f.write_str("cannot allocate JAR storage"),
            Self::PixelFormatRejected => f.write_str("frontend rejected XRGB8888"),
            Self::Engine(error) => error.fmt(f),
        }
    }
}

impl From<FfiError> for LoadError {
    fn from(error: FfiError) -> Self {
        Self::Engine(error)
    }
}

/// Copies frontend-owned content for use after the load callback and on reset.
///
/// # Safety
/// A supplied data pointer must be readable for `size` bytes and a supplied
/// path must be a valid NUL-terminated string for the duration of this call.
#[allow(unsafe_code)]
pub(crate) unsafe fn read(info: &GameInfo) -> Result<Vec<u8>, LoadError> {
    let limit = EngineConfig::default().limits.archive.archive_bytes;
    if !info.data.is_null() && info.size != 0 {
        if info.size > limit.min(isize::MAX as usize) {
            return Err(LoadError::ContentTooLarge);
        }
        // SAFETY: Libretro supplies readable bytes during load. The size was
        // checked above and u8 has no alignment requirement.
        let bytes = unsafe { std::slice::from_raw_parts(info.data.cast::<u8>(), info.size) };
        let mut owned = Vec::new();
        owned
            .try_reserve_exact(bytes.len())
            .map_err(|_| LoadError::Allocation)?;
        owned.extend_from_slice(bytes);
        return Ok(owned);
    }
    if info.path.is_null() {
        return Err(LoadError::MissingContent);
    }
    // SAFETY: The frontend keeps its NUL-terminated content path alive during load.
    let path = unsafe { CStr::from_ptr(info.path) }
        .to_str()
        .map_err(|_| LoadError::InvalidPath)?;
    let file = File::open(path).map_err(LoadError::Io)?;
    let limit = limit as u64;
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(LoadError::Io)?;
    if bytes.len() as u64 > limit {
        return Err(LoadError::ContentTooLarge);
    }
    Ok(bytes)
}

pub(crate) struct Game {
    jar: Vec<u8>,
    pub(crate) engine: KiloxEngine,
    pub(crate) input: InputState,
    pub(crate) audio: [i16; AUDIO_FRAMES * 2],
    booting: bool,
    failed: bool,
}

impl Game {
    pub(crate) fn new(jar: Vec<u8>) -> Result<Self, FfiError> {
        let (engine, booting) = boot(&jar)?;
        Ok(Self {
            jar,
            engine,
            input: InputState::default(),
            audio: [0; AUDIO_FRAMES * 2],
            booting,
            failed: false,
        })
    }

    pub(crate) fn reset(&mut self) -> Result<(), FfiError> {
        let (engine, booting) = boot(&self.jar)?;
        self.engine = engine;
        self.input = InputState::default();
        self.booting = booting;
        self.failed = false;
        Ok(())
    }

    pub(crate) fn advance(&mut self) -> Result<(), FfiError> {
        if self.failed {
            return Ok(());
        }
        let result = if self.booting {
            self.engine.boot(FRAME_NANOS).map(|status| {
                self.booting = status != RunStatus::Complete;
            })
        } else {
            self.engine.step_frame(FRAME_NANOS).map(|_| ())
        };
        self.failed = result.is_err();
        result
    }

    pub(crate) fn failed(&self) -> bool {
        self.failed
    }

    pub(crate) fn video(&self) -> &[u32] {
        let pixels = self.engine.framebuffer_argb();
        if pixels.len() == BLACK_FRAME.len() {
            pixels
        } else {
            &BLACK_FRAME
        }
    }

    pub(crate) fn pull_audio(&mut self) -> usize {
        if self.failed {
            self.audio.fill(0);
            AUDIO_FRAMES
        } else {
            self.engine.pull_audio_pcm(&mut self.audio)
        }
    }
}

fn boot(jar: &[u8]) -> Result<(KiloxEngine, bool), FfiError> {
    let mut config = EngineConfig::default();
    config.initial_wall_clock_millis = host_epoch_millis();
    config.audio_sample_rate_hz = SAMPLE_RATE;
    let mut engine = KiloxEngine::prepare_runtime(jar, None, 1, WIDTH, HEIGHT, config)?;
    let booting = engine.boot(0)? != RunStatus::Complete;
    Ok((engine, booting))
}

fn host_epoch_millis() -> Option<i64> {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(duration) => i64::try_from(duration.as_millis()).ok(),
        Err(error) => i64::try_from(error.duration().as_millis())
            .ok()
            .map(|millis| -millis),
    }
}
