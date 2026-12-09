// SPDX-License-Identifier: GPL-3.0-only
//! Desktop GPU window lifecycle and input delivery.

pub(crate) mod input;
mod surface;

use std::{
    collections::BTreeSet,
    fmt,
    sync::Arc,
    time::{Duration, Instant},
};

use kilox::{
    session::{MidletRuntime, MidletState},
    surface::Point,
};
use kilox_wgpu::{Effect, Sampling};
use winit::{
    application::ApplicationHandler,
    dpi::{PhysicalPosition, PhysicalSize},
    event::{ElementState, KeyEvent, MouseButton, TouchPhase, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::{Window, WindowId},
};

use crate::{
    audio::DesktopAudio,
    config::{Filter, Renderer, RunConfig, Shader},
    keymap::DesktopKey,
    replay::InputRecorder,
    runner::{
        boot_with_log, dispatch_key_repeat, dispatch_keyboard, drive_window_frame,
        print_guest_stderr,
    },
    runtime_log::RuntimeLog,
    save,
    session::{enqueue_pointer, format_runtime_error, surface_frame_hash},
};

use self::{
    input::{map_key, Pointer, PointerCapture},
    surface::{FrameOptions, SurfaceError, WindowSurface},
};

#[derive(Debug)]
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

struct App<'a> {
    runtime: &'a mut MidletRuntime,
    config: &'a RunConfig,
    log: &'a mut RuntimeLog,
    audio: Option<DesktopAudio>,
    window: Option<(Arc<Window>, WindowSurface)>,
    error: Option<WindowError>,
    title: String,
    title_paused: bool,
    title_commands: Vec<Vec<u16>>,
    paused: bool,
    suspended: bool,
    last_tick: Instant,
    next_frame: Instant,
    frame_interval: Duration,
    held_keys: BTreeSet<DesktopKey>,
    physical_keys: BTreeSet<DesktopKey>,
    command_keys: BTreeSet<i32>,
    mouse: Option<PhysicalPosition<f64>>,
    pointer: PointerCapture,
    recorder: Option<InputRecorder>,
}

