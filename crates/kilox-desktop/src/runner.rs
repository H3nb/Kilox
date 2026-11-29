// SPDX-License-Identifier: GPL-3.0-only
//! Desktop event loop, rendering, input dispatch, and headless smoke mode.

use std::collections::BTreeSet;
use std::fs;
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
use crate::config::RunConfig;
use crate::keymap::{map_key, softkey_slot};
use crate::save;

const STARTUP_TICKS_LIMIT: u32 = 240;

pub fn run(config: &RunConfig) -> Result<(), String> {
    let jar_bytes = fs::read(&config.jar_path)
        .map_err(|err| format!("failed to read JAR '{}': {err}", config.jar_path.display()))?;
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
    save::attach_record_slot(&mut runtime, config);
    boot_midlet(&mut runtime, config.step_budget)?;

    if let Some(ticks) = config.smoke_ticks {
        return run_smoke(&mut runtime, config, ticks);
    }

    run_window(&mut runtime, config)
}

fn open_runtime<'a>(
    jar_bytes: &'a [u8],
    jad_bytes: Option<&[u8]>,
    config: &RunConfig,
    surface: Surface,
) -> Result<MidletRuntime<'a>, String> {
    let result = match &config.main_class {
        Some(class_name) => MidletRuntime::new_with_heap_profile(
            jar_bytes,
            class_name.as_bytes(),
            surface,
            config.heap_profile,
        ),
        None => MidletRuntime::new_from_package_with_heap_profile(
            jar_bytes,
            jad_bytes,
            config.midlet_number,
            surface,
            config.heap_profile,
        ),
    };

    result.map_err(|err| format_load_error(&err, jar_bytes, config))
}

