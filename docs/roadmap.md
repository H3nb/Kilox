# Kilox Roadmap

Development is organized around **concrete, observable milestones** rather than abstract checklists.

## Phase 0 — Repository & Worktree Consolidation (Done)
- Preserve unique WIP from legacy Codex worktrees on local archive branches.
- Remove obsolete worktrees so only one clean workspace remains.
- Consolidate active development on the local `dev` branch while keeping `main` untouched until ready for publication.

## Phase 1 — Documentation & Workflow Reset (Done)
- Archive historical prototyping logs and specs into `docs/archive/`.
- Establish lean, clear living docs and updated [AGENTS.md](../AGENTS.md) rules.

## Phase 2 — Minimal Desktop Runner (`kilox-desktop`) (Current)
- Build a lightweight Windows desktop executable on top of the existing `MidletRuntime`.
- Capabilities:
  - Open a `.jar` (and optional `.jad`) from command-line arguments.
  - Display the emulated logical screen scaled cleanly in a native window.
  - Map desktop keyboard keys (arrows, Enter/Space, `0`–`9`, `*`/`#`, softkeys `Q`/`E`, pause `P`) and mouse clicks to MIDP key/pointer/command events.
  - Print clear diagnostics in the console when a MIDlet requests an unimplemented API or hits a fault.
- Acceptance: Launch and visually interact with bundled Canvas/Form/Sprite MIDlet fixtures on Windows.

## Phase 3 — Modular Refactor & Cargo Workspace
- Split `src/execution.rs` (28k+ lines) into cohesive submodules (< 800 lines each) with existing tests green.
- Decouple and retire the 91-version checkpoint matrix so new features do not carry serialization boilerplate.
- Reorganize into multi-crate workspace: `kilox-classfile`, `kilox-vm`, `kilox-midp`, `kilox-host`, `kilox-desktop`.

## Phase 4 — Scalable Runtime: Generic `ClassLoader` + `classlib/` + `NativeRegistry`
- Replace hardcoded `ClassId`/`Op` class dispatch with dynamic `ClassDef` loading and a `(class, method, desc) -> NativeFn` registry.
- Introduce `classlib/` for clean-room Java implementations of CLDC/MIDP classes.
- Implement high-impact missing classes directly in `classlib/` (e.g. `TiledLayer`, `LayerManager`, `TextBox`, `Date`/`Calendar`), and progressively migrate heavy legacy Rust bindings (`Vector`, `Hashtable`, `Stack`, `Sprite`, etc.).

## Phase 5 — Game Compatibility & Mobile Hosts
- Prioritize missing features based on real games tested in `kilox-desktop`:
  - Persistent disk-backed RMS storage
  - Audio output (MMAPI PCM/MIDI/tone hooks via `kilox-host`)
  - High-impact vendor extensions (Nokia UI, etc.) behind clean optional modules
- Build a clean C/FFI or Rust binding layer in `kilox-host` and bring up Android/iOS host frontends sharing the exact same `kilox-vm` and `kilox-midp` crates.
- Revisit generic single-format save-state/rewind once gameplay is stable.
