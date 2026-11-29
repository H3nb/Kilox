# Kilox

Kilox is an experimental, clean-room, host-neutral **Java ME (CLDC 1.1 / MIDP 2.0–2.1) virtual machine** written in Rust (`GPL-3.0-only`).

The goal is a clean, modular VM core that can power **desktop, mobile, and CLI hosts** to run classic feature-phone applications and games.

## Project Status (on `dev`)

- **Core VM & MIDP runtime (functional, currently undergoing modularization):** Parses JAR/JAD packages and `.class` files, verifies legacy CLDC `StackMap` frames, executes typed bytecode with GC and virtual threading, renders offscreen LCDUI/Canvas/Sprite/PNG/Unifont graphics, and supports bounded RMS, HTTP, and media primitives.
- **Desktop runner (`crates/kilox-desktop`):** Opens `.jar` (and optional `.jad`) MIDlets in a native desktop window with scaled nearest-neighbor output, keyboard/softkey/pointer controls, and headless `--smoke-ticks` testing.
- **Next priority:** Split the legacy `src/execution.rs` monolith into a multi-crate Cargo workspace (`kilox-classfile`, `kilox-vm`, `kilox-midp`, `kilox-host`) and transition pure-Java standard libraries to clean-room `classlib/` Java sources.

## Quick Commands

```sh
# Run a MIDlet JAR in the desktop window
cargo run -p kilox-desktop -- path/to/game.jar

# Try a bundled demo fixture immediately (Form + Command)
cargo run -p kilox-desktop -- tests/fixtures/lcdui-form-command-48_0.jar

# Run headless smoke test without opening a window
cargo run -p kilox-desktop -- tests/fixtures/lcdui-form-command-48_0.jar --smoke-ticks 10

# Format & lint check
cargo fmt --all -- --check
cargo clippy --locked -p kilox-desktop --all-targets -- -D warnings

# Focused tests
cargo test --locked -p kilox-desktop
cargo test --locked --test surface_tests --test presentation_tests --test session_tests
```

## Documentation

See [docs/README.md](docs/README.md) for the short documentation index:
- [docs/architecture.md](docs/architecture.md) — Modular architecture & migration target
- [docs/roadmap.md](docs/roadmap.md) — Staged product roadmap
- [docs/licensing.md](docs/licensing.md) — Clean-room & `GPL-3.0-only` boundaries
- [AGENTS.md](AGENTS.md) — Contributor & AI agent guidelines

## License

Original code and documentation in Kilox are licensed under **GPL-3.0-only** ([LICENSE](LICENSE)). Third-party font assets under `assets/fonts/` retain their upstream notices.
