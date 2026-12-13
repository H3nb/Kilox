// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
//! Reproducible release-mode performance baseline for Kilox (`P5.1` / `Audit A.2`).
//!
//! Run with:
//! `cargo run --locked --release -p kilox-ffi --example bench_baseline`

use std::time::{Duration, Instant};

use kilox::{
    execution::{
        last_prepare_error_detail, last_runtime_error_detail, SchedulerRunStop, SchedulerStep,
        Value,
    },
    session::{
        KeyInput, MidletHeapLimits, MidletHeapProfile, MidletLimits, MidletRuntime, PointerInput,
        TimedInput,
    },
    surface::{Point, Surface},
};
use kilox_audio::{AudioMixer, Mp3VoiceInput, PcmVoiceInput};
#[cfg(feature = "default-soundfont")]
use kilox_audio::{MidiSynthConfig, MidiVoiceInput, SoundBank};

const BENCH_MICRO_JAR: &[u8] = include_bytes!("../../../tests/fixtures/bench-micro-48_0.jar");
const FORM_COMMAND_JAR: &[u8] =
    include_bytes!("../../../tests/fixtures/lcdui-form-command-48_0.jar");
const CLASSLIB_GAME_JAR: &[u8] = include_bytes!("../../../tests/fixtures/classlib-game-48_0.jar");
const M3G_WORLD_JAR: &[u8] = include_bytes!("../../../tests/fixtures/m3g-world.jar");
const M3G_HD_SCREEN_JAR: &[u8] = include_bytes!("../../../tests/fixtures/m3g-hd-screen.jar");
const SINE_MP3: &[u8] = include_bytes!("../../kilox-audio/tests/fixtures/sine-440.mp3");

const WIDTH: u32 = 240;
const HEIGHT: u32 = 320;
const BLACK: u32 = 0xff00_0000;

struct Stats {
    samples: usize,
    median_us: f64,
    mean_us: f64,
    p95_us: f64,
    min_us: f64,
    max_us: f64,
    cv_pct: f64,
}

impl Stats {
    fn from_durations(raw: &[Duration]) -> Self {
        let mut us: Vec<f64> = raw.iter().map(|d| d.as_secs_f64() * 1_000_000.0).collect();
        us.sort_by(|a, b| a.total_cmp(b));
        let n = us.len();
        let mean_us = us.iter().sum::<f64>() / n as f64;
        let median_us = if n % 2 == 1 {
            us[n / 2]
        } else {
            (us[n / 2 - 1] + us[n / 2]) * 0.5
        };
        let p95_idx = ((n as f64 * 0.95).ceil() as usize)
            .saturating_sub(1)
            .min(n - 1);
        let p95_us = us[p95_idx];
        let min_us = us[0];
        let max_us = us[n - 1];
        let variance = us
            .iter()
            .map(|v| {
                let diff = *v - mean_us;
                diff * diff
            })
            .sum::<f64>()
            / n as f64;
        let cv_pct = if mean_us > 0.0 {
            (variance.sqrt() / mean_us) * 100.0
        } else {
            0.0
        };
        Self {
            samples: n,
            median_us,
            mean_us,
            p95_us,
            min_us,
            max_us,
            cv_pct,
        }
    }
}

fn static_int(vm: &MidletRuntime, name: &[u8]) -> i32 {
    match vm.session().scheduler().static_field(name, b"I") {
        Some(Value::Int(v)) => v,
        other => panic!("missing int field {name:?}: {other:?}"),
    }
}

fn run_to_idle(vm: &mut MidletRuntime) {
    for _ in 0..512 {
        match vm.run(250_000) {
            Ok(SchedulerRunStop::Complete | SchedulerRunStop::Quiescent) => return,
            Ok(SchedulerRunStop::BudgetExhausted) => {}
            other => panic!(
                "unexpected VM stop: {other:?} ({:?})",
                last_runtime_error_detail()
            ),
        }
    }
    panic!("VM did not reach idle within 128M step safety cap");
}

