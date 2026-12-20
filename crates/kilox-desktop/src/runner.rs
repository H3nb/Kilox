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
use crate::replay::{InitialState, InputRecorder};
use crate::replay::{InputRecording, InputReplayer};
use crate::runtime_log::RuntimeLog;
use crate::save;
#[cfg(feature = "wgpu")]
use crate::session::try_activate_softkey_command;
use crate::session::{
    boot_midlet_detailed, count_non_black_pixels, lifecycle_fault, open_runtime_detailed,
    read_jar_bounded, surface_frame_hash, visible_command_labels, write_png, write_ppm,
    DesktopSession, OpenRuntimeParams,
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
    let replay = config
        .replay_path
        .as_deref()
        .map(InputRecording::load)
        .transpose()?;
    let jar_bytes = read_jar_bounded(&config.jar_path, config.limits.archive.archive_bytes)?;
    let jad_bytes = match &config.jad_path {
        Some(path) => Some(
            fs::read(path)
                .map_err(|err| format!("failed to read JAD '{}': {err}", path.display()))?,
        ),
        None => None,
    };

    let jar_display = config.jar_path.to_string_lossy();
    let params = OpenRuntimeParams {
        jar_bytes: &jar_bytes,
        jad_bytes: jad_bytes.as_deref(),
        jar_display_name: &jar_display,
        midlet_number: config.midlet_number,
        main_class: config.main_class.as_deref(),
        width: config.width,
        height: config.height,
        limits: config.limits,
        device_profile: config.device_profile,
    };
    let (mut runtime, jad_digest) = open_runtime_detailed(&params).map_err(|e| e.message)?;

    let shared_gpu = cfg!(feature = "wgpu")
        && config.renderer_3d == Renderer::Gpu
        && config.smoke_ticks.is_none();
    if config.renderer_3d == Renderer::Gpu && !shared_gpu {
        #[cfg(feature = "wgpu")]
        crate::gpu_3d::install(&mut runtime, config.scale_3d.unwrap_or(1))?;
        #[cfg(not(feature = "wgpu"))]
        return Err("--3d gpu requires a build with --features wgpu".to_owned());
    }
    let rms = save::attach_record_slot(&mut runtime, config);
    crate::net::attach_if_allowed(&mut runtime, config.allow_network);
    let clock_ms = InputRecording::clock(replay.as_ref());
    let mut initial = InitialState::new(&params, jad_digest, clock_ms, config.step_budget);
    initial.rms = rms;
    initial.gpu_scale = (config.renderer_3d == Renderer::Gpu).then(|| config.scale_3d.unwrap_or(1));
    if let Some(rec) = &replay {
        rec.validate(
            &runtime,
            &initial,
            (config.width, config.height),
            config.fps,
            config.smoke_ticks.unwrap_or_default(),
            config.replay_strict,
        )?;
    }
    let recorder = config
        .record_path
        .as_ref()
        .map(|_| InputRecorder::new(InputRecording::start(config, &runtime, initial)));
    if !config.trace_mask.is_empty() {
        runtime.set_trace_mask(config.trace_mask, kilox::execution::DEFAULT_TRACE_CAPACITY);
    }

    let echo_console = config.console || !config.trace_mask.is_empty();
    let mut session = DesktopSession::from_runtime(runtime, echo_console);
    if !shared_gpu {
        boot_with_log(session.runtime_mut(), config, log, clock_ms)?;
        session.poll_diagnostics();
    }

    let result = if let Some(ticks) = config.smoke_ticks {
        run_smoke(
            &mut session,
            config,
            ticks,
            log,
            replay.map(InputReplayer::new),
            recorder,
        )
    } else {
        #[cfg(feature = "wgpu")]
        let window_result =
            crate::gpu_window::run(session.runtime_mut(), config, log, clock_ms, recorder)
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
    clock_ms: i64,
) -> Result<(), String> {
    let boot = boot_midlet_detailed(runtime, config.step_budget, clock_ms).map_err(|f| f.message);
    log.snapshot(runtime, "startup");
    boot
}

fn run_smoke(
    session: &mut DesktopSession,
    config: &RunConfig,
    ticks: u32,
    log: &mut RuntimeLog,
    mut replayer: Option<InputReplayer>,
    mut recorder: Option<InputRecorder>,
) -> Result<(), String> {
    if let Some(fault) = lifecycle_fault(session.runtime()) {
        return Err(fault.message);
    }
    let mut completed = 0;
    let frame_nanos = 1_000_000_000u64 / u64::from(config.fps);
    for tick in 0..ticks {
        if let Some(rep) = &mut replayer {
            rep.apply_tick(tick, session)
                .map_err(|err| format!("replay input rejected at tick {tick} ({err:?})"))?;
        }
        session
            .drive_detailed(frame_nanos, config.step_budget, tick)
            .map_err(|fault| fault.message)?;
        completed = tick + 1;
        if let Some(rec) = &mut recorder {
            rec.advance_tick();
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
        "Smoke run complete: ticks={completed}, state={:?}, screen={w}x{h}, non_black_pixels={non_black}/{}, hash=0x{frame_hash:016x}, commands={commands:?}",
        session.runtime().state(),
        surface.pixels().len()
    );
    if let (Some(path), Some(rec)) = (&config.record_path, recorder) {
        rec.finish(Some(frame_hash)).save(path)?;
    }
    if let Some(rep) = replayer {
        let rec = rep.recording();
        if completed != rec.total_ticks {
            let message = format!(
                "replay tick mismatch (expected {}, completed {completed})",
                rec.total_ticks
            );
            if config.replay_strict {
                return Err(message);
            }
            eprintln!("warning: {message}");
        }
        if let Some(expected) = rec.expected_final_frame_hash {
            if expected == frame_hash {
                println!("Replay golden frame hash MATCHED (0x{frame_hash:016x})");
            } else {
                let message=format!("replay frame hash mismatch (expected 0x{expected:016x}, got 0x{frame_hash:016x})");
                if config.replay_strict {
                    return Err(message);
                }
                eprintln!("warning: {message}");
            }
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
    recorder: Option<&mut InputRecorder>,
) {
    if let Some(code) = map_key(key).filter(|code| !command_keys.contains(code)) {
        if let Some(rec) = recorder {
            rec.record_host_key(runtime, KeyInput::Repeated(code));
        }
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
            rec.record_host_key(runtime, event);
        }
        let profile = runtime.device_profile();
        let mapped_event = match event {
            KeyInput::Pressed(code) => KeyInput::Pressed(profile.map_canonical_key(code)),
            KeyInput::Released(code) => KeyInput::Released(profile.map_canonical_key(code)),
            KeyInput::Repeated(code) => KeyInput::Repeated(profile.map_canonical_key(code)),
            other => other,
        };
        let _ = runtime.enqueue_input(TimedInput {
            at_nanos: now,
            key: mapped_event,
        });
    }
}
