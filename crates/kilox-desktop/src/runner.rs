// SPDX-License-Identifier: GPL-3.0-only
//! Desktop event loop, rendering, input dispatch, and headless smoke mode.

use std::collections::BTreeSet;
use std::fs;
use std::io::Read;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use kilox::archive::PackageArchive;
use kilox::execution::SchedulerRunStop;
use kilox::presentation::Presentation;
use kilox::session::{
    KeyInput, MidletError, MidletRuntime, MidletState, PointerInput, TimedInput, TimelineError,
};
use kilox::surface::{Point, Surface};
use minifb::{Key, KeyRepeat, MouseButton, MouseMode, Window, WindowOptions};

use crate::audio::DesktopAudio;
use crate::config::{Renderer, RunConfig};
use crate::keymap::{key_transition, map_key, softkey_slot, KeyEvents};
use crate::runtime_log::RuntimeLog;
use crate::save;

const STARTUP_TICKS_LIMIT: u32 = 2_000;

pub fn run(config: &RunConfig) -> Result<(), String> {
    let mut log = RuntimeLog::open(config)?;
    let result = run_session(config, &mut log);
    if let Err(message) = &result {
        log.write(&format!("error: {message}\n"));
    }
    result
}

fn run_session(config: &RunConfig, log: &mut RuntimeLog) -> Result<(), String> {
    let limit = config.limits.archive.archive_bytes;
    let mut jar_bytes = Vec::new();
    fs::File::open(&config.jar_path)
        .and_then(|file| {
            file.take((limit as u64).saturating_add(1))
                .read_to_end(&mut jar_bytes)
        })
        .map_err(|err| format!("failed to read JAR '{}': {err}", config.jar_path.display()))?;
    if jar_bytes.len() > limit {
        return Err(format!(
            "JAR '{}' exceeds the configured --jar-mib limit",
            config.jar_path.display()
        ));
    }
    let jad_bytes = match &config.jad_path {
        Some(path) => Some(
            fs::read(path)
                .map_err(|err| format!("failed to read JAD '{}': {err}", path.display()))?,
        ),
        None => None,
    };

    let logical_surface = Surface::new(config.width, config.height, 0xff00_0000)
        .map_err(|err| format!("invalid logical screen dimensions: {err}"))?;

    let mut runtime = open_runtime(&jar_bytes, jad_bytes.as_deref(), config, logical_surface)?;
    let shared_gpu = config.renderer_3d == Renderer::Gpu
        && config.renderer == Renderer::Gpu
        && config.smoke_ticks.is_none();
    if config.renderer_3d == Renderer::Gpu && !shared_gpu {
        #[cfg(feature = "wgpu")]
        crate::gpu_3d::install(&mut runtime, config.scale_3d.unwrap_or(1))?;
        #[cfg(not(feature = "wgpu"))]
        return Err("--3d gpu requires a build with --features wgpu".to_owned());
    }
    runtime.set_device_profile(config.device_profile);
    runtime.set_aac_playback_supported(true);
    save::attach_record_slot(&mut runtime, config);
    if !shared_gpu {
        boot_with_log(&mut runtime, config, log)?;
    }

    let result = if let Some(ticks) = config.smoke_ticks {
        run_smoke(&mut runtime, config, ticks, log)
    } else {
        match config.renderer {
            Renderer::Software => run_window(&mut runtime, config, log),
            #[cfg(feature = "wgpu")]
            Renderer::Gpu => {
                crate::gpu_window::run(&mut runtime, config, log).map_err(|err| err.to_string())
            }
            #[cfg(not(feature = "wgpu"))]
            Renderer::Gpu => Err("GPU windows require a build with --features wgpu".to_owned()),
        }
        .and_then(|()| dump_window_frame(&mut runtime, config))
    };
    log.snapshot(&runtime, "end");
    if result.is_ok() {
        log.write("session ended\n");
    }
    result
}

