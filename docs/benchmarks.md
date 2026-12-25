# Kilox Performance Benchmarks (Post-SOTA `S1`â€“`S6d`)

This document records the reproducible `--release` performance benchmarks for Kilox on clean-room fixtures after completing the SOTA Performance & Maintainability Track (`S1`â€“`S6d`).

## Environment & Commands

- **Commit:** `85a3d06` (`dev`, finalized `S1`â€“`S6d` tree)
- **Date:** 2026-12-14
- **Host Hardware:** AMD Ryzen 7 7445HS (6 cores / 12 threads, 3.20 GHz base), 16 GiB RAM, NVIDIA GeForce RTX 4050 Laptop GPU (Vulkan, DiscreteGpu) + AMD Radeon 740M iGPU
- **OS & Toolchain:** Windows 11 (`x86_64-pc-windows-msvc`), `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, LLVM `23.1.1`
- **Logical Resolution:** `240x320` ARGB (`Surface`) across all startup, 2D, and 3D workloads
- **Clean-room Fixtures:** `tests/fixtures/bench-micro-48_0.jar` (built via `python tests/fixtures/generate_bench_micro.py`), `lcdui-form-command-48_0.jar`, `classlib-game-48_0.jar`, `m3g-world.jar`, `m3g-hd-screen.jar`, and `crates/kilox-audio/tests/fixtures/sine-440.mp3`

### Reproduction Commands

```sh
# 1. Core CPU, bytecode, synchronized classlib, GC, scheduler, 2D, software 3D, PCM/MP3, and SF2 MIDI baseline:
cargo run --locked --release -p kilox-ffi --example bench_baseline

# 2. Guest 3D M3G software 1x vs WgpuRenderer3d 1x/2x/4x (requires Vulkan/DX12/Metal adapter):
cargo test --locked --release -p kilox-desktop --features wgpu hd_screen_frame_cost -- --ignored --nocapture

# 3. Direct GPU vs CPU-readback presentation at 1x/2x/4x (240x320 -> 960x1280):
cargo test --locked --release -p kilox-wgpu compare_direct_and_logical_presentation_cost -- --ignored --nocapture
```

### Key Architectural Drivers (`S1`â€“`S6d`)

- **`S1`:** Workspace `[profile.release]` ThinLTO and `[profile.dist]` (`codegen-units = 1`, `strip = "symbols"`).
- **`S2`:** 3-state `SurfaceAlpha` (`Opaque` / `BinaryAlpha` / `Translucent`), bit-exact nearest-integer SWAR `source_over`, and linear rotation loops in `kilox-graphics`.
- **`S3a`â€“`S3c`:** Modular `kilox-3d` software rasterizer (`raster/{triangle,primitives,fragment,tile,fast}`) with `ActivePass` buffer reuse, PoT wrap, incremental `f32` plane stepping, hybrid scanline / 4Ã—4 tile rasterization, and 3 fixed-point fast paths (`OpaqueTextured`, `AlphaBlendedTextured`, `UntexturedGouraud`).
- **`S4a`â€“`S4c`:** `kilox-wgpu` dynamic uniform/vertex rings & single-pass 3D draw batching, zero-copy lazy-depth immediate 3D directly on resident `working`, bounded LRU GPU sprite cache (`cache_key`), and instanced `Opaque`/`BinaryAlpha` 2D quad batching.
- **`S5a`:** `MidiSynthConfig` (`default` / `low_spec()`), `#![forbid(unsafe_code)]` wait-free `AtomicU32` SPSC `ReadyPcm` ring, and unity-rate/interior-span PCM mixing fast paths (`S5b` skipped because MIDI p95 stayed at `<= 1.71%` of callback budget).
- **`S6a`â€“`S6d`:** Closed-world CHA + polymorphic MIC + 2-slot register MRU cache, compact `Box<[u64]>` heap instances with precomputed `ClassInfo.ref_slots` + reusable bitset `GcScratch`, unified SoA `ThreadStack` with 2-slot wide zero-copy calls, and lazy single-pass symbolic-stack 8-byte `RegOp` register IR (`reg_ir.rs` + `reg_loop.rs`) preserving Track 3 `LeafPattern` inlining.

