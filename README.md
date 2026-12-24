# Kilox

[![CI](https://github.com/H3nb/Kilox/actions/workflows/rust.yml/badge.svg)](https://github.com/H3nb/Kilox/actions/workflows/rust.yml)
[Component licenses](docs/licensing.md)
[![Rust MSRV](https://img.shields.io/badge/MSRV-1.95%2B-orange.svg)](Cargo.toml)

**Kilox** is an experimental, clean-room, host-neutral **Java ME (CLDC 1.1 / MIDP 2.0–2.1) virtual machine** written in Rust.

It is architected as a deterministic, memory-safe VM core (`#![forbid(unsafe_code)]` across all core crates) that powers **Desktop, Libretro/RetroArch, CLI, and WebAssembly-ready FFI** frontends from one shared runtime.

---

## Highlights

- **Clean-room CLDC 1.1 & MIDP 2.0–2.1 Runtime:** Dual-tier bytecode engine (compact `HotOp` fast-path + canonical reference interpreter with bit-for-bit parity tests), deterministic mark-sweep GC, virtual clock, thread scheduler, durable RMS, and clean-room Java standard libraries across split `classlib/` profile bundles (`cldc`, `midp`, `shared-3d`).
- **2D & Scalable 3D Graphics:** CPU software renderer by default plus `wgpu` GPU presentation (nearest/linear, CRT shader) and HD 2D/3D rasterization (`--3d-scale 2..16`) supporting **JSR-184 M3G 1.1**, **JSR-239 OpenGL ES 1.1 / EGL**, and **Mascot Capsule Micro3D V3** (full packed MBAC v5 + MTRA v4/v5).
- **Audio & Media (`kilox-audio`):** Buffered mixer with nonblocking callback reads (try_lock) with built-in lossless AOSP SONiVOX GM SoundBank + custom SoundFont SF2 MIDI synthesis (`rustysynth`), real-time `MIDIControl`, WAV/PCM, AMR-NB, MP3, optional AAC, iMelody, SMAF, and JSR-135 tone sequences.
- **Vendor Extensions & Device Profiles:** Configurable profiles (`k800i`, `generic`, `nokia-s40`, `nokia-touch`, `siemens`) including **Nokia UI 1.0–2.0 (non-OS)**, `DirectGraphics`, multi-touch, and gesture recognition.
- **Modern Save/Load State & Developer Workbench:** Atomic binary snapshots (`KiloxEngine::save_state` / `load_state` & Libretro `retro_serialize`), default `egui` + `wgpu` desktop GUI (Library, Player, Save Slots, Dev Console, Heap Inspector / Value Scanner / RAM Watch, Visual Batch Sweep), deterministic TAS replay, `--trace`, `diagnose`, `audit`, and parallel `sweep`.
- **Cross-Platform Embedding:** Owned `'static + Send`, zero-`std::fs` `KiloxEngine` (`kilox-ffi`), ARM64 Android cross-checks, and **Libretro** C ABI core (`kilox-libretro`).

---

See [SDK compatibility](docs/sdk-compatibility.md) for supported versions, migration and the cross-adapter conformance gate.

See the [Swift and C# probes](examples/native-sdk/README.md) for native DLL integration and the iOS verification boundary.

For local Windows x64 and Android ARM64 SDK ZIPs, run `python tools/package_sdk.py` on a clean Windows checkout with [the native toolchains](docs/native-sdk.md). Packages are written under `target/sdk5a/`.

Try the [standalone Rust host](examples/rust-sdk/README.md) with `cargo run --locked --manifest-path examples/rust-sdk/Cargo.toml`. The Android Player will be developed separately. The [ARM64 NativeActivity probe](examples/android-native/README.md) builds a temporary test APK without a Kotlin binding.

## Workspace Architecture (14 Crates)

| Crate / Directory | Role |
| --- | --- |
| `kilox-classfile` | `.class` parser (`v45.3–50.0`), `OwnedPackageArchive`, JAD/Manifest parsing |
| `kilox-host` | Zero-dependency `Send` host traits (`Surface`, `Presentation`, `Renderer3d`, `AudioDecoder`, `RecordStorage`, `HttpTransport`, `DeviceFeedback`, `HostClipboard`) |
| `kilox-graphics` | Logical-resolution 2D CPU rasterizer, PNG/JPEG/GIF decoding, Fira/Unifont 4-bit AA text, Nokia 2D |
| `kilox-3d` | Shared fixed-function software 3D rasterizer (M3G 1.1, GLES 1.1, Mascot Capsule V3) |
| `kilox-audio` | Host-neutral media decoders, buffered PCM resampler/mixer, SF2 MIDI synthesizer |
| `kilox-vm` | Core VM engine: verifier, classloader, heap/GC, dual-path interpreter, scheduler, `NativeRegistry`, snapshot codec |
| `kilox-midp` | MIDP session layer: `HeadlessSession`, `MidletRuntime`, `DeviceProfile`, virtual timeline, pacing, opt-in `fs` RMS |
| [kilox-wasm](crates/kilox-wasm/README.md) | Browser SDK adapter over kilox-ffi |
| [kilox-cabi](crates/kilox-cabi/README.md) | Native ABI 1.1 preview with package inspection, profiles, text, commands and host events |
| `kilox-ffi` | Thin, zero-`std::fs`, `'static + Send` `KiloxEngine` embedding facade (`wasm32`-clean) |
| `kilox-wgpu` | Optional WGSL presentation and scalable HD 2D/3D GPU backend |
| `kilox-desktop` | Interactive `egui` + `wgpu` desktop GUI, CLI runner, `diagnose`, `audit`, and parallel `sweep` |
| `kilox-libretro` | Libretro C ABI v1 core with video, audio, input, RMS, SoundFont, and `retro_serialize` |
| `kilox` (`src/lib.rs`) | Thin root facade re-exporting core workspace crates |
| `classlib/` | Clean-room Java sources built reproducibly into `cldc`, `midp`, and `shared-3d` JARs |

---

## Quick Start

**Prerequisites:** Rust **1.95+** (stable), Python 3 (for rebuilding/verifying `classlib/`), and Java 17 JDK (only required if modifying `classlib/src/`). On Linux, install `libasound2-dev libwayland-dev libx11-dev libxkbcommon-dev pkg-config` for desktop builds.

**Windows.** Build with `cargo build --locked --release -p kilox-desktop` and double-click `target/release/kilox-desktop.exe` to open the Library without a console window. Open a JAR, drop a folder, or use Settings for library folders, SoundFont and the default game profile. Recent games and Library cards show icons from the JAR. The Player toolbar provides playback, checkpoints, disk slots, recording, replay, screenshots and game settings. Changes to resolution, renderer and GPU scale take effect with Apply & Reload. F11 toggles the developer tools.

For an interactive Windows console build, use `cargo build --locked --release -p kilox-desktop --no-default-features --features wgpu --target-dir target/console`. A separate target directory keeps the default GUI executable intact.

```sh
# Launch the interactive desktop GUI (Library + Player + Dev Workbench + Batch Sweep)
cargo run --release -p kilox-desktop

# Run a MIDlet JAR directly from CLI (with optional live VM diagnostics)
cargo run --release -p kilox-desktop -- path/to/game.jar --trace exceptions,probes

# Try bundled clean-room demos immediately
cargo run -p kilox-desktop -- tests/fixtures/lcdui-form-command-48_0.jar
cargo run -p kilox-desktop -- tests/fixtures/classlib-game-48_0.jar --width 4 --height 4 --scale 8

# Launch with GPU presentation (CRT scanlines) or 4x HD 3D rendering (`gui`/`wgpu` enabled by default)
cargo run --release -p kilox-desktop -- path/to/game.jar --renderer gpu --shader crt
cargo run --release -p kilox-desktop -- tests/fixtures/m3g-hd-screen.jar --renderer gpu --3d gpu --3d-scale 4

# Single-command triage bundle (static audit, trace, hotspots, contact sheet)
cargo run --release -p kilox-desktop --no-default-features -- diagnose path/to/game.jar --out-dir triage/

# Record a fixed-step run and fail CI if replay prerequisites, ticks or final frame differ
cargo run --release -p kilox-desktop --no-default-features -- game.jar --no-save --smoke-ticks 120 --record run.krec.json
cargo run --release -p kilox-desktop --no-default-features -- game.jar --no-save --smoke-ticks 120 --replay run.krec.json --replay-strict

# Static API coverage scan & parallel headless batch sweep across a local JAR folder
cargo run --release -p kilox-desktop --no-default-features -- audit path/to/roms -r --out coverage.json
cargo run --release -p kilox-desktop --no-default-features -- sweep path/to/roms -r -j 8 --ticks 120 --clock-ms 1700000000000 --report sweep.json --thumbs thumbs/

# Build the Libretro core library (see crates/kilox-libretro/README.md)
cargo build --locked --release -p kilox-libretro
```

For sweep comparisons, repeat the same --clock-ms and run options with --diff sweep.json. Reports distinguish comparable entries from changed inputs and incomplete evidence, including older reports.

Frontend authors can use the [kilox-ffi MIDI example](crates/kilox-ffi/src/lib.rs) to select a SoundFont before boot. A default engine leaves MIDI synthesis disabled until the host supplies a bank.

Replay v2 seeds the guest clock before construction. Use the same JAR, effective JAD, entry point, device, dimensions, FPS, budget, heap limits, renderer and initial RMS. Initial files are identified by fingerprints. Edit text in the Player replaces the selected LCDUI value. Ordinary text is stored in replay JSON in clear text. Private edits and keypad input with an editable PASSWORD or SENSITIVE field produce an omission marker that makes the recording unplayable. Use the recorded tick count if the MIDlet exited early. Ordinary playback warns on mismatches and accepts v1 with incomplete initial conditions. Strict playback requires headless mode and a v2 reference hash. The diagnose command accepts --replay and defaults to the recorded ticks, dimensions, FPS and budget.

### Runtime Options

- **Device Profiles:** `--device k800i|generic|nokia-s40|nokia-touch|siemens` (default: `k800i`).
- **Renderers:** Defaults to `--renderer software --3d software`. Combining `--renderer gpu --3d gpu` presents the composited HD frame directly without per-frame readbacks; `--3d-scale N` above `1` also enables native HD 2D shapes and text on the resident screen.
- **Embedding & RMS:** `kilox` and `kilox-midp` default to host-supplied `RecordStorage` with zero `std::fs`; enable feature `fs` for disk-backed `RecordSlot`.
- **Libretro guide:** See [crates/kilox-libretro/README.md](crates/kilox-libretro/README.md).

---

## Verification Gate

Local checks and GitHub Actions CI run the exact same single-door script:

```sh
# Quick local iteration (guardrails, fmt, clippy, crate unit tests)
python tools/verify.py --fast

# Full CI-equivalent verification gate
python tools/verify.py --full
```

---

## Documentation

See [docs/README.md](docs/README.md) for the full documentation index:

- [AGENTS.md](AGENTS.md) — Engineering discipline, architectural invariants, and verification gate
- [CONTRIBUTING.md](CONTRIBUTING.md) — Contributor guidelines and clean-room rules
- [SECURITY.md](SECURITY.md) — Security policy and vulnerability reporting
- [docs/architecture.md](docs/architecture.md) — Workspace module map, host boundary contracts, and capability matrix
- [docs/roadmap.md](docs/roadmap.md) — Phased product roadmap
- [docs/benchmarks.md](docs/benchmarks.md) — Reproducible release-mode performance baselines
- [docs/KILOX_AI_EXECUTION_PLAN.md](docs/KILOX_AI_EXECUTION_PLAN.md) — Active task sequence and handoffs
- [docs/licensing.md](docs/licensing.md) — component licenses, clean-room provenance, and dependency audit

---

## Clean-Room Policy & License

Copyright (c) 2026 Hendra Bara'langi'.

Kilox is an independent, clean-room implementation authored from public JVM, CLDC, MIDP, JSR, and vendor specifications. **Never submit copyrighted games/ROMs, proprietary JDK/SDK binaries, or code derived from other Java ME emulators.**

Kilox-authored core and SDK sources use MPL-2.0. The desktop Player uses GPL-3.0-only. Standalone Rust probes in `examples/` use MIT. See [component licensing and bundled assets](docs/licensing.md).
