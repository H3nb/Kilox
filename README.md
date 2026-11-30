# Kilox

Kilox is an experimental, clean-room, host-neutral **Java ME (CLDC 1.1 / MIDP 2.0–2.1) virtual machine** written in Rust (`GPL-3.0-only`).

The goal is a clean, modular VM core that can power **desktop, mobile, and CLI hosts** to run classic feature-phone applications and games.

## Project Status (on `dev`)

- **Core VM & MIDP runtime (modular workspace + `classlib/`):** 5-crate Rust workspace (`kilox-classfile`, `kilox-host`, `kilox-graphics`, `kilox`, `kilox-desktop`) plus clean-room Java `classlib/` loaded on demand via `NativeRegistry` (`LayerManager`, `TiledLayer`, `Runtime`, `Date`, with legacy CLDC/MIDP modules cleanly separated).
- **Desktop runner (`crates/kilox-desktop`):** Opens `.jar` (and optional `.jad`) MIDlets in a native desktop window with scaled nearest-neighbor output, keyboard/softkey/pointer controls, and headless `--smoke-ticks` testing.
- **Next priority:** Expand real-game compatibility (Phase 5) using `classlib/` + `NativeRegistry` guided by real MIDlets (persistent RMS, MMAPI audio, missing CLDC/MIDP/Nokia APIs) and add mobile host adapters on top of `kilox-host`.

## Quick Commands

```sh
# Run a MIDlet JAR in the desktop window
cargo run -p kilox-desktop -- path/to/game.jar

# Run with a new diagnostic log. Press F12 in the window for a thread snapshot.
cargo run -p kilox-desktop -- path/to/game.jar --log kilox-session.log

# Try bundled demos immediately (Form + Command, or TiledLayer + LayerManager)
cargo run -p kilox-desktop -- tests/fixtures/lcdui-form-command-48_0.jar
cargo run -p kilox-desktop -- tests/fixtures/classlib-game-48_0.jar --width 4 --height 4 --scale 8

# Rebuild or verify clean-room Java classlib JAR (only needed after editing classlib/src/)
python tools/build_classlib.py --check

# Format & lint check
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings

# Focused tests
cargo test --locked -p kilox-desktop
cargo test --locked --test classlib_runtime_tests --test surface_tests --test presentation_tests --test session_tests
```

## Documentation

See [docs/README.md](docs/README.md) for the short documentation index:
- [docs/architecture.md](docs/architecture.md) — Modular architecture & migration target
- [docs/roadmap.md](docs/roadmap.md) — Staged product roadmap
- [docs/licensing.md](docs/licensing.md) — Clean-room & `GPL-3.0-only` boundaries
- [AGENTS.md](AGENTS.md) — Contributor & AI agent guidelines

## License

Copyright (c) 2026 Hendra Bara'langi'. Original code and documentation in Kilox are licensed under **GPL-3.0-only** ([LICENSE](LICENSE)). Third-party font assets under `assets/fonts/` retain their upstream notices.
