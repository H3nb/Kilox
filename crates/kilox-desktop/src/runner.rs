// SPDX-License-Identifier: GPL-3.0-only
//! Desktop event loop, rendering, input dispatch, and headless smoke mode.

use std::collections::BTreeSet;
use std::fs;
use std::time::{Duration, Instant};

use kilox::presentation::Presentation;
use kilox::session::{KeyInput, MidletRuntime, MidletState, PointerInput, TimedInput};
use kilox::surface::Point;
use minifb::{Key, KeyRepeat, MouseButton, MouseMode, Window, WindowOptions};

use crate::audio::DesktopAudio;
use crate::config::{Renderer, RunConfig};
use crate::diagnostics::{ConsoleChannel, DiagnosticsHub};
use crate::keymap::{key_transition, map_key, softkey_slot, KeyEvents};
use crate::replay::{InputRecorder, InputRecording, InputReplayer};
use crate::runtime_log::RuntimeLog;
use crate::save;
use crate::session::{
    boot_midlet, count_non_black_pixels, enqueue_pointer, format_runtime_error, open_runtime,
    read_jar_bounded, surface_frame_hash, try_activate_softkey_command, visible_command_labels,
    write_png, write_ppm, DesktopSession, OpenRuntimeParams, MAX_SPEED_MULTIPLIER,
    MIN_SPEED_MULTIPLIER,
};

pub fn run(config: &RunConfig) -> Result<(), String> {
    let mut log = RuntimeLog::open(config)?;
    let result = run_session(config, &mut log);
    if let Err(message) = &result {
        log.write(&format!("error: {message}\n"));
    }
    result
}

fn run_session(config: &RunConfig, log: &mut RuntimeLog) -> Result<(), String> {
    let jar_bytes = read_jar_bounded(&config.jar_path, config.limits.archive.archive_bytes)?;
    let jad_bytes = match &config.jad_path {
        Some(path) => Some(
            fs::read(path)
                .map_err(|err| format!("failed to read JAD '{}': {err}", path.display()))?,
        ),
        None => None,
    };

    let jar_display = config.jar_path.to_string_lossy();
    let mut runtime = open_runtime(&OpenRuntimeParams {
        jar_bytes: &jar_bytes,
        jad_bytes: jad_bytes.as_deref(),
        jar_display_name: &jar_display,
        midlet_number: config.midlet_number,
        main_class: config.main_class.as_deref(),
        width: config.width,
        height: config.height,
        limits: config.limits,
        device_profile: config.device_profile,
    })?;

    let shared_gpu = config.renderer_3d == Renderer::Gpu
        && config.renderer == Renderer::Gpu
        && config.smoke_ticks.is_none();
    if config.renderer_3d == Renderer::Gpu && !shared_gpu {
        #[cfg(feature = "wgpu")]
        crate::gpu_3d::install(&mut runtime, config.scale_3d.unwrap_or(1))?;
        #[cfg(not(feature = "wgpu"))]
        return Err("--3d gpu requires a build with --features wgpu".to_owned());
    }
    save::attach_record_slot(&mut runtime, config);
    if !config.trace_mask.is_empty() {
        runtime.set_trace_mask(config.trace_mask, kilox::execution::DEFAULT_TRACE_CAPACITY);
    }

    let echo_console = config.console || !config.trace_mask.is_empty();
    let mut session = DesktopSession::from_runtime(runtime, echo_console);
    if !shared_gpu {
        boot_with_log(session.runtime_mut(), config, log)?;
        session.poll_diagnostics();
    }

    let result = if let Some(ticks) = config.smoke_ticks {
        run_smoke(&mut session, config, ticks, log)
    } else {
        match config.renderer {
            Renderer::Software => run_window(&mut session, config, log),
            #[cfg(feature = "wgpu")]
            Renderer::Gpu => crate::gpu_window::run(session.runtime_mut(), config, log)
                .map_err(|err| err.to_string()),
            #[cfg(not(feature = "wgpu"))]
            Renderer::Gpu => Err("GPU windows require a build with --features wgpu".to_owned()),
        }
        .and_then(|()| dump_window_frame(session.runtime_mut(), config))
    };

    session.flush_diagnostics();
    log.snapshot(session.runtime(), "end");
    if result.is_ok() {
        log.write("session ended\n");
    }
    result
}

