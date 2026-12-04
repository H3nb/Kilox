# Kilox

Kilox is an experimental, clean-room, host-neutral **Java ME (CLDC 1.1 / MIDP 2.0–2.1) virtual machine** written in Rust (`GPL-3.0-only`).

The goal is a clean, high-performance, modular VM core that can power **desktop, mobile (Android/iOS), Web, and CLI hosts**—both first-party and community-built—to run classic feature-phone applications and games.

## Project Status (on `dev`)

- **Core VM & MIDP runtime (13-crate Rust workspace + `classlib/`):** `kilox-classfile`, `kilox-host`, `kilox-graphics`, `kilox-3d`, `kilox-audio`, `kilox-vm`, `kilox-midp`, `kilox-ffi`, `kilox-desktop`, `kilox-wgpu`, `kilox-android`, `kilox-libretro`, and thin root facade `kilox`, paired with 215 clean-room Java classes and interfaces in `classlib/src/` (including CLDC `Random`/`Vector`/`Stack`/`Hashtable`, MIDP `Layer`/`Sprite`/`TiledLayer`/`LayerManager`, M3G 1.1, OpenGL ES 1.1/EGL, Mascot Capsule v3, Nokia UI 1.1, and JSR extensions).
- **Desktop runner (`crates/kilox-desktop`) & FFI facade (`crates/kilox-ffi`):** Desktop runner opens `.jar`/`.jad` MIDlets with scaled output, keyboard/softkey/pointer controls, disk RMS saves, `cpal` + SF2 MIDI/PCM audio, and `--smoke-ticks` diagnostics; `kilox-ffi` exposes a `'static + Send`, zero-`std::fs` `KiloxEngine` ready for Android/iOS/WASM hosts.
- **Android embedding demo:** The bundled clean-room MIDlets exercise the JNI binding, CPU display and optional Vulkan HD rendering, touch and keypad input, app-private RMS, and streaming PCM. [Build and test the Android app](android/README.md).
- **Active priorities.** Follow the [AI execution plan](docs/KILOX_AI_EXECUTION_PLAN.md) for task order and the [audit execution plan](docs/AUDIT_EXECUTION_PLAN.md) for findings, acceptance criteria, and closure evidence.

## Quick Commands

```sh
# Run a MIDlet JAR in the desktop window
cargo run -p kilox-desktop -- path/to/game.jar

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

The experimental Libretro core loads MIDlet JARs. Core Options default to Sony Ericsson K800i, 240×320, `en-US`, and 250,000 instructions per frame. Reopen content to apply profile, resolution, or locale changes. The frame budget changes live.

RetroPad D-pad sends navigation, A sends Fire, and Y/B send left/right softkeys. X, L, R, Start, Select, L2, L3 and R3 send `5`, `4`, `6`, `0`, `#`, `*`, `1` and `9`. Hold R2 for the full numeric keypad. In this layer D-pad up/left/right/down send `2`/`4`/`6`/`8`, A/B/Y send `3`/`7`/`9`, and L sends `1`. X, Start, Select and L2 keep their assignments. The primary pointer maps to the guest screen.

Libretro saves RMS under `<save_dir>/kilox/<package_sha256>.rms` when the frontend supplies a save directory. Without one, RMS lasts for the current session. Place an SF2 in `<system_dir>/kilox/soundfont.sf2` or `<system_dir>/default.sf2` for MIDI synthesis. Kilox tries them in that order and logs when MIDI is muted. PCM and tones remain available.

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
