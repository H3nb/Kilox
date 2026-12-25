# Kilox — Contributor & AI Agent Guidelines

Kilox is an independent, clean-room, host-neutral **Java ME (CLDC 1.1 / MIDP 2.0–2.1) virtual machine** in Rust, built so desktop, mobile (Android/iOS), and Web frontends—authored by maintainers or third-party developers—can embed the same high-performance core.

Start with this file and only the specific document in [docs/README.md](docs/README.md) relevant to your task. **Do not read `docs/archive/` or `tests/fixtures/README.md`** unless explicitly investigating historical provenance.

## 1. Mandatory Rules (Non-Negotiable)

1. **Clean-room and component licenses:** Apply the component-specific SPDX identifiers in [docs/licensing.md](docs/licensing.md). All authored code is written independently from public JVM/CLDC/MIDP/JSR/vendor specifications and original reasoning. **Never** read, copy, translate, or adapt source code, decompilations, or internals from other VMs/emulators (including KEmulator, FreeJ2ME, MicroEmulator, or JL-Mod Plus). Never commit copyrighted games, proprietary JDK/SDK binaries, or TCK/RI assets.
2. **Memory safety & panic-free library boundary:** Keep `#![forbid(unsafe_code)]` outside `kilox-libretro` and `kilox-cabi`. The latter denies unsafe code and unsafe operations in unsafe functions with per-item opt-ins only for reviewed ABI exports, raw memory access and ownership transfers under [SDK4B1](docs/KILOX_CABI_RFC.md). Libretro uses `#![deny(unsafe_code)]` with per-item opt-ins for Libretro C exports, frontend pointers, and callbacks. Each exception requires a `// SAFETY:` comment. Keep the VM single-owner and do not require `Sync`. Validate untrusted guest inputs (JARs, class files, descriptors, array bounds, division/NaN/projection guards) explicitly. Do not introduce new `.unwrap()`, `.expect()`, or `panic!()` in production paths (all 14 workspace library/host crates, including `kilox-vm`, deny `clippy::unwrap_used`, `clippy::expect_used`, and `clippy::panic`). Return typed errors (`Result` / `ExecutionError`).
3. **Minimal, license-compatible dependencies (explicit approval required):** Prefer `std` and existing workspace crates. Never duplicate crate responsibilities (e.g., do not pull archive/ZIP crates into `kilox-graphics` or root `kilox` when `kilox-classfile` owns them). **Never add a new external crate to `Cargo.toml` without explicit user approval.** Every direct and transitive dependency must pass `python tools/verify.py --only licenses` (`GPL-3.0-only`-compatible; never `GPL-2.0-only`, `Ubuntu-font-1.0`, or unaudited `MPL-2.0`), preserve `Cargo.lock`, and update `docs/licensing.md` in the same commit.
4. **Publication & branch boundary:** Work directly on `dev` in a single workspace (no extra Git worktrees unless explicitly requested). Do **not** merge into `main`, push to GitHub, or publish releases without explicit user approval.

## 2. Engineering Discipline & Scope Control

- **Decision hierarchy:** When trade-offs arise, prioritize in this order: **Correctness & Safety > Clarity & Simplicity > Performance on hot paths**.
- **Understand before editing:** Read the relevant implementation, affected contracts, and invariants before writing code.
- **Simplest complete design:** Express intended behavior as clearly and directly as possible. Avoid speculative abstractions, unnecessary duplication, and excessive coupling. Every abstraction must serve a concrete current need.
- **Plan before coding (non-SE owner safeguard):** Before implementing any new feature or multi-file refactor, state a brief 5-line plan (goal, affected files, whether any new external crate is needed, and how it will be verified) and stay strictly within the agreed scope. Do not invent unplanned "bonus features" outside the user's request or `docs/KILOX_AI_EXECUTION_PLAN.md`.
- **Strict scope discipline (no drive-by refactors):** Limit structural cleanup strictly to code directly touched by the active task. Keep each increment small and atomic (split work exceeding ~500–800 lines of new code into sequential verified sub-tasks). If you spot unrelated technical debt, report it briefly instead of expanding the diff.
- **Self-explanatory code & honest tests:** Prefer clear naming and control flow; use comments to explain *why* (invariants or spec subtleties), not *what*. Every bug fix must include a focused regression test verifying real observable behavior (pixels, audio, state, exceptions). **Never weaken or delete existing assertions** just to make a test pass.