pub(crate) fn boot_with_log(
    runtime: &mut MidletRuntime,
    config: &RunConfig,
    log: &mut RuntimeLog,
) -> Result<(), String> {
    let boot = boot_midlet(runtime, config.step_budget);
    log.snapshot(runtime, "startup");
    boot
}

fn run_smoke(
    session: &mut DesktopSession,
    config: &RunConfig,
    ticks: u32,
    log: &mut RuntimeLog,
) -> Result<(), String> {
    let mut replayer = match &config.replay_path {
        Some(path) => Some(InputReplayer::new(InputRecording::load(path)?)),
        None => None,
    };
    let frame_nanos = 1_000_000_000u64 / u64::from(config.fps);
    for tick in 0..ticks {
        if let Some(rep) = &mut replayer {
            rep.apply_tick(tick, session);
        }
        if let Err(err) = session.drive_scaled(frame_nanos, config.step_budget) {
            return Err(format_runtime_error(
                &format!("runtime fault at tick {tick}"),
                &err,
                session.runtime(),
            ));
        }
        log.sample(session.runtime());
        if session.runtime().state() == Some(MidletState::Destroyed) {
            eprintln!("MIDlet exited cleanly at tick {tick}");
            break;
        }
    }

    let Some(surface) = session.runtime().session().presented_surface() else {
        return Err("session has no display surface".to_owned());
    };
    let (w, h) = surface.dimensions();
    let non_black = count_non_black_pixels(surface);
    let frame_hash = surface_frame_hash(surface);
    let commands = visible_command_labels(session.runtime());
    println!(
        "Smoke run complete: ticks={ticks}, state={:?}, screen={w}x{h}, non_black_pixels={non_black}/{}, hash=0x{frame_hash:016x}, commands={commands:?}",
        session.runtime().state(),
        surface.pixels().len()
    );
    if let Some(expected) = replayer
        .as_ref()
        .and_then(|r| r.recording().expected_final_frame_hash)
    {
        if expected == frame_hash {
            println!("Replay golden frame hash MATCHED (0x{frame_hash:016x})");
        } else {
            eprintln!(
                "warning: replay frame hash mismatch (expected 0x{expected:016x}, got 0x{frame_hash:016x})"
            );
        }
    }

    if let Some(ppm_path) = &config.dump_ppm {
        write_ppm(ppm_path, surface)?;
        println!("Saved frame to {}", ppm_path.display());
    }
    if let Some(png_path) = &config.dump_png {
        write_png(png_path, surface)?;
        println!("Saved PNG frame to {}", png_path.display());
    }
    Ok(())
}

