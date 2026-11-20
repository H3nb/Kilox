# Kilox

Kilox is an experimental, host-independent Java ME virtual machine core written in Rust. It owns guest execution state so supported computations and sessions can be inspected, paused and restored after the original process exits.

Kilox is **research software**, not a complete CLDC/MIDP implementation or production emulator. It may eventually become an optional engine for [JL-Mod Plus](https://github.com/H3nb/JL-Mod-Plus); neither Android integration nor replacement of the existing runtime is part of the current scope.

## What works today

The local `codex/cldc-midp-runtime` branch integrates **bounded, tested experiments**:

- **Inputs and execution:** CLDC-era class-file structure parsing (45.x–48.0), JAR/JAD input, selected bytecodes, VM-owned frames, guest objects/arrays and exceptions, UTF-16 Strings and a partial class library. Parsing is not CLDC verification.
- **Scheduling and host interaction:** virtual execution contexts, monitors, timers, callbacks, explicit host requests, pause and execution-rate control.
- **Sessions and graphics:** a limited MIDlet lifecycle and Canvas/display subset, CPU drawing, PNG images, bounded LCDUI Font and text support, session-owned record stores, resource streams and input scheduling.
- **Recovery:** bounded, versioned VM/session checkpoints and tests that continue in a **different OS process**. This is evidence for the exercised subsets, not general save-state support.

Full CLDC verification, general class loading and initialization, complete
CLDC/MIDP libraries and suite management, rewind, host application integration,
and broad compatibility testing remain open. See the [project status](docs/project-status.md)
for verified capabilities and limits.

**VM state is not a complete game state.** Display/audio resources, external I/O and real-world effects require explicit host policies.

## Build and test

Install stable Rust with `rustfmt` and `clippy`. Standard tests use committed original fixtures; no Java SDK is required.

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

For the optional offline font-data consistency check:

```sh
python tools/convert_unifont.py --check
```

Dependencies are declared in `Cargo.toml` and locked in `Cargo.lock`. Passing Rust CI does **not** establish Java ME compatibility.

## Code and documentation

| Path | Purpose |
| --- | --- |
| [`src/classfile.rs`](src/classfile.rs), [`src/archive.rs`](src/archive.rs), [`src/descriptor.rs`](src/descriptor.rs) | Class-file and application inputs |
| [`src/execution.rs`](src/execution.rs), [`src/class_library/`](src/class_library/) | Guest execution, state and partial library support |
| [`src/session.rs`](src/session.rs) | Headless sessions and host-facing state |
| [`src/graphics.rs`](src/graphics.rs), [`src/surface.rs`](src/surface.rs), [`src/presentation.rs`](src/presentation.rs) | CPU drawing and presentation boundaries |
| [`tests/`](tests/), [`examples/`](examples/) | Original fixtures, regression tests and probes |

Read [`AGENTS.md`](AGENTS.md) before modifying code. The [documentation map](docs/README.md) identifies authoritative engineering, testing, architecture and licensing documents. The [project plan](docs/project-plan.md) describes goals rather than completed features.

## Identity and compatibility

The local runtime crate is `kilox` (`0.1.0`, `publish = false`). A fresh
clone of [public `main`](https://github.com/H3nb/Kilox/tree/main) contains the
public research baseline and documents results from the unpublished runtime branch.

Legacy checkpoint/session magic (`J2MECP`, `J2MSES`) and original `org/j2mevm/probe` guest fixture names remain unchanged to preserve image compatibility and fixture provenance.

## License and clean-room development

Original Kilox code is [GPL-3.0-only](LICENSE). Use permitted version-specific specifications, independently developed reasoning and original fixtures—never copied implementation code or internal designs from other VMs/emulators. External dependencies and assets have their own license/notice obligations.

Java specification implementation-use terms, SDK/TCK redistribution and certification/trademark rights are separate questions. Follow the [implementation-use review](https://github.com/H3nb/Kilox/issues/43) for the public integration decision. See [licensing and provenance](docs/licensing-and-provenance.md) and the [specification map](docs/specification-map.md).

## AI-assisted development

AI coding agents help develop the runtime, original fixtures and documentation.
Maintainers review contributions, verify evidence and decide what to publish.
The same clean-room and provenance rules apply to work from humans and agents.