fn boot_package_limits(jar: &[u8], heap: MidletHeapLimits) -> MidletRuntime {
    let limits = MidletLimits {
        heap,
        ..MidletLimits::frontend_defaults()
    };
    let mut vm = MidletRuntime::new_from_package_with_limits(
        jar,
        None,
        1,
        Surface::new(WIDTH, HEIGHT, BLACK).expect("valid surface"),
        limits,
    )
    .unwrap_or_else(|e| panic!("prepare failed: {e:?} ({:?})", last_prepare_error_detail()));
    run_to_idle(&mut vm);
    vm.request_start().expect("request_start");
    run_to_idle(&mut vm);
    vm
}

fn boot_package(jar: &[u8], heap: MidletHeapProfile) -> MidletRuntime {
    boot_package_limits(jar, MidletHeapLimits::from(heap))
}

fn boot_class(jar: &[u8], class: &[u8], heap: MidletHeapProfile) -> MidletRuntime {
    let limits = MidletLimits {
        heap: MidletHeapLimits::from(heap),
        ..MidletLimits::frontend_defaults()
    };
    let mut vm = MidletRuntime::new_with_limits(
        jar,
        class,
        Surface::new(WIDTH, HEIGHT, BLACK).expect("valid surface"),
        limits,
    )
    .unwrap_or_else(|e| panic!("prepare failed: {e:?} ({:?})", last_prepare_error_detail()));
    run_to_idle(&mut vm);
    vm.request_start().expect("request_start");
    run_to_idle(&mut vm);
    vm
}

fn trigger_key(vm: &mut MidletRuntime, key: i32) {
    let now = vm.session().timeline().now_nanos();
    vm.enqueue_input(TimedInput {
        at_nanos: now,
        key: KeyInput::Pressed(key),
    })
    .expect("enqueue key press");
    vm.enqueue_input(TimedInput {
        at_nanos: now,
        key: KeyInput::Released(key),
    })
    .expect("enqueue key release");
    run_to_idle(vm);
}

fn bench_cold_boot() {
    println!("## 1. Cold Boot & Startup (`240x320`, `MidletLimits::frontend_defaults`)");
    println!(
        "| Fixture | Warmup / N | Median (ms) | Mean (ms) | p95 (ms) | Min / Max (ms) | CV% | Boot Steps |"
    );
    println!("| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |");

    struct BootCase {
        label: &'static str,
        jar: &'static [u8],
        class: Option<&'static [u8]>,
    }
    let cases = [
        BootCase {
            label: "lcdui-form-command-48_0.jar",
            jar: FORM_COMMAND_JAR,
            class: None,
        },
        BootCase {
            label: "classlib-game-48_0.jar",
            jar: CLASSLIB_GAME_JAR,
            class: None,
        },
        BootCase {
            label: "bench-micro-48_0.jar",
            jar: BENCH_MICRO_JAR,
            class: None,
        },
        BootCase {
            label: "m3g-world.jar",
            jar: M3G_WORLD_JAR,
            class: Some(b"m3gprobe/M3gWorldProof"),
        },
    ];
    let warmup = 5;
    let iters = 30;
    for case in &cases {
        let mut last_steps = 0u64;
        for _ in 0..warmup {
            let vm = match case.class {
                Some(cls) => boot_class(case.jar, cls, MidletHeapProfile::Large),
                None => boot_package(case.jar, MidletHeapProfile::Large),
            };
            last_steps = vm.session().scheduler().executed_steps();
        }
        let mut samples = Vec::with_capacity(iters);
        for _ in 0..iters {
            let start = Instant::now();
            let vm = match case.class {
                Some(cls) => boot_class(case.jar, cls, MidletHeapProfile::Large),
                None => boot_package(case.jar, MidletHeapProfile::Large),
            };
            samples.push(start.elapsed());
            last_steps = vm.session().scheduler().executed_steps();
        }
        let s = Stats::from_durations(&samples);
        println!(
            "| `{}` | {warmup} / {} | {:.3} | {:.3} | {:.3} | {:.3} / {:.3} | {:.1}% | {} |",
            case.label,
            s.samples,
            s.median_us / 1000.0,
            s.mean_us / 1000.0,
            s.p95_us / 1000.0,
            s.min_us / 1000.0,
            s.max_us / 1000.0,
            s.cv_pct,
            last_steps,
        );
    }
    println!();
}

