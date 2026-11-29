# Kilox Roadmap

Development is organized around **concrete, observable milestones** rather than abstract checklists.

## Phase 0 — Repository & Worktree Consolidation (Done)
- Preserve unique WIP from legacy Codex worktrees on local archive branches.
- Remove obsolete worktrees so only one clean workspace remains.
- Consolidate active development on the local `dev` branch while keeping `main` untouched until ready for publication.

## Phase 1 — Documentation & Workflow Reset (Done)
- Archive historical prototyping logs and specs into `docs/archive/`.
- Establish lean, clear living docs and updated [AGENTS.md](../AGENTS.md) rules.

## Phase 2 — Minimal Desktop Runner (`kilox-desktop`) (Done)
- Built `crates/kilox-desktop` as a separate workspace crate on top of `MidletRuntime` and `Presentation`.
- Supports manifest-based `.jar`/`.jad` launch (`--midlet`, `--jad`) and direct `--class` launch, scaled desktop window output, MIDP keyboard/softkey/pointer input, pause (`P`), and headless `--smoke-ticks` / `--dump-ppm` diagnostics.
- Verified on bundled Form, Canvas, GameCanvas, and GraphicsDrawing MIDlet fixtures.

## Phase 3 — Modular Refactor & Cargo Workspace (Done)
- Extracted independent workspace crates with one-way dependencies and `#![forbid(unsafe_code)]`:
  - `crates/kilox-classfile` (`.class`, ZIP/JAR, manifest, JAD)
  - `crates/kilox-host` (zero-dependency `Surface`, `Presentation`, input, HTTP, platform-request traits)
  - `crates/kilox-graphics` (2D CPU rasterizer, PNG decode, Unifont text, Nokia UI graphics)
- Split the 28,242-line `src/execution.rs` monolith into a ~160-line module hub + focused submodules (`types`, `bytecode`, `class_env`, `verify`, `prepare`, `bundle`, `state`, `interpreter`, `scheduler`, `tests`).
- Isolated the frozen 91-version legacy checkpoint matrix, codec, and validators into `src/execution/checkpoint/` so normal VM development no longer touches checkpoint boilerplate.
- Verified with `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, all library unit tests, core integration suites, and `kilox-desktop`.

## Phase 4 — Scalable Runtime: `classlib/` Java + `NativeRegistry` (Done)
- Built reproducible clean-room Java build pipeline (`tools/build_classlib.py` + `classlib/stubs/` + `classlib/src/` -> `classlib/kilox-classlib.jar`, CLDC 1.1 version 48.0, zero JDK runtime dependency).
- Added generic `NativeRegistry` (`src/execution/natives.rs`) dispatched via a single `Op::NativeCall` opcode and on-demand bootstrap loader (`src/execution/classlib.rs`) with proper bootstrap vs guest package isolation (`ClassEnvironment::is_bootstrap_class`).
- Shipped 4 high-impact CLDC/MIDP classes directly in `classlib/` without adding any `ClassId`, `ObjectBody`, or checkpoint versions:
  - `javax.microedition.lcdui.game.LayerManager` (100% pure Java)
  - `javax.microedition.lcdui.game.TiledLayer` (Java + 1 `NativeRegistry` size hook)
  - `java.lang.Runtime` (Java + `freeMemory`/`totalMemory` native hooks + MIDP `SecurityException` on `exit`)
  - `java.util.Date` (100% pure Java)
- Enabled explicit standard `RuntimeException` subclass constructors (`IllegalArgumentException`, `IndexOutOfBoundsException`, `SecurityException`, etc.) across guest & classlib code.
- Verified end-to-end with `tests/classlib_runtime_tests.rs` (pixel-exact `TiledLayer` + `LayerManager` rendering & animated tile switching + `Runtime`/`Date`), `build_classlib.py --check`, strict workspace Clippy, and `kilox-desktop`.

## Phase 5 — Game Compatibility & Mobile Hosts (Next)
- Prioritize missing features based on real games tested in `kilox-desktop`:
  - Persistent disk-backed RMS storage
  - Audio output (MMAPI PCM/MIDI/tone hooks via `kilox-host`)
  - High-impact vendor extensions (Nokia UI, etc.) behind clean optional modules
- Build a clean C/FFI or Rust binding layer in `kilox-host` and bring up Android/iOS host frontends sharing the exact same `kilox-vm` and `kilox-midp` crates.
- Revisit generic single-format save-state/rewind once gameplay is stable.
