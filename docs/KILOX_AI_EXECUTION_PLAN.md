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
Desktop GUI (independent of the profile phases)
  D0 → D1 → D2a → D2b → D3 → D4a → D4b → D5 → D6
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

## Kilox Desktop GUI redesign

**Implemented, broader D6 measurements pending.** Make finding and launching a MIDlet quick, give its screen priority during play, and keep diagnostic tools one action away. Work within [kilox-desktop](../crates/kilox-desktop/src/ui.rs) using the current egui, winit, wgpu and embedded Fira fonts. No new crates, guest UI changes, VM ownership changes, preference migration or save format changes. Keep CLI, headless and standalone GPU window behavior intact.

### Layout contract

- **Navigation.** Keep Library, Player and Batch Sweep in a stable header with Settings and Dev Mode (F11). Give a running session or sweep a short status even on other tabs. Keep long titles in the content area. Switching tabs preserves the current session and its existing pacing. Move FPS, steps and backend details into diagnostics.
- **Library.** Lead with search, Open JAR, Add Folder and Rescan. Restore recent launches with their icons even without a configured folder. Show a responsive grid of fixed-height cards with icon, title, vendor, Play and Settings. Preserve JAR and folder drop, sibling JAD lookup and search by path. Distinguish first use, scanning, no matches and unreadable files. Offer the appropriate next action in each state.
- **Player.** Expose all actions on a wrapping toolbar. Group playback, audio, keypad, checkpoint, rewind, disk slots, recording, replay, screenshot and close above game settings, resolution, renderer, 3D scale and filtering. Keep Stop visible during recording or replay. Require Apply & Reload for pending profile changes. Anchor both dynamic softkeys to the scaled screen.
- **Settings.** Group folder management and Rescan, SoundFont, and default profile in global Settings. Reuse the profile editor for per-game overrides, identify the scope and show effective settings. Separate immediate display controls from device, renderer, logical size, GPU scale and other changes requiring Apply & Reload in a running session. Allow cancellation without persisting a draft.
- **Small windows.** Collapse secondary actions before reducing the screen. Use a dismissible panel for keypad or developer tools when they cannot fit beside it. Preserve keypad preference across resizing. Keep important faults visible with recovery actions. Use a reserved status line for short feedback so it never shifts the image.

### Implementation order and acceptance

Paths below are relative to `crates/kilox-desktop/src/`. Library CPU measurements cover layout and tessellation. Full presentation latency, audio output, memory and the multi-DPI matrix still require separate measurements.

| ID | Work | Acceptance check |
| --- | --- | --- |
| D0 | Capture the current Library, Player, F11 and Sweep views. Measure first usable window, scan completion, input-to-next-present, CPU time building the UI, VM step time, frame intervals, idle redraws and peak memory separately in `ui/renderer.rs` and `ui/controller.rs`. | Save reproducible release results. The existing FPS estimate counts host redraws. Count VM advances separately and label presentation submission as a proxy for visible response. |
| D1 | Centralize existing dark colors, typography, spacing (4/8/16/24 logical points), focus and error states in the UI theme. Simplify the header in `ui/controller.rs`. | Long titles and progress never push navigation off-screen. Keyboard focus is visible. Status is legible without relying on color. |
| D2a | Move folder discovery, bounded archive reads and icon decoding out of window creation and Rescan in `library.rs` and `ui/library_view.rs`. Use a bounded desktop worker, coalesce rescans and wake the waiting event loop on results. | A deliberately slow scan cannot block Open JAR, window input or an initial JAR launch. Retain the previous list until replacement. Discard stale results after folder changes, preserve direct launches, deduplicate and sort deterministically. Test worker shutdown. |
| D2b | Build normalized keys and search strings once per entry. Recompute matches on query or catalog changes. Lay out only visible grid rows plus a small margin. Budget icon memory and uploads. | An unchanged redraw does no path canonicalization, full-list filtering or offscreen texture creation. Verify scrolling, resizing, duplicate names, empty results, missing icons and changed files on rescan. |
| D3 | Implement Library and Settings layouts in `ui/library_view.rs` and share the editor with `ui/player_view/controls.rs`. | Launch in one click from a card or Recent. Verify default and per-game precedence with existing preferences. Cancel preserves the running game and files. Changing a draft never reloads a game. |
| D4a | Simplify controls and share button/shortcut actions in `ui/player_view/controls.rs` and `ui/controller.rs`. Read slot metadata on opening Save slots and refresh after writes. | Test P, F5/F8, F6/F7, pause/step, save/load, recording and replay. No repeated slot filesystem queries while idle. Success notices clear without hiding faults. |
| D4b | Adapt viewport, keypad and input focus in `ui/player_view.rs`, `ui/player_view/keypad.rs` and `ui/renderer.rs`. Keep GPU resident textures and the CPU dirty-screen path. | Preserve aspect ratio and pointer mapping at all corners. Verify Q/E, held keys, drag release, focus loss, tab changes and modal input isolation. No stuck keys or guest events from search. No new per-frame pixel copies or GPU readbacks. |
| D5 | Make Console and Inspector collapsible, retain Watch and its HUD. Separate Sweep setup, progress and results in `ui/dev_panels.rs` and `ui/sweep_view.rs`. Update counts on arrivals and render visible results only. | Check filters and totals against the report. Debug launch retains the selected device and resolution. Closed tools incur no extra view work. Preserve active watches. Wake on progress without forcing idle redraws or changing VM cadence. |
| D6 | Repeat D0, inspect before/after screenshots and run the verification gate below. | Record measured deltas and remaining limits. Confirm the same replay final frame hash, RMS data and save restoration. Check actual audio output across pause, resume and mute. |

### Evaluation protocol

- Compare release builds on the same machine, display refresh rate, DPI, backend, profile, input recording and local corpus. Separate cold and warm launches. Use empty, 100 and 1,000-entry libraries, a 2D session, a GPU 3D session, and a running sweep. Run three trials per workload with 60 seconds of steady interaction for frame statistics. Keep game assets and traces local.
- Check 680×520 and 1120×760 logical windows plus a maximized window at 100%, 150% and 200% scaling where supported. Include portrait and landscape games, long names, keyboard-only launch, missing files, failed boot, paused and destroyed sessions. Compare usable viewport area at equal window and keypad settings.
- **Provisional targets for D0 calibration.** On the reference machine aim for p95 search-to-present submission under 100 ms with 1,000 entries and p95 UI CPU work under 4 ms at 60 Hz during play. No periodic redraws in a settled idle Library without active work. Investigate any repeatable regression in VM throughput, frame pacing, startup, memory or audio before accepting a change. Report measured values separately from targets.

---

## Verification Gate

Use the single source of truth in [AGENTS.md](../AGENTS.md#6-verification-gate-single-source-of-truth) (`python tools/verify.py --fast` during iteration, `python tools/verify.py --full` before completing any task).