fn open_runtime(
    jar_bytes: &[u8],
    jad_bytes: Option<&[u8]>,
    config: &RunConfig,
    surface: Surface,
) -> Result<MidletRuntime, String> {
    let result = match &config.main_class {
        Some(class_name) => {
            MidletRuntime::new_with_limits(jar_bytes, class_name.as_bytes(), surface, config.limits)
        }
        None => MidletRuntime::new_from_package_with_limits(
            jar_bytes,
            jad_bytes,
            config.midlet_number,
            surface,
            config.limits,
        ),
    };

    result.map_err(|err| format_load_error(&err, jar_bytes, config))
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

fn boot_midlet(runtime: &mut MidletRuntime, budget: usize) -> Result<(), String> {
    seed_wall_clock(runtime);

    // 1. Run constructor until MIDlet reaches initial Paused state.
    for _ in 0..STARTUP_TICKS_LIMIT {
        if runtime.state().is_some() {
            break;
        }
        let stop = match runtime.run(budget) {
            Ok(stop) => stop,
            Err(err) => {
                return Err(format_runtime_error(
                    "MIDlet constructor failed",
                    &err,
                    runtime,
                ));
            }
        };
        if stop == SchedulerRunStop::Quiescent && runtime.state().is_none() {
            if let Err(err) = runtime.drive(16_666_667, budget) {
                return Err(format_runtime_error(
                    "MIDlet constructor failed",
                    &err,
                    runtime,
                ));
            }
        }
    }

    match runtime.state() {
        Some(MidletState::Paused) => {
            runtime
                .request_start()
                .map_err(|err| format!("failed to request startApp(): {err:?}"))?;
        }
        Some(MidletState::Active) => {}
        Some(MidletState::Destroyed) => {
            return Err("MIDlet destroyed itself during construction".to_string());
        }
        Some(_) => {}
        None => {
            return Err(
                "MIDlet constructor did not finish within startup budget (try increasing --budget)"
                    .to_string(),
            );
        }
    }

    // 2. Drive one initial tick so startApp() can paint its first frame.
    if let Err(err) = runtime.run(budget) {
        return Err(format_runtime_error(
            "MIDlet startApp() failed",
            &err,
            runtime,
        ));
    }
    Ok(())
}

fn run_smoke(
    runtime: &mut MidletRuntime,
    config: &RunConfig,
    ticks: u32,
    log: &mut RuntimeLog,
) -> Result<(), String> {
    let frame_nanos = 1_000_000_000u64 / u64::from(config.fps);
    for tick in 0..ticks {
        if let Err(err) = runtime.drive(frame_nanos, config.step_budget) {
            return Err(format_runtime_error(
                &format!("runtime fault at tick {tick}"),
                &err,
                runtime,
            ));
        }
        log.sample(runtime);
        if runtime.state() == Some(MidletState::Destroyed) {
            eprintln!("MIDlet exited cleanly at tick {tick}");
            break;
        }
    }

    let surface = runtime
        .session()
        .presented_surface()
        .expect("fresh session has a display surface");
    let (w, h) = surface.dimensions();
    let non_black = surface
        .pixels()
        .iter()
        .filter(|&&px| (px & 0x00ff_ffff) != 0)
        .count();
    let commands = visible_command_labels(runtime);
    println!(
        "Smoke run complete: ticks={ticks}, state={:?}, screen={w}x{h}, non_black_pixels={non_black}/{}, commands={commands:?}",
        runtime.state(),
        surface.pixels().len()
    );

    if let Some(ppm_path) = &config.dump_ppm {
        write_ppm(ppm_path, surface)?;
        println!("Saved frame to {}", ppm_path.display());
    }
    Ok(())
}

fn run_window(
    runtime: &mut MidletRuntime,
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
    let mut last_commands = String::new();

    let mut audio = DesktopAudio::start(config)?;
    let mut last_tick = Instant::now();

    eprintln!(
        "Kilox desktop running '{}' ({}x{} @ {}x scale). Press P to pause, Esc to quit.",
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
                runtime.pause();
                if let Some(audio_sink) = &mut audio {
                    audio_sink.sync(runtime, true)?;
                }
            } else {
                runtime.resume();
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
            window.set_title(&format!(
                "Kilox - {title_base}{}",
                if paused { " [PAUSED]" } else { "" }
            ));
        }

        if !paused {
            if let Some(audio_sink) = &audio {
                audio_sink.poll_delivery(runtime)?;
            }
            for &key in &held_keys {
                if window.is_key_down(key)
                    && !edges.iter().any(|&(edge, _)| edge == key)
                    && window.is_key_pressed(key, KeyRepeat::Yes)
                {
                    dispatch_key_repeat(runtime, key, &command_keys);
                }
            }
            dispatch_keyboard(runtime, edges, &mut held_keys, &mut command_keys);
            dispatch_pointer(
                runtime,
                &window,
                &presentation,
                &mut pointer_down,
                &mut last_pointer,
            );

            drive_window_frame(
                runtime,
                config.step_budget,
                &mut last_tick,
                frame_work_budget,
            )
            .map_err(|err| format_runtime_error("MIDlet stopped with fault", &err, runtime))?;
            log.sample(runtime);
            if runtime.state() == Some(MidletState::Destroyed) {
                eprintln!("MIDlet notified exit (Destroyed).");
                print_guest_stderr(runtime);
                break;
            }
            if let Some(audio_sink) = &mut audio {
                audio_sink.sync(runtime, false)?;
            }
        }

        if window.is_key_pressed(Key::F12, KeyRepeat::No) {
            log.snapshot(runtime, "manual snapshot");
        }

        let cmds = visible_command_labels(runtime);
        let cmd_summary = if cmds.is_empty() {
            String::new()
        } else {
            format!(" | Commands: {}", cmds.join(" / "))
        };
        if cmd_summary != last_commands {
            let status = if paused { " [PAUSED]" } else { "" };
            window.set_title(&format!("Kilox - {title_base}{status}{cmd_summary}"));
            last_commands = cmd_summary;
        }

        if let Some(surface) = runtime.session().presented_surface() {
            presentation
                .present_into_rgb(surface, &mut frame_buffer)
                .map_err(|err| format!("presentation error: {err}"))?;
        }

        window
            .update_with_buffer(&frame_buffer, out_w as usize, out_h as usize)
            .map_err(|err| format!("failed to update window framebuffer: {err}"))?;

        if runtime.state() == Some(MidletState::Destroyed) {
            eprintln!("MIDlet notified exit (Destroyed).");
            print_guest_stderr(runtime);
            break;
        }
    }

    Ok(())
}

