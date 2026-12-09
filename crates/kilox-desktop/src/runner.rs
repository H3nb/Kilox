// SPDX-License-Identifier: GPL-3.0-only
//! Desktop CLI session runner, headless smoke execution, and shared input dispatch.

#[cfg(feature = "wgpu")]
use std::collections::BTreeSet;
use std::fs;
#[cfg(feature = "wgpu")]
use std::time::{Duration, Instant};

#[cfg(feature = "wgpu")]
use kilox::session::{KeyInput, TimedInput};
use kilox::session::{MidletRuntime, MidletState};

use crate::config::{Renderer, RunConfig};
#[cfg(feature = "wgpu")]
use crate::diagnostics::{ConsoleChannel, DiagnosticsHub};
#[cfg(feature = "wgpu")]
use crate::keymap::{key_transition, map_key, softkey_slot, DesktopKey};
#[cfg(feature = "wgpu")]
use crate::replay::InputRecorder;
use crate::replay::{InputRecording, InputReplayer};
use crate::runtime_log::RuntimeLog;
use crate::save;
#[cfg(feature = "wgpu")]
use crate::session::try_activate_softkey_command;
use crate::session::{
    boot_midlet, count_non_black_pixels, format_runtime_error, open_runtime, read_jar_bounded,
    surface_frame_hash, visible_command_labels, write_png, write_ppm, DesktopSession,
    OpenRuntimeParams,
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

    let shared_gpu = cfg!(feature = "wgpu")
        && config.renderer_3d == Renderer::Gpu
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
        #[cfg(feature = "wgpu")]
        let window_result = crate::gpu_window::run(session.runtime_mut(), config, log)
            .map_err(|err| err.to_string());
        #[cfg(not(feature = "wgpu"))]
        let window_result: Result<(), String> = Err(
            "interactive windows require a build with --features wgpu (or pass --smoke-ticks for headless execution)"
                .to_owned(),
        );
        window_result.and_then(|()| dump_window_frame(session.runtime_mut(), config))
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

#[cfg(feature = "wgpu")]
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

#[cfg(feature = "wgpu")]
pub(crate) fn dispatch_key_repeat(
    runtime: &mut MidletRuntime,
    key: DesktopKey,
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
    edges: impl IntoIterator<Item = (DesktopKey, bool)>,
    held_keys: &mut BTreeSet<DesktopKey>,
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
