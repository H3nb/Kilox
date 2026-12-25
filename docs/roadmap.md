# Kilox Roadmap

Development is organized around concrete, observable milestones. Use the [AI execution plan](KILOX_AI_EXECUTION_PLAN.md) for active task order.

## Phase 0 — Repository & Worktree Consolidation (Done)
- Consolidated active development onto a single `dev` workspace while keeping `main` untouched.

## Phase 1 — Documentation & Workflow Reset (Done)
- Established lean living documentation with [AGENTS.md](../AGENTS.md) guardrails and unified CI/local verification via [tools/verify.py](../tools/verify.py).

## Phase 2 — Desktop Frontend (`kilox-desktop`) (Done)
- Built `crates/kilox-desktop` with `egui` + `winit`/`wgpu` GUI (Library, Player, Dev Workbench, RAM Watch, Visual Sweep) and headless `--no-default-features` CLI (`--smoke-ticks`, `diagnose`, `audit`, `sweep`).

## Phase 3 — Modular Workspace & Monolith Split (Done)
- Extracted `kilox-classfile`, `kilox-host`, `kilox-graphics`, `kilox-3d`, `kilox-audio`, `kilox-vm`, `kilox-midp`, `kilox-ffi`, `kilox-wgpu`, and `kilox-libretro` with `#![forbid(unsafe_code)]` across all core crates.

## Phase 4 — Scalable Runtime: `classlib/` Java + `NativeRegistry` (Done)
- Built reproducible split profile JARs (`cldc`, `midp`, `shared-3d`) via `tools/build_classlib.py` and generic `Op::NativeCall` dispatch with compiler-exhaustive GC pre-flight budgets.

## Phase 5 — Real-World Game Compatibility & Cross-Platform Readiness (In Progress)
- **Completed:**
  - CLDC 1.0/1.1 & MIDP 1.0/2.0–2.1 admission, JVMS obfuscator identifiers, liveness-aware verification, and `static synchronized` methods.
  - Dual-tier bytecode engine (lazy 8-byte `RegOp` register IR in `reg_loop.rs` + canonical `interpreter.rs` with bit-for-bit parity tests, CHA/MIC/MRU, compact `Box<[u64]>` heap, and unified SoA `ThreadStack`).
  - Durable RMS saves (`RecordStorage` / `RecordSlot`) and host-neutral audio (`kilox-audio`: built-in AOSP SONiVOX GM SoundBank + SF2 MIDI, WAV, MP3, AMR-NB, optional AAC, iMelody, SMAF, JSR-135 `MetaDataControl` & `StopTimeControl`).
  - Shared `kilox-3d` software rasterizer powering JSR-184 M3G 1.1, JSR-239 OpenGL ES 1.1/EGL, and Mascot Capsule Micro3D V3 (full packed MBAC v5 + MTRA v4/v5).
  - Clean-room `classlib/src/` migration for `StringBuffer`, `java.io` streams, `Timer`, `RecordEnumeration`, all high-level LCDUI widgets, Nokia UI 1.0–2.0 (non-OS, `DirectGraphics`, `DeviceFeedback`, `HostClipboard`, multi-touch, and gestures), Vodafone v10 Sound (`com.vodafone.v10.sound.*`), Siemens Audio/Feedback (`MelodyComposer`/`Melody`/`Light`/`Vibrator`), and sandboxed JSR-75 `FileConnection` (`VirtualFileSystem: Send` + deterministic `MemoryVfs`).
  - [Swift and C# consumers](../examples/native-sdk/README.md) verified on Windows x64 with shared RMS. iOS ARM64 device and simulator archives inspected, execution unverified.
  - [Rust 1.0.0-rc.1 candidate and Windows x64 SDK qualification](sdk-compatibility.md) with local source and binary archives.
  - [SDK conformance](sdk-compatibility.md) for Rust, C11, C++17 and browser consumers in both feature modes.
  - [Web SDK preview](../crates/kilox-wasm/README.md) for Chromium and Firefox with local minimal and standard ZIPs.
  - [Local native SDK ZIPs](native-sdk.md) for Windows x64 MSVC and Android ARM64 with default and minimal feature variants.
  - [Android native SDK probe](../examples/android-native/README.md) verified ARM64 via translation on API 36 with input, composited pixels, AAudio, lifecycle and RMS reload.
  - [Native ABI 1.1 preview](../crates/kilox-cabi/README.md) with C and C++ static and dynamic consumers on Windows x86-64.
  - Desktop and Libretro share the Rust SDK with package inspection, budgeted stepping, typed errors, device audio, explicit GPU readback, LCDUI and bounded events and a [standalone consumer](../examples/rust-sdk/README.md) (`wasm32`-clean), ARM64 Android cross-checks for FFI and Libretro, Libretro C ABI core (Core Options v2, touch overlays, rumble, rotation), and atomic binary save/load state (`kilox-vm/src/snapshot.rs` + `retro_serialize`).
  - SOTA Performance & Maintainability Track (`S1`–`S6e`): ThinLTO release/dist profiles, 3-state `SurfaceAlpha` + SWAR 2D, modular tile/fixed-point `kilox-3d`, batched/zero-copy `kilox-wgpu` 2D/3D, wait-free SPSC `ReadyPcm` + `MidiSynthConfig`, and `RegOp` register-tier VM ([docs/benchmarks.md](benchmarks.md)).
- **Next:** On-demand catalog/frontend APIs (`P4.1`, `P4.2b`, `P4.5b`) as needed, and new CLDC profiles (`P5.4` DoJa/WIPI-Java) once MIDP matures.

## Phase 6 — Optional Host GPU Backend (Done / Ongoing Polish)
- Shipped `kilox-wgpu` for WGSL presentation (nearest/linear, CRT), native/HD 3D and 2D vector/Fira text rasterization (up to 16× with SSAA mipmaps and HD offscreen pool), and validated Vulkan surface lifecycle on desktop.