### MIDlet compatibility

- **Use specifications and real-world evidence together.** Start with public specifications and vendor documentation. Investigate reproducible failures in commercial MIDlets even when their inputs violate a specification. Identify what the MIDlet relies on and distinguish inferred handset behavior from direct observations.
- **Prefer documented variations.** When reproducible evidence supports a compatibility extension, implement the narrowest deterministic rule for the affected input or API. Explain the evidence and limits of any deviation. Use `DeviceProfile` for device-specific behavior. Avoid fixes keyed to titles or JAR hashes, blanket exception suppression, and simulated success. Preserve memory safety, resource limits, and valid input behavior.
- **Verify the affected behavior.** Use a minimal, original regression fixture. When relaxing validation, cover valid input, the tolerated case, and a nearby case that must still fail. Recheck the affected MIDlet locally when available. Report only what was verified. For example, successful startup alone cannot establish correct audio playback.

## 3. Architecture, Performance & Anti-Contradiction Guardrails

To prevent drift across multiple AI providers/harnesses, follow these invariants strictly:

- **Workspace Layout (14 crates):**
  - `kilox-classfile`, `kilox-host`, `kilox-graphics`, `kilox-3d`, `kilox-audio`, `kilox-vm` (core VM engine, classlib loader, and native dispatch), `kilox-midp` (MIDP profile, `HeadlessSession`, `MidletRuntime`, `DeviceProfile`, timeline, pacing, in-memory RMS, and optional `fs` `RecordSlot`), `kilox-ffi` (`'static + Send`, zero-`std::fs` `KiloxEngine`), `kilox-cabi` (native C adapter), `kilox-wasm` (web adapter), `kilox-desktop`, `kilox-wgpu` (optional host-side framebuffer presentation), `kilox-libretro` (Libretro C ABI host), plus thin root facade `kilox` (`src/lib.rs`).
- **Modular file sizing & cohesion (enforced by `tools/verify.py --only file-sizes` / `tools/file_size_guard.py`):** Prioritize single-responsibility cohesion over cosmetic splits (never create `helpers.rs`/`part2.rs` dumps); use the modern `foo.rs` + `foo/` layout rather than fat `mod.rs` files. Keep new Rust files within layered caps: **pure production `200–450` ideal / `<= 500` advisory / `700` hard cap**, **inline `#[cfg(test)] <= 150` lines** (extract larger unit suites to sibling `tests.rs` / `*_tests.rs`), **parent/module-root files (`lib.rs`, `mod.rs`, `foo.rs` with prod submodules) `<= 300` advisory / `400` hard cap**, **single functions `<= 80` ideal / `<= 120` target** (document explicit exceptions for flat dispatch tables), **test `.rs` files `<= 550` advisory / `800` hard cap**, **Java `classlib/src/` `<= 600` advisory / `850` hard cap**, and **`tools/*.py <= 450` advisory / `600` hard cap**. Legacy ceilings in `tools/file_size_guard.py` are frozen debt—**never grow them**, and ratchet them down (or remove them) whenever a file shrinks. Keep benchmark-justified exceptions (e.g., `reg_loop.rs`) separate in `ARCHITECTURAL_EXCEPTIONS`.
- **Standard libraries belong in `classlib/src/` + `NativeRegistry`:** Write all new pure-Java CLDC/MIDP/JSR/vendor classes in `classlib/src/` (compiled into `classlib/kilox-classlib-{cldc,midp,shared-3d}.jar` via `python tools/build_classlib.py`). Wire low-level VM/host hooks through `crates/kilox-vm/src/execution/natives.rs` (`Op::NativeCall`). **Never** add new hardcoded `ClassId`, `Op`, or `ObjectBody` variants for pure-Java library classes, and never leave empty pure-Java bodies shadowing native hooks.
- **Dual-interpreter & GC pre-flight discipline:**
  - Any semantic change to bytecode execution in `crates/kilox-vm/src/execution/vm/interp/interpreter.rs` **must** be audited against `crates/kilox-vm/src/execution/vm/interp/reg_loop.rs` and `crates/kilox-vm/src/execution/vm/interp/reg_ir.rs` so fast-path and slow-path behavior never diverge.
  - Every native that allocates heap objects, arrays, strings, or images **must** declare its pre-flight budget in its owning registry. The VM collects these budgets in `crates/kilox-vm/src/execution/vm/runtime/gc/budget.rs`, using `crates/kilox-vm/src/execution/natives/gc_budget.rs` for CLDC and `crates/kilox-midp/src/profile/natives/budget.rs` for MIDP.