fn bench_bytecode_throughput() {
    println!(
        "## 2. Bytecode Throughput & `synchronized` Classlib Hot Paths (`bench-micro-48_0.jar`)"
    );
    println!(
        "| Workload | Warmup / N | Steps / iter | Median (ms) | p95 (ms) | CV% | Throughput (MIPS) | vs Compute |"
    );
    println!("| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |");

    let cases: &[(&str, i32, usize, usize)] = &[
        ("compute_alu_array (hot_loop)", 49, 10, 50),
        ("sync_baos (4,384 sync calls)", 50, 10, 50),
        ("sync_string_buffer (2,464 sync calls)", 51, 10, 50),
        ("sync_vector (4,160 sync calls)", 52, 10, 50),
    ];

    let mut compute_mips = None;
    for &(label, key, warmup, iters) in cases {
        let mut vm = boot_package(BENCH_MICRO_JAR, MidletHeapProfile::Large);
        for _ in 0..warmup {
            trigger_key(&mut vm, key);
        }
        let mut samples = Vec::with_capacity(iters);
        let mut steps_per_iter = 0u64;
        for _ in 0..iters {
            let ops_before = static_int(&vm, b"completedOps");
            let steps_before = vm.session().scheduler().executed_steps();
            let start = Instant::now();
            trigger_key(&mut vm, key);
            samples.push(start.elapsed());
            let steps_after = vm.session().scheduler().executed_steps();
            let ops_after = static_int(&vm, b"completedOps");
            assert_eq!(ops_after - ops_before, 1, "{label} did not complete");
            steps_per_iter = steps_after - steps_before;
        }
        let s = Stats::from_durations(&samples);
        let mips = steps_per_iter as f64 / s.median_us;
        let base = *compute_mips.get_or_insert(mips);
        println!(
            "| `{label}` | {warmup} / {} | {} | {:.3} | {:.3} | {:.1}% | {:.2} | {:.2}x |",
            s.samples,
            steps_per_iter,
            s.median_us / 1000.0,
            s.p95_us / 1000.0,
            s.cv_pct,
            mips,
            mips / base,
        );
    }
    println!();
}