### Pre-SOTA (`0fc8f04`) vs Final (`85a3d06`) Summary

| Workload | Pre-SOTA Median | Final Median | Speedup |
| --- | ---: | ---: | ---: |
| `compute_alu_array` | 6.793 ms (264.08 MIPS) | **4.036 ms (444.51 MIPS)** | **1.68x** |
| `sync_baos (4,384 sync calls)` | 9.417 ms (15.80 MIPS) | **0.275 ms (536.42 MIPS)** | **34.24x** |
| `sync_string_buffer (2,464 sync calls)` | 4.399 ms (28.32 MIPS) | **0.436 ms (211.11 MIPS)** | **10.09x** |
| `sync_vector (4,160 sync calls)` | 9.496 ms (14.13 MIPS) | **0.603 ms (219.05 MIPS)** | **15.75x** |
| `Bounded heap GC churn (512 cap)` | 7.355 ms | **4.468 ms** | **1.65x** |
| `3D M3G Software 1x (bench_baseline)` | 6.105 ms (163.8 FPS) | **0.815 ms (1,227.2 FPS)** | **7.49x** |
| `3D GPU 4x (hd_screen_frame_cost)` | 2.220 ms | **0.997 ms** | **2.23x** |
| `Direct GPU 1x presentation` | 0.729 ms | **0.305 ms** | **2.39x** |
| `Audio buffered (256 frames)` | 19.90 us | **15.30 us** | **1.30x** |

---

## 1. Cold Boot & Startup (`240x320`, `MidletLimits::frontend_defaults`)

Measures full end-to-end startup from raw JAR bytes: ZIP/manifest parsing, classlib dependency collection, bytecode verification & preparation, `MIDlet.<init>`, `startApp()`, and initial display publication.

| Fixture | Warmup / N | Median (ms) | Mean (ms) | p95 (ms) | Min / Max (ms) | CV% | Boot Steps |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `lcdui-form-command-48_0.jar` | 5 / 30 | 2.765 | 2.897 | 3.380 | 2.666 / 3.525 | 8.8% | 1,050 |
| `classlib-game-48_0.jar` | 5 / 30 | 2.998 | 3.286 | 4.723 | 2.774 / 4.835 | 18.1% | 1,810 |
| `bench-micro-48_0.jar` | 5 / 30 | 4.467 | 4.619 | 5.304 | 4.142 / 6.057 | 9.0% | 4,737 |
| `m3g-world.jar` | 5 / 30 | 19.608 | 20.464 | 27.105 | 17.309 / 27.979 | 12.0% | 109,179 |

---

## 2. Bytecode Throughput & `synchronized` Classlib Hot Paths (`bench-micro-48_0.jar`)

Directly compares Kilox's lazy `RegOp` register-tier (`reg_loop.rs`) compute throughput against `synchronized` CLDC 1.1 classlib containers/streams.

| Workload | Warmup / N | Steps / iter | Median (ms) | p95 (ms) | CV% | Throughput (MIPS) | vs Compute |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `compute_alu_array (reg_loop)` | 10 / 50 | 1,794,025 | **4.036** | 5.537 | 13.0% | **444.51** | 1.00x |
| `sync_baos (4,384 sync calls)` | 10 / 50 | 147,247 | **0.275** | 0.380 | 20.2% | **536.42** | 1.21x |
| `sync_string_buffer (2,464 sync calls)` | 10 / 50 | 92,063 | **0.436** | 0.761 | 22.3% | **211.11** | 0.47x |
| `sync_vector (4,160 sync calls)` | 10 / 50 | 132,165 | **0.603** | 0.797 | 10.4% | **219.05** | 0.49x |

---

## 3. Allocation & GC Pauses (`bench-micro-48_0.jar`)

Workload retains 128 live `byte[64]` roots while allocating 1,024 temporary `byte[128]` + `StringBuffer(16)` pairs (~3,072 heap objects) per iteration.

