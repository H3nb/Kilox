// SPDX-License-Identifier: GPL-3.0-only
//! Top-level Kilox Desktop GUI coordinator integrating Library, Player,
//! Dev Workbench (Console + Inspector), and Visual Parallel Sweep.

mod dev_panels;
mod library_view;
mod player_view;
mod renderer;
mod sweep_view;
mod watch_panel;

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use kilox::session::{KeyInput, MidletState};
use kilox_wgpu::{PublishedScreen, WgpuRenderer3d};
use winit::keyboard::KeyCode;

use crate::audio::DesktopAudio;
use crate::config::Renderer;
use crate::diagnostics::ConsoleChannel;
use crate::gpu_window::input::map_key as map_winit_key;
use crate::keymap::{key_transition, map_key, softkey_slot, DesktopKey};
use crate::library::{DesktopPrefs, GameProfileConfig};
use crate::replay::InputReplayer;
use crate::save;
use crate::session::{
    extract_suite_metadata, format_runtime_error, open_runtime, read_jar_bounded,
    surface_frame_hash, DesktopSession, OpenRuntimeParams, MAX_SPEED_MULTIPLIER,
    MIN_SPEED_MULTIPLIER,
};

use self::dev_panels::DevPanelsState;
use self::library_view::{LibraryAction, LibraryViewState};
use self::player_view::{ActivePlayer, PlayerAction};
use self::renderer::{run_host_loop, GpuHostContext, GuiController};
use self::sweep_view::SweepViewState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveTab {
    Library,
    Player,
    Sweep,
}

struct KiloxGuiApp {
    prefs: DesktopPrefs,
    tab: ActiveTab,
    gpu: Option<GpuHostContext>,
    pending_initial_jar: Option<PathBuf>,
    library: LibraryViewState,
    player: Option<ActivePlayer>,
    dev_panels: DevPanelsState,
    sweep: SweepViewState,
    held_keys: BTreeSet<DesktopKey>,
    command_keys: BTreeSet<i32>,
    last_frame_instant: Instant,
    last_vm_tick: Instant,
    next_vm_frame: Instant,
    fps_ema: f32,
    launch_error: Option<String>,
}

