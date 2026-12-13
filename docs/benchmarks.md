# Kilox Performance Baseline (`P5.1` / Audit `A.2`)

This document records the reproducible `--release` performance baseline for Kilox on clean-room fixtures so subsequent interpreter (`P5.2`), save-state (`P5.3`), 3D (`P4.3`), and audio optimizations can be evaluated against identical workloads and methodology.

## Environment & Commands

- **Commit:** `0fc8f04` (plus P5.1 harness & deterministic step/GC counters on `dev`)
- **Date:** 2026-12-06
- **Host Hardware:** AMD Ryzen 7 7445HS (6 cores / 12 threads, 3.20 GHz base), 16 GiB RAM, NVIDIA GeForce RTX 4050 Laptop GPU (Driver `32.0.16.1742`, Vulkan) + AMD Radeon 740M iGPU
- **OS & Toolchain:** Windows 11 (`x86_64-pc-windows-msvc`), `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, LLVM `23.1.1`
- **Logical Resolution:** `240x320` ARGB (`Surface`) across all startup, 2D, and 3D workloads
- **Clean-room Fixtures:** `tests/fixtures/bench-micro-48_0.jar` (built via `python tests/fixtures/generate_bench_micro.py`), `lcdui-form-command-48_0.jar`, `classlib-game-48_0.jar`, `m3g-world.jar`, `m3g-hd-screen.jar`, and `crates/kilox-audio/tests/fixtures/sine-440.mp3`

### Reproduction Commands

```sh
# 1. Core CPU, bytecode, synchronized classlib, GC, scheduler, 2D, software 3D, and audio mixer baseline:
cargo run --locked --release -p kilox-ffi --example bench_baseline

# 2. Guest 3D M3G software 1x vs WgpuRenderer3d 1x/2x/4x (requires Vulkan/DX12/Metal adapter):
cargo test --locked --release -p kilox-desktop --features wgpu hd_screen_frame_cost -- --ignored --nocapture