fn boot_midlet(runtime: &mut MidletRuntime<'_>, budget: usize) -> Result<(), String> {
    update_wall_clock(runtime);

    // 1. Run constructor until MIDlet reaches initial Paused state.
    for _ in 0..STARTUP_TICKS_LIMIT {
        if runtime.state().is_some() {
            break;
        }
        if let Err(err) = runtime.run(budget) {
            return Err(format_runtime_error(
                "MIDlet constructor failed",
                &err,
                runtime,
            ));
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
    runtime: &mut MidletRuntime<'_>,
    config: &RunConfig,
    ticks: u32,
) -> Result<(), String> {
    let frame_nanos = 1_000_000_000u64 / u64::from(config.fps);
    for tick in 0..ticks {
        update_wall_clock(runtime);
        if let Err(err) = runtime.drive(frame_nanos, config.step_budget) {
            return Err(format_runtime_error(
                &format!("runtime fault at tick {tick}"),
                &err,
                runtime,
            ));
        }
        if runtime.state() == Some(MidletState::Destroyed) {
            eprintln!("MIDlet exited cleanly at tick {tick}");
            break;
        }
    }

    let surface = runtime.session().surface();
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

fn run_window(runtime: &mut MidletRuntime<'_>, config: &RunConfig) -> Result<(), String> {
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

    let mut frame_buffer = vec![0u32; (out_w as usize) * (out_h as usize)];
    let mut held_keys: BTreeSet<i32> = BTreeSet::new();
    let mut pointer_down = false;
    let mut last_pointer: Option<Point> = None;
    let mut paused = false;
    let mut has_presented_frame = false;
    let mut last_tick = Instant::now();
    let max_frame_dt = Duration::from_millis(100);
    let frame_work_budget =
        Duration::from_nanos((1_000_000_000u64 / u64::from(config.fps)) * 3 / 4);
    let mut last_commands = String::new();

    let audio = DesktopAudio::start(config)?;

    eprintln!(
        "Kilox desktop running '{}' ({}x{} @ {}x scale). Press P to pause, Esc to quit.",
        config.jar_path.display(),
        config.width,
        config.height,
        config.scale
    );

    while window.is_open() && !window.is_key_down(Key::Escape) {
        if window.is_key_pressed(Key::P, KeyRepeat::No) {
            paused = !paused;
            if paused {
                runtime.pause();
                if let Some(audio_sink) = &audio {
                    audio_sink.sync(runtime, true);
                }
            } else {
                runtime.resume();
                last_tick = Instant::now();
            }
            window.set_title(&format!(
                "Kilox - {title_base}{}",
                if paused { " [PAUSED]" } else { "" }
            ));
        }

        if !paused {
            dispatch_keyboard(runtime, &window, &mut held_keys);
            dispatch_pointer(
                runtime,
                &window,
                &presentation,
                &mut pointer_down,
                &mut last_pointer,
            );

            let now = Instant::now();
            let elapsed = now.duration_since(last_tick).min(max_frame_dt);
            last_tick = now;
            let elapsed_nanos = u64::try_from(elapsed.as_nanos()).unwrap_or(16_666_667);

            update_wall_clock(runtime);
            let mut stop = match runtime.drive(elapsed_nanos, config.step_budget) {
                Ok(stop) => stop,
                Err(err) => {
                    eprintln!("MIDlet stopped with fault: {err:?}");
                    break;
                }
            };
            let mut faulted = false;
            while stop == SchedulerRunStop::BudgetExhausted && now.elapsed() < frame_work_budget {
                update_wall_clock(runtime);
                stop = match runtime.run(config.step_budget) {
                    Ok(stop) => stop,
                    Err(err) => {
                        eprintln!("MIDlet stopped with fault: {err:?}");
                        faulted = true;
                        break;
                    }
                };
            }
            if faulted {
                break;
            }
            if runtime.state() == Some(MidletState::Destroyed) {
                eprintln!("MIDlet notified exit (Destroyed).");
                break;
            }
            if let Some(audio_sink) = &audio {
                audio_sink.sync(runtime, false);
            }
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

        if !runtime.is_painting() || !has_presented_frame {
            let presented = presentation
                .present(runtime.session().surface())
                .map_err(|err| format!("presentation error: {err}"))?;
            for (dst, &src) in frame_buffer.iter_mut().zip(presented.pixels()) {
                *dst = src & 0x00ff_ffff;
            }
            has_presented_frame = true;
        }

        window
            .update_with_buffer(&frame_buffer, out_w as usize, out_h as usize)
            .map_err(|err| format!("failed to update window framebuffer: {err}"))?;

        if runtime.state() == Some(MidletState::Destroyed) {
            eprintln!("MIDlet notified exit (Destroyed).");
            break;
        }
    }

    if let Some(ppm_path) = &config.dump_ppm {
        write_ppm(ppm_path, runtime.session().surface())?;
        eprintln!("Saved final frame to {}", ppm_path.display());
    }

    Ok(())
}

fn dispatch_keyboard(
    runtime: &mut MidletRuntime<'_>,
    window: &Window,
    held_keys: &mut BTreeSet<i32>,
) {
    let now = runtime.session().timeline().now_nanos();
    let mut currently_down: BTreeSet<i32> = BTreeSet::new();

    for key in window.get_keys() {
        if let Some(code) = map_key(key) {
            currently_down.insert(code);
        }
    }

    for &code in currently_down.difference(held_keys) {
        if let Some(slot) = softkey_slot(code) {
            if try_activate_softkey_command(runtime, slot) {
                continue;
            }
        }
        let _ = runtime.enqueue_input(TimedInput {
            at_nanos: now,
            key: KeyInput::Pressed(code),
        });
    }

    for &code in held_keys.difference(&currently_down) {
        let _ = runtime.enqueue_input(TimedInput {
            at_nanos: now,
            key: KeyInput::Released(code),
        });
    }

    *held_keys = currently_down;
}

fn try_activate_softkey_command(runtime: &mut MidletRuntime<'_>, slot: usize) -> bool {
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
    runtime: &mut MidletRuntime<'_>,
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

    let now = runtime.session().timeline().now_nanos();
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
        match runtime.enqueue_pointer(now, pointer_event) {
            Ok(()) | Err(TimelineError::PointerUnavailable | TimelineError::QueueFull) => {}
            Err(err) => eprintln!("pointer event skipped: {err:?}"),
        }
    }
}

fn visible_command_labels(runtime: &MidletRuntime<'_>) -> Vec<String> {
    runtime
        .session()
        .scheduler()
        .visible_commands()
        .map(|cmd| String::from_utf16_lossy(cmd.short_label))
        .collect()
}

fn update_wall_clock(runtime: &mut MidletRuntime<'_>) {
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

fn format_runtime_error(phase: &str, err: &MidletError, runtime: &MidletRuntime<'_>) -> String {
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
        if let Ok(archive) = PackageArchive::open(jar_bytes) {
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