impl KiloxGuiApp {
    fn new(initial_jar: Option<PathBuf>) -> Self {
        let prefs = DesktopPrefs::load();
        let library = LibraryViewState::new(&prefs);
        let now = Instant::now();
        Self {
            prefs,
            tab: ActiveTab::Library,
            gpu: None,
            pending_initial_jar: initial_jar,
            library,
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

    fn launch_midlet(
        &mut self,
        jar_path: PathBuf,
        jad_path: Option<PathBuf>,
        override_cfg: Option<GameProfileConfig>,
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
        let mut runtime = match open_runtime(&OpenRuntimeParams {
            jar_bytes: &jar_bytes,
            jad_bytes: jad_bytes.as_deref(),
            jar_display_name: &jar_display,
            midlet_number: run_cfg.midlet_number,
            main_class: run_cfg.main_class.as_deref(),
            width: run_cfg.width,
            height: run_cfg.height,
            limits: run_cfg.limits,
            device_profile: run_cfg.device_profile,
        }) {
            Ok(rt) => rt,
            Err(err) => {
                self.launch_error = Some(err);
                return;
            }
        };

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
                match renderer.enable_resident_screen() {
                    Ok(published) => {
                        resident_screen = Some(published);
                    }
                    Err(err) => {
                        self.launch_error = Some(format!("GPU resident screen failed: {err}"));
                        return;
                    }
                }
                runtime.set_renderer_3d(Box::new(renderer));
                if scale < requested_scale {
                    format!(
                        "GPU ({} · {}) {}x (clamped from {}x)",
                        gpu.adapter_backend, gpu.adapter_name, scale, requested_scale
                    )
                } else {
                    format!(
                        "GPU ({} · {}) {}x",
                        gpu.adapter_backend, gpu.adapter_name, scale
                    )
                }
            } else {
                if let Err(err) = crate::gpu_3d::install(&mut runtime, requested_scale) {
                    self.launch_error = Some(err);
                    return;
                }
                format!("GPU (Offscreen) {requested_scale}x")
            }
        } else {
            "CPU / Software".to_owned()
        };
        save::attach_record_slot(&mut runtime, &run_cfg);

        let mut session = DesktopSession::from_runtime(runtime, false);
        session.diagnostics_mut().push(
            0,
            ConsoleChannel::Host,
            format!(
                "Loaded '{}' ({}x{}, {:?}, {})",
                title, run_cfg.width, run_cfg.height, run_cfg.device_profile, render_backend_label
            ),
        );

        let boot_err = session.boot(run_cfg.step_budget).err();
        let audio = match DesktopAudio::start(&run_cfg) {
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
        if let Some(err) = boot_err {
            active.fault_banner = Some(err);
            active.paused = true;
        }

        self.prefs.record_recent(jar_path.clone());
        self.library.ensure_entry_loaded(&jar_path);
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

    fn toggle_mute(&mut self) {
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
            match DesktopAudio::start(&run_cfg) {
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

impl GuiController for KiloxGuiApp {
    fn on_gpu_ready(&mut self, gpu: GpuHostContext) {
        self.gpu = Some(gpu);
        if let Some(jar_path) = self.pending_initial_jar.take() {
            let jad_path = {
                let candidate = jar_path.with_extension("jad");
                candidate.is_file().then_some(candidate)
            };
            self.launch_midlet(jar_path, jad_path, None);
        }
    }

    fn resident_screen_source(&self) -> Option<(&PublishedScreen, bool, u32)> {
        if self.tab != ActiveTab::Player {
            return None;
        }
        self.player.as_ref().and_then(|p| {
            p.resident_screen
                .as_ref()
                .map(|screen| (screen, self.prefs.nearest_filter, p.last_viewport_height_px))
        })
    }

    fn set_resident_texture(&mut self, tex: Option<(egui::TextureId, (u32, u32))>) {
        if let Some(player) = &mut self.player {
            player.resident_texture = tex;
        }
    }

    fn title(&self) -> String {
        match &self.player {
            Some(p) if self.tab == ActiveTab::Player => {
                let paused = if p.paused { " [PAUSED]" } else { "" };
                let speed = p.session.speed_multiplier();
                let spd = if (speed - 1.0).abs() > f32::EPSILON {
                    format!(" [{speed:.2}x]")
                } else {
                    String::new()
                };
                format!("Kilox Desktop - {}{paused}{spd}", p.title)
            }
            _ => "Kilox Desktop".to_owned(),
        }
    }

    fn tick(&mut self, now: Instant) {
        self.sweep.poll();

        let frame_elapsed = now.saturating_duration_since(self.last_frame_instant);
        self.last_frame_instant = now;
        let secs = frame_elapsed.as_secs_f32();
        if secs > 0.0005 && secs < 0.5 {
            self.fps_ema = self.fps_ema * 0.9 + (1.0 / secs) * 0.1;
        }

        let Some(player) = &mut self.player else {
            return;
        };
        if player.paused
            || player.fault_banner.is_some()
            || player.session.runtime().state() == Some(MidletState::Destroyed)
        {
            self.last_vm_tick = now;
            self.next_vm_frame = now;
            return;
        }

        // Decouple VM stepping from spurious UI-only repaints (e.g. mouse hover/resize)
        // so busy-loop games are never starved by 1ms micro-ticks.
        if now + Duration::from_millis(2) < self.next_vm_frame {
            return;
        }
        let frame_interval = Duration::from_nanos(1_000_000_000u64 / u64::from(player.fps.max(1)));
        self.next_vm_frame = now + frame_interval;
        // Reserve ~25% of the frame interval for egui tessellation & GPU submission so
        // the host smoothly hits 60 Hz while giving busy games ~12.5 ms of VM work/frame.
        let work_budget = frame_interval * 3 / 4;

        if let Some(audio) = &player.audio {
            if let Err(err) = audio.poll_delivery(player.session.runtime_mut()) {
                let now_ms = player.session.runtime().session().timeline().now_nanos() / 1_000_000;
                player
                    .session
                    .diagnostics_mut()
                    .push(now_ms, ConsoleChannel::Audio, err);
            }
        }

        // Re-apply frozen RAM Watch values right before stepping the VM frame.
        player
            .watch_manager
            .apply_frozen_values(player.session.runtime_mut());

        let vm_start = Instant::now();
        let fixed_step_mode = player.replayer.is_some() || player.recorder.is_some();
        if let Some(rep) = &mut player.replayer {
            rep.apply_next_tick(&mut player.session);
        }
        let step_result = if fixed_step_mode {
            self.last_vm_tick = now;
            player
                .session
                .step_single_frame_budgeted(player.fps, player.step_budget, work_budget)
        } else {
            player.session.drive_frame_budgeted(
                player.step_budget,
                &mut self.last_vm_tick,
                work_budget,
            )
        };
        match step_result {
            Ok(steps) => {
                player.last_frame_steps = steps;
                player.last_frame_vm_ms = vm_start.elapsed().as_secs_f32() * 1000.0;
                player.mark_screen_dirty();
                if let Some(rec) = &mut player.recorder {
                    rec.advance_tick();
                }
                if let Some(rep) = &player.replayer {
                    if rep.is_finished() {
                        let expected = rep.recording().expected_final_frame_hash;
                        let actual = player
                            .session
                            .runtime()
                            .session()
                            .presented_surface()
                            .map(surface_frame_hash);
                        let msg = match (expected, actual) {
                            (Some(exp), Some(act)) if exp == act => {
                                format!("Replay finished — golden hash MATCHED (0x{act:016x})")
                            }
                            (Some(exp), Some(act)) => {
                                format!("Replay finished — hash mismatch (exp 0x{exp:016x}, got 0x{act:016x})")
                            }
                            _ => "Replay finished".to_owned(),
                        };
                        player.status_toast = Some(msg);
                        player.replayer = None;
                    }
                }
            }
            Err(err) => {
                let msg = format_runtime_error(
                    "MIDlet stopped with fault",
                    &err,
                    player.session.runtime(),
                );
                let now_ms = player.session.runtime().session().timeline().now_nanos() / 1_000_000;
                player
                    .session
                    .diagnostics_mut()
                    .push(now_ms, ConsoleChannel::Vm, msg.clone());
                player.fault_banner = Some(msg);
                player.paused = true;
                return;
            }
        }

        if player.session.runtime().state() == Some(MidletState::Destroyed) {
            player.session.flush_diagnostics();
            let now_ms = player.session.runtime().session().timeline().now_nanos() / 1_000_000;
            player.session.diagnostics_mut().push(
                now_ms,
                ConsoleChannel::Vm,
                "MIDlet exited cleanly (Destroyed)",
            );
            player.status_toast = Some("MIDlet exited cleanly".to_owned());
        }

        if let Some(audio) = &mut player.audio {
            if let Err(err) = audio.sync(player.session.runtime_mut(), false) {
                let now_ms = player.session.runtime().session().timeline().now_nanos() / 1_000_000;
                player
                    .session
                    .diagnostics_mut()
                    .push(now_ms, ConsoleChannel::Audio, err);
            }
        }
    }

    fn render_ui(&mut self, ui: &mut egui::Ui) {
        // Top navigation bar
        egui::Panel::top("top_nav").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Kilox");
                ui.separator();
                ui.selectable_value(&mut self.tab, ActiveTab::Library, "Library");
                let player_label = match &self.player {
                    Some(p) => format!("Player ({})", p.title),
                    None => "Player".to_owned(),
                };
                ui.selectable_value(&mut self.tab, ActiveTab::Player, player_label);
                let sweep_label = if self.sweep.is_running() {
                    "Batch Sweep (Running...)"
                } else {
                    "Batch Sweep"
                };
                ui.selectable_value(&mut self.tab, ActiveTab::Sweep, sweep_label);

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .selectable_label(self.prefs.dev_mode, "Dev Mode (F11)")
                        .clicked()
                    {
                        self.prefs.dev_mode = !self.prefs.dev_mode;
                        self.prefs.save();
                    }
                    if let Some(player) = &self.player {
                        ui.separator();
                        ui.weak(format!(
                            "{:.0} FPS | {}k steps/f ({:.1}ms)",
                            self.fps_ema,
                            player.last_frame_steps / 1000,
                            player.last_frame_vm_ms
                        ));
                    }
                });
            });
        });

