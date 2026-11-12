# Kilox

**Kilox is an experimental, independent Java ME VM written in Rust** — investigating whether a VM that owns its execution state can support reliable checkpoint/restore and eventually rewind. Intended as a possible *optional* engine for JL-Mod Plus, **not** a replacement for its existing Android runtime.

> **Current status — G1 and bounded WP02 execution experiments (partial G2), plus local WP03/WP04 feasibility.** G1 reads bounded CLDC-era class structures. WP02 validates and steps a restricted integer `()I` / `(I)I` subset, plus local-only Object/Throwable identity, explicit non-null Throwable propagation, and one guest-state graph with VM-owned object identity, guest fields and per-machine statics. W14 proves a bounded core-state restore in a new process; W15 extends the local v2 image with one synthetic, pure host request and a separate active-resource refusal policy. These experiments are **not** full class-file/CLDC verification, a general bytecode interpreter, a general-purpose object heap, general exception semantics, a MIDlet runtime, accepted G3/G3H completion, or rewind. No Java ME compatibility or TCK certification is claimed.

## Research goals and gates

1. Validate class input against version-specific CLDC 1.1 requirements, including correct distinction between parsing and verification.
2. Implement a small bytecode interpreter with VM-owned frames and observable specification-correct results.
3. Prove a bounded, versioned snapshot can reconstruct VM-owned heap, PC, frames and class state in a **new process**, with the old process terminated.
4. Extend proof to virtual threads, monitors, timers, and explicit host callbacks without guessing at unsnapshotable resources.
5. Deliver declared MIDP 1.0–2.1 compatibility in phases, keeping foundations suitable for later MIDP 3.0 on CLDC; evaluate Android hosting after evidence. See the [profile evolution study](docs/profile-evolution.md).

A **VM core snapshot is not a complete game save state**: display, audio, I/O, host resources, and external time must be reconciled separately. Failure of the proof is an acceptable research outcome; we will not paper it over with compatibility patches or overbuilt frameworks.

## Project identity and compatibility

The project and Rust crate are named **Kilox** (`kilox`). Earlier checkpoint/session magic bytes and the original `org/j2mevm/probe` test classes remain unchanged to preserve compatibility with saved research images and reproducible fixture hashes. Historical GitHub URLs are retained for provenance; the crate is not published (`publish = false`).

## Scope and structure

Development follows the adopted [staged project plan](docs/project-plan.md):
define the next increment, reduce its main risks, and accept executable evidence
before expanding scope. Read [project status](docs/project-status.md) to resume
existing work without duplicating open PRs. Architecture and gates describe
targets, not capabilities already implemented.

- A **single Rust library crate**; desktop first. No Android/JNI, JIT, full Java SE, proprietary device extensions or speculative crate workspace at this stage.
- [`AGENTS.md`](AGENTS.md): mandatory engineering and clean-room rules for humans and coding agents.
- [`docs/README.md`](docs/README.md): documentation map; use it to locate the owning architecture, standards, testing, validation and licensing policy.
- [`docs/architecture.md`](docs/architecture.md): current technical hypotheses and state ownership.
- [`docs/validation-plan.md`](docs/validation-plan.md): gates with concrete success/failure evidence.
- [`src/classfile.rs`](src/classfile.rs): G1 bounded, borrowed class-file reader (versions 45.x–48.0), not a verifier.
- [`src/execution.rs`](src/execution.rs): WP02 bounded integer, reference-identity, guest-field/state and local-exception experiments, plus W14/W15 local checkpoint and synthetic host-request feasibility; see the [execution scope](docs/wp02-execution-contract.md), [checkpoint contract](docs/wp03-checkpoint-contract.md) and [host contract](docs/wp04-host-feasibility-contract.md).
- [`docs/testing.md`](docs/testing.md): original guest fixture policy, public CI and private compatibility corpus.
- [`docs/adr/`](docs/adr/): accepted architectural decisions.

## Development

With a current stable Rust toolchain, rustfmt and clippy installed:

```sh
cargo generate-lockfile # only when deliberately updating dependency resolution
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

These validate the Rust crate and the exercised parser/experimental execution tests, **not** complete JVM/CLDC compatibility or recovery. External dependencies are declared in `Cargo.toml`. `Cargo.lock` is committed for reproducibility; CI deliberately requires it. See [development guidance](docs/development.md).

## Clean-room and licensing

**License:** [GNU General Public License v3.0 only](LICENSE) (`GPL-3.0-only`). Our implementation must be written independently from *official version-appropriate JVMS/JSR technical contracts and original tests*, **never by copying, studying or adapting code/implementation internals from an existing VM/emulator**. External Java-defined names needed for interoperability are dictated by the specifications. Third-party crates require dependency, license and attribution review; current dependencies are listed in `Cargo.toml` and `Cargo.lock`.

The GPL license **does not by itself grant permission** to reuse copyrighted Java class libraries, proprietary JSR PDFs/reference implementations/TCKs, or to claim Java certification/trademark rights. The legal conditions for implementing applicable JSR specifications require separate review before public conformance claims or integration. See [licensing and provenance](docs/licensing-and-provenance.md) and [specification map](docs/specification-map.md).

This project is not affiliated with or endorsed by Oracle or Java platform owners.