fn bench_gc_pauses() {
    println!("## 3. Allocation & GC Pauses (`bench-micro-48_0.jar`, 128 live roots + 3,072 objects/iter)");

    let warmup = 5;
    let iters = 30;
    let large_limits = MidletHeapLimits::from(MidletHeapProfile::Large);

    // Control run (Large heap, 0 GCs during measured window).
    let mut vm_large = boot_package_limits(BENCH_MICRO_JAR, large_limits);
    for _ in 0..warmup {
        trigger_key(&mut vm_large, 53);
    }
    let gc_large_before = vm_large.session().scheduler().gc_collections();
    let mut large_samples = Vec::with_capacity(iters);
    for _ in 0..iters {
        let start = Instant::now();
        trigger_key(&mut vm_large, 53);
        large_samples.push(start.elapsed());
    }
    let gc_large = vm_large.session().scheduler().gc_collections() - gc_large_before;
    let large_stats = Stats::from_durations(&large_samples);

    // Bounded heap runs (512 and 2,048 object record caps).
    println!(
        "| Mode | Warmup / N | Median (ms) | Mean (ms) | p95 (ms) | CV% | GCs / iter | Reclaimed / GC |"
    );
    println!("| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |");
    println!(
        "| `Large` heap ({} cap, control) | {warmup} / {} | {:.3} | {:.3} | {:.3} | {:.1}% | {:.1} | - |",
        large_limits.object_records,
        large_stats.samples,
        large_stats.median_us / 1000.0,
        large_stats.mean_us / 1000.0,
        large_stats.p95_us / 1000.0,
        large_stats.cv_pct,
        gc_large as f64 / iters as f64,
    );

    for cap in [512usize, 2_048usize] {
        let bounded = MidletHeapLimits {
            object_records: cap,
            ..large_limits
        };
        let mut vm = boot_package_limits(BENCH_MICRO_JAR, bounded);
        for _ in 0..warmup {
            trigger_key(&mut vm, 53);
        }
        let gc_before = vm.session().scheduler().gc_collections();
        let reclaimed_before = vm.session().scheduler().gc_reclaimed_objects();
        let mut samples = Vec::with_capacity(iters);
        for _ in 0..iters {
            let start = Instant::now();
            trigger_key(&mut vm, 53);
            samples.push(start.elapsed());
        }
        let gc_count = vm.session().scheduler().gc_collections() - gc_before;
        let reclaimed_total = vm.session().scheduler().gc_reclaimed_objects() - reclaimed_before;
        let stats = Stats::from_durations(&samples);
        let gcs_per_iter = gc_count as f64 / iters as f64;
        let avg_reclaimed = if gc_count > 0 {
            reclaimed_total as f64 / gc_count as f64
        } else {
            0.0
        };
        println!(
            "| Bounded heap ({cap} cap) | {warmup} / {} | {:.3} | {:.3} | {:.3} | {:.1}% | {:.1} | {:.0} |",
            stats.samples,
            stats.median_us / 1000.0,
            stats.mean_us / 1000.0,
            stats.p95_us / 1000.0,
            stats.cv_pct,
            gcs_per_iter,
            avg_reclaimed,
        );
    }

    // Individual GC safepoint pause distribution across 512-cap and 2,048-cap heaps.
    println!();
    for cap in [512usize, 2_048usize] {
        let bounded = MidletHeapLimits {
            object_records: cap,
            ..large_limits
        };
        let mut vm_pause = boot_package_limits(BENCH_MICRO_JAR, bounded);
        for _ in 0..2 {
            trigger_key(&mut vm_pause, 53);
        }
        let mut pause_samples = Vec::new();
        let rounds = if cap == 512 { 6 } else { 15 };
        for _ in 0..rounds {
            let now = vm_pause.session().timeline().now_nanos();
            vm_pause
                .enqueue_input(TimedInput {
                    at_nanos: now,
                    key: KeyInput::Pressed(53),
                })
                .expect("enqueue key");
            vm_pause
                .enqueue_input(TimedInput {
                    at_nanos: now,
                    key: KeyInput::Released(53),
                })
                .expect("enqueue key");
            loop {
                let t0 = Instant::now();
                let step = vm_pause.step().expect("step");
                let dt = t0.elapsed();
                match step {
                    SchedulerStep::GarbageCollected { .. } => pause_samples.push(dt),
                    SchedulerStep::Complete | SchedulerStep::Quiescent => break,
                    _ => {}
                }
            }
        }
        let pause_stats = Stats::from_durations(&pause_samples);
        println!(
            "- Individual GC safepoint pause (`{cap}` cap, `N = {}` collections): median **{:.2} us**, mean **{:.2} us**, p95 **{:.2} us**, max **{:.2} us**, CV **{:.1}%**",
            pause_stats.samples,
            pause_stats.median_us,
            pause_stats.mean_us,
            pause_stats.p95_us,
            pause_stats.max_us,
            pause_stats.cv_pct,
        );
    }
    println!();
}

fn bench_scheduler_responsiveness() {
    println!("## 4. Scheduling Responsiveness (`bench-micro-48_0.jar`, 2 threads x 100 wait/notify hops)");
    let warmup = 5;
    let iters = 40;
    let mut vm = boot_package(BENCH_MICRO_JAR, MidletHeapProfile::Large);
    for _ in 0..warmup {
        trigger_key(&mut vm, 54);
    }
    let mut samples = Vec::with_capacity(iters);
    let mut steps_per_iter = 0u64;
    for _ in 0..iters {
        let before = static_int(&vm, b"pingPongDone");
        let steps_before = vm.session().scheduler().executed_steps();
        let start = Instant::now();
        trigger_key(&mut vm, 54);
        samples.push(start.elapsed());
        steps_per_iter = vm.session().scheduler().executed_steps() - steps_before;
        assert_eq!(static_int(&vm, b"pingPongDone") - before, 1);
    }
    let s = Stats::from_durations(&samples);
    let us_per_hop = s.median_us / 100.0;
    let hops_per_sec = 1_000_000.0 / us_per_hop;
    println!(
        "| Workload | Warmup / N | Median (ms) | p95 (ms) | CV% | us / hop | Hops / sec | Steps / iter |"
    );
    println!("| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |");
    println!(
        "| `2-thread wait/notify ping-pong` | {warmup} / {} | {:.3} | {:.3} | {:.1}% | {:.2} | {:.0} | {} |",
        s.samples,
        s.median_us / 1000.0,
        s.p95_us / 1000.0,
        s.cv_pct,
        us_per_hop,
        hops_per_sec,
        steps_per_iter,
    );
    println!();
}

