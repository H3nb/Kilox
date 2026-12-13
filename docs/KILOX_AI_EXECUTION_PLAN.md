# Kilox AI Execution Plan

**Version:** 2.3 (2026-12-13)

**Long-term target:** Cross-platform Java ME VM (Desktop, Android/iOS, Console, Web/WASM, Libretro/RetroArch) with a pure **CLDC 1.0/1.1** core and pluggable profiles (**MIDP 2.0/2.1** first, followed by **DoJa/Star** and **WIPI-Java** after MIDP matures; CLDC 8 and native WIPI-C are out of scope).

**Document role:** Active execution queue of open tasks, triggers, dependencies, and acceptance criteria for AI agents and contributors. Historical audit closure evidence is archived in `docs/archive/AUDIT_EXECUTION_PLAN.md`. Clean-room, `GPL-3.0-only`, `unsafe`, and test rules follow [AGENTS.md](../AGENTS.md).

---

## Working With This Plan

Hand off **one atomic sub-task per session**—never an entire phase at once:

```text
Read AGENTS.md and docs/KILOX_AI_EXECUTION_PLAN.md.
Complete ONLY sub-task [ID] end to end.
Follow all constraints, verify guest-visible semantics against the cited primary specs, and run the verification gate in AGENTS.md before finishing.
Do not refactor outside the scope of this sub-task.
Report: (1) modified files, (2) exact commands and actual verification results, and (3) residual technical notes.
```

---

## Execution Order & Dependencies

Task IDs remain stable across revisions so cross-references do not break.

```text
Completed Foundation & MIDP Baseline (Phases 1–3, P4.2a/P4.3/P4.4/P4.5a/P4.5c, P5.1–P5.3) — DONE

Open Release Verification:
  P2.3 (RetroArch GUI smoke on a local RetroArch installation; C ABI harness DONE)

Phase 4 On-Demand (Triggered only by real game or frontend needs):
  P4.1  (JSR-120/205 SMS & JSR-82 Bluetooth host traits)
  P4.2b (Optional VideoDecoder, CameraCapture, AudioCapture host traits)
  P4.5b (Siemens 2D Graphics: ExtendedImage, GraphicObject/Manager, Sprite, TiledBackground)

Phase 5 Multi-Profile Expansion:
  P5.4 (New profiles after MIDP catalog maturity: kilox-doja → kilox-wipi)
```

---

## Completed Baseline (Summary)

