# Kilox — Contributor & AI Agent Guidelines

Kilox is an independent, clean-room, host-neutral Java ME (CLDC 1.1 / MIDP 2.0–2.1) virtual machine in Rust, designed to stay modular so desktop, mobile, and CLI hosts can be built on top of the same core.

Start with this file and only the specific document in [docs/README.md](docs/README.md) relevant to your task. **Do not read `docs/archive/`** unless explicitly investigating historical context.

## Mandatory Rules (Non-Negotiable)

1. **Clean-room & `GPL-3.0-only`:** All authored code is `GPL-3.0-only` and written independently from public JVM/CLDC/MIDP specifications and original reasoning. **Never** read, copy, translate, or adapt source code, decompilations, or internals from other VMs/emulators (including KEmulator, FreeJ2ME, MicroEmulator, or JL-Mod Plus). Never commit copyrighted games, proprietary JDK/SDK binaries, or TCK/RI assets.
2. **Memory safety in VM core:** Keep `#![forbid(unsafe_code)]` in the core VM and runtime libraries. Validate untrusted guest inputs (JARs, class files, descriptors, array bounds, arithmetic) explicitly.
3. **Dependencies:** Prefer the Rust standard library. Before adding a new crate, verify it is genuinely needed and has `GPL-3.0-only`-compatible transitive licenses (MIT, Apache-2.0, Zlib, BSD, etc.; avoid `GPL-2.0-only`). Preserve `Cargo.lock`.
4. **Publication boundary:** Keep active work on the local `dev` branch. Do **not** merge into `main`, push to GitHub, or publish releases without explicit user approval.

## Architecture & Modularity Guardrails

- **No god files:** Keep Rust source files small and focused (target **< 600–800 lines** per file; refactor/split before adding substantial code to an oversized file such as legacy `src/execution.rs`).
- **One direction of dependencies:** Keep VM execution (`kilox-vm`), Java ME runtime (`kilox-midp`), host contracts (`kilox-host`), and platform frontends (`kilox-desktop`, future mobile hosts) cleanly separated. OS windows, GPU handles, audio streams, and file handles stay in the host layer.
- **No more hardcoded pure-Java libraries in VM internals:** The target direction is a generic `ClassLoader` + `NativeRegistry` in Rust paired with clean-room Java source in `classlib/`. Avoid adding new hardcoded `ClassId`/`Op` variants for pure-Java library classes once the generic loader is in place.
- **No checkpoint version explosion:** Do **not** add new `*_RUNTIME_VERSION` checkpoint constants or per-feature save-state encodings. Keep guest state owned by the VM so a single generic serializer can be built cleanly once gameplay is working.

## Workflow & Token Discipline

- **Single working branch:** Work directly on `dev` inside this workspace. **Do not create extra Git worktrees** unless the user explicitly asks for parallel work.
- **No diary commits:** Do not create commits whose only purpose is appending status logs to Markdown files. Update `docs/` only when an architecture contract, milestone, or build command actually changes.
- **Deliver observable progress:** Prefer small, end-to-end usable increments over speculative frameworks or endless micro-patches.
- **Focused verification:** Run targeted `cargo fmt --check`, `cargo clippy`, and relevant `cargo test` commands for modified modules rather than rebuilding all targets unnecessarily on every minor edit.
- **Escalate big decisions:** Ask the user before major architectural pivots, destructive Git actions, adding new external crates, or changing licensing/public repo state.
