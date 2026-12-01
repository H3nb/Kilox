# Kilox Architecture

This document describes **where the codebase is today** and the **target modular architecture** we are migrating toward step by step.

## Design Goals

1. **Host-neutral core:** The VM and MIDP runtime never own OS windows, GPU contexts, audio devices, or platform file pickers. Hosts plug in via explicit traits and events.
2. **Modular scaling:** Adding new MIDP or JSR classes must not require editing the bytecode interpreter or heap core.
3. **Memory safety & hostile-input discipline:** Core crates forbid `unsafe` and validate guest bytecode, archives, bounds, and arithmetic explicitly.
4. **Recoverable state by design (not by boilerplate):** Keep guest-visible state owned by the VM heap/scheduler rather than hidden host pointers, so a single generic snapshot format can be added cleanly later without per-class version explosions.

## Current Workspace Layout (Phase 4 Complete)

```text
kilox/
├── crates/
│   ├── kilox-classfile/   # .class parser, ZIP/JAR reader, JAD/Manifest parser
│   ├── kilox-host/        # Zero-dependency host traits & types (Surface, Presentation,
│   │                      # Key/Pointer input, HttpTransport, PlatformRequestPolicy)
│   ├── kilox-graphics/    # Host-neutral 2D CPU rasterizer, PNG decode, Unifont, Nokia UI graphics
│   ├── kilox-3d/          # Shared fixed-function software rasterizer for M3G and GLES
│   ├── kilox-audio/       # Host-neutral software PCM mixer & rustysynth SF2 MIDI synthesizer
│   └── kilox-desktop/     # Desktop frontend (minifb windowing, cpal audio output, RecordSlot disk saves)
├── src/                   # Root `kilox` crate (VM core + session runtime, re-exporting sub-crates)
│   ├── execution.rs       # Slim module hub (~160 lines) + core VM budget constants
│   ├── execution/         # Modular VM internals:
│   │   ├── classlib.rs    # On-demand loader for embedded `classlib/kilox-classlib.jar`
│   │   ├── natives.rs     # Generic NativeRegistry dispatched via single `Op::NativeCall`
│   │   ├── types.rs       # Error, callback, host, and session service types
│   │   ├── bytecode.rs    # Op, ClassId, ArrayKind, bootstrap/guest package access checks
│   │   ├── class_env.rs   # ClassEnvironment (with bootstrap vs guest boundary), IntProgram
│   │   ├── verify.rs      # Bytecode decoding and CLDC StackMap/type verification
│   │   ├── prepare.rs     # Descriptor parsing, admission checks, IntProgram preparation
│   │   ├── bundle.rs      # Closed-bundle class environment & method linker
│   │   ├── state.rs       # Heap records, frames, monitors, IntMachine, SchedulerMachine
│   │   ├── interpreter.rs # Bytecode execution loop & exception unwinding
│   │   ├── scheduler.rs   # Virtual thread preemption & host service dispatch
│   │   ├── checkpoint/    # Isolated legacy 91-version checkpoint codec & validators (frozen)
│   │   └── tests.rs       # Inline VM unit tests (separated from production modules)
│   ├── class_library/     # Legacy pure-Rust CLDC helpers (superseded for new classes by classlib/)
│   └── session/           # HeadlessSession, MidletRuntime, RMS records, virtual timeline
├── classlib/              # Clean-room CLDC & MIDP pure-Java libraries
│   ├── src/               # Clean-room Java implementations (LayerManager, TiledLayer, Runtime, Date, ...)
│   ├── stubs/             # Compile-time-only stubs matching built-in VM classes (zero JDK rt.jar)
│   └── kilox-classlib.jar # Reproducible 48.0 JAR built by `python tools/build_classlib.py`
├── assets/fonts/          # Bundled GNU Unifont bitmap data & upstream licenses
└── tests/                 # Original Java fixtures and integration tests
```

## Key Architectural Transitions

### 1. Breaking Up the `src/execution.rs` Monolith (Completed in Phase 3)
`src/execution.rs` was reduced from **28,242 lines (1.13 MB)** to a **~160-line module hub**, with core execution split into focused submodules and the legacy checkpoint stack isolated in `src/execution/checkpoint/`.