pub(crate) fn dump_window_frame(
    runtime: &mut MidletRuntime,
    config: &RunConfig,
) -> Result<(), String> {
    if let Some(ppm_path) = &config.dump_ppm {
        let Some(surface) = runtime
            .read_presented_surface()
            .map_err(|error| format!("could not read the completed frame: {error:?}"))?
        else {
            return Ok(());
        };
        write_ppm(ppm_path, surface)?;
        eprintln!("Saved final frame to {}", ppm_path.display());
    }

    Ok(())
}

pub(crate) fn print_guest_stderr(runtime: &MidletRuntime) {
    let Some(bytes) = runtime.session().scheduler().standard_error() else {
        return;
    };
    if bytes.is_empty() {
        return;
    }
    let raw: Vec<u8> = bytes.iter().map(|&b| b as u8).collect();
    let text = String::from_utf8_lossy(&raw);
    eprintln!("--- Guest System.err ---\n{}", text.trim_end());
}

pub(crate) fn drive_window_frame(
    runtime: &mut MidletRuntime,
    step_budget: usize,
    last_tick: &mut Instant,
    work_budget: Duration,
) -> Result<(), MidletError> {
    let mut now = Instant::now();
    let work_until = now + work_budget;
    // Advance the VM clock once per host frame (or when waking a guest timer),
    // not on every BudgetExhausted slice. Splitting a 16.6ms frame into ~1ms
    // micro-ticks starves busy-loop games that compute integer pixel deltas
    // from `System.currentTimeMillis()` between `repaint()`/`serviceRepaints()`.
    let mut advance_clock = true;
    loop {
        let stop = if advance_clock {
            let elapsed = now.duration_since(*last_tick);
            *last_tick = now;
            advance_clock = false;
            runtime.drive(
                u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX),
                step_budget,
            )?
        } else {
            runtime.run(step_budget)?
        };
        now = Instant::now();
        if now >= work_until || runtime.state() == Some(MidletState::Destroyed) {
            return Ok(());
        }
        match stop {
            SchedulerRunStop::BudgetExhausted => {}
            SchedulerRunStop::Quiescent | SchedulerRunStop::Complete => {
                let session = runtime.session();
                let Some(deadline) = session.scheduler().next_timer_deadline() else {
                    return Ok(());
                };
                let delay =
                    Duration::from_nanos(deadline.saturating_sub(session.timeline().now_nanos()));
                if delay.is_zero() || delay >= work_until.duration_since(*last_tick) {
                    return Ok(());
                }
                // Wake guest timers inside the frame when possible. CPU time
                // spent in the previous slice already counts toward the wait.
                let wait = (*last_tick + delay).saturating_duration_since(now);
                if !wait.is_zero() {
                    std::thread::sleep(wait);
                    now = Instant::now();
                    if now >= work_until {
                        return Ok(());
                    }
                }
                advance_clock = true;
            }
            _ => return Ok(()),
        }
    }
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

