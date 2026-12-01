# Kilox Architecture

This document is the single source of truth for **where Kilox is today** (actual 7-crate layout and known technical debt) and **where it is heading** (target modular & cross-platform architecture).

## Design Principles

1. **Host-neutral, logical-resolution core:** The VM and MIDP runtime operate strictly in logical display coordinates (e.g., 240×320) and never own OS windows, GPU contexts, audio devices, or OS file handles. Hosts plug in via `kilox-host` traits and handle upscaling, HD 2D/3D rasterization, audio output, and storage.
2. **Modular scaling via `classlib/` + `NativeRegistry`:** Standard Java ME, JSR, and vendor classes live as clean-room Java in `classlib/src/` and call Rust only through `Op::NativeCall(NativeId)`—never by adding hardcoded `ClassId`/`Op` variants to the VM core.
3. **Memory safety & hostile-input discipline:** All 7 crates enforce `#![forbid(unsafe_code)]` and validate untrusted JARs, bytecode, descriptors, bounds, and arithmetic explicitly.
4. **Embeddable across platforms:** Public runtime types are moving to `'static + Send` (owned `Arc<[u8]>`, `Send` host traits, `#[non_exhaustive]` public enums) so third-party Rust, Kotlin/Android (UniFFI), Swift/iOS (UniFFI), C, and WebAssembly frontends can embed Kilox cleanly.
5. **Determinism & virtual time by design:** All observable guest state lives inside VM structs, derived render caches are rebuildable from heap state, and all guest clocks flow from a single host-driven virtual timeline—keeping future save/load state, rewind, speedhack, and memory inspection straightforward without speculative scaffolding today.

## Current Workspace Layout (7 Crates)

```text
kilox/
├── crates/
│   ├── kilox-classfile/   # .class parser (v45.3–50.0), ZIP/JAR reader, JAD/Manifest parser (0 OS deps)
│   ├── kilox-host/        # Zero-dependency host traits & contracts (Surface, Presentation,
│   │                      # Key/Pointer input, HttpTransport, PlatformRequestPolicy, Renderer3d)
│   ├── kilox-graphics/    # Host-neutral 2D CPU rasterizer, PNG/JPEG/GIF decode, Unifont, Nokia 2D
│   ├── kilox-3d/          # Shared fixed-function software 3D rasterizer (M3G, GLES, Mascot Capsule)
│   ├── kilox-audio/       # Host-neutral PCM resampler/mixer & rustysynth SF2 MIDI synthesizer
│   └── kilox-desktop/     # Desktop frontend (minifb windowing, cpal audio, disk RMS saves)
├── src/                   # Root `kilox` crate (currently combines VM core + MIDP runtime)
│   ├── lib.rs             # Crate facade re-exporting sub-crates + execution/session modules
│   ├── execution.rs       # Slim module hub (~173 lines) + VM budget constants
│   ├── execution/
│   │   ├── interpreter.rs # Full bytecode slow-path interpreter & exception unwinding
│   │   ├── hot_loop.rs    # Register-hoisted fast-path loop over compact 8-byte HotOp streams
│   │   ├── hot_ops.rs     # Op -> HotOp lowering & peephole superinstructions
│   │   ├── state.rs       # Heap records, frames, monitors, IntMachine, SchedulerMachine
│   │   ├── gc.rs          # Pre-flight deterministic mark-sweep GC (`allocation_need`)
│   │   ├── verify.rs      # Bytecode decoder & CLDC StackMap / Java 6 StackMapTable verifier
│   │   ├── prepare.rs     # Descriptor parsing, admission checks, IntProgram preparation
│   │   ├── bundle.rs      # Closed-bundle class environment & method linker
│   │   ├── scheduler.rs   # Virtual thread preemption, monitor queues & host dispatch
│   │   ├── classlib.rs    # On-demand bootstrap loader for `classlib/kilox-classlib.jar`
│   │   ├── natives.rs     # Generic NativeRegistry (`Op::NativeCall`) + gles/m3g/mascot/nokia
│   │   ├── checkpoint/    # Frozen legacy 91-version checkpoint stack (scheduled for feature-gating)
│   │   └── ...            # Legacy hardcoded CLDC/MIDP modules (being migrated to classlib/)
│   └── session/           # HeadlessSession, MidletRuntime, RMS records, virtual timeline, DeviceProfile
├── classlib/              # Clean-room Java libraries (193 classes in src/, 57 compile-only stubs/)
│   └── kilox-classlib.jar # Reproducible 48.0 JAR built via `python tools/build_classlib.py`
├── assets/fonts/          # Bundled GNU Unifont bitmap data & upstream licenses
└── tests/                 # Integration tests & clean-room Java fixtures
```

