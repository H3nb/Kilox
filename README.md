# Kilox

Kilox is an experimental, clean-room, host-neutral **Java ME (CLDC 1.1 / MIDP 2.0–2.1) virtual machine** written in Rust (`GPL-3.0-only`).

The goal is a clean, high-performance, modular VM core that can power **desktop, mobile (Android/iOS), Web, and CLI hosts**—both first-party and community-built—to run classic feature-phone applications and games.

## Project Status (on `dev`)

- **Core VM & MIDP runtime (13-crate Rust workspace + `classlib/`):** `kilox-classfile`, `kilox-host`, `kilox-graphics`, `kilox-3d`, `kilox-audio`, `kilox-vm`, `kilox-midp`, `kilox-ffi`, `kilox-desktop`, `kilox-wgpu`, `kilox-android`, `kilox-libretro`, and thin root facade `kilox`, paired with 243 clean-room Java classes and interfaces in `classlib/src/` (including CLDC `StringBuffer`, `java.io` streams, `Random`/`Vector`/`Stack`/`Hashtable`, MIDP `Timer`, `RecordEnumeration`, high-level LCDUI widgets, `Layer`/`Sprite`/`TiledLayer`/`LayerManager`, M3G 1.1, OpenGL ES 1.1/EGL, Mascot Capsule v3, Nokia UI 1.1, and JSR extensions).
- **Desktop app (`crates/kilox-desktop`) & FFI facade (`crates/kilox-ffi`):** Desktop defaults to an interactive `egui` + `wgpu` GUI (Library launcher, Player with virtual keypad/softkeys, save-state slots, speed control, live Dev Console/Threads/RMS Inspector, and visual parallel Batch Sweep) while keeping direct CLI launch (`--smoke-ticks`, `--console`, `--dump-png`/`--dump-ppm`), `kilox-desktop sweep` parallel headless testing, and `--no-default-features` lean CLI builds; `kilox-ffi` exposes a `'static + Send`, zero-`std::fs` `KiloxEngine` ready for Android/iOS/WASM hosts.
- **Android embedding demo:** The bundled clean-room MIDlets exercise the JNI binding, CPU display and optional Vulkan HD rendering, touch and keypad input, app-private RMS, and streaming PCM. [Build and test the Android app](android/README.md).
- **Active priorities.** Follow the [AI execution plan](docs/KILOX_AI_EXECUTION_PLAN.md) for task order and the [audit execution plan](docs/AUDIT_EXECUTION_PLAN.md) for findings, acceptance criteria, and closure evidence.

## Quick Commands

```sh
# Launch the interactive desktop GUI (Library + Player + Dev Workbench + Batch Sweep)
cargo run -p kilox-desktop

# Run a MIDlet JAR directly from CLI (add --console and/or --trace all for live VM diagnostics)
cargo run -p kilox-desktop -- path/to/game.jar --trace exceptions,probes

# Run a single-command AI/dev triage bundle (static API audit, VM trace, hotspots, contact sheet, optional --replay)
cargo run --release -p kilox-desktop --no-default-features -- diagnose path/to/game.jar --out-dir triage/

# Scan a folder of JARs for static API usage & top missing JSR/vendor classes (zero execution)
cargo run --release -p kilox-desktop --no-default-features -- audit path/to/roms -r --out coverage.json

# Run parallel headless batch testing across a folder of JARs with JSON report & thumbnails
cargo run --release -p kilox-desktop --no-default-features -- sweep path/to/roms -r -j 8 --ticks 120 --report sweep.json --thumbs thumbs/

# Build the experimental Libretro core library
cargo build --locked --release -p kilox-libretro

# Opt in to a resizable GPU window with CRT scanlines
cargo run -p kilox-desktop --features wgpu -- path/to/game.jar --renderer gpu --shader crt

# Try 4x internal screen rendering in a release build
cargo run --locked --release -p kilox-desktop --features wgpu -- tests/fixtures/m3g-hd-screen.jar --renderer gpu --3d gpu --3d-scale 4

# Run with a diagnostic log (press F12 in the window for a thread snapshot)
cargo run -p kilox-desktop -- path/to/game.jar --log kilox-session.log

# Try bundled demos immediately (Form + Command, or TiledLayer + LayerManager)
cargo run -p kilox-desktop -- tests/fixtures/lcdui-form-command-48_0.jar
cargo run -p kilox-desktop -- tests/fixtures/classlib-game-48_0.jar --width 4 --height 4 --scale 8

# Rebuild or verify clean-room Java classlib JAR (required after editing classlib/src/)
python tools/build_classlib.py --check

# Format & lint check
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings

# Focused tests
cargo test --locked -p kilox-host -p kilox-graphics -p kilox-3d -p kilox-audio -p kilox-desktop
cargo test --locked --test classlib_runtime_tests --test surface_tests --test presentation_tests --test session_tests
```

Desktop defaults to `--renderer software` and `--3d software`. `--renderer gpu` selects GPU presentation and supports `--filter nearest|linear` and `--shader none|crt`. GPU presentation letterboxes completed frames and maps mouse and touch input to guest coordinates. Combining `--renderer gpu --3d gpu` presents the composited HD frame directly, with logical CPU pixels resolved on demand. With both GPU options active, `--3d-scale N` above 1 also enables native HD shapes and text on the resident screen. `--3d gpu` independently selects GPU 3D and works with either window renderer or `--smoke-ticks`. The integer scale defaults to 1. The adapter's dimension limit and 64 MiB per color/depth attachment set determine the maximum. Offscreen images, guest input and `--dump-ppm` use logical pixels. Desktop uses software for immediate Mascot Capsule draws into CPU-owned images to avoid a synchronous GPU transfer per draw.

Rust embedders can attach their own `RecordStorage` with the default features of `kilox` or `kilox-midp`. Enable the `fs` feature to use the filesystem-backed `RecordSlot` API. Desktop enables that feature for its RMS saves.

Desktop accepts `--device k800i|generic|nokia-s40|nokia-touch|siemens`. The profile selects guest identity and input capabilities independently of the logical display size.

The experimental Libretro core runs MIDlet JARs in RetroArch. [Build and install the core, configure input, and locate SoundFonts and RMS saves](crates/kilox-libretro/README.md).

## Documentation

See [docs/README.md](docs/README.md) for the documentation index:
- [AGENTS.md](AGENTS.md) — Contributor & AI agent guidelines
- [docs/architecture.md](docs/architecture.md) — Current workspace architecture & migration target
- [docs/roadmap.md](docs/roadmap.md) — Staged product roadmap
- [docs/KILOX_AI_EXECUTION_PLAN.md](docs/KILOX_AI_EXECUTION_PLAN.md) — Task order and implementation handoffs
- [docs/AUDIT_EXECUTION_PLAN.md](docs/AUDIT_EXECUTION_PLAN.md) — Audit findings and closure evidence
- [docs/licensing.md](docs/licensing.md) — Clean-room & `GPL-3.0-only` boundaries

## License

Copyright (c) 2026 Hendra Bara'langi'. Original code and documentation in Kilox are licensed under **GPL-3.0-only** ([LICENSE](LICENSE)). Third-party font assets under `assets/fonts/` retain their upstream notices.