| Mode | Warmup / N | Median (ms) | Mean (ms) | p95 (ms) | CV% | GCs / iter | Reclaimed / GC |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `Large` heap (32,768 cap, control) | 5 / 30 | 4.073 | 4.429 | 7.095 | 21.5% | 0.1 | - |
| Bounded heap (512 cap) | 5 / 30 | 4.468 | 5.356 | 7.792 | 50.2% | 13.5 | 304 |
| Bounded heap (2,048 cap) | 5 / 30 | 4.467 | 4.530 | 5.590 | 11.0% | 2.2 | 1,840 |

Individual mark-sweep safepoint pauses (measured directly across `SchedulerStep::GarbageCollected` transitions):

| Heap Object Cap | Collected Samples (`N`) | Median (us) | Mean (us) | p95 (us) | Max (us) | CV% |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `512` records | 81 | **26.20** | 28.36 | 41.70 | 56.30 | 20.0% |
| `2,048` records | 33 | **115.60** | 119.94 | 155.70 | 187.10 | 12.7% |

**Observation:** Compact `Box<[u64]>` instances, precomputed `ClassInfo.ref_slots`, and reusable bitset `GcScratch` keep safepoint pauses at `26.20 us` (512 records) and `115.60 us` (2,048 records) â€” well under 1% of a 16.67 ms 60 FPS frame budget.

---

## 4. Scheduling Responsiveness (`bench-micro-48_0.jar`)

Two guest `Thread` workers perform 100 synchronized `wait()` / `notify()` round-trip handoffs (200 wakeups) and `Thread.join()`.

| Workload | Warmup / N | Median (ms) | p95 (ms) | CV% | us / hop | Hops / sec | Steps / iter |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `2-thread wait/notify ping-pong` | 5 / 40 | 0.125 | 0.139 | 6.3% | **1.25** | **800,000** | 5,665 |

---

## 5. 2D & 3D Rendering (`240x320` Logical Surface)

### 2D & Software 3D (`bench_baseline`)

| Scene | Warmup / N | Median (ms) | Mean (ms) | p95 (ms) | Min / Max (ms) | CV% | Median FPS | Steps / frame |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `2D TiledLayer(15x20) + 16 Sprites + HUD` | 20 / 120 | **0.371** | 0.425 | 0.683 | 0.353 / 0.772 | 26.2% | **2,696.1** | 20,185 |
| `3D M3G Software 1x (m3g-hd-screen, 8 draws)` | 20 / 120 | **0.815** | 0.924 | 1.452 | 0.773 / 1.504 | 22.8% | **1,227.2** | 15,679 |

### 3D Software 1x vs `WgpuRenderer3d` 1x / 2x / 4x (`hd_screen_frame_cost`, RTX 4050 Vulkan)

Guest `m3g-hd-screen.jar` (`240x320` logical, 8 M3G draws/frame, 20 warmup / 120 measured frames; GPU timings include guest `paint()` and logical CPU framebuffer resolve):

| Backend & Scale | Color+Depth Bytes | Median (ms) | Mean (ms) | p95 (ms) | vs SW 1x |
| --- | ---: | ---: | ---: | ---: | ---: |
| Software 1x | 614,400 | **0.791** | 0.809 | 0.908 | 1.00x |
| GPU 1x (Vulkan) | 614,400 | **0.845** | 0.953 | 1.268 | 0.94x |
| GPU 2x (Vulkan) | 2,457,600 | **0.916** | 0.964 | 1.230 | 0.86x |
| GPU 4x (Vulkan) | 9,830,400 | **0.997** | 1.089 | 1.566 | 0.79x |

### Direct GPU vs Logical Readback Presentation (`compare_direct_and_logical_presentation_cost`, RTX 4050 Vulkan)

`240x320` logical -> `960x1280` physical output (8 draws/frame, 20 warmup / 120 measured frames, with GPU wait):

