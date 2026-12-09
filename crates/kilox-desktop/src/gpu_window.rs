// SPDX-License-Identifier: GPL-3.0-only
//! Desktop GPU window lifecycle and input delivery.

pub(crate) mod input;
mod surface;

mod event_loop;

use std::{
    collections::BTreeSet,
    fmt,
    time::{Duration, Instant},
};

use event_loop::App;
use kilox::session::MidletRuntime;
use winit::event_loop::EventLoop;

use crate::{
    audio::DesktopAudio, config::RunConfig, replay::InputRecorder, runtime_log::RuntimeLog, save,
    session::surface_frame_hash,
};

use self::{input::PointerCapture, surface::SurfaceError};

pub(super) enum WindowError {
    EventLoop(winit::error::EventLoopError),
    Window(winit::error::OsError),
    Surface(SurfaceError),
    Guest(String),
    Audio(String),
}

impl fmt::Display for WindowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EventLoop(err) => write!(f, "GPU window event loop failed: {err}"),
            Self::Window(err) => write!(f, "could not open the GPU window: {err}"),
            Self::Surface(err) => err.fmt(f),
            Self::Guest(message) | Self::Audio(message) => f.write_str(message),
        }
    }
}

impl From<SurfaceError> for WindowError {
    fn from(err: SurfaceError) -> Self {
        Self::Surface(err)
    }
}

pub(super) fn run(
    runtime: &mut MidletRuntime,
    config: &RunConfig,
    log: &mut RuntimeLog,
) -> Result<(), WindowError> {
    let event_loop = EventLoop::new().map_err(WindowError::EventLoop)?;
    let title_base = config
        .jar_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("MIDlet");
    let now = Instant::now();
    let recorder = config.record_path.as_ref().map(|_| {
        InputRecorder::new(
            Some(title_base.to_owned()),
            Some(save::digest_hex(runtime.package_digest())),
            config.width,
            config.height,
            config.fps,
        )
    });
    let mut app = App {
        runtime,
        config,
        log,
        audio: DesktopAudio::start(config).map_err(WindowError::Audio)?,
        window: None,
        error: None,
        title: format!("Kilox - {title_base}"),
        title_paused: false,
        title_commands: Vec::new(),
        paused: false,
        suspended: true,
        last_tick: now,
        next_frame: now,
        frame_interval: Duration::from_nanos(1_000_000_000 / u64::from(config.fps)),
        held_keys: BTreeSet::new(),
        physical_keys: BTreeSet::new(),
        command_keys: BTreeSet::new(),
        mouse: None,
        pointer: PointerCapture::default(),
        recorder,
    };
    event_loop
        .run_app(&mut app)
        .map_err(WindowError::EventLoop)?;
    if let (Some(path), Some(rec)) = (&config.record_path, app.recorder) {
        let hash = app
            .runtime
            .session()
            .presented_surface()
            .map(surface_frame_hash);
        let recording = rec.finish(hash);
        recording.save(path).map_err(WindowError::Guest)?;
        eprintln!(
            "Saved input recording ({} ticks, {} events) to {}",
            recording.total_ticks,
            recording.events.len(),
            path.display()
        );
    }
    app.error.map_or(Ok(()), Err)
}