### 2. From Hardcoded Rust Classes to `classlib/` + `NativeRegistry` (Established in Phase 4)
- **Legacy pattern:** Standard library classes (`Vector`, `Hashtable`, `Sprite`, `StringBuffer`, `RecordEnumeration`, etc.) were hardcoded in Rust via `enum ClassId`, `enum Op`, and manually assembled opcodes.
- **Active pattern (`src/execution/classlib.rs` + `src/execution/natives.rs`):**
  - New pure-Java standard classes are written cleanly in `classlib/src/` and compiled reproducibly into `classlib/kilox-classlib.jar` via `python tools/build_classlib.py` (normal `cargo build`/`cargo test` do not require `javac`).
  - `classlib::collect_needed_classes` loads only transitively referenced classes on demand with bootstrap defining-context privilege (`ClassEnvironment::is_bootstrap_class`), keeping guest apps sandboxed from `java/` and `javax/`.
  - Low-level VM/host hooks declare `native` methods resolved through `natives::NativeId` and executed via one `Op::NativeCall` arm — zero new `ClassId`, `ObjectBody`, or checkpoint versions required.

### 3. Simplifying Checkpoints / Save-States
The prototype accumulated 91 `*_RUNTIME_VERSION` checkpoint constants tied to feature combinations. Going forward:
- No new per-feature checkpoint versions are added.
- Existing checkpoint code will be decoupled from normal feature work and replaced by a single generic VM-state serializer once the core runtime and desktop playback are stable.

### 4. JSR 239 NIO and fixed-function graphics

`java.nio` buffers live in classlib. A buffer view shares its backing storage
and owns its position and limit. Direct buffers expose little-endian guest
storage to the GLES binding through the NIO API.

EGL bindings are tracked per guest thread. EGL surfaces reference a logical
Canvas, GameCanvas, mutable Image, or an Image-backed pbuffer. GLES context
state, client arrays, VBOs, texture levels, and depth attachments live on the
VM heap. Native draw calls translate state into `PipelineState3d` and use the same software
rasterizer as M3G. The rasterizer borrows the logical color and depth
attachments, so they participate in the existing checkpoint format. The
renderer cache decodes texture levels on first use and after updates. GC
evicts entries whose guest storage has been collected, and restore rebuilds
the cache on demand.

Phase D currently supports EGL surface and context setup, clearing, viewport and
scissor, matrix stacks, client vertex arrays, basic lighting, indexed drawing,
VBOs, and RGB/RGBA readback. Two texture units support client and VBO
coordinates, texture matrices, uncompressed image and subimage uploads,
packed 16-bit pixel types, explicit and automatic mipmaps, and basic texture
environments. Compressed textures, framebuffer-to-texture copies, COMBINE
environments, EGL context sharing, and other fixed-function states and
extensions are pending.

### 5. Mascot Capsule Micro3D v3

Micro3D captures primitive submissions and command lists on the Java heap.
`flush()` converts the queued data to the shared 3D pipeline and borrows
the bound LCDUI color surface and guest depth array. The software cache
decodes indexed BMP textures on demand. It shares the same lifetime and
restore behavior as GLES.

This path supports points, lines, triangles, quads, point sprites, parallel
and perspective projection, and the primitive lighting and blend controls.
The bounded MBAC v5 decoder loads textured, single-pattern figures and applies
the bind transforms. Decoded positions and per-corner texture coordinates
live on the Java heap. Authored normal and face material decoding, additional
MBAC layouts, and MTRA actions remain pending.

## Host Boundary Contract

| Layer | Owns | Must Never Own |
| --- | --- | --- |
| `kilox-vm` & `kilox-midp` | Bytecode frames, heap/GC, virtual clock, logical ARGB framebuffer (`Surface`), logical UI state, virtual audio PCM buffers, RMS records | OS windows, GPU textures, native audio handles, OS threads/sockets |
| Host (`kilox-desktop`, future mobile) | Windowing & scaling, keyboard/touch mapping, audio device output, disk persistence for RMS, optional network/platform prompts | Direct mutable pointers into VM internals |

Desktop samples the completed display raster through `HeadlessSession::presented_surface`.
During a Canvas paint this returns the previous completed raster, while the VM continues
to draw to its logical surface. The desktop frame rate sets the cadence of window
updates. Guest clocks advance from elapsed host time, and a guest timer can resume
execution between window updates.

Desktop reports Sony Ericsson K800i system properties by default.
Use `--device generic` to select the original Kilox identity.
The device profile is selected by the host before launch or checkpoint restore.

The guest heap grows as objects are allocated. Hosts supply package and heap
budgets through `MidletLimits`. Desktop uses `large` as its compatibility preset
and can override the object, array, image, and instance-field budgets with the
`--heap-*` options. The `--jar-*` options govern archive input and expansion
independently of the heap. The existing checkpoint format uses the selected
profile to identify its layout and checks restored data against the host budget.