| Scale & Path | Median (ms) | p95 (ms) | Color Readbacks (incl. warmup) |
| --- | ---: | ---: | ---: |
| 1x CPU logical resolve + upload | 0.792 | 1.269 | 140 |
| 1x Direct GPU presentation | **0.305** | 0.444 | **0** |
| 2x CPU logical resolve + upload | 0.983 | 1.798 | 140 |
| 2x Direct GPU presentation | **0.344** | 0.608 | **0** |
| 4x CPU logical resolve + upload | 1.040 | 1.431 | 140 |
| 4x Direct GPU presentation | **0.658** | 0.858 | **0** |

### HD offscreen pool memory (2026-12-18)

Windows 11, RTX 4050 Laptop GPU, Vulkan, driver 617.42. Each fresh release process publishes a translucent 240×320 screen, then draws and blits one additional full-screen RGBA8 image per step until the renderer declines a mirror. The mixed run also retains a 3D color and depth target. The test releases one image, reuses its space and clears the pool.

| Scale and workload | Pool cap (MiB) | Images accepted | Mirror texels (MiB) | Dedicated GPU memory (MiB) | Shared GPU memory (MiB) |
| --- | ---: | ---: | ---: | ---: | ---: |
| 4× 2D | 256 / 300 | 16 | 75 | 202 | 19 |
| 8× 2D | 256 | 13 | 243.75 | 458 | 19 |
| 8× 2D | 300 | 16 | 300 | 458 | 19 |
| 16× 2D | 256 | 3 | 225 | 714 | 17 |
| 16× 2D | 300 | 4 | 300 | 714 | 17 |
| 16× 2D, experimental | 375 | 5 | 375 | 970 | 19 |
| 16× with 3D | 300 | 4 | 300 | 972 | 19 |

At 16× the fourth image fit within the same measured dedicated memory as the third in both workloads. The fifth added 256 MiB in 2D. The discrete desktop cap therefore fits four images. After releasing all mirrors the 300 MiB run returned to about 458 MiB dedicated in 2D and 716 MiB with 3D. These process counters include driver allocations and other renderer resources. Allocation steps vary by adapter and workload.

To reproduce, set `KILOX_REQUIRE_GPU_TESTS=1`, `KILOX_VRAM_SCALE` to 4, 8 or 16, and `KILOX_VRAM_MIB` to 256, 300 or 375 (test only). Set `KILOX_VRAM_3D=1` only for the mixed pass.

```sh
cargo test --locked --release -p kilox-wgpu --lib offscreen_pool_memory -- --ignored --nocapture --test-threads=1
```

Set `KILOX_VRAM_STEP=1` to wait for Enter after each GPU completion. For each printed PID, sum Windows `GPU Process Memory` counters `Dedicated Usage` and `Shared Usage` across matching `pid_<PID>_*` instances. Take three samples 100 ms apart and select the middle sample by dedicated usage. The table reports medians across three processes at first rejection, rounded to MiB. The test prints the pool and Kilox attachment estimates separately in bytes. The attachment estimate counts base texture levels and excludes driver overhead.

---

## 6. Audio Mixer Pull Latency (`44.1 kHz` Stereo `f32`)

Active mix of 4 resampled PCM voices (8 kHz, 11.025 kHz pitch-shifted, 22.05 kHz pitch-shifted, 44.1 kHz) plus 1 looping MP3 voice (`sine-440.mp3`). Buffered mode refills compressed rings outside the audio callback timing window, matching real-time `cpal`/Libretro callbacks.

| Mixer Mode & Block | Warmup / N | Real-Time Budget (ms) | Median (us) | Mean (us) | p95 (us) | Max (us) | CV% | % Budget (p95) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `buffered (real-time), 256 frames` | 50 / 400 | 5.80 | **15.30** | 15.89 | **20.10** | 56.00 | 15.5% | **0.35%** |
| `buffered (real-time), 512 frames` | 50 / 400 | 11.61 | **30.50** | 31.17 | **35.70** | 52.40 | 7.8% | **0.31%** |
| `sync (offline), 256 frames` | 50 / 400 | 5.80 | 25.10 | 29.15 | 64.40 | 87.60 | 41.7% | 1.11% |
| `sync (offline), 512 frames` | 50 / 400 | 11.61 | 36.70 | 44.60 | 63.20 | 334.30 | 41.9% | 0.54% |

