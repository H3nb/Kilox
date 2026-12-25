# Kilox AI Execution Plan

**Version:** 3.0 (2026-12-25)

**Long-term target:** Cross-platform Java ME VM (Desktop, Libretro/RetroArch, mobile/Web hosts) with a pure **CLDC 1.0/1.1** core and pluggable profiles (**MIDP 2.0/2.1** first, followed by **DoJa/Star** and **WIPI-Java** after MIDP matures; CLDC 8 and native WIPI-C are out of scope).

**Current strategic focus:** Prioritize **VM core correctness/performance, real-world J2ME game compatibility, Desktop Player, and Libretro**. Further SDK packaging/binding expansion beyond the shipped preview baseline is **frozen** until core MIDP game compatibility matures.

**Document role:** Lean queue of open and on-demand tasks for AI agents and contributors. Clean-room, `unsafe`, licensing, and verification rules live in [AGENTS.md](../AGENTS.md) and [licensing.md](licensing.md).

---

## Completed Baseline (Summary)

- **Core VM, MIDP & Classlib (`Phases 1–4`):** Pure CLDC 1.0/1.1 core in `kilox-vm` with pluggable profile hooks; MIDP 2.0–2.1 UI/media/net/RMS in `kilox-midp`; reproducible split `classlib/` JARs (`cldc`, `midp`, `shared-3d`); JSR-184 M3G 1.1 (`A1`–`E2` complete), JSR-239 GLES 1.1/EGL, Mascot Capsule V3, Nokia UI 1.0–2.0 (non-OS + multi-touch/gestures), Vodafone v10 & Siemens audio/feedback, and sandboxed JSR-75 `FileConnection` (`VirtualFileSystem` + `MemoryVfs`).
- **Performance & Maintainability (`S1`–`S6e` + Audit Hardening):** ThinLTO release/dist profiles, 3-state `SurfaceAlpha` + SWAR 2D, modular tile/fixed-point `kilox-3d`, batched/zero-copy `kilox-wgpu`, wait-free SPSC audio with off-lock drops/seeks and built-in AOSP SONiVOX SoundBank, lazy 8-byte `RegOp` register-tier VM over unified SoA `ThreadStack` and compact `Box<[u64]>` heap, and zero-`sha2` core (`kilox-midp` reuses `kilox-vm` SHA-256). See [Benchmarks](benchmarks.md).
- **Frontends & Save State (`D0`–`D5`, `P2`, `P5.3`):** `egui` + `winit`/`wgpu` Desktop Player (Library, Player, Save Slots, F11 Dev Workbench, TAS Replay v2, `diagnose`, `audit`, `sweep`; `native-tls` opt-in via `--features tls`), `kilox-libretro` C ABI v1 core, and atomic binary save/load state.
- **SDK Preview Baseline (`SDK1`–`SDK6D`, Frozen):** `kilox-ffi` `1.0.0-rc.1`, `kilox-cabi` ABI 1.1 preview, `kilox-wasm` browser preview, standalone Rust/C11/C++17/Swift/C#/Android/Web conformance harnesses, and local qualification scripts (`docs/sdk-compatibility.md`, `docs/native-sdk.md`). Maintained via regression gates (`--sdk` / `--full`); no new SDK surfaces unless explicitly requested by the owner.

---

## Open Active Tasks

### 1. Real-World MIDlet Compatibility & Regression Fixes (Primary Focus)
- Investigate reproducible failures in real commercial MIDlets (graphics, 3D, audio, classlib/JSR edge cases, lifecycle/timing) using `diagnose`, `audit`, and `sweep`, then land minimal clean-room regression fixtures in `tests/`.
- Follow the MIDlet compatibility rules in [AGENTS.md](../AGENTS.md): narrow deterministic fixes backed by specs or direct evidence, never keyed to titles or JAR hashes.