fn bench_2d_and_3d_software() {
    println!("## 5. 2D & 3D Software Rendering (`240x320` Logical Surface)");
    println!(
        "| Scene | Warmup / N | Median (ms) | Mean (ms) | p95 (ms) | Min / Max (ms) | CV% | FPS (median) | Steps / frame |"
    );
    println!("| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |");

    // 2D TiledLayer (15x20) + 16 animated Sprites + HUD text.
    let warmup = 20;
    let iters = 120;
    let mut vm_2d = boot_package(BENCH_MICRO_JAR, MidletHeapProfile::Large);
    for _ in 0..warmup {
        trigger_key(&mut vm_2d, 55);
    }
    let mut samples_2d = Vec::with_capacity(iters);
    let mut steps_2d = 0u64;
    for _ in 0..iters {
        let before = static_int(&vm_2d, b"frames");
        let steps_before = vm_2d.session().scheduler().executed_steps();
        let start = Instant::now();
        trigger_key(&mut vm_2d, 55);
        samples_2d.push(start.elapsed());
        steps_2d = vm_2d.session().scheduler().executed_steps() - steps_before;
        assert_eq!(static_int(&vm_2d, b"frames") - before, 1);
    }
    let s2d = Stats::from_durations(&samples_2d);
    println!(
        "| `2D TiledLayer(15x20) + 16 Sprites + HUD` | {warmup} / {} | {:.3} | {:.3} | {:.3} | {:.3} / {:.3} | {:.1}% | {:.1} | {} |",
        s2d.samples,
        s2d.median_us / 1000.0,
        s2d.mean_us / 1000.0,
        s2d.p95_us / 1000.0,
        s2d.min_us / 1000.0,
        s2d.max_us / 1000.0,
        s2d.cv_pct,
        1_000_000.0 / s2d.median_us,
        steps_2d,
    );

    // 3D Software M3G (m3g-hd-screen.jar, 8 draws/frame at 240x320).
    let mut vm_3d = boot_class(
        M3G_HD_SCREEN_JAR,
        b"m3gprobe/HdScreenProof",
        MidletHeapProfile::Large,
    );
    let drive_3d_frame = |vm: &mut MidletRuntime| {
        let before = static_int(vm, b"frames");
        let now = vm.session().timeline().now_nanos();
        let ptr = Point { x: 64, y: 100 };
        vm.enqueue_pointer(now, PointerInput::Pressed(ptr))
            .expect("pointer press");
        vm.enqueue_pointer(now, PointerInput::Released(ptr))
            .expect("pointer release");
        vm.drive(16_666_667, 50_000).expect("drive 3d frame");
        assert_eq!(static_int(vm, b"frames") - before, 1);
    };
    for _ in 0..warmup {
        drive_3d_frame(&mut vm_3d);
    }
    let mut samples_3d = Vec::with_capacity(iters);
    let mut steps_3d = 0u64;
    for _ in 0..iters {
        let steps_before = vm_3d.session().scheduler().executed_steps();
        let start = Instant::now();
        drive_3d_frame(&mut vm_3d);
        samples_3d.push(start.elapsed());
        steps_3d = vm_3d.session().scheduler().executed_steps() - steps_before;
    }
    let s3d = Stats::from_durations(&samples_3d);
    println!(
        "| `3D M3G Software 1x (m3g-hd-screen, 8 draws)` | {warmup} / {} | {:.3} | {:.3} | {:.3} | {:.3} / {:.3} | {:.1}% | {:.1} | {} |",
        s3d.samples,
        s3d.median_us / 1000.0,
        s3d.mean_us / 1000.0,
        s3d.p95_us / 1000.0,
        s3d.min_us / 1000.0,
        s3d.max_us / 1000.0,
        s3d.cv_pct,
        1_000_000.0 / s3d.median_us,
        steps_3d,
    );
    println!();
}