## Known Technical Debt (Tracked in `docs/AUDIT_EXECUTION_PLAN.md`)

1. **Root crate monolith:** `src/execution/` (~82.5k LOC) still combines VM internals and MIDP/LCDUI runtime, slowing incremental builds. Target: split into `crates/kilox-vm` and `crates/kilox-midp`.
2. **Legacy checkpoint coupling:** Although `src/execution/checkpoint/` is frozen, 160+ checkpoint references remain in production modules (`ui.rs`, `session.rs`, `form.rs`, etc.). Target: isolate behind `#[cfg(feature = "legacy-checkpoint")]`.
3. **FFI / embedding blockers:** `MidletRuntime<'a>` and `HeadlessSession<'a>` still borrow `&'a [u8]` JAR bytes, `kilox-host` traits lack `+ Send` and `#[non_exhaustive]`, and `src/session/record_slot.rs` holds the sole remaining `std::fs` call in the core. Target: owned `Arc<[u8]>`, `RecordStorage` host trait, and `crates/kilox-ffi`.
4. **3D backend consistency:** M3G uses `Box<dyn Renderer3d>`, whereas GLES and Mascot Capsule still hardcode `kilox_3d::SoftwareRenderer3d`. Target: unify all 3D APIs on a single host-injectable `Box<dyn Renderer3d + Send>`.

## Host Boundary Contract

| Layer | Owns | Must Never Own |
| --- | --- | --- |
| Core (`kilox-vm` + `kilox-midp`, currently root `kilox`) | Bytecode frames, deterministic heap/GC, virtual clock, logical ARGB `Surface`, logical UI state, virtual audio PCM/MIDI streams, RMS record bytes | OS windows, GPU handles, native audio devices, OS threads/sockets, OS file handles (`std::fs`), real wall-clock calls (`Instant::now`) |
| Host (`kilox-desktop`, Android/iOS via `kilox-ffi`, Web/WASM) | Windowing, upscaling & HD 2D/3D GPU rendering, keyboard/touch/orientation mapping, audio output device, durable RMS storage (`RecordStorage`), HTTP/platform prompts, speedhack/rewind orchestration | Direct mutable pointers into VM heap internals |

### Presentation, Limits & 3D State Ownership
- **Tear-free display sampling:** Hosts sample completed frames via `HeadlessSession::presented_surface()`; while a `Canvas.paint()` is in progress, it returns the last completed raster.
- **Host-supplied budgets:** Hosts configure archive (`--jar-*`) and heap (`--heap` / `--heap-*`) ceilings independently via `MidletLimits` (desktop defaults to `large`).
- **3D heap ownership:** M3G 1.1, JSR-239 EGL/GLES 1.1 (`java.nio`), and Mascot Capsule Micro3D v3 (primitives, command lists, bounded MBAC v5 figures) keep all guest textures, buffers, and depth attachments on the VM heap; `kilox-3d` texture caches are derived and rebuildable on demand.

### Device Profiles & Capability Advertising
- Hosts select a `DeviceProfile` before launch (desktop defaults to `SonyEricssonK800i`; `--device generic` selects the generic identity).
- System properties (`microedition.m3g.version`, `microedition.media.version`, `com.nokia.mid.ui.version`, etc.) must accurately reflect implemented capabilities for the selected profile—never advertise touch-only or stubbed APIs on keypad profiles.