impl App<'_> {
    fn open(&mut self, event_loop: &ActiveEventLoop) -> Result<(), WindowError> {
        if let Some((window, surface)) = &mut self.window {
            surface.recreate(window)?;
        } else {
            let config = self.config;
            let attributes = Window::default_attributes()
                .with_title(&self.title)
                .with_inner_size(PhysicalSize::new(
                    config.width * config.scale,
                    config.height * config.scale,
                ));
            let window = Arc::new(
                event_loop
                    .create_window(attributes)
                    .map_err(WindowError::Window)?,
            );
            let (surface, renderer) = WindowSurface::new_with_renderer(
                event_loop,
                &window,
                FrameOptions {
                    logical: (config.width, config.height),
                    sampling: match config.filter {
                        Filter::Nearest => Sampling::Nearest,
                        Filter::Linear => Sampling::Linear,
                    },
                    effect: match config.shader {
                        Shader::None => Effect::None,
                        Shader::Crt => Effect::Crt,
                    },
                },
                (config.renderer_3d == Renderer::Gpu).then(|| config.scale_3d.unwrap_or(1)),
            )?;
            if let Some(renderer) = renderer {
                self.runtime.set_renderer_3d(Box::new(renderer));
                boot_with_log(self.runtime, config, self.log).map_err(WindowError::Guest)?;
            }

            self.window = Some((window, surface));
        }
        self.last_tick = Instant::now();
        self.next_frame = self.last_tick;
        self.suspended = false;
        Ok(())
    }

    fn fail(&mut self, event_loop: &ActiveEventLoop, error: WindowError) {
        self.error = Some(error);
        event_loop.exit();
    }

    fn draw(&mut self, event_loop: &ActiveEventLoop) -> Result<(), WindowError> {
        self.next_frame = Instant::now() + self.frame_interval;
        if !self.paused {
            if let Some(audio) = &self.audio {
                audio
                    .poll_delivery(self.runtime)
                    .map_err(WindowError::Audio)?;
            }
            drive_window_frame(
                self.runtime,
                self.config.step_budget,
                &mut self.last_tick,
                self.frame_interval * 5 / 6,
            )
            .map_err(|err| {
                WindowError::Guest(format_runtime_error(
                    "MIDlet stopped with fault",
                    &err,
                    self.runtime,
                ))
            })?;
            if let Some(rec) = &mut self.recorder {
                rec.advance_tick();
            }
            self.log.sample(self.runtime);
            if self.runtime.state() == Some(MidletState::Destroyed) {
                eprintln!("MIDlet notified exit (Destroyed).");
                print_guest_stderr(self.runtime);
                event_loop.exit();
                return Ok(());
            }
            if let Some(audio) = &mut self.audio {
                audio
                    .sync(self.runtime, false)
                    .map_err(WindowError::Audio)?;
            }
        }
        self.update_title();
        if let Some((window, surface)) = &mut self.window {
            surface.draw(window, self.runtime.session().presented_surface())?;
        }
        Ok(())
    }

    fn update_title(&mut self) {
        let Some((window, _)) = &self.window else {
            return;
        };
        let scheduler = self.runtime.session().scheduler();
        let labels = || {
            scheduler
                .visible_commands()
                .map(|command| command.short_label)
        };
        if self.title_paused == self.paused
            && labels().eq(self.title_commands.iter().map(Vec::as_slice))
        {
            return;
        }
        self.title_paused = self.paused;
        self.title_commands = labels().map(<[u16]>::to_vec).collect();
        let mut title = self.title.clone();
        if self.paused {
            title.push_str(" [PAUSED]");
        }
        for (index, label) in self.title_commands.iter().enumerate() {
            title.push_str(if index == 0 { " | Commands: " } else { " / " });
            title.push_str(&String::from_utf16_lossy(label));
        }
        window.set_title(&title);
    }

    fn keyboard(
        &mut self,
        event_loop: &ActiveEventLoop,
        event: KeyEvent,
    ) -> Result<(), WindowError> {
        let PhysicalKey::Code(code) = event.physical_key else {
            return Ok(());
        };
        let pressed = event.state == ElementState::Pressed;
        if pressed && !event.repeat {
            match code {
                KeyCode::Escape => event_loop.exit(),
                KeyCode::F12 => self.log.snapshot(self.runtime, "manual snapshot"),
                KeyCode::KeyP => self.toggle_pause()?,
                _ => {}
            }
        }
        if let Some(key) = map_key(code) {
            let changed = if pressed {
                self.physical_keys.insert(key)
            } else {
                self.physical_keys.remove(&key)
            };
            if changed && !self.paused {
                dispatch_keyboard(
                    self.runtime,
                    [(key, pressed)],
                    &mut self.held_keys,
                    &mut self.command_keys,
                    self.recorder.as_mut(),
                );
            } else if event.repeat && !self.paused && self.held_keys.contains(&key) {
                dispatch_key_repeat(self.runtime, key, &self.command_keys);
            }
        }
        Ok(())
    }

    fn toggle_pause(&mut self) -> Result<(), WindowError> {
        self.paused = !self.paused;
        if self.paused {
            if let Some(event) = self.pointer.cancel() {
                enqueue_pointer(self.runtime, event);
            }
            self.runtime.pause();
            if let Some(audio) = &mut self.audio {
                audio.sync(self.runtime, true).map_err(WindowError::Audio)?;
            }
        } else {
            self.runtime.resume();
            self.last_tick = Instant::now();
            let edges: Vec<_> = self
                .physical_keys
                .difference(&self.held_keys)
                .map(|&key| (key, true))
                .chain(
                    self.held_keys
                        .difference(&self.physical_keys)
                        .map(|&key| (key, false)),
                )
                .collect();
            dispatch_keyboard(
                self.runtime,
                edges,
                &mut self.held_keys,
                &mut self.command_keys,
                self.recorder.as_mut(),
            );
        }
        Ok(())
    }

    fn release_input(&mut self) {
        self.mouse = None;
        self.physical_keys.clear();
        if let Some(event) = self.pointer.cancel() {
            enqueue_pointer(self.runtime, event);
        }
        if !self.paused {
            let releases = self.held_keys.clone().into_iter().map(|key| (key, false));
            dispatch_keyboard(
                self.runtime,
                releases,
                &mut self.held_keys,
                &mut self.command_keys,
                self.recorder.as_mut(),
            );
        }
    }

    fn point(&self, position: PhysicalPosition<f64>) -> Option<Point> {
        self.window
            .as_ref()?
            .1
            .viewport()?
            .map_input(position.x, position.y)
    }

    fn pointer(
        &mut self,
        source: Pointer,
        phase: TouchPhase,
        position: Option<PhysicalPosition<f64>>,
    ) {
        if self.paused {
            return;
        }
        let point = position.and_then(|position| self.point(position));
        let event = match phase {
            TouchPhase::Started => self.pointer.press(source, point),
            TouchPhase::Moved => self.pointer.drag(source, point),
            TouchPhase::Ended => self.pointer.release(source, point),
            TouchPhase::Cancelled => self.pointer.release(source, None),
        };
        if let Some(event) = event {
            if let Some(rec) = &mut self.recorder {
                rec.record_pointer(event);
            }
            enqueue_pointer(self.runtime, event);
        }
    }

    fn resize(&mut self, size: PhysicalSize<u32>) -> Result<(), WindowError> {
        if let Some((_, surface)) = &mut self.window {
            surface.resize(size)?;
        }
        Ok(())
    }
}

