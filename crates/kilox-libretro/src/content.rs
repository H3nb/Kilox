// SPDX-License-Identifier: MPL-2.0

use std::ffi::CStr;
use std::fmt;
use std::fs::File;
use std::io::Read;
use std::mem::MaybeUninit;
use std::time::{SystemTime, UNIX_EPOCH};

use kilox_ffi::{EngineConfig, FfiError, KiloxEngine};
use kilox_host::RecordStorageError;

use crate::{
    abi::{Callbacks, GameInfo},
    analog::AnalogInput,
    descriptors,
    input::{FrameInputOutcome, InputState, KeyEvent},
    options::{LiveOptions, Options},
    rotation,
    rumble::RumbleController,
    storage, FRAME_NANOS, FRAME_RATE, SAMPLE_RATE,
};

pub(crate) const AUDIO_FRAMES: usize = (SAMPLE_RATE / FRAME_RATE) as usize;

#[derive(Debug)]
pub(crate) enum LoadError {
    MissingContent,
    ContentTooLarge,
    InvalidPath,
    Io(std::io::Error),
    Allocation,
    PixelFormatRejected,
    Storage(RecordStorageError),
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
            Self::Storage(error) => error.fmt(f),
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
        if info.size > limit.min(isize::MAX as usize)
            || info.data.addr().checked_add(info.size).is_none()
        {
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
    pub(crate) options: Options,
    pub(crate) engine: KiloxEngine,
    pub(crate) input: InputState,
    pub(crate) rumble: RumbleController,
    pub(crate) audio: [i16; AUDIO_FRAMES * 2],
    black_frame: Vec<u32>,
    command_keys: [bool; 2],
    failed: bool,
    serialize_cache: Option<Vec<u8>>,
}

impl Game {
    pub(crate) fn new(
        jar: Vec<u8>,
        options: Options,
        callbacks: Callbacks,
    ) -> Result<Self, LoadError> {
        let (engine, rumble) = boot(&jar, options, callbacks)?;
        if let Some(environment) = callbacks.environment {
            rotation::apply(environment, options.rotation);
        }
        let (width, height) = options.dimensions;
        let pixels_len = width as usize * height as usize;
        let mut black_frame = Vec::new();
        black_frame
            .try_reserve_exact(pixels_len)
            .map_err(|_| LoadError::Allocation)?;
        black_frame.resize(pixels_len, 0);
        Ok(Self {
            jar,
            options,
            engine,
            input: InputState::default(),
            rumble,
            audio: [0; AUDIO_FRAMES * 2],
            black_frame,
            command_keys: [false; 2],
            failed: false,
            serialize_cache: None,
        })
    }

    pub(crate) fn restart(self, callbacks: Callbacks) -> Result<Self, LoadError> {
        let Self {
            jar,
            options,
            engine,
            mut rumble,
            ..
        } = self;
        rumble.stop(callbacks.rumble);
        // RMS commits on mutation. Release the old lease before reopening the slot.
        drop(engine);
        Self::new(jar, options, callbacks)
    }

    pub(crate) fn apply_live_options(&mut self, live: LiveOptions, callbacks: Callbacks) {
        let (controls_changed, rotation_changed) = self.options.apply_live(live);
        self.engine.set_frame_budget(live.frame_budget);
        self.input.sync_options(self.options);
        if !live.rumble {
            self.rumble.stop(callbacks.rumble);
        }
        if let Some(environment) = callbacks.environment {
            if controls_changed {
                descriptors::register(environment, self.options);
            }
            if rotation_changed {
                rotation::apply(environment, self.options.rotation);
            }
        }
    }

    pub(crate) fn controls(
        &mut self,
        buttons: u16,
        analog: AnalogInput,
        keyboard_mask: u32,
    ) -> Result<FrameInputOutcome, FfiError> {
        self.invalidate_serialize_cache();
        let options = self.options;
        self.input.update_controls(
            buttons,
            analog,
            keyboard_mask,
            options,
            |event| match event {
                KeyEvent::Pressed(code) => {
                    let slot = match code {
                        -6 => 0,
                        -7 => 1,
                        _ => return self.engine.send_key(code, true),
                    };
                    let screen = self.engine.ui_snapshot();
                    if self.engine.activate_command(&screen.revision, slot)? {
                        self.command_keys[slot] = true;
                        return Ok(());
                    }
                    self.engine.send_key(code, true)
                }
                KeyEvent::Released(code) => {
                    let slot = match code {
                        -6 => 0,
                        -7 => 1,
                        _ => return self.engine.send_key(code, false),
                    };
                    if std::mem::take(&mut self.command_keys[slot]) {
                        return Ok(());
                    }
                    self.engine.send_key(code, false)
                }
                KeyEvent::Repeated(code) => {
                    let consumed_softkey = match code {
                        -6 => self.command_keys[0],
                        -7 => self.command_keys[1],
                        _ => false,
                    };
                    if consumed_softkey {
                        return Ok(());
                    }
                    self.engine.send_key_repeat(code)
                }
            },
        )
    }