pub(crate) fn dispatch_keyboard(
    runtime: &mut MidletRuntime,
    edges: impl IntoIterator<Item = (Key, bool)>,
    held_keys: &mut BTreeSet<Key>,
    command_keys: &mut BTreeSet<i32>,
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
                command_keys.insert(code);
                continue;
            }
            KeyInput::Released(code) if command_keys.remove(&code) => {
                continue;
            }
            _ => {}
        }
        let _ = runtime.enqueue_input(TimedInput {
            at_nanos: now,
            key: event,
        });
    }
}

fn try_activate_softkey_command(runtime: &mut MidletRuntime, slot: usize) -> bool {
    let target = {
        let scheduler = runtime.session().scheduler();
        let Some(displayable) = scheduler.current_displayable() else {
            return false;
        };
        let command = scheduler.visible_commands().nth(slot).map(|cmd| cmd.handle);
        command.map(|handle| (displayable, handle))
    };
    let Some((displayable, command)) = target else {
        return false;
    };
    runtime.activate_command(displayable, command).is_ok()
}

fn dispatch_pointer(
    runtime: &mut MidletRuntime,
    window: &Window,
    presentation: &Presentation,
    pointer_down: &mut bool,
    last_pointer: &mut Option<Point>,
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
        enqueue_pointer(runtime, pointer_event);
    }
}

pub(crate) fn enqueue_pointer(runtime: &mut MidletRuntime, event: PointerInput) {
    let now = runtime.session().timeline().now_nanos();
    match runtime.enqueue_pointer(now, event) {
        Ok(()) | Err(TimelineError::PointerUnavailable | TimelineError::QueueFull) => {}
        Err(err) => eprintln!("pointer event skipped: {err:?}"),
    }
}

fn visible_command_labels(runtime: &MidletRuntime) -> Vec<String> {
    runtime
        .session()
        .scheduler()
        .visible_commands()
        .map(|cmd| String::from_utf16_lossy(cmd.short_label))
        .collect()
}

fn seed_wall_clock(runtime: &mut MidletRuntime) {
    if let Ok(duration) = SystemTime::now().duration_since(UNIX_EPOCH) {
        if let Ok(millis) = i64::try_from(duration.as_millis()) {
            runtime.set_wall_clock_millis(millis);
        }
    }
}

