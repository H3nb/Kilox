# Kilox Roadmap

Development is organized around **concrete, observable milestones** rather than diary logs. For active task-level execution, see [AUDIT_EXECUTION_PLAN.md](AUDIT_EXECUTION_PLAN.md).

## Phase 0 — Repository & Worktree Consolidation (Done)
- Consolidated active development onto a single `dev` workspace while preserving legacy worktrees on archive branches and keeping `main` untouched.

## Phase 1 — Documentation & Workflow Reset (Done)
- Archived early prototyping specs into `docs/archive/` and established lean living documentation with strict [AGENTS.md](../AGENTS.md) guardrails.

## Phase 2 — Minimal Desktop Runner (`kilox-desktop`) (Done)
- Built `crates/kilox-desktop` on `MidletRuntime` and `Presentation` with `.jar`/`.jad` launch, keyboard/softkey/pointer controls, and headless `--smoke-ticks` / `--dump-ppm` diagnostics.

## Phase 3 — Modular Workspace & Monolith Split (Done)
- Extracted `kilox-classfile`, `kilox-host`, and `kilox-graphics` with `#![forbid(unsafe_code)]`, split `src/execution.rs` (28k → ~173 lines) into submodules, and froze the legacy 91-version checkpoint stack in `src/execution/checkpoint/`.

## Phase 4 — Scalable Runtime: `classlib/` Java + `NativeRegistry` (Done)
- Built the reproducible `tools/build_classlib.py` pipeline (CLDC 1.1 v48.0, zero JDK runtime dependency) and generic `Op::NativeCall` dispatch via `src/execution/natives.rs`.

## Phase 5 — Real-World Game Compatibility & Cross-Platform Readiness (In Progress)
- **Completed:**
  - CLDC 1.0/1.1 & MIDP 1.0/2.0–2.1 admission, JVMS obfuscator identifiers, liveness-aware `StackMap`/`StackMapTable` verification, and `static synchronized` methods.
  - Register-hoisted `hot_loop.rs` / `hot_ops.rs` fast path, `IntFrame` buffer pooling, and GC preflight memoization (commercial smoke sweep: 69.4% → 87.8% passing 60 ticks, 62.8% → 78.4% rendering frames).
  - Durable disk RMS saves (`RecordSlot`) and host-neutral audio (`kilox-audio`: `rustysynth` SF2 MIDI + PCM mixer) wired to `cpal` in `kilox-desktop`.
  - Shared `kilox-3d` software rasterizer powering JSR-184 M3G 1.1, JSR-239 OpenGL ES 1.1/EGL + `java.nio`, and Mascot Capsule Micro3D v3 (bounded MBAC v5).
  - Clean-room `classlib/` expansion to 193 classes (Nokia UI 1.1 2D, LCDUI widgets, JSR-120 WMA, JSR-135 controls, GCF connections, and vendor shims).
  - `WP-1` (P0 correctness & safety): `NativeCall` GC pre-flight for Nokia/Mascot, `Class.forName` resolution against `classlib/`, honest JSR/AudioClip capability reporting, unified `DeviceControl` on `NativeRegistry`, zero-clone Nokia/M3G draw paths, and 3D `q == 0` guard.
  - `WP-2` (P1 performance): O(1) post-GC `ObjectHeap` index (removing `hot_loop` 2-slot cache), raised MIDlet quantum (`255`) with priority aging, incremental 3D triangle edge stepping, zero-`rawzip` `kilox-graphics`, and non-blocking `try_lock()` audio callbacks with zero-alloc `InlineVoices` desktop sync.
  - `WP-3` (P1 cross-platform & FFI): `'static + Send` `HeadlessSession`/`MidletRuntime` (`OwnedPackageArchive` on `Arc<[u8]>`), `RecordStorage` host trait with feature-gated `std::fs` (`fs`/`std-fs`), `#[non_exhaustive]` public enums, workspace metadata/features, and zero-`std::fs` `kilox-ffi` embedding facade.
  - `WP-6` (P2 modularity & cleanup): Feature-gated legacy 91-version `checkpoint/` behind `legacy-checkpoint`, migrated `Random`, `Hashtable`, `Vector`/`Stack`, and `Layer`/`Sprite` (~6.3k LOC Rust bytecode) to `classlib/src/`, and split root `kilox` into `crates/kilox-vm` + `crates/kilox-midp` (10-crate workspace).
- **Next (tracked in [AUDIT_EXECUTION_PLAN.md](AUDIT_EXECUTION_PLAN.md)):**
  - `WP-4` & `WP-5`: Unified `Box<dyn Renderer3d + Send>`, GLES fog/alpha-test/polygon-offset, Mascot `ActionTable` (MTRA) + broader MBAC, and staged Nokia UI 1.0–1.6 support.