        // Optional Dev Workbench panels when in Player tab + Dev Mode ON
        if self.prefs.dev_mode && self.tab == ActiveTab::Player {
            if let Some(player) = &mut self.player {
                egui::Panel::bottom("dev_console_panel")
                    .resizable(true)
                    .default_size(190.0)
                    .min_size(110.0)
                    .show(ui, |ui| {
                        self.dev_panels.show_console(ui, &mut player.session);
                    });

                egui::Panel::right("dev_inspector_panel")
                    .resizable(true)
                    .default_size(340.0)
                    .min_size(250.0)
                    .show(ui, |ui| {
                        self.dev_panels.show_inspector(
                            ui,
                            &mut player.session,
                            &mut player.watch_manager,
                            &player.digest_hex,
                            self.fps_ema,
                            player.last_frame_steps,
                            player.last_frame_vm_ms,
                            player.paused,
                        );
                    });
            }
        }

        // Main central workspace
        egui::CentralPanel::default().show(ui, |ui| {
            if let Some(err) = &self.launch_error {
                let mut dismiss = false;
                egui::Frame::group(ui.style())
                    .fill(egui::Color32::from_rgb(72, 24, 24))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.colored_label(egui::Color32::from_rgb(255, 190, 190), err);
                            if ui.small_button("Dismiss").clicked() {
                                dismiss = true;
                            }
                        });
                    });
                if dismiss {
                    self.launch_error = None;
                }
                ui.add_space(4.0);
            }

            match self.tab {
                ActiveTab::Library => {
                    if let Some(LibraryAction::Launch { jar_path, jad_path }) =
                        self.library.show(ui, &mut self.prefs)
                    {
                        self.launch_midlet(jar_path, jad_path, None);
                    }
                }
                ActiveTab::Player => {
                    let mut action = None;
                    if let Some(player) = &mut self.player {
                        action = player.show(ui, &mut self.prefs);
                    } else {
                        ui.centered_and_justified(|ui| {
                            ui.vertical_centered(|ui| {
                                ui.add_space(40.0);
                                ui.heading("No MIDlet Running");
                                ui.add_space(6.0);
                                ui.label("Select a game from the Library, drop a .jar onto this window, or debug a JAR from Batch Sweep.");
                                ui.add_space(8.0);
                                if ui.button("Go to Library").clicked() {
                                    self.tab = ActiveTab::Library;
                                }
                            });
                        });
                    }
                    match action {
                        Some(PlayerAction::Reload) => {
                            if let Some(p) = &self.player {
                                let jar = p.jar_path.clone();
                                let jad = p.jad_path.clone();
                                self.launch_midlet(jar, jad, None);
                            }
                        }
                        Some(PlayerAction::ApplyConfig(new_cfg)) => {
                            if let Some(p) = &self.player {
                                let jar = p.jar_path.clone();
                                let jad = p.jad_path.clone();
                                self.prefs.set_game_config(&jar, new_cfg.clone());
                                self.launch_midlet(jar, jad, Some(new_cfg));
                            }
                        }
                        Some(PlayerAction::StartRecordingFresh) => {
                            if let Some(p) = &self.player {
                                let jar = p.jar_path.clone();
                                let jad = p.jad_path.clone();
                                self.launch_midlet(jar, jad, None);
                                if let Some(fresh) = &mut self.player {
                                    fresh.start_recording();
                                }
                            }
                        }
                        Some(PlayerAction::StartReplay(recording)) => {
                            if let Some(p) = &self.player {
                                let jar = p.jar_path.clone();
                                let jad = p.jad_path.clone();
                                let total = recording.total_ticks;
                                let evs = recording.events.len();
                                self.launch_midlet(jar, jad, None);
                                if let Some(fresh) = &mut self.player {
                                    fresh.replayer = Some(InputReplayer::new(recording));
                                    fresh.status_toast = Some(format!(
                                        "Replaying {total} ticks ({evs} events) from tick 0..."
                                    ));
                                }
                            }
                        }
                        Some(PlayerAction::ToggleMute) => self.toggle_mute(),
                        Some(PlayerAction::CloseSession) => {
                            self.player = None;
                            self.tab = ActiveTab::Library;
                        }
                        None => {}
                    }
                }
                ActiveTab::Sweep => {
                    if let Some(req) = self.sweep.show(ui) {
                        self.prefs.dev_mode = true;
                        self.prefs.save();
                        let mut cfg = self.prefs.game_config_for(&req.jar_path);
                        cfg.device = req.device;
                        cfg.width = req.width;
                        cfg.height = req.height;
                        let jad = {
                            let c = req.jar_path.with_extension("jad");
                            c.is_file().then_some(c)
                        };
                        self.launch_midlet(req.jar_path, jad, Some(cfg));
                    }
                }
            }
        });
    }

    fn handles_game_key(&self, code: KeyCode) -> bool {
        if code == KeyCode::F11 {
            return true;
        }
        if self.tab != ActiveTab::Player || self.player.is_none() {
            return false;
        }
        matches!(
            code,
            KeyCode::KeyP | KeyCode::F5 | KeyCode::F6 | KeyCode::F7 | KeyCode::F8
        ) || map_winit_key(code).is_some()
    }

    fn target_frame_interval(&self) -> Duration {
        let fps = self.player.as_ref().map_or(60, |p| p.fps.max(1));
        Duration::from_nanos(1_000_000_000u64 / u64::from(fps))
    }

    fn on_key_event(&mut self, code: KeyCode, pressed: bool, repeat: bool) {
        if pressed && !repeat && code == KeyCode::F11 {
            self.prefs.dev_mode = !self.prefs.dev_mode;
            self.prefs.save();
            return;
        }
        if self.tab != ActiveTab::Player {
            return;
        }
        let Some(player) = &mut self.player else {
            return;
        };

        if pressed && !repeat {
            match code {
                KeyCode::KeyP => {
                    player.toggle_pause();
                    let now = Instant::now();
                    self.last_vm_tick = now;
                    self.next_vm_frame = now;
                    return;
                }
                KeyCode::F5 => {
                    match player.session.save_quick_checkpoint() {
                        Ok(bytes) => {
                            player.status_toast =
                                Some(format!("Checkpoint saved ({} KB)", bytes.div_ceil(1024)));
                        }
                        Err(err) => player.status_toast = Some(err),
                    }
                    return;
                }
                KeyCode::F8 => {
                    match player
                        .session
                        .restore_quick_checkpoint(player.audio.as_mut())
                    {
                        Ok(true) => {
                            player.fault_banner = None;
                            player.mark_screen_dirty();
                            let now = Instant::now();
                            self.last_vm_tick = now;
                            self.next_vm_frame = now;
                            player.status_toast = Some("Rewound to checkpoint".to_owned());
                        }
                        Ok(false) => {
                            player.status_toast = Some("No checkpoint saved yet".to_owned());
                        }
                        Err(err) => player.status_toast = Some(err),
                    }
                    return;
                }
                KeyCode::F6 => {
                    let next = (player.session.speed_multiplier() * 0.5).max(MIN_SPEED_MULTIPLIER);
                    player.session.set_speed_multiplier(next);
                    return;
                }
                KeyCode::F7 => {
                    let next = (player.session.speed_multiplier() * 2.0).min(MAX_SPEED_MULTIPLIER);
                    player.session.set_speed_multiplier(next);
                    return;
                }
                _ => {}
            }
        }

        if player.paused || player.replayer.is_some() {
            return;
        }
        let Some(key) = map_winit_key(code) else {
            return;
        };
        if repeat {
            if let Some(midp_code) = map_key(key).filter(|c| !self.command_keys.contains(c)) {
                player.session.enqueue_key(KeyInput::Repeated(midp_code));
            }
            return;
        }
        let Some(event) = key_transition(&mut self.held_keys, key, pressed) else {
            return;
        };
        match event {
            KeyInput::Pressed(midp_code)
                if softkey_slot(midp_code).is_some_and(|slot| player.send_softkey(slot)) =>
            {
                self.command_keys.insert(midp_code);
                return;
            }
            KeyInput::Released(midp_code) if self.command_keys.remove(&midp_code) => {
                return;
            }
            _ => {}
        }
        player.send_key(event);
    }

    fn on_dropped_file(&mut self, path: PathBuf) {
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("jar"))
        {
            let jad = {
                let c = path.with_extension("jad");
                c.is_file().then_some(c)
            };
            self.launch_midlet(path, jad, None);
        } else if path.is_dir() && self.prefs.add_library_dir(path) {
            self.library.rescan(&self.prefs);
            self.tab = ActiveTab::Library;
        }
    }

    fn wants_continuous_repaint(&self) -> bool {
        self.sweep.is_running()
            || self.player.as_ref().is_some_and(|p| {
                !p.paused
                    && p.fault_banner.is_none()
                    && p.session.runtime().state() != Some(MidletState::Destroyed)
            })
    }
}

pub fn run_gui(initial_jar: Option<PathBuf>) -> Result<(), String> {
    let app = KiloxGuiApp::new(initial_jar);
    run_host_loop(app)
}
