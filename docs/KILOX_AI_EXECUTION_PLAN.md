# Kilox AI Execution Plan

**Version:** 2.2 (2026-12-07)

**Current baseline:** 13-crate Rust workspace and clean-room Java sources in `classlib/src/`, verified against primary specifications for CLDC 1.1 (JSR-139), MIDP 2.0/2.1 (JSR-118), JSR-120/205, JSR-82, JSR-135, JSR-184, JSR-239, JSR-75, Nokia UI 1.0–2.0, Vodafone v10, Siemens Audio/Feedback, and HI Corporation Micro3D V3.

**Long-term target:** Cross-platform Java ME VM (Desktop, Android/iOS, Console, Web/WASM, Libretro/RetroArch) with a pure **CLDC 1.0/1.1** core and pluggable profiles (**MIDP 2.0/2.1** first, followed by **DoJa/Star** and **WIPI-Java** after MIDP matures; CLDC 8 and native WIPI-C are out of scope).

**Document role:** Single active execution queue of atomic tasks for AI agents and contributors. Historical audit closure evidence is archived in `docs/archive/AUDIT_EXECUTION_PLAN.md`. Clean-room, `GPL-3.0-only`, `unsafe`, and test rules follow [AGENTS.md](../AGENTS.md).

---

## Working With This Plan

Hand off **one sub-task (`P3.4`, `P5.1`, etc.) per session**—never an entire phase at once:

```text
Read AGENTS.md and docs/KILOX_AI_EXECUTION_PLAN.md.
Complete ONLY sub-task [ID, e.g. P3.4] end to end.
Follow all constraints, verify guest-visible semantics against the cited primary specs, and run the verification gate before finishing.
Do not refactor outside the scope of this sub-task.
Report: (1) modified files, (2) exact commands and actual verification results, and (3) residual technical notes.
```

---

## Execution Order & Dependencies (Impact-First)

Task IDs remain stable across revisions so cross-references do not break; execution order reflects real-world game impact and measurement discipline:

```text
Phase 1 (Foundation, WASM, & Major Debt Cleanup) — DONE
  P1.1 (Docs sync) → P1.2 (WallClock + locale + WASM CI) → P1.3 (MSRV + kilox-3d determinism)
  → P1.4a–c (Retire legacy VM checkpoint codec) → P1.5 (Anti-panic lints on 5 clean crates)

Phase 2 (Cross-Platform Core & Quick Compatibility Wins) — DONE
  P2.1–P2.3 (kilox-libretro + C ABI validation) · P2.4 (Charsets, DeviceProfile, keyRepeated, shims)

Phase 3 (Shrink kilox-vm Toward Pure CLDC 1.1) — DONE
  P3.1 (StringBuffer, Timer, RecordComparator) — DONE
  P3.2 (Relocate media decoders to kilox-audio) — DONE
  P3.3 (java.io streams & RecordEnumeration + panic cleanup) — DONE
  P3.4 (Split classlib bundles: cldc, midp, shared-3d) — DONE
  P3.5 (Pragmatic LCDUI: TextBox/Gauge/DateField/CustomItem wired + Alert/AlertType/Choice/ChoiceGroup/List/StringItem/TextField migrated to classlib) — DONE
    │
    ▼
  P5.1 (Reproducible Benchmark Baseline / Audit A.2) — DONE
  P5.3 (Modern Save/Load State + retro_serialize) — DONE
  P5.2 (Dual-interpreter evaluation & synchronized fast-path optimization / Audit E.4e) — DONE
    │
    ▼
Phase 4 (Real-Workload Compatibility First; Speculative APIs On-Demand)
  Priority 1 (Real-game compass) — DONE:
    P4.3 (JSR-184 M3G 1.1 & Mascot Capsule V3 / Audit E.1) — DONE
    P4.4 (Nokia UI 1.0–2.0 non-OS, DirectGraphics, Sound, Multi-Touch / Audit E.3) — DONE
  Priority 2 (Lightweight MMAPI & catalog-driven vendors):
    P4.2a (Honest MMAPI properties, MetaDataControl, StopTimeControl, clean video/capture rejection) — DONE
    P4.5a (Vodafone v10 audio + Siemens Melody/MelodyComposer/Light/Vibrator) — DONE
    P4.5c (Sandboxed JSR-75 FileConnection via VirtualFileSystem: Send + MemoryVfs) — DONE
  On-Demand (Only when triggered by real game/frontend needs):
    P4.1  (JSR-120/205 SMS & JSR-82 Bluetooth host traits)
    P4.2b (Optional VideoDecoder, CameraCapture, AudioCapture host traits)
    P4.5b (Siemens 2D Graphics: ExtendedImage, GraphicObject/Manager, Sprite, TiledBackground)

Phase 5 (Multi-Profile Expansion; P5.1–P5.3 DONE)
  P5.4 (New profiles after MIDP matures: kilox-doja → kilox-wipi) ◄── NEXT (after MIDP catalog maturity)
```

---

## Open CI & Release Verification Items (Tracked With Audit)

These items are independent of feature phases and should be closed whenever the target environment is available:
- **Ubuntu CI & native Linux workspace gate (`Audit A.1` & `C.4`):** **Done.** Verified green on GitHub Actions `ubuntu-24.04` (Rust 1.100.0, run `#47749825484`, commit `24662cd`) across classlib reproducibility, `fmt`, `clippy`, isolated feature builds, `wasm32` + `aarch64-linux-android` cross-checks, `cargo doc`, and full workspace tests.
- **RetroArch GUI smoke (`P2.3`):** Load the release `kilox_libretro` library in a local RetroArch GUI installation to complement the verified C ABI host harness.

---