---

## 7. Polyphonic SF2 MIDI Pull Latency (`44.1 kHz` Stereo `f32`)

20-voice polyphonic chord/arpeggio synthesized through the built-in AOSP SONiVOX GM SoundBank (`rustysynth`) comparing `MidiSynthConfig::default()` (`64` voices, reverb & chorus enabled) against `MidiSynthConfig::low_spec()` (`24` voices, reverb & chorus disabled).

| Synth Preset & Block | Warmup / N | Real-Time Budget (ms) | Median (us) | Mean (us) | p95 (us) | Max (us) | CV% | % Budget (p95) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `default (64 poly, fx on), 256 frames` | 50 / 400 | 5.80 | **72.30** | 99.38 | **99.00** | 2,216.10 | 168.2% | **1.71%** |
| `default (64 poly, fx on), 512 frames` | 50 / 400 | 11.61 | **136.40** | 145.66 | **183.60** | 499.00 | 22.9% | **1.58%** |
| `low_spec (24 poly, fx off), 256 frames` | 50 / 400 | 5.80 | **45.60** | 46.71 | **55.60** | 121.50 | 17.2% | **0.96%** |
| `low_spec (24 poly, fx off), 512 frames` | 50 / 400 | 11.61 | **92.25** | 100.51 | **141.30** | 370.20 | 24.5% | **1.22%** |

---

## 8. Lossless Fira Bitmap Compression

Run `python tools/bench_fira_compression.py` from the repository root. The script checks the manifest digests and verifies that every encoding restores all 2,267,900 bytes of the original 4-bit bitmap file. Compact layouts store glyph metrics and pixels in separate streams, ordered by strike or code point.

Measured on Windows 11 x64, Ryzen 7 7445HS, Python 3.14.4 and zlib 1.3.1.zlib-ng. Decode time is the median of seven batches of three decodes and includes rebuilding the original file for compact layouts. Timings cover Python decoding and reconstruction of the bitmap only.

| Encoding | Layout | Bytes | Savings vs. bundled | Decode (ms) |
| --- | --- | ---: | ---: | ---: |
| Bundled zlib | Original | 923,162 | 0.00% | 8.45 |
| zlib 9 | Original | 923,162 | 0.00% | 8.45 |
| bzip2 9 | Original | 1,027,903 | -11.35% | 106.80 |
| XZ 6 | Original | 690,540 | 25.20% | 60.52 |
| zlib 9 | Compact by strike | 725,923 | 21.37% | 60.70 |
| bzip2 9 | Compact by strike | 814,776 | 11.74% | 145.29 |
| XZ 6 | Compact by strike | 584,208 | 36.72% | 105.01 |
| zlib 9 | Compact by code point | 894,687 | 3.08% | 83.08 |
| bzip2 9 | Compact by code point | 836,641 | 9.37% | 171.27 |
| XZ 6 | Compact by code point | 565,388 | 38.76% | 124.24 |

---

## Limitations & Measurement Notes

- **OS jitter on Windows:** Occasional scheduler preemption spikes appear in `Max` and `CV%` for sub-millisecond workloads (e.g., `256-frame` audio/MIDI pulls and bounded GC churn); use **median** and **p95** for regression comparisons.
- **Software vs GPU 1x in `hd_screen_frame_cost`:** After `S3a`â€“`S3c`, software 1x (`0.791 ms`) is slightly faster than GPU 1x (`0.845 ms`) on this 8-draw logical workload because `hd_screen_frame_cost` resolves the GPU framebuffer back to CPU memory each frame; on the direct GPU presentation path (0 readbacks), GPU 1x drops to `0.305 ms` and GPU 4x (`960x1280`) runs at `0.658 ms`.
- **Individual GC pause measurement:** Per-collection safepoint pauses are timed across single-step `SchedulerStep::GarbageCollected` returns (adding ~15 ns of host dispatch overhead, negligible vs 26â€“116 us sweep duration).
- **Platform scope:** Numbers above reflect Windows x86_64 + RTX 4050 Vulkan.