### 2. Mascot Capsule V3 Open Follow-Ups (`C1` & `C2`)
- **`C1` (Multi-slot skin texture mapping — probed, mapping unresolved):** In `Figure.java` and `MascotV5Probe`, compare one-slot skin switching against two-slot MBAC v5 (`selectTexture(1)` then `selectTexture(0)`). Require version-matched HI Corporation Micro3D V3 documentation or direct handset observation before altering MBAC v5 slot remapping.
- **`C2` (Pattern bitmask policy — visibility tested, exception policy unresolved):** In `Figure.setPattern` and `mascot/primitive/model.rs`, separate tested visibility masking from the unresolved exception policy around 32 vs. 33 pattern counts (HI Micro3D V3 Programming Manual §4.3.3 vs. Javadoc conflict). Keep uncertain behavior unchanged pending matching evidence.

### 3. Manual / Hardware Release Checks
- **`P2.3` (RetroArch GUI smoke):** Load the release `kilox_libretro` library in a local RetroArch GUI installation to complement the automated C ABI host harness ([Libretro guide](../crates/kilox-libretro/README.md)).
- **`D6` (Desktop GUI post-redesign measurements):** Repeat release measurements (idle redraws, 1,000-entry Library search/scroll, multi-DPI, and audio output across pause/resume/mute) when touching Desktop UI hot paths.

---

## On-Demand Tasks (Wait for Real Game or Host Trigger)

> Any API touching OS/hardware resources **must** go through optional `Send` traits in `kilox-host` (zero `unsafe`) so core crates remain WASM/Libretro-safe.

- **`P4.1` · JSR-120/205 (SMS/WMA) & JSR-82 (Bluetooth):** Add optional `MessageTransport: Send` / `BluetoothTransport: Send` only when real games or a frontend need them; until then keep honest unsupported behavior (`LocalDevice` throws `BluetoothStateException`, property lookup returns `null`).
- **`P4.2b` · Optional `VideoDecoder`, `CameraCapture`, `AudioCapture`:** Add host traits and `VideoControl` compositing only when a frontend supplies platform codecs/capture.
- **`P4.5b` · Siemens 2D Graphics (`com.siemens.mp.game.*` / `com.siemens.mp.ui.Image`):** Pure-Java `ExtendedImage`, `GraphicObject`, `GraphicObjectManager`, `Sprite`, and `TiledBackground` only when real Siemens MIDlets require them.
- **`P5.4` · New CLDC Profiles (After MIDP Matures):**
  1. `crates/kilox-doja` (NTT DoCoMo DoJa 1.0–5.x / Star over `classlib-cldc`, Mascot Capsule V3, SMAF/MIDI, `.jam` parser, `IApplication`, Scratchpad).
  2. `crates/kilox-wipi` (WIPI-Java `org.kwis.msp.*` only; reject native ARM WIPI-C binaries cleanly).

---

## Shipped Contracts

### `P5.3` · Modern Save/Load State (`retro_serialize`)
- **Status:** Done.
- **Contract & compatibility:** Zero-dependency, `#![forbid(unsafe_code)]`, panic-free binary snapshot codec ([snapshot.rs](../crates/kilox-vm/src/snapshot.rs)) with `SNAPSHOT_SCHEMA_VERSION`, `IntProgram::layout_digest()` (SHA-256), trailing IEEE CRC-32, atomic staged restore (`StagedSchedulerSnapshot`), durable `RecordStorage` commit before swap, and `UnresolvedRenderPass` rejection when an M3G target is bound. Exposed through `HeadlessSession`, `MidletRuntime`, `KiloxEngine`, and `kilox-libretro` (`retro_serialize*`, `RETRO_SERIALIZATION_QUIRK_CORE_VARIABLE_SIZE`). Preserve the determinism, virtual-clock, and stable-heap-identity invariants in [AGENTS.md](../AGENTS.md) whenever modifying VM or profile state.

---

## Verification Gate

Use the single source of truth in [AGENTS.md](../AGENTS.md#6-verification-gate-single-source-of-truth):
- `python tools/verify.py --fast` — quick daily loop
- `python tools/verify.py --core` — complete core/VM/MIDP/Desktop/Libretro verification
- `python tools/verify.py --sdk` — SDK & cross-adapter conformance checks
- `python tools/verify.py --full` — complete CI-equivalent gate (`--core` + `--sdk`)
