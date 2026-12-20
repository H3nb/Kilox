// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use kilox_wgpu::{PublishedScreen, WgpuRenderer3d};

use crate::audio::DesktopAudio;
use crate::config::Renderer;
use crate::diagnostics::ConsoleChannel;
use crate::keymap::DesktopKey;
use crate::library::{DesktopPrefs, GameProfileConfig};
use crate::replay::{InitialState, InputRecorder, InputRecording, InputReplayer};
use crate::save;

use crate::session::{
    extract_suite_metadata, open_runtime_detailed, read_jar_bounded, DesktopSession,
    OpenRuntimeParams,
};

use super::dev_panels::DevPanelsState;
use super::library_view::LibraryViewState;
use super::player_view::ActivePlayer;
use super::renderer::GpuHostContext;
use super::sweep_view::SweepViewState;

pub(super) enum InputMode {
    Live,
    Record,
    Replay(Box<InputRecording>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ActiveTab {
    Library,
    Player,
    Sweep,
}

pub(super) struct KiloxGuiApp {
    pub(super) prefs: DesktopPrefs,
    pub(super) tab: ActiveTab,
    pub(super) gpu: Option<GpuHostContext>,
    pub(super) pending_initial_jar: Option<PathBuf>,
    pub(super) library: LibraryViewState,
    pub(super) settings: super::settings::Settings,
    pub(super) player: Option<ActivePlayer>,
    pub(super) dev_panels: DevPanelsState,
    pub(super) sweep: SweepViewState,
    pub(super) held_keys: BTreeSet<DesktopKey>,
    pub(super) command_keys: BTreeSet<i32>,
    pub(super) last_frame_instant: Instant,
    pub(super) last_vm_tick: Instant,
    pub(super) next_vm_frame: Instant,
    pub(super) fps_ema: f32,
    pub(super) launch_error: Option<String>,
}

impl KiloxGuiApp {
    pub(super) fn new(initial_jar: Option<PathBuf>) -> Self {
        let prefs = DesktopPrefs::load();
        let library = LibraryViewState::new(&prefs);
        let now = Instant::now();
        Self {
            prefs,
            tab: ActiveTab::Library,
            gpu: None,
            pending_initial_jar: initial_jar,
            library,
            settings: Default::default(),
            player: None,
            dev_panels: DevPanelsState::default(),
            sweep: SweepViewState::default(),
            held_keys: BTreeSet::new(),
            command_keys: BTreeSet::new(),
            last_frame_instant: now,
            last_vm_tick: now,
            next_vm_frame: now,
            fps_ema: 60.0,
            launch_error: None,
        }
    }

    pub(super) fn launch_midlet(
        &mut self,
        jar_path: PathBuf,
        jad_path: Option<PathBuf>,
        override_cfg: Option<GameProfileConfig>,
    ) {
        self.launch_with_inputs(jar_path, jad_path, override_cfg, InputMode::Live)
    }

    pub(super) fn launch_with_inputs(
        &mut self,
        jar_path: PathBuf,
        jad_path: Option<PathBuf>,
        override_cfg: Option<GameProfileConfig>,
        mode: InputMode,
    ) {
        let game_cfg = override_cfg.unwrap_or_else(|| self.prefs.game_config_for(&jar_path));
        let run_cfg = game_cfg.to_run_config(
            jar_path.clone(),
            jad_path.clone(),
            self.prefs.soundfont_path.clone(),
            self.prefs.muted,
        );

        let jar_bytes = match read_jar_bounded(&jar_path, run_cfg.limits.archive.archive_bytes) {
            Ok(bytes) => bytes,
            Err(err) => {
                self.launch_error = Some(err);
                return;
            }
        };
        let jad_bytes = match &jad_path {
            Some(path) => match fs::read(path) {
                Ok(b) => Some(b),
                Err(err) => {
                    self.launch_error =
                        Some(format!("failed to read JAD '{}': {err}", path.display()));
                    return;
                }
            },
            None => None,
        };

        let meta = extract_suite_metadata(&jar_bytes, run_cfg.limits.archive);
        let title = meta.name.unwrap_or_else(|| {
            jar_path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "MIDlet".to_owned())
        });

        let jar_display = jar_path.to_string_lossy();
        let params = OpenRuntimeParams {
            jar_bytes: &jar_bytes,
            jad_bytes: jad_bytes.as_deref(),
            jar_display_name: &jar_display,
            midlet_number: run_cfg.midlet_number,
            main_class: run_cfg.main_class.as_deref(),
            width: run_cfg.width,
            height: run_cfg.height,
            limits: run_cfg.limits,
            device_profile: run_cfg.device_profile,
        };
        let (mut runtime, jad_digest) = match open_runtime_detailed(&params) {
            Ok(rt) => rt,
            Err(err) => {
                self.launch_error = Some(err.message);
                return;
            }
        };

        let mut gpu_scale = None;
        let mut resident_screen: Option<PublishedScreen> = None;
        let render_backend_label = if run_cfg.renderer_3d == Renderer::Gpu {
            let requested_scale = run_cfg.scale_3d.unwrap_or(1);
            if let Some(gpu) = &self.gpu {
                let probe = match WgpuRenderer3d::with_screen_scale(
                    gpu.device.clone(),
                    gpu.queue.clone(),
                    1,
                ) {
                    Ok(r) => r,
                    Err(err) => {
                        self.launch_error = Some(format!("GPU renderer init failed: {err}"));
                        return;
                    }
                };
                let max_scale = probe
                    .max_screen_scale((run_cfg.width, run_cfg.height), true)
                    .unwrap_or(1)
                    .max(1);
                let scale = requested_scale.min(max_scale);
                gpu_scale = Some(scale);
                let mut renderer = if scale == 1 {
                    probe
                } else {
                    match WgpuRenderer3d::with_screen_scale(
                        gpu.device.clone(),
                        gpu.queue.clone(),
                        scale,
                    ) {
                        Ok(r) => r,
                        Err(err) => {
                            self.launch_error = Some(format!("GPU renderer init failed: {err}"));
                            return;
                        }
                    }
                };
                renderer.prefer_cpu_immediate_images();
                match renderer.enable_resident_screen_for_adapter(gpu.device_type) {
                    Ok(published) => {
                        resident_screen = Some(published);
                    }
                    Err(err) => {
                        self.launch_error = Some(format!("GPU resident screen failed: {err}"));
                        return;
                    }
                }
                if let Err(err) = runtime.install_startup_renderer(Box::new(renderer)) {
                    self.launch_error = Some(err.to_string());
                    return;
                }
                if scale < requested_scale {
                    format!(
                        "GPU ({} Â· {}) {}x (clamped from {}x)",
                        gpu.adapter_backend, gpu.adapter_name, scale, requested_scale
                    )
                } else {
                    format!(
                        "GPU ({} Â· {}) {}x",
                        gpu.adapter_backend, gpu.adapter_name, scale
                    )
                }
            } else {
                gpu_scale = Some(requested_scale);
                if let Err(err) = crate::gpu_3d::install(&mut runtime, requested_scale) {
                    self.launch_error = Some(err);
                    return;
                }
                format!("GPU (Offscreen) {requested_scale}x")
            }
        } else {
            "CPU / Software".to_owned()
        };
        // Release the previous slot lock before reloading the same suite.
        self.player = None;
        let rms = save::attach_record_slot(&mut runtime, &run_cfg);
        crate::net::attach_if_allowed(&mut runtime, run_cfg.allow_network);
        let replay = match &mode {
            InputMode::Replay(rec) => Some(rec.as_ref()),
            _ => None,
        };
        let clock_ms = InputRecording::clock(replay);
        let mut initial = InitialState::new(&params, jad_digest, clock_ms, run_cfg.step_budget);
        initial.rms = rms;
        initial.gpu_scale = gpu_scale;
        if let Some(rec) = replay {
            let _ = rec.validate(
                runtime.inspection(),
                &initial,
                (run_cfg.width, run_cfg.height),
                run_cfg.fps,
                rec.total_ticks,
                false,
            );
        }
        let recorder = matches!(mode, InputMode::Record).then(|| {
            InputRecorder::new(InputRecording::start(
                &run_cfg,
                runtime.inspection(),
                initial,
            ))
        });

        let mut session = DesktopSession::from_engine(runtime, false);
        session.diagnostics_mut().push(
            0,
            ConsoleChannel::Host,
            format!(
                "Loaded '{}' ({}x{}, {:?}, {})",
                title, run_cfg.width, run_cfg.height, run_cfg.device_profile, render_backend_label
            ),
        );

        let boot_err = session
            .boot_detailed(run_cfg.step_budget, clock_ms)
            .err()
            .map(|fault| fault.message);
        let audio = match DesktopAudio::start(&run_cfg, &mut session.engine) {
            Ok(sink) => sink,
            Err(err) => {
                session.diagnostics_mut().push(
                    0,
                    ConsoleChannel::Audio,
                    format!("Audio init failed: {err}"),
                );
                None
            }
        };

        let mut active = ActivePlayer::new(
            jar_path.clone(),
            jad_path,
            title,
            game_cfg,
            render_backend_label,
            session,
            audio,
            resident_screen,
        );
        if let Some(rec) = recorder {
            active.recorder = Some(rec);
            active.status_toast = Some("Recording inputs from tick 0...".to_owned());
        }
        if let InputMode::Replay(rec) = mode {
            active.status_toast = Some(format!(
                "Replaying {} ticks ({} events) from tick 0...",
                rec.total_ticks,
                rec.events.len()
            ));
            active.replayer = Some(InputReplayer::new(*rec));
        }
        if let Some(err) = boot_err {
            active.fault_banner = Some(err);
            active.paused = true;
        }

        self.prefs.record_recent(jar_path.clone());
        let icon = self.library.ensure_entry_loaded(&jar_path, &self.prefs);
        if let Some(gpu) = &self.gpu {
            gpu.window.set_window_icon(icon.and_then(|img| {
                winit::window::Icon::from_rgba(img.rgba.clone(), img.width, img.height).ok()
            }));
        }
        self.held_keys.clear();
        self.command_keys.clear();
        self.dev_panels.reset_for_new_session();
        self.player = Some(active);
        self.tab = ActiveTab::Player;
        let now = Instant::now();
        self.last_frame_instant = now;
        self.last_vm_tick = now;
        self.next_vm_frame = now;
        self.launch_error = None;
    }

    pub(super) fn toggle_mute(&mut self) {
        self.prefs.muted = !self.prefs.muted;
        self.prefs.save();
        let Some(player) = &mut self.player else {
            return;
        };
        if self.prefs.muted {
            player.audio = None;
            let now_ms = player.session.runtime().session().timeline().now_nanos() / 1_000_000;
            player
                .session
                .diagnostics_mut()
                .push(now_ms, ConsoleChannel::Audio, "Audio muted");
        } else {
            let game_cfg = self.prefs.game_config_for(&player.jar_path);
            let run_cfg = game_cfg.to_run_config(
                player.jar_path.clone(),
                player.jad_path.clone(),
                self.prefs.soundfont_path.clone(),
                false,
            );
            match DesktopAudio::start(&run_cfg, &mut player.session.engine) {
                Ok(sink) => player.audio = sink,
                Err(err) => {
                    let now_ms =
                        player.session.runtime().session().timeline().now_nanos() / 1_000_000;
                    player.session.diagnostics_mut().push(
                        now_ms,
                        ConsoleChannel::Audio,
                        format!("Audio unmute failed: {err}"),
                    );
                }
            }
        }
    }
}
