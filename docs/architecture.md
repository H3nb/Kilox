# Kilox Architecture

This document describes **where the codebase is today** and the **target modular architecture** we are migrating toward step by step.

## Design Goals

1. **Host-neutral core:** The VM and MIDP runtime never own OS windows, GPU contexts, audio devices, or platform file pickers. Hosts plug in via explicit traits and events.
2. **Modular scaling:** Adding new MIDP or JSR classes must not require editing the bytecode interpreter or heap core.
3. **Memory safety & hostile-input discipline:** Core crates forbid `unsafe` and validate guest bytecode, archives, bounds, and arithmetic explicitly.
4. **Recoverable state by design (not by boilerplate):** Keep guest-visible state owned by the VM heap/scheduler rather than hidden host pointers, so a single generic snapshot format can be added cleanly later without per-class version explosions.

## Current Workspace Layout (Phase 3 Complete)

```text
kilox/
├── crates/
│   ├── kilox-classfile/   # .class parser, ZIP/JAR reader, JAD/Manifest parser
│   ├── kilox-host/        # Zero-dependency host traits & types (Surface, Presentation,
│   │                      # Key/Pointer input, HttpTransport, PlatformRequestPolicy)
│   ├── kilox-graphics/    # Host-neutral 2D CPU rasterizer, PNG decode, Unifont, Nokia UI graphics
│   └── kilox-desktop/     # Minimal desktop frontend (Windows/Linux/macOS via minifb)
├── src/                   # Root `kilox` crate (VM core + session runtime, re-exporting sub-crates)
│   ├── execution.rs       # Slim module hub (~160 lines) + core VM budget constants
│   ├── execution/         # Modular VM internals:
│   │   ├── types.rs       # Error, callback, host, and session service types
│   │   ├── bytecode.rs    # Op, ClassId, ArrayKind, access checks
│   │   ├── class_env.rs   # ClassEnvironment, MethodProgram, IntProgram definitions
│   │   ├── verify.rs      # Bytecode decoding and CLDC StackMap/type verification
│   │   ├── prepare.rs     # Descriptor parsing, admission checks, IntProgram preparation
│   │   ├── bundle.rs      # Closed-bundle class environment & method linker
│   │   ├── state.rs       # Heap records, frames, monitors, IntMachine, SchedulerMachine
│   │   ├── interpreter.rs # Bytecode execution loop & exception unwinding
│   │   ├── scheduler.rs   # Virtual thread preemption & host service dispatch
│   │   ├── checkpoint/    # Isolated legacy 91-version checkpoint codec & validators (frozen)
│   │   └── tests.rs       # Inline VM unit tests (separated from production modules)
│   ├── class_library/     # Legacy pure-Rust CLDC helpers (to be superseded by classlib/)
│   └── session/           # HeadlessSession, MidletRuntime, RMS records, virtual timeline
├── classlib/              # (Phase 4) Clean-room CLDC & MIDP pure-Java libraries (.java -> .class)
├── assets/fonts/          # Bundled GNU Unifont bitmap data & upstream licenses
└── tests/                 # Original Java fixtures and integration tests
```

## Key Architectural Transitions

### 1. Breaking Up the `src/execution.rs` Monolith (Completed in Phase 3)
`src/execution.rs` was reduced from **28,242 lines (1.13 MB)** to a **~160-line module hub**, with core execution split into focused submodules (`types`, `bytecode`, `class_env`, `verify`, `prepare`, `bundle`, `state`, `interpreter`, `scheduler`, `tests`) and the legacy checkpoint stack isolated in `src/execution/checkpoint/`. Further splitting of `interpreter.rs`, `verify.rs`, and extracting `kilox-vm` / `kilox-midp` happens naturally alongside Phase 4.

### 2. From Hardcoded Rust Classes to `classlib/` + `NativeRegistry`
- **Legacy pattern:** Standard library classes (`Vector`, `Hashtable`, `Sprite`, `StringBuffer`, `RecordEnumeration`, etc.) were hardcoded in Rust via `enum ClassId`, `enum Op`, and manually assembled opcodes.
- **Target pattern:**
  - `kilox-vm` treats all classes uniformly through a dynamic `ClassLoader` (`ClassDef`).
  - Only genuinely low-level or host-facing methods register Rust implementations in a `NativeRegistry` keyed by `(class_name, method_name, descriptor)`.
  - Pure-Java standard classes live in `classlib/` as clean-room `.java` source compiled to bytecode and loaded like ordinary classes.

### 3. Simplifying Checkpoints / Save-States
The prototype accumulated 91 `*_RUNTIME_VERSION` checkpoint constants tied to feature combinations. Going forward:
- No new per-feature checkpoint versions are added.
- Existing checkpoint code will be decoupled from normal feature work and replaced by a single generic VM-state serializer once the core runtime and desktop playback are stable.

## Host Boundary Contract

| Layer | Owns | Must Never Own |
| --- | --- | --- |
| `kilox-vm` & `kilox-midp` | Bytecode frames, heap/GC, virtual clock, logical ARGB framebuffer (`Surface`), logical UI state, virtual audio PCM buffers, RMS records | OS windows, GPU textures, native audio handles, OS threads/sockets |
| Host (`kilox-desktop`, future mobile) | Windowing & scaling, keyboard/touch mapping, audio device output, disk persistence for RMS, optional network/platform prompts | Direct mutable pointers into VM internals |