fn write_ppm(path: &Path, surface: &Surface) -> Result<(), String> {
    let (w, h) = surface.dimensions();
    let mut out = Vec::with_capacity(32 + (w as usize) * (h as usize) * 3);
    out.extend_from_slice(format!("P6\n{w} {h}\n255\n").as_bytes());
    for &argb in surface.pixels() {
        out.push(((argb >> 16) & 0xff) as u8);
        out.push(((argb >> 8) & 0xff) as u8);
        out.push((argb & 0xff) as u8);
    }
    fs::write(path, out).map_err(|err| format!("failed to write PPM '{}': {err}", path.display()))
}

pub(crate) fn format_runtime_error(
    phase: &str,
    err: &MidletError,
    runtime: &MidletRuntime,
) -> String {
    let mut msg = format!("{phase}: {err:?}");
    if let Some(detail) = kilox::execution::last_runtime_error_detail() {
        msg.push_str(&format!("\nDetail: {detail}"));
    }
    let scheduler = runtime.session().scheduler();
    if let Some(failure) = scheduler.failure() {
        if let (Some(owner), Some((name, desc))) = (
            scheduler.method_owner_name(failure.method_id),
            scheduler.method_signature(failure.method_id),
        ) {
            msg.push_str(&format!(
                "\nMethod: {}.{}{}(pc={})",
                String::from_utf8_lossy(owner),
                String::from_utf8_lossy(name),
                String::from_utf8_lossy(desc),
                failure.pc
            ));
        }
        for tid in scheduler.thread_ids() {
            if let Some(ex) = scheduler.thread_uncaught_exception(tid) {
                let class_name = scheduler
                    .object_class_name(ex)
                    .map(|b| String::from_utf8_lossy(b).into_owned())
                    .or_else(|| scheduler.exception_class_name(ex).map(str::to_string))
                    .unwrap_or_else(|| "<unknown>".to_string());
                let top = scheduler
                    .throwable_trace(ex)
                    .and_then(|t| t.first())
                    .and_then(|f| {
                        let owner = scheduler.method_owner_name(f.method_id())?;
                        let (name, desc) = scheduler.method_signature(f.method_id())?;
                        Some(format!(
                            "{}.{}{}@pc={}",
                            String::from_utf8_lossy(owner),
                            String::from_utf8_lossy(name),
                            String::from_utf8_lossy(desc),
                            f.pc()
                        ))
                    });
                let root = scheduler.thread_root_method(tid).and_then(|mid| {
                    let owner = scheduler.method_owner_name(mid)?;
                    let (name, desc) = scheduler.method_signature(mid)?;
                    Some(format!(
                        "{}.{}{}",
                        String::from_utf8_lossy(owner),
                        String::from_utf8_lossy(name),
                        String::from_utf8_lossy(desc),
                    ))
                });
                msg.push_str(&format!(
                    "\nUncaught(thread={tid}, root={}): {class_name} at {}",
                    root.as_deref().unwrap_or("?"),
                    top.as_deref().unwrap_or("?"),
                ));
            }
        }
    }
    msg
}

fn format_load_error(err: &MidletError, jar_bytes: &[u8], config: &RunConfig) -> String {
    let mut msg = format!("Could not load '{}': {err:?}", config.jar_path.display());
    if let Some(detail) = kilox::execution::last_prepare_error_detail() {
        msg.push_str(&format!("\nDetail: {detail}"));
    }
    if config.main_class.is_none() && matches!(err, MidletError::Package(_)) {
        if let Ok(archive) = PackageArchive::open_with_limits(jar_bytes, config.limits.archive) {
            let classes: Vec<&str> = archive
                .names()
                .filter(|name| name.ends_with(".class"))
                .take(8)
                .collect();
            if !classes.is_empty() {
                msg.push_str(&format!(
                    "\nHint: if this JAR has no MIDlet-1 manifest entry, pass --class <ClassName>.\n      Classes found in archive: {}",
                    classes.join(", ")
                ));
            }
        }
    }
    msg
}
