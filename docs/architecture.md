# Kilox Architecture

This document describes **where the codebase is today** and the **target modular architecture** we are migrating toward step by step.

## Design Goals

1. **Host-neutral core:** The VM and MIDP runtime never own OS windows, GPU contexts, audio devices, or platform file pickers. Hosts plug in via explicit traits and events.
2. **Modular scaling:** Adding new MIDP or JSR classes must not require editing the bytecode interpreter or heap core.
3. **Memory safety & hostile-input discipline:** Core crates forbid `unsafe` and validate guest bytecode, archives, bounds, and arithmetic explicitly.
4. **Recoverable state by design (not by boilerplate):** Keep guest-visible state owned by the VM heap/scheduler rather than hidden host pointers, so a single generic snapshot format can be added cleanly later without per-class version explosions.

## Target Workspace Layout

```text
kilox/
├── crates/
│   ├── kilox-classfile/   # .class parser, ZIP/JAR reader, JAD/Manifest parser
│   ├── kilox-vm/          # Generic ClassLoader, CLDC StackMap verifier, interpreter,
│   │                      # heap/GC, virtual threads/monitors, NativeRegistry
│   ├── kilox-midp/        # Native hooks & state for CLDC/MIDP (LCDUI, Graphics,
│   │                      # PNG, Unifont, RMS, Media, GCF, Nokia UI)
│   ├── kilox-host/        # Host traits (framebuffer, input, audio, storage, net, clock)
│   │                      # and future C/FFI boundary for Android/iOS
│   └── kilox-desktop/     # Minimal desktop frontend (Windows/Linux/macOS)
├── classlib/              # Clean-room CLDC & MIDP pure-Java libraries (.java -> .class)
├── assets/fonts/          # Bundled GNU Unifont bitmap data & upstream licenses
└── tests/                 # Original Java fixtures and integration tests
```

## Key Architectural Transitions from Legacy Prototype

### 1. Breaking Up the `src/execution.rs` Monolith
The initial prototype grew into a single crate where `src/execution.rs` exceeded 28,000 lines. During Phase 3, `src/execution.rs` is split mechanically (keeping tests green at each step) into small, cohesive modules (`loader`, `verifier`, `interpreter`, `heap`, `scheduler`, `checkpoint`) before extracting workspace crates.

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