- **Hot-path & real-time performance discipline:**
  - Avoid per-frame or per-draw heap allocations and full pixel-buffer clones (`Surface::clone()`) in 2D/3D draw paths and audio sync loops—use split borrows or reusable scratch buffers.
  - Never take blocking mutex locks or perform parsing/allocations inside real-time audio callbacks (`kilox-audio` / host audio threads); prepare state off-lock and use `try_lock()` or lock-free handoff.
  - Justify complex hot-path optimizations with measurable impact; do not add speculative complexity without a clear bottleneck.
- **Host-neutral & cross-platform core contract:**
  - **Profile architecture target.** Keep `kilox-vm` a pure CLDC 1.0/1.1 core with pluggable profiles. MIDP comes first, followed by DoJa and WIPI-Java after MIDP matures. CLDC 8 and native WIPI-C fall outside this target.
  - Keep core crates strictly in **Logical Resolution** (e.g., 240×320); delegate upscaling, HD 2D/3D rasterization, windowing, audio drivers, and OS file handles to host traits in `kilox-host`.
  - **Zero OS handles in core:** Never add `std::fs`, `std::net`, `std::thread`, or OS window/audio handles inside core VM/runtime crates. Filesystem RMS persistence belongs to an opt-in `RecordStorage` host adapter.
  - **One 3D backend abstraction:** Route M3G, GLES, and Mascot Capsule through `Box<dyn Renderer3d + Send>`—never hardcode concrete `SoftwareRenderer3d` in new native bindings.
  - **Public API stability:** New public runtime types must be `'static + Send` (own `Arc<[u8]>`, no borrowing lifetime `'a`), host traits must require `Send`, and public enums/errors must carry `#[non_exhaustive]`.
- **Honest JSR & vendor capability reporting:** Never advertise a `System.getProperty(...)` version (e.g., `com.nokia.mid.ui.version`) or return `isSupported() == true` for a stubbed/no-op API. Tie device-specific versions (e.g., Nokia UI 1.2 vs 1.6 touch) to `DeviceProfile`.

## 4. Future-Feature Invariants (Do Not Break; Do Not Overbuild Yet)