## PHASE 1 — Foundation Stabilization, Web/WASM Readiness, & Debt Cleanup

**Done.** All tasks `P1.1` through `P1.5` are verified.

### `P1.1` · Synchronize Source-of-Truth Documentation
- **Status:** Done. Audited crate counts, classlib sources, profile target boundaries (CLDC 1.0/1.1 core with pluggable MIDP → DoJa → WIPI-Java; CLDC 8 and WIPI-C excluded), and local documentation links across `README.md`, `AGENTS.md`, `docs/README.md`, `docs/roadmap.md`, `docs/architecture.md`, and this plan.

### `P1.2` · Remove `SystemTime::now()`, Host-Injected `microedition.locale`, & `wasm32` CI
- **Status:** Done. Removed `std::time::SystemTime::now()` from core crates (`WallClock::at(0)` fallback; host-supplied `EngineConfig.initial_wall_clock_millis`), normalized host-injected `microedition.locale` with `"en-US"` default per [MIDP 2.0 `java.lang` System Properties](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/java/lang/package-summary.html#package_description), and added mandatory `wasm32-unknown-unknown` FFI checks to `.github/workflows/rust.yml`.

### `P1.3` · `kilox-3d` Determinism & MSRV Evaluation
- **Status:** Done. Software texture cache uses `BTreeMap<TextureId, CachedTexture>` with deterministic retention order and fallible pixel/mipmap allocations. Locked dependency metadata requires at most Rust 1.90 (`ordered-float 5.5.1` via `wgpu-hal 29.0.4`); workspace code sets MSRV **1.95** due to `AtomicU64::try_update` / `AtomicI64::try_update` ([Rust 1.95](https://blog.rust-lang.org/2026/04/16/Rust-1.95.0/)).

### `P1.4` · Retire Legacy VM Checkpoint Codec
**Done.** Modern save/load state is tracked in [P5.3](#p53--modern-saveload-state-retro_serialize).
- **`P1.4a`:** Migrated 119 functional test files off `checkpoint()` onto `fork_detached()`, direct continuation, or session replay.
- **`P1.4b`:** Removed legacy checkpoint suites and dev-dependency flags while preserving all 550 regular integration tests and 3,627 assertions.
- **`P1.4c`:** Removed the legacy VM/MIDP checkpoint codec, APIs, Cargo features, and CI jobs (880 workspace tests passing, 3 benchmarks ignored).

### `P1.5` · Lock Anti-Panic Lints on 5 Clean Crates
- **Status:** Done. Production builds of `kilox-3d`, `kilox-host`, `kilox-graphics`, `kilox-classfile`, and `kilox-ffi` enforce `deny` for `clippy::unwrap_used`, `clippy::expect_used`, and `clippy::panic`.

---

## PHASE 2 — Cross-Platform Core (`kilox-libretro`) & Compatibility Quick Wins

**Status:** Done. C ABI frontend validation is covered in `P2.3`; local RetroArch GUI smoke remains tracked under Open CI & Release Verification Items.

### `P2.1` · `crates/kilox-libretro` Scaffolding (Video, Audio, Input)
- **Status:** Done. Exposes Libretro C ABI v1 (`cdylib` + `rlib`) over `KiloxEngine` with zero new external dependencies, 240×320 initial framebuffer, 60 Hz frame clock, 44.1 kHz stereo PCM, and RetroPad + pointer on port 0. Verified via 25-export C ABI test harness. [Official `libretro.h`](https://github.com/libretro/RetroArch/blob/master/libretro-common/include/libretro.h).

### `P2.2` · RMS Save, SoundFont, & Core Options in `kilox-libretro`
- **Status:** Done. Wired `GET_SAVE_DIRECTORY` (31) for per-digest RMS slots, `GET_SYSTEM_DIRECTORY` (9) for optional SoundFonts, and `SET_VARIABLES` / `GET_VARIABLE` / `GET_VARIABLE_UPDATE` (15–17) for profile, resolution, locale, and live instruction budget updates.

### `P2.3` · End-to-End Libretro Validation & `kilox-ffi` API Audit
- **Status:** Done (C ABI). Release Windows DLL executed `lcdui-form-command-48_0.jar`, `classlib-game-48_0.jar`, `midi-rms-48_0.jar`, and `m3g-world.jar` for 64 ticks each with content reload and durable RMS. Added `KiloxEngine::activate_visible_command` for Libretro softkeys. [Libretro guide](../crates/kilox-libretro/README.md).

### `P2.4` · Real-MIDlet Compatibility Quick Wins (Charsets, Profiles, `keyRepeated`, Shims)
- **Status:** Done (892 passing, 3 benchmarks ignored). Shared Windows-1252, Windows-1251, Shift_JIS, and GBK decoding across `String`, `InputStreamReader`, and `OutputStreamWriter` via locked `encoding_rs` ([WHATWG Encoding Standard §9, §10.1, §12.3](https://encoding.spec.whatwg.org/)); added `NokiaS40`, `NokiaTouch`, and `Siemens` profiles with honest capability reporting; wired host `Canvas.keyRepeated` ([MIDP Canvas](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Canvas.html)); grounded `MIDlet.checkPermission` ([MIDP `checkPermission`](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/midlet/MIDlet.html#checkPermission(java.lang.String))); added Motorola Fun Lights / Lighting / Vibrator stubs ([MOTOMAGX Guide, Ch. 30](https://web.mit.edu/21w.789/www/papers/Java_ME_Developer_Guide_for_MOTOMAGX.pdf#page=131)). [Compatibility tests](../tests/session_snapshot/quick_compatibility_tests.rs).

---

## PHASE 3 — Shrinking `kilox-vm` Toward a Pure CLDC 1.1 Core

> **Rationale.** Separating MIDP libraries and media decoders from `kilox-vm` reduces coupling and keeps MIDP-specific state outside the CLDC core for save states (`P5.3`) and future pluggable profiles (`P5.4`).

### `P3.1` · Batch 1 Migration (`RecordComparator`, `StringBuffer`, `Timer`) to `classlib/src/`
- **Status:** Done (895 passing, 3 benchmarks ignored). Migrated `RecordComparator` declarations/constants ([JSR-118 RecordComparator](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/rms/RecordComparator.html)), `StringBuffer` over `char[]` with synchronized `String(StringBuffer)` snapshot ([JSR-139 StringBuffer](https://nikita36078.github.io/J2ME_Docs/docs/cldc-1.1/java/lang/StringBuffer.html)), and `Timer`/`TimerTask` backed by guest `Thread` and `Object.wait(long)` ([JSR-118 Timer](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/java/util/Timer.html)).

### `P3.2` · Relocate Media Decoders (`amr-nb`, `nanomp3`, etc.) Out of `kilox-vm`
- **Status:** Done (896 passing, 3 benchmarks ignored). `kilox-vm` no longer depends on `amr-nb`, `nanomp3`, or `kilox-audio`. All decoders and probes live in `kilox-audio/src/decode/` behind `kilox-host::audio::AudioDecoder` with shared 4 MiB encoded / 16 MiB decoded caps. [JSR-135 Manager](https://docs.oracle.com/javame/config/cldc/opt-pkgs/api/mm/jsr135/javax/microedition/media/Manager.html) · [RFC 3839 §3](https://www.rfc-editor.org/rfc/rfc3839.html#section-3) · [RFC 4867 §§5.1, 5.3](https://www.rfc-editor.org/rfc/rfc4867.html#section-5).

### `P3.3` · Batch 2 Migration (`java.io` Streams & `RecordEnumeration`) + Panic Cleanup
- **Status:** Done (897 passing, 0 failed, 3 GPU benchmarks ignored; `kilox-classlib.jar` reproducible at `401,147` bytes; `fmt`, `clippy`, `wasm32`, and `aarch64-linux-android` passing).
- **Streams (`java.io`):** Migrated `ByteArrayInputStream`, `ByteArrayOutputStream`, `DataInput`/`DataInputStream`, `DataOutput`/`DataOutputStream`, `PrintStream`, and `InputStreamReader` into `classlib/src/java/io/` with thin `NativeRegistry` hooks (1 MiB buffer policy, `System.out`/`System.err` diagnostics sink, shared `legacy_charset.rs` decoding). Deleted `data_input.rs`, `data_output.rs`, `print_stream.rs`, `input_stream_reader.rs`, and `input_stream_reader_codec.rs`. [CLDC 1.1 `java.io`](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/package-summary.html).
- **RMS Enumeration (`javax.microedition.rms`):** Migrated `RecordEnumerationImpl` and `RecordStoreEvents` into `classlib/src/javax/microedition/rms/` with three `NativeRegistry` hooks (`RmsRecordIds`, `RmsStoreVersion`, `RmsStoreListeners`). Deleted `rms_enumeration.rs`, `rms_enumeration/`, `ObjectBody::RecordEnumeration`, `Op::RmsEnumeration`, and 4 `ClassId` variants. Zero production `.unwrap()`/`.expect()`/`panic!()`/`unreachable!()` remain in touched VM modules (`rms.rs`, `rms_binding.rs`, `natives.rs`, `classlib.rs`, `program_inspection.rs`, `gc.rs`, `standard_streams.rs`, `legacy_charset.rs`). [MIDP 2.0 `RecordEnumeration`](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/rms/RecordEnumeration.html).

---

### `P3.4` · Split `classlib/` Bundles (`cldc`, `midp`, `shared-3d`)
- **Status:** Done (899 passing, 0 failed, 3 GPU benchmarks ignored; `fmt`, `clippy`, `wasm32`, and `aarch64-linux-android` passing).
- **Reproducible profile JARs:** `tools/build_classlib.py` compiles `classlib/src/` into three disjoint CLDC 1.1 (v48.0) archives and enforces zero `javax/`/`com/` constant-pool references in `cldc`: `kilox-classlib-cldc.jar` (44 classes, 68,687 bytes), `kilox-classlib-midp.jar` (177 classes, 299,520 bytes), and `kilox-classlib-shared-3d.jar` (13 classes, 32,984 bytes). Removed the legacy monolithic `kilox-classlib.jar`.
- **Pluggable profile loader:** `kilox-vm` embeds only `kilox-classlib-cldc.jar` and accepts ordered `&[ClasslibBundle]` (`Cldc`, `StaticArchive`, `OwnedArchive`, `'static + Send`, `#[non_exhaustive]`) via `IntProgram::prepare_*_with_classlibs`. `kilox-midp` embeds `midp` + `shared-3d` and passes `midp_classlib_bundles()` (`[cldc, midp, shared-3d]`) when preparing sessions. Regressions verify CLDC isolation, `shared-3d` isolation, `OwnedArchive` loading, and typed rejection of corrupt bundles.

---

### `P3.5` · Pragmatic LCDUI Wiring & Clean Widget Migration
- **Status:** Done (901 passing, 0 failed, 3 GPU benchmarks ignored; `classlib` reproducible at 243 classes: `cldc` 44 / `midp` 186 / `shared-3d` 13; `fmt`, `clippy`, `wasm32`, and `aarch64-linux-android` passing). `Display`, `Canvas`, `Graphics`, `Image`, `Font`, and `Form` remain thin native handles by design; zero high-level LCDUI widgets remain in `ObjectBody`.
- **Priority 1 — `TextBox`, `Gauge`, `DateField`, `ImageItem`, `Spacer`, & `CustomItem`:** Wired `TextBox` (`ui_displayable.rs`, `ui.rs`: `PASSWORD` masking, `UNEDITABLE` styling, vertical scrolling, keypad editing, `visible_text_box` / `edit_text_box`), `Gauge` (definite/indefinite bars, Left/Right stepping, `ItemStateListener`, `set_gauge_value`), `DateField` (timezone-aware Gregorian rows, `edit_date_field`), `ImageItem`, `Spacer`, and full `CustomItem` lifecycle (`showNotify`/`hideNotify`, `_kiloxMeasure`, clipped `paint(g, w, h)`, `repaint()`/`invalidate()`, key + local-translated pointer dispatch) via `LcduiBridge.notifyItemDirty`. Verified in [lcdui_widgets_tests.rs](../tests/lcdui/lcdui_widgets_tests.rs). [MIDP 2.0 `TextBox`](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/TextBox.html) · [MIDP 2.0 `CustomItem`](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/CustomItem.html) · [MIDP 2.0 `Gauge`](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Gauge.html) · [MIDP 2.0 `DateField`](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/DateField.html).
- **Priority 2 — `Alert`/`AlertType`, `Choice`/`ChoiceGroup`/`List`, `StringItem`, & `TextField` (`-1,398` net Rust LOC):** Migrated all five remaining widget families into `classlib/src/javax/microedition/lcdui/` (`Alert`, `AlertType`, `Choice`, `ChoiceData`, `ChoiceGroup`, `List`, `StringItem`, `TextField`, deduplicating `TextBox` validation). Removed `ObjectBody::{Alert, ChoiceGroup, List, StringItem, TextField}`, `ClassId::{Alert, AlertType, Choice, ChoiceGroup, List, StringItem, TextField}`, 65 hardcoded `form_binding::Call` variants, `alert_constants.rs`, `command::constant_record`, and the last hardcoded UI constant installation in `scheduler.rs`, leaving `alert.rs`, `choice.rs`, `list.rs`, and `form.rs` panic-free and preserving all host inspection/interaction APIs (`visible_list`, `select_list_element`, `visible_choice_groups`, `select_choice`, `visible_text_fields`, `edit_text_field`). [MIDP 2.0 `Alert`](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Alert.html) · [MIDP 2.0 `Choice`](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Choice.html) · [MIDP 2.0 `List`](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/List.html) · [MIDP 2.0 `TextField`](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/TextField.html).

### Level 3 · CLDC Core and MIDP Profile Boundary

- **Done (`L3.2`–`L3.5`, `L2.3`).** `kilox-vm` owns the CLDC engine and generic profile hooks. `kilox-midp` owns the MIDP profile, its natives, and RMS. The VM is organized into `load`, `interp`, `runtime`, and `debug`, and all workspace crates enforce the production anti-panic lints. See [Architecture](architecture.md).
- The closing audit verified typed rejection of invalid `IntMachine` entry points and platform-class shadowing, interpreter parity, and the full workspace gate.
- Lines of code (LOC) are an advisory indicator. Completion depends on clear crate boundaries, cohesive code, and verified behavior. The earlier estimate of roughly 30,000 LOC carries no acceptance requirement.

---

## PHASE 4 — Compatibility & API Expansion (Real-Workload First)

> **Core Principle:** Any API touching OS/hardware resources (Bluetooth, SMS, Video, Camera, Haptics, Clipboard, Files) **must** go through optional `Send` traits in `kilox-host` (zero `unsafe`) so core crates stay WASM/Libretro-safe. Prioritize work by real-game compatibility impact; defer speculative host traits until a real game or frontend needs them.

### Priority 1 — High-Impact Real-Game Compatibility

#### `P4.3` · JSR-184 (M3G 1.1) & Mascot Capsule Micro3D V3 (Closes Audit `E.1`)
- **Status:** Done.
- **Primary references:** Original Japanese HI Corporation `BAC6`/`TRA4` Ver 2.1 manuals and Mascot Capsule V3 Javadoc (`Figure`, `Graphics3D`, `Effect3D`), plus JSR-184 M3G 1.1 specification.
- **M3G 1.1 fixes (`classlib/src/javax/microedition/m3g/`):**
  - `SkinnedMesh`: added weighted 3x3 inverse-transpose normal skinning, nearest-integer position quantization, skeleton-descendant validation, duplicate-entry merging, and normalized weights in `getBoneVertices()`.
  - `MorphingMesh`: added normal, vertex color (3/4-component clamped `[0, 255]`), and multi-unit texture-coordinate morphing plus JSR-184 `MORPH_WEIGHTS` zero-padding for shorter animation tracks.
  - `Group.pick` / `RayIntersection`: added barycentric `texS`/`texT` interpolation with `Texture2D` transforms, vertex normal interpolation, null-`Appearance` skip, `PolygonMode` culling/winding (with mirrored-transform parity), and camera-space `Sprite3D` picking with `CompositingMode.alphaThreshold` and depth ordering vs `Mesh`.
  - `M3gSpriteQuad` / `Object3D` / `Loader`: added null-`Appearance` guard on `Sprite3D`, `AnimationController.getWeight()` suppression and multi-track blending in `Object3D.animate()`, and relative URI normalization (`\` / `.` / `..`) in `Loader.resolveUri()`.
- **Mascot Capsule V3 (`E.1`, `crates/kilox-3d/src/mascot/`, `classlib/src/com/mascotcapsule/micro3d/v3/`, `natives/mascot.rs`):**
  - Expanded packed MBAC v5 (`model.rs`) to decode the variable-length pattern/texture count table (`w20 = num_textures`, `w22 = num_patterns`, `w24 = num_colors`), multi-pattern models, multi-texture models, RGB24 palette flat polygons, and mixed flat+textured continuous bitstreams (`3,299/3,299` real MBAC v5 files matched to the exact byte).
  - Implemented real MTRA v4/v5 (`action.rs`) 28-byte header + 7 bone track types (`0..=6`, `Scale -> Roll -> Rotate -> Translate`) + v5 dynamic-polygon visibility keyframes (`485/485` MTRA v5 + `2/2` MTRA v4 files matched to the exact byte), preserving legacy matrix-track compatibility.
  - Wired per-polygon pattern filtering (`Figure.setPattern` `(1 << (n - 1))` + MTRA v5 dynamic polygons), multi-texture `Figure.setTexture(Texture[])` slot binding, and deterministic `BTreeMap` batching for per-polygon `doubleFace`, `blendMode` (`normal`/`half`/`add`/`sub`), `colorKey`, `lighting`, and `sphereMap` flags.
- **Verification:** Clean-room guest probes [`M3gSpecFixesProbe.java`](../tests/fixtures/java/M3gSpecFixesProbe.java) (`tests/graphics_3d/m3g_loader_anim_tests.rs`) and [`MascotV5Probe.java`](../tests/fixtures/java/MascotV5Probe.java) (`tests/graphics_3d/mascot_guest_tests.rs`), unit suites in `kilox-3d`, and shared software + `wgpu` parity tests in [`fixed_function.rs`](../crates/kilox-3d/tests/support/fixed_function.rs) (`mascot_blending_and_colorkey`, `lights`, `second_texture`). Black-box interactive 545-JAR 3D sweep (`442` M3G, `86` Mascot Capsule, `11` M3G+Mascot, `6` Fishlabs): **`496/545` (91.0%)** rendered (`M3G` `399/442`, `Mascot Capsule` improved `62/86 -> 81/86` [94.2%, 0 timeouts, 0 MBAC/MTRA load errors], `M3G+Mascot` improved `3/11 -> 11/11` [100.0%], `Fishlabs` `5/6`).

#### `P4.4` · Nokia UI 1.0–2.0 (Non-OS) & Multi-Touch (Closes Audit `E.3`)
- **Status:** Done.
- **Primary references:** Nokia SDK 2.0 Javadocs (`com.nokia.mid.ui`, `com.nokia.mid.ui.gestures`, `com.nokia.mid.ui.multipointtouch`, `com.nokia.mid.sound`) and original Nokia UI 1.1 documentation.
- **Implemented:**
  1. **Nokia UI 1.0–1.1:** Audited and expanded `DirectGraphicsImpl` byte pixel formats (`TYPE_BYTE_1_GRAY`, `TYPE_BYTE_1_GRAY_VERTICAL`, `TYPE_BYTE_2_GRAY`, `TYPE_BYTE_4_GRAY`, `TYPE_BYTE_8_GRAY`, `TYPE_BYTE_332_RGB`) with atomic `getPixels` pre-validation alongside verified short/int formats and flip/rotate manipulations; fixed `DirectUtils.createImage(byte[], int, int)` mutability; fixed `com.nokia.mid.sound.Sound` state transitions (`init` release-on-error, `play` restart events, `resume` before first play, `release` stop-before-uninit, `getConcurrentSoundCount` validation, non-silent minimum gain).
  2. **Host traits & FFI:** Added optional `Send` host traits `DeviceFeedback` and `HostClipboard` plus `MultiPointerInput` / `InputEvent::MultiPointer` in `kilox-host` (preserving `PointerInput` and `KiloxEngine::send_pointer`), serialized in `SessionTimeline` snapshots, and wired through `SessionServiceHandler`, `HeadlessSession`, `MidletRuntime`, and `KiloxEngine` (`EngineConfig.{device_feedback,clipboard}` + `KiloxEngine::send_multi_pointer`). Added virtual-clock `DeviceControl.getUserInactivityTime()` / `resetUserInactivityTime()`.
  3. **Nokia UI 1.2–2.0 (non-OS) & profiles:** Added `DirectUtils.STYLE_LIGHT` + `DirectUtils.getFont`, `Clipboard.copyToClipboard`, `CanvasItem`/`TextEditor`/`TextEditorListener`, corrected `MultipointTouch` constants & static methods (`getMaxPointers`/`getState`/`getX`/`getY`), and implemented pure-Java `GestureRegistrationManager`/`GestureInteractiveZone`/`GestureRecognizer` (tap, long-press, drag, drop, flick, 2-finger pinch, recognition start/end) dispatched from the VM UI lane on `DeviceProfile::NokiaTouch`. Updated `DeviceProfile` (`NokiaS40` -> `"1.4"`, `NokiaTouch` -> `"1.6"`, truthful `com.nokia.mid.ui.{gestures,multipointtouch}`), and added safe OS-specific stubs (`SoftNotification`, `CategoryBar`) reporting `"false"` capability properties.
- **Verification:** Clean-room guest & FFI suites in [`tests/lcdui/nokia_ui20_tests.rs`](../tests/lcdui/nokia_ui20_tests.rs) (`NokiaUi20Probe`), [`tests/cldc_lib/system_properties_guest.rs`](../tests/cldc_lib/system_properties_guest.rs) (`JsrPropertiesProbe`), [`tests/lcdui/nokia_graphics_tests.rs`](../tests/lcdui/nokia_graphics_tests.rs), [`tests/lcdui/device_lights_guest_tests.rs`](../tests/lcdui/device_lights_guest_tests.rs), and `crates/kilox-ffi/src/tests.rs`.

---

### Priority 2 — Lightweight MMAPI & Catalog-Driven Vendors

#### `P4.2a` · Honest MMAPI Properties & Lightweight Controls
- **Status:** Done.
- **Primary references:** JSR-135 MMAPI 1.1 specification (`javax.microedition.media` system properties, `PlayerListener.STOPPED_AT_TIME`, `MetaDataControl`, `StopTimeControl`).
- **Implemented:**
  1. **Honest JSR-135 system properties (`crates/kilox-vm/src/execution/{vm/types.rs,cldc/system.rs}`, `crates/kilox-midp/src/session.rs`):** Exposed `supports.mixing="true"` and dynamic `supports.audio.capture` / `supports.video.capture` / `supports.recording` (default `"false"`, wired through `SessionServiceHandler` hooks for future `P4.2b` host adapters), keeping `audio.encodings`, `video.encodings`, `video.snapshot.encodings`, and `streamable.contents` at `null` while capture/streaming remain unsupported.
  2. **Bounded metadata extraction (`crates/kilox-host/src/audio.rs`, `crates/kilox-audio/src/{metadata.rs,decode.rs}`):** Added default `AudioDecoder::extract_metadata` (`MAX_METADATA_ENTRIES = 16`, `MAX_METADATA_KEY_BYTES = 64`, `MAX_METADATA_VALUE_BYTES = 256`) with panic-free parsers for WAV `LIST/INFO`, MP3 ID3v2.2/2.3/2.4 + ID3v1 fallback, SMF MIDI meta events (`0xFF 0x02`/`0x03`), iMelody (`NAME:`/`COMPOSER:`), Nokia OTA (`BasicSongType`), and ISO-BMFF `moov/udta/meta/ilst`.
  3. **`MetaDataControl`, `StopTimeControl`, & Snapshot v2 (`crates/kilox-vm/src/execution/midp_media/`, `crates/kilox-vm/src/execution/snapshot/media_ui.rs`, `classlib/src/javax/microedition/media/control/`):** Implemented `MetaDataControl` (exposed only when metadata keys exist; `null`/unknown key throws `IllegalArgumentException`, closed player throws `IllegalStateException`) and `StopTimeControl` (`RESET = Long.MAX_VALUE`, virtual-clock deadline scaling with `RateControl`/`TempoControl`, `PlayerListener.STOPPED_AT_TIME` boxed `Long` delivery, immediate stop when `stopTime <= position`, auto-reset after firing, double-set `IllegalStateException` while started), plus `SNAPSHOT_SCHEMA_VERSION = 2` preserving active `stop_time`, `metadata`, and queued `StoppedAtTime` events.
- **Verification:** Unit suites in `kilox-audio` (`metadata::tests`) and `kilox-vm` (`midp_media::player::tests`), plus clean-room guest & snapshot suite [`tests/media_net_rms/mmapi_controls_tests.rs`](../tests/media_net_rms/mmapi_controls_tests.rs) (`MmapiControlsProbe.java`) covering MMAPI properties, WAV/MIDI/MP3 metadata, `StopTimeControl`, clean `MediaException` rejection of capture/RTSP/video MIME and video-only 3GP, `null` `VideoControl`/`RecordControl`, and mid-playback snapshot round-trip.

#### `P4.5a` · Vodafone v10 Sound & Siemens Audio/Feedback
- **Status:** Done.
- **Primary references:** Vodafone VSCL 1.0/1.1 Javadoc (`com.vodafone.v10.sound.{Sound,SoundEventType,SoundPlayer,SoundTrack,SoundTrackListener}`) and Siemens MIDP 1.0 Game API Javadoc (`com.siemens.mp.game.{MelodyComposer,Melody,Light,Vibrator}`, `com.siemens.mp.misc.NativeMem`).
- **Implemented (pure Java in `classlib/src/`, zero new Rust VM hooks or external crates):**
  1. Implemented `com.vodafone.v10.sound.{Sound,SoundEventType,SoundPlayer,SoundTrack,SoundTrackListener}` over MMAPI `Manager`/`Player`/`VolumeControl`/`PlayerListener` (reusing `kilox-audio` SMAF/MIDI/WAV/MP3 decoders), with defensive `byte[]` copy, resource loading, 4-track pool allocation (highest-ID `getTrack()`), volume (`0..127`), mute, panpot (`0..127`), synchronous master/slave tracks, `play(0)` endless loop, `kill()`/`disposePlayer()`, and `EV_END`/`EV_PAUSE` callbacks.
  2. Implemented `com.siemens.mp.game.{MelodyComposer,Melody}` (extending `com.siemens.mp.misc.NativeMem`) with exact spec-verified `TONE_*` / `TONELENGTH_*` / repeat / mark constants compiled into bounded JSR-135 `ToneControl` sequences (`device://tone`) and `Melody.stop()`.
  3. Wired `com.siemens.mp.game.{Light,Vibrator}` to `DeviceControl` / `DeviceFeedback` (`setLightOn`/`setLightOff`, `triggerVibrator`/`startVibrator`/`stopVibrator`, safely ignoring hardware rejection).
- **Verification:** Clean-room guest probe [`VendorAudioFeedbackProbe.java`](../tests/fixtures/java/VendorAudioFeedbackProbe.java) verified in [`tests/media_net_rms/vendor_audio_tests.rs`](../tests/media_net_rms/vendor_audio_tests.rs).

---

### On-Demand — Deferred Until Triggered by Real Games or Frontends

#### `P4.1` · JSR-120/205 (SMS/WMA) & JSR-82 (Bluetooth) via `kilox-host`
- **Trigger:** Implement only when real games or a frontend require virtual SMS sandbox handling or multiplayer Bluetooth bridging; until then, keep clean `SecurityException` / unsupported discovery.
- **Design when triggered:** Optional `MessageTransport: Send` (`sms://`, `TextMessage`/`BinaryMessage`, `MessageListener`) and `BluetoothTransport: Send` (`LocalDevice`, async `DiscoveryAgent`, `btspp://`, `btl2cap://`) in `kilox-host`, advertising JSR-120/205 and JSR-82 properties **only** when the corresponding host adapter is attached.

#### `P4.2b` · Optional `VideoDecoder`, `CameraCapture`, & `AudioCapture` Host Traits
- **Trigger:** Implement only when a desktop/mobile frontend is ready to supply a platform video decoder or microphone/camera capture backend.
- **Design when triggered:** Optional `AudioCapture: Send` (`capture://audio`), `VideoDecoder: Send`, and `CameraCapture: Send` (`video/3gpp`, `video/mp4`, `capture://video`) in `kilox-host`, paired with `VideoControl` (`initDisplayMode`, `setDisplayLocation`, `setDisplaySize`, `setVisible`, `getSnapshot`) compositing host-decoded ARGB frames into the logical screen.

#### `P4.5b` · Siemens 2D Graphics (`com.siemens.mp.game.*` / `com.siemens.mp.ui.Image`)
- **Trigger:** Implement only when real Siemens MIDlets in a game catalog require Siemens 1-bit/8-bit bitmap decoding and sprite/tile compositing.
- **Design when triggered:** Pure-Java `ExtendedImage`, `GraphicObject`, `GraphicObjectManager`, `Sprite`, `TiledBackground`, and `com.siemens.mp.ui.Image` bitmap helpers over MIDP `Image`/`Graphics`/`createRGBImage`.

#### `P4.5c` · Sandboxed JSR-75 `FileConnection` (`VirtualFileSystem: Send`)
- **Status:** Done.
- **Primary references:** JSR-75 FileConnection Optional Package 1.0 Final Release (`javax.microedition.io.file.{FileConnection,FileSystemRegistry,FileSystemListener,ConnectionClosedException,IllegalModeException}`, RFC 2396 URL rules, system properties `microedition.io.file.FileConnection.version`, `file.separator`, `fileconn.dir.*`).
- **Implemented (pure virtual filesystem in core, zero `std::fs` or OS handles in VM):**
  1. **Host contract & deterministic `MemoryVfs` (`crates/kilox-host/src/vfs.rs`, `vfs/memory.rs`, `vfs/image.rs`):** Added `VirtualFileSystem: Send` positional/chunked trait, strict fail-closed `VfsPath` parser/validator (RFC 2396 `%hh` + unescaped Unicode, blocks remote hosts, `.`/`..`, `\`, `\0`, control bytes, `:`), `*`-only iterative `wildcard_match`, quota-enforced `MemoryVfs` (`BTreeMap`, `standard_phone_layout` `c/`+`e/`, `standard_generic_layout` `root1/`, `fileconn.dir.*` seeding), and CRC-32-verified binary `export_bytes`/`import_bytes`. OS directory mapping remains an optional host/frontend policy behind the same trait.
  2. **Classlib & zero-overhead `Connector` dispatch (`classlib/src/javax/microedition/io/`, `crates/kilox-vm/src/execution/natives/vfs.rs`, `gc_budget.rs`):** Added `ConnectionClosedException`, `IllegalModeException`, pure-Java `KiloxFileConnection` + buffered 4 KiB `KiloxFileInputStream`/`KiloxFileOutputStream`, `FileSystemRegistry`, and on-demand `file:` dispatch from `Connector.open*` (zero extra frames/overhead on HTTP calls; `bundle.rs` and `http_connection.rs` both shrunk).
  3. **Honest discovery & FFI (`crates/kilox-midp/src/session/{vfs_slot.rs,device.rs,midlet.rs}`, `crates/kilox-ffi/src/lib.rs`):** Default-deny when no VFS is attached (`FileConnection.version = null`, `ConnectionNotFoundException`, permission `0`); attaches via `MidletRuntime::set_vfs` / `EngineConfig.vfs` with `DeviceProfile::default_memory_vfs(...)`, advertising `FileConnection.version=1.0`, `file.separator=/`, `fileconn.dir.*`, and `MIDlet.checkPermission("javax.microedition.io.Connector.file.{read,write}")` only when attached.
- **Verification:** Security/codec unit tests in `kilox-host::vfs::memory::tests`, FFI test in `crates/kilox-ffi/src/tests.rs`, and clean-room guest probe [`FileConnectionProbe.java`](../tests/fixtures/java/FileConnectionProbe.java) in [`tests/media_net_rms/file_connection_tests.rs`](../tests/media_net_rms/file_connection_tests.rs).

---

## PHASE 5 — Benchmarks, Modern Save State, Optimization, & Multi-Profile Expansion

### `P5.1` · Reproducible Performance Baseline (Audit `A.2`)
- **Status:** Done. Added deterministic step/GC counters (`executed_steps()`, `gc_collections()`, `gc_reclaimed_objects()`, excluded from `PartialEq`) in `kilox-vm`, clean-room benchmark fixture `tests/fixtures/bench-micro-48_0.jar` (`tests/fixtures/generate_bench_micro.py`), zero-dependency release harness [`crates/kilox-ffi/examples/bench_baseline.rs`](../crates/kilox-ffi/examples/bench_baseline.rs), and recorded full CPU + Vulkan GPU release measurements in [docs/benchmarks.md](benchmarks.md).
- **Headline baseline (`x86_64` Windows, Ryzen 7 7445HS, RTX 4050 Vulkan, `--release`):** Cold boot 2.04–4.66 ms (`m3g-world`: 25.07 ms); pure `hot_loop` compute **264.08 MIPS** vs `synchronized` classlib hot paths **14.13–28.32 MIPS** (0.05x–0.11x — primary target for `P5.2`); GC safepoint median **27.1 us** (512 cap) / **141.4 us** (2,048 cap); 2-thread `wait/notify` **1.12 us/hop**; 2D `240x320` `TiledLayer+16 Sprites+HUD` **0.349 ms** (2,869 FPS); 3D M3G `240x320` **6.105–6.339 ms** software 1x vs **1.806 / 2.450 / 2.220 ms** `wgpu` 1x/2x/4x; buffered audio mixer 256-frame pull **19.90 us** median / **34.60 us** p95 (0.60% of 5.80 ms budget).

### `P5.3` · Modern Save/Load State (`retro_serialize`)
- **Status:** Done. Added zero-dependency, `#![forbid(unsafe_code)]`, panic-free binary snapshot codec ([`crates/kilox-vm/src/snapshot.rs`](../crates/kilox-vm/src/snapshot.rs), `execution/snapshot/{objects,vm,media_ui}.rs`) with `SNAPSHOT_SCHEMA_VERSION` (initial `1`, bumped to `2` in `P4.2a`), `IntProgram::layout_digest()` (pure-Rust SHA-256), trailing IEEE CRC-32, sparse monitor serialization, `PackageInputStream` archive reopening, and atomic staged restore (`StagedSchedulerSnapshot`).
- **Session, FFI & Libretro wiring:** Added `HeadlessSession::{save_snapshot,restore_snapshot}`, `MidletRuntime::{save_snapshot,restore_snapshot}`, `KiloxEngine::{save_state,save_state_into,load_state}`, `AudioMixer::reset_voices()`, `Renderer3dSlot::invalidate_caches()`, atomic durable `RecordStorage` commit before in-memory swap, and `UnresolvedRenderPass` rejection when an M3G target is still bound. Wired `retro_serialize_size`, `retro_serialize`, and `retro_unserialize` in `kilox-libretro` with `RETRO_ENVIRONMENT_SET_SERIALIZATION_QUIRKS` (`RETRO_SERIALIZATION_QUIRK_CORE_VARIABLE_SIZE`), cached size/payload handoff, and padded-buffer support ([`libretro.h`](https://github.com/libretro/RetroArch/blob/master/libretro-common/include/libretro.h)). Verified in [`tests/session_snapshot/snapshot_tests.rs`](../tests/session_snapshot/snapshot_tests.rs), `kilox-ffi`, and `kilox-libretro`.

### `P5.2` · Evaluate Dual-Interpreter Unification & Measured Optimization (Audit `E.4e`)
- **Status:** Done. Evaluated unifying `interpreter.rs` and `hot_loop.rs` + `hot_ops.rs` against `P5.1` release measurements and retained the two-tier architecture (compact 8-byte `HotOp` burst loop + canonical slow-path `interpreter.rs` reference) to preserve ~300 MIPS compute throughput and exact slice-parity testing.
- **Measured optimization (`hot_helpers.rs`, `hot_ops.rs`, `hot_loop.rs`, `scheduler.rs`):** Threaded uncontended monitor acquire/release (`HotMonitorContext`) into `run_hot_burst()` for synchronized instance calls/returns and `monitorenter`/`monitorexit` with full structured-locking parity, and closed the remaining classlib hot-loop fallback holes (`CallKind::Special`, `protected` `GetField`/`PutField`, `PutFieldRefFast`, `AStoreRef`, `ArrayCopyFast`, `StringGetChars`, `DupX1`, `CheckCast`, `InstanceOf`, `BoxedIntValue`, `StringLiteralCached`) while keeping `size_of::<HotOp>() <= 8`.
- **Verified results (`--release`, recorded in [docs/benchmarks.md](benchmarks.md)):** `compute_alu_array` `264.08 -> 298.16 MIPS` (**+12.9%**, zero regression), `sync_baos` `15.80 -> 104.01 MIPS` (**6.58x**), `sync_vector` `14.13 -> 94.69 MIPS` (**6.70x**), `sync_string_buffer` `28.32 -> 74.17 MIPS` (**2.62x**), bounded GC churn (512 cap) `7.355 -> 4.697 ms` (**1.57x**), with 100% hot/slow bit-for-bit slice parity across synchronized contention, `StringBuffer`, `Vector` + subclass protected fields, `ByteArrayOutputStream`, and `System.arraycopy` (`crates/kilox-vm/tests/unit/interpreter_parity.rs`).

### `P5.4` · New Profiles (Only After MIDP Matures)
- **Prerequisites:** MIDP 2.0/2.1 + 3D + Audio stable on real game catalogs, and `P3.4` (`classlib-cldc` split) complete.
- **Order:**
  1. **`crates/kilox-doja` (NTT DoCoMo DoJa 1.0–5.x / Star):** Reuse **CLDC 1.0/1.1** ([NTT DoCoMo DoJa-5.x Guide](https://www.docomo.ne.jp/english/binary/pdf/service/developer/make/content/iappli/technical_data/doja/jguidefordoja5_x_en_080527.pdf)), **Mascot Capsule V3**, and **SMAF/MIDI**. Add `.jam` parser, `IApplication` lifecycle, Scratchpad (over `RecordStorage`), and `classlib-doja` (`com.nttdocomo.ui.*`).
  2. **`crates/kilox-wipi` (WIPI-Java only):** Profile `org.kwis.msp.*` over `classlib-cldc`. Reject native ARM WIPI-C binaries with a typed error; never mix ARM CPU emulation into Kilox.

---

## Mandatory Verification Gate (Every Commit)

```sh
# Fast local iteration (guardrails, fmt, clippy, crate unit tests):
python tools/verify.py --fast

# Full CI-equivalent gate (required before completion):
python tools/verify.py --full
```