fn run_window(
    session: &mut DesktopSession,
    config: &RunConfig,
    log: &mut RuntimeLog,
) -> Result<(), String> {
    let logical = (config.width, config.height);
    let out_w = config.width * config.scale;
    let out_h = config.height * config.scale;
    let presentation = Presentation::new(logical, logical, (out_w, out_h))
        .map_err(|err| format!("invalid window dimensions {out_w}x{out_h}: {err}"))?;

    let title_base = config
        .jar_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("MIDlet");

    let mut window = Window::new(
        &format!("Kilox - {title_base}"),
        out_w as usize,
        out_h as usize,
        WindowOptions {
            resize: false,
            ..WindowOptions::default()
        },
    )
    .map_err(|err| format!("failed to create desktop window: {err}"))?;
    window.set_target_fps(config.fps as usize);
    let key_events = KeyEvents::default();
    window.set_input_callback(Box::new(key_events.clone()));

    let mut frame_buffer = vec![0u32; (out_w as usize) * (out_h as usize)];
    let mut held_keys = BTreeSet::new();
    let mut command_keys = BTreeSet::new();
    let mut pointer_down = false;
    let mut last_pointer: Option<Point> = None;
    let mut paused = false;
    let frame_work_budget =
        Duration::from_nanos((1_000_000_000u64 / u64::from(config.fps)) * 5 / 6);
    let mut last_title = String::new();

    let mut audio = DesktopAudio::start(config)?;
    let mut last_tick = Instant::now();
    let mut recorder = config.record_path.as_ref().map(|_| {
        InputRecorder::new(
            Some(title_base.to_owned()),
            Some(save::digest_hex(session.runtime().package_digest())),
            config.width,
            config.height,
            config.fps,
        )
    });
    let mut replayer = match &config.replay_path {
        Some(path) => Some(InputReplayer::new(InputRecording::load(path)?)),
        None => None,
    };
    let mut replay_tick = 0u32;

    eprintln!(
        "Kilox desktop running '{}' ({}x{} @ {}x scale). P: pause, F5/F8: quick save/load, F6/F7: speed, Esc: quit.",
        config.jar_path.display(),
        config.width,
        config.height,
        config.scale
    );

    while window.is_open() && !window.is_key_down(Key::Escape) {
        let mut edges = key_events.take();
        if window.is_key_pressed(Key::P, KeyRepeat::No) {
            paused = !paused;
            if paused {
                session.runtime_mut().pause();
                if let Some(audio_sink) = &mut audio {
                    audio_sink.sync(session.runtime_mut(), true)?;
                }
            } else {
                session.runtime_mut().resume();
                last_tick = Instant::now();
                let down: BTreeSet<_> = window
                    .get_keys()
                    .into_iter()
                    .filter(|&key| map_key(key).is_some())
                    .collect();
                edges.clear();
                edges.extend(down.difference(&held_keys).map(|&key| (key, true)));
                edges.extend(held_keys.difference(&down).map(|&key| (key, false)));
            }
        }

        if window.is_key_pressed(Key::F5, KeyRepeat::No) {
            match session.save_quick_checkpoint() {
                Ok(bytes) => eprintln!("Quick checkpoint saved ({bytes} bytes)"),
                Err(err) => eprintln!("warning: {err}"),
            }
        }
        if window.is_key_pressed(Key::F8, KeyRepeat::No) {
            match session.restore_quick_checkpoint(audio.as_mut()) {
                Ok(true) => {
                    last_tick = Instant::now();
                    eprintln!("Quick checkpoint restored");
                }
                Ok(false) => eprintln!("No quick checkpoint saved yet (press F5 first)"),
                Err(err) => eprintln!("warning: {err}"),
            }
        }
        if window.is_key_pressed(Key::F6, KeyRepeat::No) {
            let next = (session.speed_multiplier() * 0.5).max(MIN_SPEED_MULTIPLIER);
            session.set_speed_multiplier(next);
            eprintln!("Speed: {:.2}x", session.speed_multiplier());
        }
        if window.is_key_pressed(Key::F7, KeyRepeat::No) {
            let next = (session.speed_multiplier() * 2.0).min(MAX_SPEED_MULTIPLIER);
            session.set_speed_multiplier(next);
            eprintln!("Speed: {:.2}x", session.speed_multiplier());
        }

        if !paused {
            if let Some(audio_sink) = &audio {
                audio_sink.poll_delivery(session.runtime_mut())?;
            }
            if let Some(rep) = &mut replayer {
                rep.apply_tick(replay_tick, session);
                replay_tick = replay_tick.saturating_add(1);
            } else {
                for &key in &held_keys {
                    if window.is_key_down(key)
                        && !edges.iter().any(|&(edge, _)| edge == key)
                        && window.is_key_pressed(key, KeyRepeat::Yes)
                    {
                        dispatch_key_repeat(session.runtime_mut(), key, &command_keys);
                    }
                }
                dispatch_keyboard_with_recorder(
                    session.runtime_mut(),
                    edges,
                    &mut held_keys,
                    &mut command_keys,
                    recorder.as_mut(),
                );
                dispatch_pointer(
                    session.runtime_mut(),
                    &window,
                    &presentation,
                    &mut pointer_down,
                    &mut last_pointer,
                    recorder.as_mut(),
                );
            }

            if replayer.is_some() {
                let frame_nanos = 1_000_000_000u64 / u64::from(config.fps.max(1));
                session
                    .drive_scaled(frame_nanos, config.step_budget)
                    .map_err(|err| {
                        format_runtime_error("MIDlet stopped with fault", &err, session.runtime())
                    })?;
            } else {
                session
                    .drive_frame_budgeted(config.step_budget, &mut last_tick, frame_work_budget)
                    .map_err(|err| {
                        format_runtime_error("MIDlet stopped with fault", &err, session.runtime())
                    })?;
            }
            if let Some(rec) = &mut recorder {
                rec.advance_tick();
            }
            log.sample(session.runtime());
            if session.runtime().state() == Some(MidletState::Destroyed) {
                eprintln!("MIDlet notified exit (Destroyed).");
                if !config.console {
                    print_guest_stderr(session.runtime());
                }
                break;
            }
            if let Some(audio_sink) = &mut audio {
                audio_sink.sync(session.runtime_mut(), false)?;
            }
        }

        if window.is_key_pressed(Key::F12, KeyRepeat::No) {
            log.snapshot(session.runtime(), "manual snapshot");
            let snap = session.telemetry();
            session.diagnostics_mut().push(
                snap.virtual_time_ms,
                ConsoleChannel::Host,
                format!(
                    "Snapshot: state={} threads={} objects={} steps={} gc={}",
                    snap.state,
                    snap.thread_count,
                    snap.object_count,
                    snap.executed_steps,
                    snap.gc_collections
                ),
            );
        }

        let cmds = visible_command_labels(session.runtime());
        let speed = session.speed_multiplier();
        let speed_tag = if (speed - 1.0).abs() > f32::EPSILON {
            format!(" [{speed:.2}x]")
        } else {
            String::new()
        };
        let pause_tag = if paused { " [PAUSED]" } else { "" };
        let cmd_tag = if cmds.is_empty() {
            String::new()
        } else {
            format!(" | Commands: {}", cmds.join(" / "))
        };
        let title = format!("Kilox - {title_base}{pause_tag}{speed_tag}{cmd_tag}");
        if title != last_title {
            window.set_title(&title);
            last_title = title;
        }

        if let Some(surface) = session.runtime().session().presented_surface() {
            presentation
                .present_into_rgb(surface, &mut frame_buffer)
                .map_err(|err| format!("presentation error: {err}"))?;
        }

        window
            .update_with_buffer(&frame_buffer, out_w as usize, out_h as usize)
            .map_err(|err| format!("failed to update window framebuffer: {err}"))?;

        if session.runtime().state() == Some(MidletState::Destroyed) {
            eprintln!("MIDlet notified exit (Destroyed).");
            if !config.console {
                print_guest_stderr(session.runtime());
            }
            break;
        }
    }

    if let (Some(path), Some(rec)) = (&config.record_path, recorder) {
        let hash = session
            .runtime()
            .session()
            .presented_surface()
            .map(surface_frame_hash);
        let recording = rec.finish(hash);
        recording.save(path)?;
        eprintln!(
            "Saved input recording ({} ticks, {} events) to {}",
            recording.total_ticks,
            recording.events.len(),
            path.display()
        );
    }

    Ok(())
}