## SDK3 buffered audio

Run `cargo test --release --locked -p kilox-audio --lib callback_cost -- --ignored --nocapture`.
Windows x86-64 MSVC, Rust 1.99.1, 48 kHz, stereo i16, 256 frames, 16 held live notes with the fixture sine bank. Each cell is mean elapsed time over 2,000 iterations following warmup. The busy case deliberately holds the mixer lock for every pull.

| MIDI preset | Pull (ns) | Voice sync (ns) | Busy pull (ns) |
| --- | ---: | ---: | ---: |
| Default | 61134 | 217 | 27 |
| Low spec | 38770 | 218 | 27 |

The release `buffered_seek_replaces` test drains 2,646 buffered frames at 44.1 kHz and observes 1,450 silent frames in a 4,096-frame pull without refill. This measures forced starvation. Real device scheduling remains host dependent.

A separate local wasm32-unknown-unknown release probe in Node 24.14 used the built-in bank, the same live notes and buffered sine MP3. Instrumented function entries for Rust allocation, zeroed allocation, reallocation and dlmalloc malloc recorded zero hits inside two batches of 2,000 pulls including first use. The whole-program control counted 11,679 entries including nested calls. This one-off check covers those paths and target only. Native timing above excludes instrumentation.

## SDK4A Desktop release comparison

Windows x86-64 MSVC, `cargo build --release --locked -p kilox-desktop`, baseline `02218a36` and migrated `c4ead6e3`. Measure elapsed milliseconds from process launch to exit, including startup and replay validation. Use the same directory, alternate order and discard one warmup pair. Record with the baseline and run both binaries with `--no-save --smoke-ticks N --replay run.krec.json --replay-strict`. All rows matched the baseline tick count and final pixel hash.

| Fixture | Ticks | Input | Pairs | Baseline median ms | SDK4A median ms |
| --- | ---: | --- | ---: | ---: | ---: |
| embedding-budget-48_0.jar | 120 | key 49 | 9 | 108.60 | 108.86 |
| classlib-game-48_0.jar | 100000 | idle | 15 | 125.06 | 125.55 |
| android-embedding.jar | 100000 | idle | 15 | 125.54 | 138.52 |

For the active replay use key presses at ticks 4, 8, ... 116 and releases two ticks later. Obtain the expected hash from the baseline after adding input (`0xb3b56d5d2a5bd325`). The idle Android fixture took about 13 ms longer over 100,000 ticks in this run. These short process timings include host scheduling variation and do not measure device FPS. Separately, 3 consecutive 4,096-frame stereo i16 pulls at 44,000 Hz from live-midi-burst-48_0.jar with embedding-sine.sf2 matched byte for byte in the old Desktop mixer and the new device path.

## SDK6D Rust session probe

Windows x64 MSVC, Ryzen 7 7445HS, Rust 1.99.1, release mode. Run
`cargo run --locked --release --manifest-path examples/rust-sdk/Cargo.toml --example session_probe`
and repeat with `--no-default-features`. One process per mode. The original
`android-embedding.jar` runs at 240 by 320, with two warmup sessions then 32
measured sessions of 300 ticks. Each session imports the previous RMS, boots,
restores at tick 150, checks input pixels and nonzero PCM before and after
rewind, then destroys the engine. The timed tick includes 735 stereo frames
at 44.1 kHz. Peak working set was sampled from the Windows process every 20 ms.

| Mode | Boot with import p50 / p95 (ms) | Advance and pull p50 / p95 / p99 (us) | Peak working set (bytes) |
|---|---:|---:|---:|
| Default | 2.529 / 3.458 | 5.5 / 24.7 / 45.1 | 13926400 |
| Minimal | 3.352 / 3.701 | 8.8 / 25.5 / 44.3 | 13365248 |

These local observations include mostly idle Canvas ticks. They establish
no speed ranking, hardware latency, sustained gameplay FPS or leak guarantee.