fn bench_audio_mixer() {
    println!(
        "## 6. Audio Mixer Pull Latency (`44.1 kHz` Stereo `f32`, 4 Resampled PCM + 1 MP3 Voice)"
    );
    println!(
        "| Mixer Mode & Block | Warmup / N | Budget (ms) | Median (us) | Mean (us) | p95 (us) | Max (us) | CV% | % Budget (p95) |"
    );
    println!("| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |");

    const OUT_RATE: u32 = 44_100;
    let pcm_8k: Vec<i16> = (0..8_000)
        .map(|i| ((i as f32 * 440.0 * std::f32::consts::TAU / 8_000.0).sin() * 12_000.0) as i16)
        .collect();
    let pcm_11k: Vec<i16> = (0..11_025)
        .map(|i| ((i as f32 * 554.0 * std::f32::consts::TAU / 11_025.0).sin() * 10_000.0) as i16)
        .collect();
    let pcm_22k: Vec<i16> = (0..22_050)
        .map(|i| ((i as f32 * 659.0 * std::f32::consts::TAU / 22_050.0).sin() * 9_000.0) as i16)
        .collect();
    let pcm_44k: Vec<i16> = (0..44_100)
        .map(|i| ((i as f32 * 880.0 * std::f32::consts::TAU / 44_100.0).sin() * 8_000.0) as i16)
        .collect();

    let pcm_voices = [
        PcmVoiceInput {
            handle: 1,
            sample_rate_hz: 8_000,
            channels: 1,
            samples: &pcm_8k,
            frame: 0,
            remaining_passes: -1,
            volume: 80,
            speed_milli: 100_000,
            pitch_milli: 0,
        },
        PcmVoiceInput {
            handle: 2,
            sample_rate_hz: 11_025,
            channels: 1,
            samples: &pcm_11k,
            frame: 0,
            remaining_passes: -1,
            volume: 75,
            speed_milli: 105_000,
            pitch_milli: 200,
        },
        PcmVoiceInput {
            handle: 3,
            sample_rate_hz: 22_050,
            channels: 1,
            samples: &pcm_22k,
            frame: 0,
            remaining_passes: -1,
            volume: 70,
            speed_milli: 100_000,
            pitch_milli: -300,
        },
        PcmVoiceInput {
            handle: 4,
            sample_rate_hz: 44_100,
            channels: 1,
            samples: &pcm_44k,
            frame: 0,
            remaining_passes: -1,
            volume: 65,
            speed_milli: 100_000,
            pitch_milli: 0,
        },
    ];
    let mp3_voices = [Mp3VoiceInput {
        handle: 5,
        mp3_bytes: SINE_MP3,
        content_hash: 0x51a0_0440_0001,
        sample_rate_hz: 44_100,
        channels: 1,
        position_nanos: 0,
        duration_nanos: 1_000_000_000,
        remaining_passes: -1,
        volume: 85,
        speed_milli: 100_000,
        pitch_milli: 0,
    }];

    let warmup = 50;
    let iters = 400;
    for (buffered, mode_name) in [(true, "buffered (real-time)"), (false, "sync (offline)")] {
        for block_frames in [256usize, 512usize] {
            let mixer = if buffered {
                AudioMixer::new_buffered(OUT_RATE, None)
            } else {
                AudioMixer::new(OUT_RATE, None)
            };
            let renderer = mixer.renderer();
            mixer.sync_all_voices(&pcm_voices, &[], &mp3_voices);

            let mut out = vec![0.0f32; block_frames * 2];
            for i in 0..warmup {
                if buffered && i % 4 == 0 {
                    mixer.sync_all_voices(&pcm_voices, &[], &mp3_voices);
                }
                renderer.render_interleaved_f32(&mut out, 2);
            }
            let mut samples = Vec::with_capacity(iters);
            let mut energy = 0.0f64;
            for i in 0..iters {
                if buffered && i % 4 == 0 {
                    // Host replenishment runs outside the audio callback timing window.
                    mixer.sync_all_voices(&pcm_voices, &[], &mp3_voices);
                }
                let start = Instant::now();
                renderer.render_interleaved_f32(&mut out, 2);
                samples.push(start.elapsed());
                energy += f64::from(out[0].abs());
            }
            assert!(energy > 0.0, "expected non-silent mixed PCM output");
            let s = Stats::from_durations(&samples);
            let budget_ms = block_frames as f64 / OUT_RATE as f64 * 1000.0;
            let pct_budget = (s.p95_us / 1000.0) / budget_ms * 100.0;
            println!(
                "| `{mode_name}, {block_frames} frames` | {warmup} / {} | {:.2} | {:.2} | {:.2} | {:.2} | {:.2} | {:.1}% | {:.2}% |",
                s.samples,
                budget_ms,
                s.median_us,
                s.mean_us,
                s.p95_us,
                s.max_us,
                s.cv_pct,
                pct_budget,
            );
        }
    }
    println!();
}

