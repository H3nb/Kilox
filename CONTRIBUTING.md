# Contributing to Kilox

Thank you for your interest in contributing to **Kilox**! Because Kilox is a clean-room `GPL-3.0-only` Java ME virtual machine, please follow the rules below before opening an issue or pull request.

## 1. Clean-Room & Licensing Rules (Non-Negotiable)

- **License:** All original code and documentation contributed to Kilox is licensed under **`GPL-3.0-only`** (see [LICENSE](LICENSE) and [docs/licensing.md](docs/licensing.md)).
- **Clean-room engineering only:** Implement features and bug fixes independently from public primary specifications (JVMS, CLDC 1.0/1.1 JSR-139, MIDP 2.0/2.1 JSR-118, JSR-135, JSR-184, JSR-239, Nokia UI SDK docs, HI Corporation Micro3D V3 specs).
- **Prohibited sources:** **Never** copy, translate, or adapt source code, decompilations, or internals from other Java/J2ME VMs or emulators (including KEmulator, FreeJ2ME, MicroEmulator, or JL-Mod Plus).
- **No copyrighted binaries:** Never commit or attach commercial MIDlet JARs/ROMs, proprietary JDK/SDK binaries, or TCK/RI assets to issues, pull requests, or git history. Always reproduce bugs with minimal, original clean-room Java fixtures in `tests/`.

## 2. Engineering Standards

Full architectural guardrails live in [AGENTS.md](AGENTS.md). In brief:

- **Memory safety & panic discipline:** Keep `#![forbid(unsafe_code)]` across all core crates (`kilox-android` and `kilox-libretro` use `#![deny(unsafe_code)]` with per-item `// SAFETY:` comments for FFI/JNI boundaries). Do not introduce `.unwrap()`, `.expect()`, or `panic!()` in production paths.
- **Host-neutral core:** Never introduce `std::fs`, `std::net`, `std::thread`, real wall-clock (`Instant::now` / `SystemTime::now`), or OS window/audio handles into `kilox-vm`, `kilox-midp`, or `kilox-ffi`. Route host capabilities through `Send` traits in `kilox-host`.
- **Standard libraries in `classlib/src/`:** Add new Java ME / JSR / vendor classes as clean-room Java in `classlib/src/` compiled via `python tools/build_classlib.py`, wired to low-level VM hooks via `Op::NativeCall`.
- **Minimal dependencies:** Prefer `std` and existing workspace crates. Any new dependency must be `GPL-3.0-only`-compatible (never `GPL-2.0-only`), justified, and recorded in `Cargo.lock`.
- **Line endings:** Keep Markdown files LF-terminated (`.gitattributes`).

## 3. Branching & Pull Requests

- Target pull requests against `dev` unless explicitly asked to target `main`.
- Keep pull requests focused on a single bug fix or atomic feature increment.
- Include clean-room regression tests verifying observable behavior (pixels, audio, state, or exceptions). Never weaken existing assertions.

## 4. Mandatory Verification Gate

Run these checks locally before opening a pull request:

```sh
# Required whenever classlib/src/ or classlib/stubs/ changes:
python tools/build_classlib.py --check

# Formatting & lint:
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings

# Cross-platform checks:
cargo check --locked --target wasm32-unknown-unknown -p kilox-ffi --no-default-features
cargo check --locked --target aarch64-linux-android -p kilox-android

# Full workspace tests:
cargo test --locked --workspace --no-fail-fast
```