impl ApplicationHandler for App<'_> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.suspended {
            if let Err(err) = self.open(event_loop) {
                self.fail(event_loop, err);
            }
        }
    }

    fn suspended(&mut self, _: &ActiveEventLoop) {
        self.suspended = true;
        self.release_input();
        if let Some((_, surface)) = &mut self.window {
            surface.suspend();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some((window, _)) = &self.window else {
            return;
        };
        if window.id() != id || self.error.is_some() {
            return;
        }
        let result = match event {
            WindowEvent::Resized(size) => self.resize(size),
            WindowEvent::RedrawRequested if !self.suspended => self.draw(event_loop),
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => self.keyboard(event_loop, event),
            event => {
                match event {
                    WindowEvent::CloseRequested => event_loop.exit(),
                    WindowEvent::Focused(false) => self.release_input(),
                    WindowEvent::CursorLeft { .. } => self.mouse = None,
                    WindowEvent::CursorMoved { position, .. } => {
                        self.mouse = Some(position);
                        self.pointer(Pointer::Mouse, TouchPhase::Moved, Some(position));
                    }
                    WindowEvent::MouseInput {
                        state,
                        button: MouseButton::Left,
                        ..
                    } => {
                        let phase = if state == ElementState::Pressed {
                            TouchPhase::Started
                        } else {
                            TouchPhase::Ended
                        };
                        self.pointer(Pointer::Mouse, phase, self.mouse);
                    }
                    WindowEvent::Touch(touch) => {
                        self.pointer(Pointer::Touch(touch.id), touch.phase, Some(touch.location))
                    }
                    _ => {}
                }
                Ok(())
            }
        };
        if let Err(err) = result {
            self.fail(event_loop, err);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if !self.suspended && self.error.is_none() {
            if let Some((window, _)) = &self.window {
                if Instant::now() >= self.next_frame {
                    window.request_redraw();
                    self.next_frame = Instant::now() + self.frame_interval;
                }
                event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_frame));
            }
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }
}