#[cfg(feature = "default-soundfont")]
fn build_polyphonic_bench_smf() -> Vec<u8> {
    fn push_vlq(out: &mut Vec<u8>, mut value: u32) {
        let mut buf = [0u8; 4];
        let mut n = 0usize;
        buf[n] = (value & 0x7F) as u8;
        n += 1;
        value >>= 7;
        while value > 0 {
            buf[n] = ((value & 0x7F) as u8) | 0x80;
            n += 1;
            value >>= 7;
        }
        while n > 0 {
            n -= 1;
            out.push(buf[n]);
        }
    }

    // 480 TPQN, 120 BPM (500,000 us/quarter), 4 beats = 2.0 seconds looping sequence.
    // 5 melodic channels + percussion sustain 20 simultaneous notes across the loop.
    let mut track = Vec::new();
    track.extend_from_slice(&[0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20]); // 120 BPM
                                                                          // Program changes: Piano (0), Strings (48), Finger Bass (33), Saw Lead (81), Nylon Guitar (24)
    for (ch, prog) in [(0u8, 0u8), (1, 48), (2, 33), (3, 81), (4, 24)] {
        track.extend_from_slice(&[0x00, 0xC0 | ch, prog]);
    }
    // Tick 0: 16 sustained chord notes + 4 percussion hits = 20 simultaneous voices.
    let chord_notes: &[(u8, u8, u8)] = &[
        (0, 60, 96),
        (0, 64, 92),
        (0, 67, 92),
        (0, 71, 88),
        (1, 48, 84),
        (1, 55, 84),
        (1, 60, 80),
        (1, 64, 80),
        (2, 36, 100),
        (2, 43, 92),
        (3, 72, 86),
        (3, 76, 86),
        (3, 79, 86),
        (4, 52, 82),
        (4, 59, 82),
        (4, 62, 82),
        (9, 36, 104),
        (9, 38, 96),
        (9, 42, 88),
        (9, 49, 90),
    ];
    for &(ch, note, vel) in chord_notes {
        track.extend_from_slice(&[0x00, 0x90 | ch, note, vel]);
    }
    // Arpeggio re-triggers every 120 ticks (eighth-note subdivisions) to keep envelopes active.
    let arp_notes: &[(u8, u8)] = &[
        (0, 72),
        (3, 84),
        (4, 67),
        (9, 42),
        (0, 76),
        (3, 81),
        (4, 64),
        (9, 36),
    ];
    for step in 0..15u32 {
        let (ch, note) = arp_notes[(step as usize) % arp_notes.len()];
        push_vlq(&mut track, 120);
        track.extend_from_slice(&[0x90 | ch, note, 90]);
        if step > 0 {
            let (prev_ch, prev_note) = arp_notes[((step - 1) as usize) % arp_notes.len()];
            track.extend_from_slice(&[0x00, 0x80 | prev_ch, prev_note, 0]);
        }
    }
    // Final 120 ticks to 1,920 ticks (2.0s), release all sustained notes cleanly.
    push_vlq(&mut track, 120);
    for (idx, &(ch, note, _)) in chord_notes.iter().enumerate() {
        if idx > 0 {
            track.push(0x00);
        }
        track.extend_from_slice(&[0x80 | ch, note, 0]);
    }
    track.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]);

    let mut smf = Vec::with_capacity(14 + 8 + track.len());
    smf.extend_from_slice(b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\xe0MTrk");
    smf.extend_from_slice(&(track.len() as u32).to_be_bytes());
    smf.extend_from_slice(&track);
    smf
}

