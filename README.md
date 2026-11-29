# Kilox

Kilox is an experimental, clean-room, host-neutral **Java ME (CLDC 1.1 / MIDP 2.0–2.1) virtual machine** written in Rust (`GPL-3.0-only`).

The goal is a clean, modular VM core that can power **desktop, mobile, and CLI hosts** to run classic feature-phone applications and games.

## Project Status (on `dev`)

- **Core VM & MIDP runtime (functional, currently undergoing modularization):** Parses JAR/JAD packages and `.class` files, verifies legacy CLDC `StackMap` frames, executes typed bytecode with GC and virtual threading, renders offscreen LCDUI/Canvas/Sprite/PNG/Unifont graphics, and supports bounded RMS, HTTP, and media primitives.
- **Current priority:** Ship a minimal Windows desktop runner (`kilox-desktop`) so MIDlets can be opened and played visually, then split the legacy `src/execution.rs` monolith into a multi-crate Cargo workspace and transition pure-Java standard libraries to clean-room `classlib/` Java sources.

## Quick Commands

```sh
# Format check
cargo fmt --all -- --check

# Focused tests
cargo test --locked --test surface_tests --test presentation_tests --test session_tests

# Full validation
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

## Documentation

See [docs/README.md](docs/README.md) for the short documentation index:
- [docs/architecture.md](docs/architecture.md) — Modular architecture & migration target
- [docs/roadmap.md](docs/roadmap.md) — Staged product roadmap
- [docs/licensing.md](docs/licensing.md) — Clean-room & `GPL-3.0-only` boundaries
- [AGENTS.md](AGENTS.md) — Contributor & AI agent guidelines

## License

Original code and documentation in Kilox are licensed under **GPL-3.0-only** ([LICENSE](LICENSE)). Third-party font assets under `assets/fonts/` retain their upstream notices.