pub(crate) fn dump_window_frame(
    runtime: &mut MidletRuntime,
    config: &RunConfig,
) -> Result<(), String> {
    if config.dump_ppm.is_none() && config.dump_png.is_none() {
        return Ok(());
    }
    let Some(surface) = runtime
        .read_presented_surface()
        .map_err(|error| format!("could not read the completed frame: {error:?}"))?
    else {
        return Ok(());
    };
    if let Some(ppm_path) = &config.dump_ppm {
        write_ppm(ppm_path, surface)?;
        eprintln!("Saved final frame to {}", ppm_path.display());
    }
    if let Some(png_path) = &config.dump_png {
        write_png(png_path, surface)?;
        eprintln!("Saved final PNG frame to {}", png_path.display());
    }
    Ok(())
}

pub(crate) fn print_guest_stderr(runtime: &MidletRuntime) {
    let mut hub = DiagnosticsHub::new(256, false);
    hub.poll_guest_streams(runtime);
    let now_ms = runtime.session().timeline().now_nanos() / 1_000_000;
    hub.flush_partial_lines(now_ms);
    let lines = hub.tail_channel(ConsoleChannel::Stderr, 256);
    if !lines.is_empty() {
        eprintln!("--- Guest System.err ---\n{}", lines.join("\n"));
    }
}