#[cfg(feature = "default-soundfont")]
fn bench_polyphonic_midi() {
    println!(
        "## 7. Polyphonic SF2 MIDI Pull Latency (`44.1 kHz` Stereo `f32`, Built-in SoundBank, 20-Voice Chord/Arpeggio)"
    );
    println!(
        "| Synth Preset & Block | Warmup / N | Budget (ms) | Median (us) | Mean (us) | p95 (us) | Max (us) | CV% | % Budget (p95) |"
    );
    println!("| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |");

    const OUT_RATE: u32 = 44_100;
    let bank = SoundBank::builtin().expect("load built-in SoundBank");
    let smf = build_polyphonic_bench_smf();
    let midi_voice = MidiVoiceInput {
        handle: 10,
        smf_bytes: &smf,
        content_hash: 0x5100_0020,
        position_nanos: 0,
        duration_nanos: 2_000_000_000,
        remaining_passes: -1,
        volume: 100,
        speed_milli: 100_000,
        pitch_milli: 0,
        live_events: &[],
    };

    let warmup = 50;
    let iters = 400;
    let presets = [
        ("default (64 poly, fx on)", MidiSynthConfig::default()),
        ("low_spec (24 poly, fx off)", MidiSynthConfig::low_spec()),
    ];
    for (preset_name, config) in presets {
        for block_frames in [256usize, 512usize] {
            let mixer =
                AudioMixer::new_buffered_with_midi_config(OUT_RATE, Some(bank.clone()), config);
            let renderer = mixer.renderer();
            mixer.sync_voices(&[], &[midi_voice]);

            let mut out = vec![0.0f32; block_frames * 2];
            for _ in 0..warmup {
                renderer.render_interleaved_f32(&mut out, 2);
            }
            let mut samples = Vec::with_capacity(iters);
            let mut energy = 0.0f64;
            for _ in 0..iters {
                let start = Instant::now();
                renderer.render_interleaved_f32(&mut out, 2);
                samples.push(start.elapsed());
                energy += out.iter().map(|s| f64::from(s.abs())).sum::<f64>();
            }
            assert!(
                energy > 0.0,
                "expected non-silent polyphonic MIDI output for {preset_name}"
            );
            let s = Stats::from_durations(&samples);
            let budget_ms = block_frames as f64 / OUT_RATE as f64 * 1000.0;
            let pct_budget = (s.p95_us / 1000.0) / budget_ms * 100.0;
            println!(
                "| `{preset_name}, {block_frames} frames` | {warmup} / {} | {:.2} | {:.2} | {:.2} | {:.2} | {:.2} | {:.1}% | {:.2}% |",
                s.samples,
                budget_ms,
                s.median_us,
                s.mean_us,
                s.p95_us,
                s.max_us,
                s.cv_pct,
                pct_budget,
            );
        }
    }
    println!();
}

#[cfg(not(feature = "default-soundfont"))]
fn bench_polyphonic_midi() {
    println!("## 7. Polyphonic SF2 MIDI Pull Latency (skipped: `default-soundfont` disabled)\n");
}

fn main() {
    let build_profile = if cfg!(debug_assertions) {
        "DEBUG (WARNING: run with --release for valid baseline numbers)"
    } else {
        "release"
    };
    println!("# Kilox Baseline Benchmark Run");
    println!(
        "- Target: `{}` / `{}` | Profile: `{build_profile}`",
        std::env::consts::ARCH,
        std::env::consts::OS
    );
    println!();

    bench_cold_boot();
    bench_bytecode_throughput();
    bench_gc_pauses();
    bench_scheduler_responsiveness();
    bench_2d_and_3d_software();
    bench_audio_mixer();
    bench_polyphonic_midi();
}
