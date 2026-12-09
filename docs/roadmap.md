# Kilox Roadmap

Development is organized around concrete, observable milestones. Use the [AI execution plan](KILOX_AI_EXECUTION_PLAN.md) for task order and the [audit execution plan](AUDIT_EXECUTION_PLAN.md) for acceptance criteria.

## Phase 0 — Repository & Worktree Consolidation (Done)
- Consolidated active development onto a single `dev` workspace while preserving legacy worktrees on archive branches and keeping `main` untouched.

## Phase 1 — Documentation & Workflow Reset (Done)
- Archived early prototyping specs into `docs/archive/` and established lean living documentation with strict [AGENTS.md](../AGENTS.md) guardrails.

## Phase 2 — Minimal Desktop Runner (`kilox-desktop`) (Done)
- Built `crates/kilox-desktop` on `MidletRuntime` and `Presentation` with `.jar`/`.jad` launch, keyboard/softkey/pointer controls, and headless `--smoke-ticks` / `--dump-ppm` diagnostics.

## Phase 3 — Modular Workspace & Monolith Split (Done)
- Extracted `kilox-classfile`, `kilox-host`, and `kilox-graphics` with `#![forbid(unsafe_code)]`, split `src/execution.rs` (28k → ~173 lines) into submodules.

## Phase 4 — Scalable Runtime: `classlib/` Java + `NativeRegistry` (Done)
- Built the reproducible `tools/build_classlib.py` pipeline (CLDC 1.1 v48.0, zero JDK runtime dependency) and generic `Op::NativeCall` dispatch via `src/execution/natives.rs`.

## Phase 5 — Real-World Game Compatibility & Cross-Platform Readiness (In Progress)
- **Completed:**
  - CLDC 1.0/1.1 & MIDP 1.0/2.0–2.1 admission, JVMS obfuscator identifiers, liveness-aware `StackMap`/`StackMapTable` verification, and `static synchronized` methods.
  - Register-hoisted `hot_loop.rs` / `hot_ops.rs` fast path, `IntFrame` buffer pooling, and GC preflight memoization (commercial smoke sweep: 69.4% → 87.8% passing 60 ticks, 62.8% → 78.4% rendering frames).
  - Durable disk RMS saves (`RecordSlot`) and host-neutral audio (`kilox-audio`: `rustysynth` SF2 MIDI + PCM mixer) wired to `cpal` in `kilox-desktop`.
  - Shared `kilox-3d` software rasterizer powering JSR-184 M3G 1.1 (`SkinnedMesh`, `MorphingMesh`, `RayIntersection`/`Group.pick`, `Sprite3D`, weighted `AnimationTrack`, zlib `Loader`), JSR-239 OpenGL ES 1.1/EGL + `java.nio`, and Mascot Capsule Micro3D v3 (full packed MBAC v5 multi-pattern/multi-texture/flat+textured, MTRA v4/v5 7-track + dynamic polygons, per-polygon materials).
  - Clean-room `classlib/src/` expansion to 262 classes and interfaces (including CLDC `StringBuffer`, `java.io` streams, MIDP `Timer`, `RecordEnumeration`, all high-level LCDUI widgets `Alert`/`List`/`ChoiceGroup`/`StringItem`/`TextField`/`TextBox`/`Gauge`/`DateField`/`CustomItem`, JSR-135 `MetaDataControl`/`StopTimeControl`, Nokia UI 1.0–2.0 non-OS/multi-touch/gestures, and vendor shims).
  - Owned `Send + 'static` runtime, `kilox-ffi` embedding facade, `kilox-libretro` C ABI core, host RMS storage contract, and `kilox-audio` media decoder relocation.
  - ARM64 Android CPU embedding tested on hardware with a clean-room MIDlet, lifecycle, input, RMS, and streaming PCM.
  - Split VM and MIDP crates, split `classlib/` into `cldc`/`midp`/`shared-3d` profile bundles, retired legacy VM checkpoints, stabilized `ObjectBody` in `kilox-vm` (~58.1k LOC) by migrating collections, streams, timers, `RecordEnumeration`, and all high-level LCDUI widgets to Java, established the reproducible release benchmark baseline (`docs/benchmarks.md`), closed the `synchronized` classlib hot-loop cliff (`P5.2`: 2.6x–6.7x speedup with zero compute regression and 100% hot/slow parity), shipped modern atomic save/load state (`kilox-vm/src/snapshot.rs`, `KiloxEngine`, and `kilox-libretro` `retro_serialize*`), completed `P4.3`/`E.1` M3G 1.1 + Mascot Capsule Micro3D V3 compatibility & `wgpu` parity, completed `P4.4`/`E.3` Nokia UI 1.0–2.0 (non-OS), host feedback/clipboard traits, and `NokiaTouch` multi-touch & gestures, and completed `P4.2a` honest MMAPI capability properties, bounded `MetaDataControl`, virtual-clock `StopTimeControl`, and clean video/capture rejection.
- **Next:** Complete catalog-driven vendor/JSR-75 support (`P4.5`), and evaluate new CLDC profiles (`P5.4` DoJa/WIPI-Java) once MIDP matures.

## Phase 6 — Optional Host GPU Backend (Near Term)

- Present the software framebuffer with optional WGSL effects while preserving guest pixels and input mapping.
- Validated native and HD GPU 3D on desktop and Android, including resident mixed frames, Android Vulkan surface recreation, and startup software fallback.