# 3. Direct GPU vs CPU-readback presentation at 1x/2x/4x (240x320 -> 960x1280):
cargo test --locked --release -p kilox-wgpu compare_direct_and_logical_presentation_cost -- --ignored --nocapture
```

---

## 1. Cold Boot & Startup (`240x320`, `MidletLimits::frontend_defaults`)

Measures full end-to-end startup from raw JAR bytes: ZIP/manifest parsing, classlib dependency collection, bytecode verification & preparation, `MIDlet.<init>`, `startApp()`, and initial display publication.

| Fixture | Warmup / N | Median (ms) | Mean (ms) | p95 (ms) | Min / Max (ms) | CV% | Boot Steps |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `lcdui-form-command-48_0.jar` | 5 / 30 | 2.038 | 2.065 | 2.419 | 1.730 / 2.438 | 8.9% | 1,050 |
| `classlib-game-48_0.jar` | 5 / 30 | 2.743 | 2.768 | 3.264 | 2.368 / 3.637 | 10.5% | 1,810 |
| `bench-micro-48_0.jar` | 5 / 30 | 4.662 | 4.753 | 5.616 | 4.092 / 5.704 | 9.7% | 4,737 |
| `m3g-world.jar` | 5 / 30 | 25.067 | 25.428 | 28.449 | 23.283 / 28.499 | 5.6% | 109,149 |

---

## 2. Bytecode Throughput & `synchronized` Classlib Hot Paths (`bench-micro-48_0.jar`)

Directly compares Kilox's register-hoisted `hot_loop` compute throughput against `synchronized` CLDC 1.1 classlib containers/streams (the primary evaluation target for `P5.2`).

| Workload | Warmup / N | Steps / iter | Median (ms) | p95 (ms) | CV% | Throughput (MIPS) | vs Compute |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `compute_alu_array (hot_loop)` | 10 / 50 | 1,794,025 | 6.793 | 7.806 | 6.7% | **264.08** | 1.00x |
| `sync_string_buffer (2,464 sync calls)` | 10 / 50 | 124,575 | 4.399 | 5.608 | 12.4% | **28.32** | 0.11x |
| `sync_baos (4,384 sync calls)` | 10 / 50 | 148,783 | 9.417 | 10.443 | 8.1% | **15.80** | 0.06x |
| `sync_vector (4,160 sync calls)` | 10 / 50 | 134,213 | 9.496 | 10.657 | 7.0% | **14.13** | 0.05x |

**Key finding for `P5.2`:** Uncontended `synchronized` classlib methods (`Vector`, `ByteArrayOutputStream`, `StringBuffer`) dropped effective bytecode throughput by **9x–19x** relative to `hot_loop` compute because monitor entry/exit, `protected` field accesses, `CallKind::Special` private helpers, `dup_x1`, `AASTORE`, reference `PutField`, `System.arraycopy`, `String.getChars`, `checkcast`, and `Integer.intValue()` forced exits out of `run_hot_burst()` back into the slow scheduler loop.

### `P5.2` / Audit `E.4e` — Dual-Interpreter Evaluation & Measured Before/After

**Architecture decision (keep two-tier fast burst + canonical slow fallback):**
- Retaining the register-hoisted 8-byte `HotOp` burst loop (`hot_ops.rs` + `hot_loop.rs` + `hot_helpers.rs`) paired with the canonical single-step fallback (`interpreter.rs`) is strictly superior to collapsing `hot_loop.rs` into `interpreter.rs`:
  1. `hot_ops.rs` lowers wide `Op` streams into compact 8-byte `HotOp`s (`size_of::<HotOp>() <= 8`) with safe 2-op/3-op peephole superinstructions, pre-resolved field slots, and O(1) class-init guards. Collapsing into wide `Op` single-stepping would regress pure compute far beyond the `<= 5%` budget.
  2. Duplicating allocating/UI/media/host-service ops into `hot_loop.rs` would bloat the hot dispatch loop and hurt instruction-cache locality.
  3. Keeping `interpreter.rs` as the canonical reference enables automated lock-step slice-parity testing (`hot.run_with_session(...) == slow.step_with_session(...)` at prime slice boundaries in `crates/kilox-vm/tests/unit/interpreter_parity.rs`).

**Changes applied (`hot_helpers.rs`, `hot_ops.rs`, `hot_loop.rs`, `scheduler.rs`):**
- Threaded scheduler monitor context (`HotMonitorContext`) into `run_hot_burst()` for uncontended `synchronized` instance calls/returns (`FastReturnKind::SyncInstance`) and explicit `monitorenter`/`monitorexit` with full structured-locking parity and atomic fallback on contention, waiters, or `ObjectWaitReacquire`.
- Lowered `CallKind::Special` (private helper calls like `bufferFor`/`grow`), verified `protected` `GetField`/`PutField`, reference `PutFieldRefFast`, `AStoreRef`, `ArrayCopyFast`, `StringGetChars`, `DupX1`, `CheckCast`, `InstanceOf`, `BoxedIntValue`, and `StringLiteralCached` while keeping `HotOp <= 8` bytes.

**Before (`P5.1`, commit `0fc8f04`) vs After (`P5.2`, `--release`, same hardware/command):**

| Workload | Before Median (ms) | After Median (ms) | Before MIPS | After MIPS | Speedup |
| --- | ---: | ---: | ---: | ---: | ---: |
| `compute_alu_array (hot_loop)` | 6.793 | **6.017** | 264.08 | **298.16** | **1.13x** (+12.9%, bar `<= 5%` regression) |
| `sync_baos (4,384 sync calls)` | 9.417 | **1.430** | 15.80 | **104.01** | **6.58x** |
| `sync_vector (4,160 sync calls)` | 9.496 | **1.417** | 14.13 | **94.69** | **6.70x** |
| `sync_string_buffer (2,464 sync calls)` | 4.399 | **1.680** | 28.32 | **74.17** | **2.62x** |
| `Bounded heap GC churn (512 cap)` | 7.355 | **4.697** | — | — | **1.57x** |
| `3D M3G Software 1x (m3g-hd-screen)` | 6.105 | **5.909** | — | — | **1.03x** (`163.8 -> 169.2 FPS`) |

### Track 3 — Leaf-Inlined Classlib Calls, Narrow Field Stores & Array/I/O Superinstructions

**Changes applied (`hot_ops`, `hot_calls.rs`, `hot_helpers.rs`, `hot_loop.rs`, `package_input.rs`, `DataInputStream.java`, `StringBuffer.java`, `ByteArrayOutputStream.java`, `Vector.java`):**
- Added bytecode-verified in-loop leaf execution (`LeafPattern`) for trivial getters (`Vector.size()`, `BAOS.size()`), `Vector.elementAt(I)`, `ByteArrayInputStream.read()`, `StringBuffer.append(C)`, `ByteArrayOutputStream.write(I)`, and `PackageInputStream.{read, readRange, available, skip}` with exact step-count and uncontended monitor parity.
- Lowered polymorphic `CallVirtualFast` per target, narrow `PutStaticFast`/`PutFieldPrimFast` (`Z`/`B`/`C`/`S`), subclass `GetField`/`PutField` receivers, `ThisGetFieldFast`, and 3/5-op array loads (`LoadRefLoadIntALoad{Byte,UByte,Int}`, `GetStaticALoad{Byte,UByte}`) while keeping `size_of::<HotOp>() <= 8`.
- Retained pre-sized caller operand stacks across hot calls/returns (`saved_sp`), skipped primitive parameter assignability checks, tracked `sync_frame_count` for O(1) unnested `ReturnSync`, and inlined common non-growing/direct-read paths in `DataInputStream`, `StringBuffer`, `ByteArrayOutputStream`, and `Vector`.

**Before (commit `2c71401`) vs After (Track 3, `--release`, same hardware/command):**

| Workload | Before Median (ms) | After Median (ms) | Before MIPS | After MIPS | Speedup |
| --- | ---: | ---: | ---: | ---: | ---: |
| `compute_alu_array (hot_loop)` | 5.783 | **5.795** | 310.22 | **309.56** | **1.00x** (parity-neutral) |
| `sync_baos (4,384 sync calls)` | 1.194 | **0.294** | 124.60 | **500.75** | **4.06x** |
| `sync_string_buffer (2,464 sync calls)` | 1.481 | **0.448** | 84.09 | **205.45** | **3.31x** |
| `sync_vector (4,160 sync calls)` | 1.298 | **0.817** | 103.43 | **161.70** | **1.59x** |
| `m3g-world.jar` cold boot | 24.171 | **20.739** | — | — | **1.17x** |

---

## 3. Allocation & GC Pauses (`bench-micro-48_0.jar`)

Workload retains 128 live `byte[64]` roots while allocating 1,024 temporary `byte[128]` + `StringBuffer(16)` pairs (~3,072 heap objects) per iteration.

| Mode | Warmup / N | Median (ms) | Mean (ms) | p95 (ms) | CV% | GCs / iter | Reclaimed / GC |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `Large` heap (32,768 cap, control) | 5 / 30 | 7.648 | 8.289 | 12.003 | 20.7% | 0.1 | - |
| Bounded heap (512 cap) | 5 / 30 | 7.355 | 7.598 | 9.217 | 10.3% | 13.5 | 304 |
| Bounded heap (2,048 cap) | 5 / 30 | 7.166 | 7.262 | 8.336 | 7.9% | 2.2 | 1,840 |

Individual mark-sweep safepoint pauses (measured directly across `SchedulerStep::GarbageCollected` transitions):

| Heap Object Cap | Collected Samples (`N`) | Median (us) | Mean (us) | p95 (us) | Max (us) | CV% |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `512` records | 81 | **27.10** | 28.05 | 38.30 | 41.70 | 17.6% |
| `2,048` records | 33 | **141.40** | 156.14 | 225.90 | 276.50 | 21.7% |

**Observation:** Safepoint mark-sweep pause scales roughly linearly at ~70 ns per live/swept heap record (`27 us` at 512 records, `141 us` at 2,048 records — well under 1% of a 16.67 ms 60 FPS frame budget). Tighter object caps slightly improve end-to-end churn time compared to a 32,768-record heap due to better L1/L2 cache locality during allocation.

---

## 4. Scheduling Responsiveness (`bench-micro-48_0.jar`)

Two guest `Thread` workers perform 100 synchronized `wait()` / `notify()` round-trip handoffs (200 wakeups) and `Thread.join()`.

| Workload | Warmup / N | Median (ms) | p95 (ms) | CV% | us / hop | Hops / sec | Steps / iter |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `2-thread wait/notify ping-pong` | 5 / 40 | 0.113 | 0.267 | 51.3% | **1.12** | **888,889** | 5,665 |

---

## 5. 2D & 3D Rendering (`240x320` Logical Surface)

### 2D & Software 3D (`bench_baseline`)

| Scene | Warmup / N | Median (ms) | Mean (ms) | p95 (ms) | Min / Max (ms) | CV% | Median FPS | Steps / frame |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `2D TiledLayer(15x20) + 16 Sprites + HUD` | 20 / 120 | **0.349** | 0.419 | 0.684 | 0.319 / 1.089 | 33.3% | **2,869.0** | 20,185 |
| `3D M3G Software 1x (m3g-hd-screen, 8 draws)` | 20 / 120 | **6.105** | 6.189 | 6.991 | 5.687 / 7.426 | 6.4% | **163.8** | 15,679 |

### 3D Software 1x vs `WgpuRenderer3d` 1x / 2x / 4x (`hd_screen_frame_cost`, RTX 4050 Vulkan)

Guest `m3g-hd-screen.jar` (`240x320` logical, 8 M3G draws/frame, 20 warmup / 120 measured frames; GPU timings include guest `paint()` and logical framebuffer resolve):

| Backend & Scale | Color+Depth Bytes | Median (ms) | Mean (ms) | p95 (ms) | Speedup vs SW 1x |
| --- | ---: | ---: | ---: | ---: | ---: |
| Software 1x | 614,400 | 6.339 | 6.433 | 7.449 | 1.00x |
| GPU 1x (Vulkan) | 614,400 | **1.806** | 1.818 | 2.622 | **3.51x** |
| GPU 2x (Vulkan) | 2,457,600 | **2.450** | 2.456 | 3.527 | **2.59x** |
| GPU 4x (Vulkan) | 9,830,400 | **2.220** | 2.274 | 2.975 | **2.86x** |

### Direct GPU vs Logical Readback Presentation (`compare_direct_and_logical_presentation_cost`, RTX 4050 Vulkan)

`240x320` logical -> `960x1280` physical output (8 draws/frame, 20 warmup / 120 measured frames, with GPU wait):

| Scale & Path | Median (ms) | p95 (ms) | Color Readbacks (incl. warmup) |
| --- | ---: | ---: | ---: |
| 1x CPU logical resolve + upload | 1.229 | 2.061 | 140 |
| 1x Direct GPU presentation | **0.729** | 1.453 | **0** |
| 2x CPU logical resolve + upload | 1.235 | 2.147 | 140 |
| 2x Direct GPU presentation | **0.724** | 1.482 | **0** |
| 4x CPU logical resolve + upload | 1.320 | 2.347 | 140 |
| 4x Direct GPU presentation | **0.662** | 1.695 | **0** |

---

## 6. Audio Mixer Pull Latency (`44.1 kHz` Stereo `f32`)

Active mix of 4 resampled PCM voices (8 kHz, 11.025 kHz pitch-shifted, 22.05 kHz pitch-shifted, 44.1 kHz) plus 1 looping MP3 voice (`sine-440.mp3`). Buffered mode refills compressed rings outside the audio callback timing window, matching real-time `cpal`/Android/Libretro callbacks.

| Mixer Mode & Block | Warmup / N | Real-Time Budget (ms) | Median (us) | Mean (us) | p95 (us) | Max (us) | CV% | % Budget (p95) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `buffered (real-time), 256 frames` | 50 / 400 | 5.80 | **19.90** | 29.58 | **34.60** | 1,903.20 | 328.3% | **0.60%** |
| `buffered (real-time), 512 frames` | 50 / 400 | 11.61 | **40.20** | 48.11 | **69.10** | 328.30 | 61.0% | **0.60%** |
| `sync (offline), 256 frames` | 50 / 400 | 5.80 | 23.30 | 30.17 | 51.90 | 395.10 | 71.2% | 0.89% |
| `sync (offline), 512 frames` | 50 / 400 | 11.61 | 46.70 | 61.43 | 104.40 | 304.50 | 49.9% | 0.90% |

---

## Limitations & Measurement Notes

- **OS jitter on Windows:** Occasional scheduler preemption spikes appear in `Max` and `CV%` for sub-millisecond workloads (e.g., `2-thread ping-pong` and `256-frame` audio pulls); use **median** and **p95** for regression comparisons.
- **Audio SoundFont exclusion:** The `bench_baseline` audio workload measures PCM resampling + MP3 mixing independently of MIDI synthesis; MIDI synthesis cost depends on voice polyphony and the active SoundBank (either the built-in AOSP SONiVOX GM bank or a custom `.sf2`).
- **Individual GC pause measurement:** Per-collection safepoint pauses are timed across single-step `SchedulerStep::GarbageCollected` returns (adding ~15 ns of host dispatch overhead, negligible vs 27–141 us sweep duration).
- **Platform scope:** Numbers above reflect Windows x86_64 + RTX 4050 Vulkan; Android ARM64 hardware smoke methodology is documented in [android/README.md](../android/README.md).