    pub(crate) fn advance(&mut self) -> Result<(), FfiError> {
        if self.failed {
            return Ok(());
        }
        self.invalidate_serialize_cache();
        let result = self.engine.advance(FRAME_NANOS).map(|_| ());
        self.failed = result.is_err();
        result
    }

    pub(crate) fn failed(&self) -> bool {
        self.failed
    }

    pub(crate) fn video(&self) -> &[u32] {
        let (width, height) = self.options.dimensions;
        let pixels_len = width as usize * height as usize;
        self.engine
            .cpu_frame()
            .filter(|pixels| {
                pixels.len() == pixels_len && self.engine.logical_size() == self.options.dimensions
            })
            .unwrap_or(&self.black_frame)
    }

    pub(crate) fn pull_audio(&mut self) -> usize {
        if self.failed {
            self.audio.fill(0);
            AUDIO_FRAMES
        } else {
            self.engine.pull_audio_pcm(&mut self.audio)
        }
    }

    pub(crate) fn invalidate_serialize_cache(&mut self) {
        self.serialize_cache = None;
    }

    pub(crate) fn serialize_size(&mut self) -> Result<usize, FfiError> {
        if self.failed {
            return Ok(0);
        }
        let payload = self.ensure_serialize_cache()?;
        Ok(payload.len().saturating_add(4))
    }

    pub(crate) fn serialize_into(&mut self, dst: &mut [MaybeUninit<u8>]) -> Result<bool, FfiError> {
        if self.failed {
            return Ok(false);
        }
        let payload = self.ensure_serialize_cache()?;
        let Ok(payload_len) = u32::try_from(payload.len()) else {
            return Ok(false);
        };
        let Some(total) = payload.len().checked_add(4) else {
            return Ok(false);
        };
        if dst.len() < total {
            return Ok(false);
        }
        for (slot, byte) in dst[..4].iter_mut().zip(payload_len.to_le_bytes()) {
            slot.write(byte);
        }
        for (slot, &byte) in dst[4..total].iter_mut().zip(payload) {
            slot.write(byte);
        }
        dst[total..].fill(MaybeUninit::new(0));
        Ok(true)
    }

    pub(crate) fn unserialize(&mut self, src: &[u8]) -> Result<(), FfiError> {
        let Some((len_bytes, rest)) = src.split_first_chunk::<4>() else {
            return Err(FfiError::Snapshot(kilox_ffi::SnapshotError::CorruptData));
        };
        let payload_len = u32::from_le_bytes(*len_bytes) as usize;
        let Some(payload) = rest.get(..payload_len) else {
            return Err(FfiError::Snapshot(kilox_ffi::SnapshotError::CorruptData));
        };
        self.engine.load_state(payload)?;
        self.serialize_cache = None;
        self.failed = false;
        self.input = InputState::default();
        self.command_keys = [false; 2];
        self.audio.fill(0);
        Ok(())
    }

    fn ensure_serialize_cache(&mut self) -> Result<&[u8], FfiError> {
        if self.serialize_cache.is_none() {
            let bytes = self.engine.save_state()?;
            self.serialize_cache = Some(bytes);
        }
        self.serialize_cache
            .as_deref()
            .ok_or(FfiError::Snapshot(kilox_ffi::SnapshotError::InvalidState))
    }
}

fn boot(
    jar: &[u8],
    options: Options,
    callbacks: Callbacks,
) -> Result<(KiloxEngine, RumbleController), LoadError> {
    let (rumble, feedback) = RumbleController::new();
    let mut config = EngineConfig::default();
    config.device_profile = options.device_profile;
    config.key_repeat_supported = true;
    config.locale = Some(options.locale.to_owned());
    config.initial_wall_clock_millis = host_epoch_millis();
    config.audio_sample_rate_hz = SAMPLE_RATE;
    config.sound_bank = storage::sound_bank(callbacks);
    config.device_feedback = Some(Box::new(feedback));
    let (width, height) = options.dimensions;
    let mut engine = KiloxEngine::prepare_runtime(jar, None, 1, width, height, config)?;
    if let Some(slot) =
        storage::record_storage(callbacks, engine.package_digest()).map_err(LoadError::Storage)?
    {
        engine.set_record_storage(Box::new(slot))?;
    }
    engine.set_frame_budget(options.frame_budget);
    engine.advance(0)?;
    Ok((engine, rumble))
}

fn host_epoch_millis() -> Option<i64> {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(duration) => i64::try_from(duration.as_millis()).ok(),
        Err(error) => i64::try_from(error.duration().as_millis())
            .ok()
            .map(|millis| -millis),
    }
}