#[cfg(feature = "wgpu")]
pub(crate) fn drive_window_frame(
    runtime: &mut MidletRuntime,
    step_budget: usize,
    last_tick: &mut Instant,
    work_budget: Duration,
) -> Result<(), kilox::session::MidletError> {
    crate::session::drive_runtime_frame_budgeted(runtime, step_budget, last_tick, work_budget, 1.0)
}

pub(crate) fn dispatch_key_repeat(
    runtime: &mut MidletRuntime,
    key: Key,
    command_keys: &BTreeSet<i32>,
) {
    if let Some(code) = map_key(key).filter(|code| !command_keys.contains(code)) {
        let at_nanos = runtime.session().timeline().now_nanos();
        let _ = runtime.enqueue_input(TimedInput {
            at_nanos,
            key: KeyInput::Repeated(code),
        });
    }
}

#[cfg(feature = "wgpu")]
pub(crate) fn dispatch_keyboard(
    runtime: &mut MidletRuntime,
    edges: impl IntoIterator<Item = (Key, bool)>,
    held_keys: &mut BTreeSet<Key>,
    command_keys: &mut BTreeSet<i32>,
) {
    dispatch_keyboard_with_recorder(runtime, edges, held_keys, command_keys, None);
}

fn dispatch_keyboard_with_recorder(
    runtime: &mut MidletRuntime,
    edges: impl IntoIterator<Item = (Key, bool)>,
    held_keys: &mut BTreeSet<Key>,
    command_keys: &mut BTreeSet<i32>,
    mut recorder: Option<&mut InputRecorder>,
) {
    let now = runtime.session().timeline().now_nanos();
    for (key, pressed) in edges {
        let Some(event) = key_transition(held_keys, key, pressed) else {
            continue;
        };
        match event {
            KeyInput::Pressed(code)
                if softkey_slot(code)
                    .is_some_and(|slot| try_activate_softkey_command(runtime, slot)) =>
            {
                if let Some(slot) = softkey_slot(code) {
                    if let Some(rec) = recorder.as_deref_mut() {
                        rec.record_softkey(slot);
                    }
                }
                command_keys.insert(code);
                continue;
            }
            KeyInput::Released(code) if command_keys.remove(&code) => {
                continue;
            }
            _ => {}
        }
        if let Some(rec) = recorder.as_deref_mut() {
            rec.record_key(event);
        }
        let _ = runtime.enqueue_input(TimedInput {
            at_nanos: now,
            key: event,
        });
    }
}

fn dispatch_pointer(
    runtime: &mut MidletRuntime,
    window: &Window,
    presentation: &Presentation,
    pointer_down: &mut bool,
    last_pointer: &mut Option<Point>,
    recorder: Option<&mut InputRecorder>,
) {
    let is_down = window.get_mouse_down(MouseButton::Left);
    let logical_point = window.get_mouse_pos(MouseMode::Discard).and_then(|(x, y)| {
        presentation.map_input(Point {
            x: x as i32,
            y: y as i32,
        })
    });

    let event = match (is_down, *pointer_down, logical_point) {
        (true, false, Some(pt)) => {
            *pointer_down = true;
            *last_pointer = Some(pt);
            Some(PointerInput::Pressed(pt))
        }
        (true, true, Some(pt)) if *last_pointer != Some(pt) => {
            *last_pointer = Some(pt);
            Some(PointerInput::Dragged(pt))
        }
        (false, true, pt) => {
            *pointer_down = false;
            let release_pt = pt.or(*last_pointer);
            *last_pointer = None;
            release_pt.map(PointerInput::Released)
        }
        _ => None,
    };

    if let Some(pointer_event) = event {
        if let Some(rec) = recorder {
            rec.record_pointer(pointer_event);
        }
        enqueue_pointer(runtime, pointer_event);
    }
}