Modern save/load state (`crates/kilox-vm/src/snapshot.rs` + `retro_serialize`) is shipped ([P5.3](docs/KILOX_AI_EXECUTION_PLAN.md#p53--modern-saveload-state-retro_serialize) Done). Continue preserving the three invariants below for save/load state, rewind, speedhack, and memory inspection. Avoid per-feature encodings and speculative frameworks.

- **Deterministic VM-owned state (Save/Load & Rewind):** Keep all observable guest state inside VM structs (`IntMachine` / `SchedulerMachine` / heap) with deterministic iteration order (never depend on randomized `HashMap` iteration or hidden `static` globals). Keep derived renderer caches (e.g., decoded 3D textures) rebuildable from heap state.
- **Single host-driven virtual clock (Speedhack):** All guest time (`currentTimeMillis`, `Thread.sleep`, `Timer`, animations, audio/MIDI clocks) must flow from the host-driven virtual timeline—never call `std::time::Instant::now()` or `SystemTime::now()` inside core VM/MIDP crates.
- **Stable heap identity (Memory Editor):** Keep object handles stable and expose future inspection/editing through explicit safe APIs without violating `#![forbid(unsafe_code)]`.

## 5. Documentation Governance (Single Source of Truth)

Keep documentation lean, LF-terminated (`.gitattributes`), and non-overlapping—**no diary commits or prose changelogs**:

| File | Single Responsibility | Update Only When… |
| --- | --- | --- |
| `AGENTS.md` | Non-negotiable rules, engineering discipline, invariants, verification gate | A rule, invariant, or build/test command changes |
| `README.md` | Quickstart, current crate count/capabilities, CLI examples | Public crates, CLI flags, or major user-facing capabilities change |
| `docs/architecture.md` | Accurate current module map, host boundary contract, and target architecture | Crate/module boundaries or core contracts change |
| `docs/roadmap.md` | Concise milestone bullets (max 1 line per capability, no paragraph logs) | A milestone starts or completes |
| `docs/licensing.md` | Component licenses, clean-room rules, dependency license policy | Legal/licensing policy changes |
| [AI execution plan](docs/KILOX_AI_EXECUTION_PLAN.md) | Task sequence, dependencies, and implementation handoffs | A task is completed or the execution sequence changes |
| [Benchmarks](docs/benchmarks.md) | Reproducible release-mode CPU, GC, 2D/3D, and audio baselines | Performance baseline is re-measured |

## 6. Verification Gate (Single Source of Truth)

Local development and GitHub Actions CI share [tools/verify.py](tools/verify.py). Plan one assigned stage or coherent group of related tasks per session. Keep the increment size guidance in section 2. Respect narrower assignments and approval boundaries.

- **Each increment** — Run focused tests for the changed behavior and check that the intended cases ran. Fix regressions promptly. When commits are authorized, commit each coherent, tested increment separately after reviewing the staged diff. Exclude unrelated changes.
- **Integration** — Run the full gate early for high-risk changes such as shared serialization or execution semantics. Continue the assigned stage after each increment.
- **Stage close** — Review the combined diff, perform scoped cleanup, run both gates below and independently audit the final result against the acceptance criteria. Fix findings and rerun affected tests and the full gate after changes. Report any unverified requirements. The same closing gate applies to a standalone assignment.

```sh
# SDK5D uses JDK 17 and the native and Web tools. Run python tools/verify.py --only sdk5d
# Web tools for --full and --only web (see crates/kilox-wasm/README.md)
# Node 24, locked tests/web dev dependencies, Chromium, Firefox and wasm-bindgen-cli 0.2.130
# Fast iteration loop (guardrails, fmt, clippy, crate unit tests):
python tools/verify.py --fast

# Mandatory full CI-equivalent gate before closing the stage or standalone assignment:
# (classlib reproducibility, file-sizes, SPDX licenses, doc links, fmt, clippy,
#  isolated feature builds, wasm32 + aarch64-linux-android checks, cargo doc, workspace tests,
#  SDK1 exchange/SF2 probes and the standalone SDK2 and native C11/C++17 consumers in both feature modes, plus both Web SDK ZIPs in Chromium and Firefox and shared SDK5D conformance)
python tools/verify.py --full

# Local candidate only, clean Windows x64 checkout with SDK5A toolchains.
# Includes --full and extracted Rust and Windows x64 consumers with Swift and C#.
python tools/verify.py --release
```

For quick feedback before the gates, run the relevant root integration target. Check that the filter ran tests. The fast gate covers member crates and skips these root targets.

```sh
cargo test --locked -p kilox --test lcdui named_image
cargo test --locked -p kilox --test media_net_rms rms_
cargo test --locked -p kilox --test media_net_rms nokia
cargo test --locked -p kilox --test session_snapshot
```

Whenever `classlib/src/` or `classlib/stubs/` is modified, rebuild the profile JARs first with `python tools/build_classlib.py` and verify with `python tools/verify.py --full`. Avoid putting brittle hand-maintained counts (LOC, test counts, class counts) into prose docs.

Escalate to the user before major architectural pivots, destructive Git actions, adding new external crates, or changing licensing/public repo state.