- **Phases 1–3 & Level 3 (`P1.1`–`P1.5`, `P2.1`–`P2.4`, `P3.1`–`P3.5`, `L3.2`–`L3.5`):** Pure CLDC 1.0/1.1 core in `kilox-vm` with pluggable profile hooks; MIDP profile, LCDUI, media, networking, and RMS in `kilox-midp`; disjoint `classlib` JARs (`cldc`, `midp`, `shared-3d`); `kilox-libretro` C ABI v1; `wasm32` and `aarch64-linux-android` cross-checks; Ubuntu CI gate green. See [Architecture](architecture.md) and [Roadmap](roadmap.md).
- **Phase 4 Shipped (`P4.2a`, `P4.3`, `P4.4`, `P4.5a`, `P4.5c`):** JSR-184 M3G 1.1 & Mascot Capsule V3, Nokia UI 1.0–2.0 (non-OS + multi-touch/gestures), honest MMAPI properties + `MetaDataControl`/`StopTimeControl`, Vodafone v10 & Siemens audio/feedback (`P4.5a`), and sandboxed JSR-75 `FileConnection` (`VirtualFileSystem: Send` + `MemoryVfs`).
- **Phase 5 Shipped (`P5.1`–`P5.3`):** Release CPU/GPU benchmark baseline ([Benchmarks](benchmarks.md)), two-tier interpreter with uncontended synchronized fast-path parity, and modern save/load state ([`P5.3`](#p53--modern-saveload-state-retro_serialize)).

---

## Open Release Verification

- **RetroArch GUI smoke (`P2.3`):** Load the release `kilox_libretro` library in a local RetroArch GUI installation to complement the verified C ABI host harness ([Libretro guide](../crates/kilox-libretro/README.md)).

---

## Active & On-Demand Tasks

> **Core Principle:** Any API touching OS/hardware resources (Bluetooth, SMS, Video, Camera, Haptics, Clipboard, Files) **must** go through optional `Send` traits in `kilox-host` (zero `unsafe`) so core crates stay WASM/Libretro-safe.

### `P4.1` · JSR-120/205 (SMS/WMA) & JSR-82 (Bluetooth) via `kilox-host`
- **Status:** On-Demand.
- **Trigger:** Implement only when real games or a frontend require virtual SMS sandbox handling or multiplayer Bluetooth bridging; until then, keep clean `SecurityException` / unsupported discovery.
- **Scope when triggered:** Optional `MessageTransport: Send` (`sms://`, `TextMessage`/`BinaryMessage`, `MessageListener`) and `BluetoothTransport: Send` (`LocalDevice`, async `DiscoveryAgent`, `btspp://`, `btl2cap://`) in `kilox-host`, advertising JSR-120/205 and JSR-82 properties **only** when the corresponding host adapter is attached.

### `P4.2b` · Optional `VideoDecoder`, `CameraCapture`, & `AudioCapture` Host Traits
- **Status:** On-Demand.
- **Trigger:** Implement only when a desktop/mobile frontend is ready to supply a platform video decoder or microphone/camera capture backend.
- **Scope when triggered:** Optional `AudioCapture: Send` (`capture://audio`), `VideoDecoder: Send`, and `CameraCapture: Send` (`video/3gpp`, `video/mp4`, `capture://video`) in `kilox-host`, paired with `VideoControl` (`initDisplayMode`, `setDisplayLocation`, `setDisplaySize`, `setVisible`, `getSnapshot`) compositing host-decoded ARGB frames into the logical screen.

### `P4.5b` · Siemens 2D Graphics (`com.siemens.mp.game.*` / `com.siemens.mp.ui.Image`)
- **Status:** On-Demand (distinct from completed `P4.5a` Siemens audio/feedback).
- **Trigger:** Implement only when real Siemens MIDlets in a game catalog require Siemens 1-bit/8-bit bitmap decoding and sprite/tile compositing.
- **Scope when triggered:** Pure-Java `ExtendedImage`, `GraphicObject`, `GraphicObjectManager`, `Sprite`, `TiledBackground`, and `com.siemens.mp.ui.Image` bitmap helpers over MIDP `Image`/`Graphics`/`createRGBImage`.

### `P5.4` · New Profiles (Only After MIDP Matures)
- **Status:** Queued (next profile phase after MIDP catalog maturity).
- **Prerequisites:** MIDP 2.0/2.1 + 3D + Audio stable on real game catalogs, and `P3.4` (`classlib-cldc` split) complete.
- **Order:**
  1. **`crates/kilox-doja` (NTT DoCoMo DoJa 1.0–5.x / Star):** Reuse **CLDC 1.0/1.1** ([NTT DoCoMo DoJa-5.x Guide](https://www.docomo.ne.jp/english/binary/pdf/service/developer/make/content/iappli/technical_data/doja/jguidefordoja5_x_en_080527.pdf)), **Mascot Capsule V3**, and **SMAF/MIDI**. Add `.jam` parser, `IApplication` lifecycle, Scratchpad (over `RecordStorage`), and `classlib-doja` (`com.nttdocomo.ui.*`).
  2. **`crates/kilox-wipi` (WIPI-Java only):** Profile `org.kwis.msp.*` over `classlib-cldc`. Reject native ARM WIPI-C binaries with a typed error; never mix ARM CPU emulation into Kilox.

---

## Shipped Contracts

### `P5.3` · Modern Save/Load State (`retro_serialize`)
- **Status:** Done.
- **Contract & compatibility:** Zero-dependency, `#![forbid(unsafe_code)]`, panic-free binary snapshot codec ([`crates/kilox-vm/src/snapshot.rs`](../crates/kilox-vm/src/snapshot.rs)) with `SNAPSHOT_SCHEMA_VERSION`, `IntProgram::layout_digest()` (SHA-256), trailing IEEE CRC-32, atomic staged restore (`StagedSchedulerSnapshot`), durable `RecordStorage` commit before swap, and `UnresolvedRenderPass` rejection when an M3G target is bound. Exposed through `HeadlessSession`, `MidletRuntime`, `KiloxEngine`, and `kilox-libretro` (`retro_serialize*`, `RETRO_SERIALIZATION_QUIRK_CORE_VARIABLE_SIZE`). Preserve the determinism, virtual-clock, and stable-heap-identity invariants in [AGENTS.md](../AGENTS.md) whenever modifying VM or profile state.

---

## Verification Gate

Use the single source of truth in [AGENTS.md](../AGENTS.md#6-verification-gate-single-source-of-truth) (`python tools/verify.py --fast` during iteration, `python tools/verify.py --full` before completing any task).
