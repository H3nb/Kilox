# Kilox AI Execution Plan

**Version:** 2.7 (2026-12-25)

**Long-term target:** Cross-platform Java ME VM (Desktop, Android/iOS, Console, Web/WASM, Libretro/RetroArch) with a pure **CLDC 1.0/1.1** core and pluggable profiles (**MIDP 2.0/2.1** first, followed by **DoJa/Star** and **WIPI-Java** after MIDP matures; CLDC 8 and native WIPI-C are out of scope).

**Document role:** Active execution queue of open tasks, triggers, dependencies, and acceptance criteria for AI agents and contributors. Historical audit closure evidence is archived in `docs/archive/AUDIT_EXECUTION_PLAN.md`. See [licensing.md](licensing.md) for per-component licenses. Clean-room, `unsafe`, and test rules follow [AGENTS.md](../AGENTS.md).

---

## Working With This Plan

Hand off **one stage or a coherent group of related tasks per session**. Each ID remains an acceptance checkpoint. Use the [verification gate](#verification-gate) for test and commit cadence.

```text
Read AGENTS.md and docs/KILOX_AI_EXECUTION_PLAN.md.
Complete the assigned range [first ID through last ID] in this session.
Check prerequisites and guest-visible semantics against the cited primary specs.
Run focused tests per increment and make regular scoped commits when authorized.
Keep cleanup within the assignment. Close with integration checks, full verification and independent audit.
Report IDs, commit hashes, test commands and results, audit findings, blockers and next eligible work.
```

---

## Execution Order & Dependencies

Task IDs remain stable across revisions so cross-references do not break.

```text
Completed Foundation & MIDP Baseline (Phases 1–3, P4.2a/P4.3/P4.4/P4.5a/P4.5c, P5.1–P5.3) — DONE

Open Release Verification:
  P2.3 (RetroArch GUI smoke on a local RetroArch installation; C ABI harness DONE)

Public API stabilization for kilox-ffi (planned independently of profile expansion):
  SDK1 → SDK2 → SDK3 → SDK4A (Libretro and Desktop)
                  └──→ SDK4B (native adapter after SDK3B and SDK3D) → SDK5
  SDK4A + SDK5D → SDK6A (Rust API) → SDK6B (restore and saves)
                → SDK6C (distribution) → SDK6D (candidate qualification) → owner review

Phase 4 On-Demand (Triggered only by real game or frontend needs):
  P4.1  (JSR-120/205 SMS & JSR-82 Bluetooth host traits)
  P4.2b (Optional VideoDecoder, CameraCapture, AudioCapture host traits)
  P4.5b (Siemens 2D Graphics: ExtendedImage, GraphicObject/Manager, Sprite, TiledBackground)

Phase 5 Multi-Profile Expansion:
  P5.4 (New profiles after MIDP catalog maturity: kilox-doja → kilox-wipi)
Desktop GUI (independent of the profile phases)
  D0 → D1 → D2a → D2b → D3 → D4a → D4b → D5 → D6

SOTA Performance & Maintainability Track (sequential in single workspace):
  S1 (Workspace Build Profiles: ThinLTO + dist)
   ├── S2 (kilox-graphics: SurfaceAlpha + Opaque/BinaryAlpha + Bit-Exact SWAR + Linear Rotations)
   ├── S3a → S3b → S3c (kilox-3d: Modular Raster + Buffer Reuse + PoT Wrap + 4×4 Tile + 3 Fast Paths)
   ├── S4a → S4b → S4c (kilox-wgpu: 3D Ring/Batching + Zero-Copy Immediate 3D + 2D Sprite Cache/Batch)
   ├── S5a → S5b [Data-Gated] (kilox-audio: MIDI Bench + MidiSynthConfig + Wait-Free SPSC + Buffered SMF)
   └── S6a → S6b → S6c → S6d → S6e (kilox-vm: CHA/MIC/Lazy + Compact Heap + SoA Flat Stack + RegOp + Docs)
```

---

## Completed Baseline (Summary)

- **Phases 1–3 & Level 3 (`P1.1`–`P1.5`, `P2.1`–`P2.4`, `P3.1`–`P3.5`, `L3.2`–`L3.5`):** Pure CLDC 1.0/1.1 core in `kilox-vm` with pluggable profile hooks; MIDP profile, LCDUI, media, networking, and RMS in `kilox-midp`; disjoint `classlib` JARs (`cldc`, `midp`, `shared-3d`); `kilox-libretro` C ABI v1; `wasm32` and `aarch64-linux-android` cross-checks; Ubuntu CI gate green. See [Architecture](architecture.md) and [Roadmap](roadmap.md).
- **Phase 4 Shipped (`P4.2a`, `P4.3`, `P4.4`, `P4.5a`, `P4.5c`):** JSR-184 M3G 1.1 & Mascot Capsule V3, Nokia UI 1.0–2.0 (non-OS + multi-touch/gestures), honest MMAPI properties + `MetaDataControl`/`StopTimeControl`, Vodafone v10 & Siemens audio/feedback (`P4.5a`), and sandboxed JSR-75 `FileConnection` (`VirtualFileSystem: Send` + `MemoryVfs`).
- **Phase 5 Shipped (`P5.1`–`P5.3` & `S1`–`S6e`):** Release CPU/GPU/MIDI benchmarks ([Benchmarks](benchmarks.md)), lazy `RegOp` register-tier VM over unified SoA `ThreadStack` and compact `Box<[u64]>` heap, modular tile/fixed-point 3D, batched/zero-copy `wgpu`, wait-free SPSC audio, and modern save/load state ([`P5.3`](#p53--modern-saveload-state-retro_serialize)).

---

## Open Release Verification

- **RetroArch GUI smoke (`P2.3`):** Load the release `kilox_libretro` library in a local RetroArch GUI installation to complement the verified C ABI host harness ([Libretro guide](../crates/kilox-libretro/README.md)).

---

## Public API stabilization for kilox-ffi

**Status** — SDK1 through SDK4A verified on Windows x86-64, including same-host cross-process v4 exchange and the [standalone Rust consumer](../examples/rust-sdk/README.md) with default and minimal features. Cross-architecture exchange and RetroArch-managed files remain unverified. SDK4B1 approved including the narrow unsafe exception. SDK4B2 verified on Windows x86-64. SDK4B3 verified on an Android API 36 emulator with ARM64 translation. SDK5A local archives verified on Windows and the Android emulator. SDK5B validated Swift and C# on Windows x64. iOS ARM64 static archives passed inspection, Xcode linkage and runtime are unverified. Treat proposed names and examples as design targets until verified in the public API. Recheck HEAD, local changes and relevant contracts before editing. Preserve unrelated work, especially changes to Libretro and WGPU. Split large rows into independently tested increments under the same ID.

**Goal** — A frontend can inspect a package, run a MIDlet, present video, play audio, handle input and exchange saves through the safe Rust facade. Native and browser adapters translate that contract. Keep one engine per running game, including the Desktop F11 workbench.

| Owner | Responsibility |
|---|---|
| [kilox-ffi](../crates/kilox-ffi/src/lib.rs) | Public configuration, orchestration, status, presentation access, errors and host integration. Preserve single ownership, `Send`, safe Rust and host-driven time. |
| [kilox-midp](../crates/kilox-midp/src/session/headless.rs) and [kilox-vm](../crates/kilox-vm/src/snapshot.rs) | Guest lifecycle, LCDUI semantics, timeline, RMS, execution and snapshot validation. Reuse existing codecs and package loading. |
| [kilox-audio](../crates/kilox-audio/src/lib.rs) and [kilox-host](../crates/kilox-host/src/platform.rs) | Mixer, synthesis and host service contracts. Hosts own devices, OS resources and presentation handles. |
| Desktop, Libretro and future adapters | Pacing, UI, permissions, platform packaging and transport-specific framing. Keep platform types and foreign pointers outside the facade. |

**Scope** — Use existing crates and dependencies for SDK1–SDK3. Preserve existing entry points while migrating consumers. Document replacements and compatibility impact before deprecating anything. Defer a builder, parallel state enums, separate build/session capability types and snapshot inspection until a consumer demonstrates a need. Keep SDK release numbers independent of snapshot, RMS, replay and ABI compatibility decisions.

**Handoff rule** — Work in row order unless dependencies allow otherwise. SDK2 follows SDK1, SDK3 follows SDK2. Schedule SDK4A and SDK4B separately using their entry criteria. Group SDK5 work by target. For each row reproduce the gap, add observable regression tests and check acceptance before marking it complete. Record blockers against the affected ID and continue independent work. A passing build alone establishes compilation.

**SDK1 checkpoints** — Group 1A–1B for SoundFont validation, 1C for restore outcomes, 1D–1E for snapshot exchange and 1F for RMS. Commit smaller verified changes as needed. At stage close, audit all six rows against the cumulative diff and test results, including malformed inputs, rollback, legacy data, cross-consumer behavior and storage ownership. Resolve findings before declaring SDK1 complete. Leave SDK2 for its own assignment.

### SDK1 — Input safety and portable saves (P0)

Start in [SoundBank](../crates/kilox-audio/src/lib.rs), [SF2 validation](../crates/kilox-audio/src/soundfont.rs), [engine restore](../crates/kilox-ffi/src/engine.rs) and [MIDP snapshots](../crates/kilox-midp/src/session/snapshot.rs). Preserve the shipped [P5.3 contract](#p53--modern-saveload-state-retro_serialize). The full gate includes `python tools/verify.py --only sdk1` for cross-process adapter exchange, file-backed SF2 input and the [SF2 probe](../crates/kilox-audio/examples/sf2_probe.rs) under both panic strategies. Custom SF2 import requires unwinding.

| ID | Work and dependencies | Acceptance evidence |
|---|---|---|
| SDK1A (Done) | Route `from_bytes`, `from_file`, `from_seekable_reader` and public `from_reader` through consistent bounded validation. Separate the private parser from public entry points. Define bounded handling for non-seekable readers. Check RIFF bounds, SF2 table sizes, indices and relationships before expensive work. | Exercise valid built-in and custom banks, malformed lengths, truncation, bad indices, nonzero reader offsets and limits through applicable entry points. Return typed errors and preserve the old bank and playback on failure. Test the file path with its filesystem feature enabled. |
| SDK1B (Done) | After 1A, add a reproducible clean-room malformed SF2 corpus. Run isolated processes under unwind and abort and review remaining parser failure paths. | Verify errors and process survival per case. Keep unwind containment where useful until independent evidence supports removal. Corpus success alone cannot prove panic freedom. Gate untrusted SF2 import on targets lacking safe rejection. Preserve the S1 build profile. Any change to global panic strategy requires separate review. |
| SDK1C (Done) | Trace `load_state` through staged decode, durable RMS commit, runtime swap and fallible audio resynchronization. Inject a failure after commit to verify the reported outcome. | A rejected restore preserves live state, clock, frame and durable records. If post-commit audio recovery can fail, explicitly report a successful restore with a host warning or complete fallible work before commit. Verify mixer and GPU cache reset and failure recovery. |
| SDK1D (Done) | After 1C, use existing `KLOXST` schema v4 `KIND_ENGINE` for frontend exchange. Keep session and MIDlet codecs. Before committing RMS, validate boot phase, notifications and callback outcomes against the staged scheduler and heap. Match execution failures exactly and check the identity and class of uncaught exceptions. Preserve interrupted startup cleanup and reject ambiguous Desktop saves. Migrate [Desktop saves](../crates/kilox-desktop/src/session.rs) without hardcoded tag bytes. | Round-trip construct, start and ready where supported. Read legacy Desktop `KIND_MIDLET` only when phase is provable, otherwise return a precise incompatibility error. Reject malformed tags, CRC, version, package, layout and dimension mismatches. Preserve valid v4 fixtures, conditional refusals, cleanup and genuine faults. Reject CRC-correct forgeries that revive a destroyed MIDlet or inject, remove or alter a fault. Verify rollback through the frontend and raw MIDlet restore paths. Reassess schema only for an actual format change. |
| SDK1E (Done) | After 1D, test both directions between Desktop, FFI and [Libretro](../crates/kilox-libretro/src/content.rs). Keep Libretro's little-endian u32 length and optional padding in the adapter. | Compare the extracted payload for identical state and compare resumed execution with an uninterrupted run using identical inputs, clock, observable guest state, pixels and RMS. Test truncated lengths, padding and stale input latches. Distinguish core serialization from a RetroArch-managed file. Claim architecture portability only for tested pairs. |
| SDK1F (Done) | Reuse the existing package-bound RMS codec for `export_rms_bytes` and `import_rms_bytes`. Export committed records. Allow import only into a fresh prepared session before the first guest instruction, with no attached storage or open stores. | Test Desktop and Libretro storage exchange with FFI, empty and populated records, wrong digest, corruption, quota failure and atomic rejection. Reject partial boot, running, paused, restored and attached sessions. `is_booting()` alone is insufficient. Treat lowercase digest plus `.rms` as a host convention. |

### SDK2 — Minimal public Rust contract (P0)

Use [configuration and results](../crates/kilox-ffi/src/types.rs), [startup](../crates/kilox-ffi/src/engine/boot.rs) and the crate root. Keep `EngineConfig::default()` → `prepare_runtime(...)` → `advance(dt_nanos)` as the documented path. Retain `prepare_runtime_for_class`, `boot` and `step_frame` for advanced hosts. Avoid duplicating scheduler logic.

| ID | Work | Acceptance evidence |
|---|---|---|
| SDK2A (Done) | Inventory types required by public signatures. Re-export the supported configuration, error and host service types through `kilox_ffi`. Keep internals private and new extensible public results non-exhaustive. | An external Rust consumer can configure a profile, limits, storage and optional services with only `kilox-ffi` as a direct dependency. Check existing callers before changing public struct construction or matching. |
| SDK2B (Done) | Add package inspection using existing bounded JAR/JAD and manifest handling. Return package digest, name, vendor, version and numbered MIDlet entries. Retrieve icons on demand with resource limits. | Inspect a multi-entry suite without running guest code or creating audio, display or VM state. Check missing metadata, JAD handling, malformed archives, missing or oversized icons and agreement with the loader's chosen entry and digest. Declared metadata does not certify playability. |
| SDK2C (Done) | Add stable `ErrorKind` classification while retaining typed Rust causes. Document whether each failure preserves the session, requires host intervention or ends execution. | Consumers handle invalid input, guest faults, host refusal, limits, storage and snapshot errors without parsing messages. Add a recovery predicate only where the operation and session state determine it reliably. |
| SDK2D (Done) | Add `advance` over the existing boot and frame paths. Preserve AMS requests independently of emulator pause. Correct the crate example that assumes one `boot(0)` completes startup. | Check sleeping constructors, budget exhaustion, quiescence, pause/resume, first activation, first frame and destruction. Apply elapsed time at most once per call, avoid spinning on waits and compare with manual stepping. |
| SDK2E (Done) | Expose `logical_size()`, effective `audio_sample_rate()` and one minimal capability query. Document rate bounds, feature selection, host availability and effective device profile. | Check default and minimal builds, negotiated sample rate, unavailable CPU pixels, optional services and MIDI with and without a selected bank. Distinguish a bundled bank from an active bank and voice activity from audible PCM. |
| SDK2F (Done) | Provide a runnable minimal consumer and an external integration test using only public APIs. Document initialization, ownership, frame pacing, errors, saves and shutdown. | Run a clean-room MIDlet in a separate Cargo consumer with default features and with defaults disabled. Assert startup, input, pixels, audio behavior and save/restore. Record the dependency source used. A local path consumer does not prove registry distribution. |

**Rust SDK Preview candidate** — SDK1 and SDK2 use [the local path consumer and target matrix](../examples/rust-sdk/README.md). Run `python tools/verify.py --only sdk2` for isolated consumer tests. The default Android ARM64 and minimal wasm32 checks cover compilation only. No release or publication is implied.

### SDK3 — Audio, video and frontend interaction (P0–P1)

Audio, video and LCDUI can progress independently after SDK2. Preserve the single-owner engine. Put device callbacks on a separate handle. Keep GPU objects in the host.

| ID | Work and dependencies | Acceptance evidence |
|---|---|---|
| SDK3A (Done) | Replace the bank in [AudioMixer](../crates/kilox-audio/src/lib.rs) while preserving the shared renderer state. Validate and prepare off the callback. Update [voice reuse](../crates/kilox-audio/src/mixer/sync.rs) for active, paused and live MIDI. Define position, controller and delivered-message behavior. | Verify the new instruments through the original renderer, failed replacement preserving playback, removal, pause/resume and live message continuity. Keep PCM and compressed streams playing without restarting them. |
| SDK3B (Done) | After 3A, add exclusive `take_audio_puller()` for a single logical consumer. Specify how to release or reacquire it after device restart. Prevent simultaneous consumption via `pull_audio_pcm`. | Drive callback and engine concurrently. Test stereo i16 frame counts, odd tails, silence under contention and pause, restore, bank swap, engine drop and callback shutdown. Verify no stale audio or double advancement. |
| SDK3C (Done) | After 3B, expose existing MIDI configuration including the low-spec preset. Measure callback allocations, lock contention, underruns and synchronization cost before optimizing. | Test default and low-spec playback, live MIDI and buffered streams. Require nonblocking callbacks without allocation, decoding or I/O. Check silence on busy mixer. The compressed PCM handoff uses SPSC while the renderer uses `try_lock`. Report comparable release measurements. |
| SDK3D (Done) | Expose borrowed CPU pixels without readback and explicit fallible CPU readback through `cpu_frame()` and `read_cpu_frame()` or equivalent existing methods. Specify row layout, ARGB u32, dimensions and borrow lifetime. | Compare software frames and explicit GPU readback on the same fixture. A missing CPU raster preserves logical dimensions. Host-owned GPU presentation remains usable without implicit CPU readback or a concrete WGPU type in the facade. |
| SDK3E (Done) | After 3D, expose a publication generation so hosts can skip redundant uploads. Define invalidation on restore and presentation resource changes. | Test repeated reads, skipped frames, unpublished paints and restore of an older frame. Force refresh after invalidation without comparing entire pixel buffers per frame. |
| SDK3F (Done) | Add on-demand `UiSnapshot` with title, displayable kind, visible commands, labels, types, priority, slots and a screen revision. Reuse MIDP command ordering. | Test absent display, Canvas, Form, List and Alert. Activate the intended command and reject stale revisions after screen changes or restore. Keep guest handles private. |
| SDK3G (Done) | Add bounded hybrid `HostEvent` delivery with caller-reusable draining during boot and normal frames. Keep synchronous capability, foreground, refusal and platform request decisions in the host service contract. | Exercise queue and payload limits, explicit overflow, cancellation, sequence matching, restore invalidation and no reentrant engine calls. Preserve vibration frequency, duration and stop, light ID and level, clipboard copy and concurrent versus after-exit requests. Never silently discard a required response. |
| SDK3H (Done) | After 3F and 3G, integrate native TextBox and TextField requests with request identity, accept/cancel, UTF-16 length and constraints. Deliver results through deterministic guest input and [Desktop replay](../crates/kilox-desktop/src/replay.rs). | Test Unicode, invalid constraints, same-tick ordering, pause, cancellation and stale responses after restore. Compare replay in a fresh process. Exclude sensitive text from logs and default recordings and explicitly flag any resulting replay limitation. |

**SDK3 handoff** — See the [host contract](../examples/rust-sdk/README.md) and [callback measurements](benchmarks.md). Windows tests cover Vulkan readback versus software and fresh-process Desktop text replay. Keep text edits at the current virtual tick, reject overtaking queued input and refuse playback when private edits were omitted. Preserve the device lease and restore invalidation during consumer migration. Mobile device audio, browser presentation and GUI interaction remain separate checks.

### SDK4 — Consumer validation and consolidation

**Track A (P1)** starts with SDK2F and the relevant SDK3 rows. **Track B (P0 for native consumers)** can start after SDK2F, SDK3B and SDK3D. It does not depend on F11 migration or the full LCDUI surface. Expose later features only after their Rust contracts pass. Keep each change isolated in the shared workspace.

| ID | Work and dependencies | Acceptance evidence |
|---|---|---|
| SDK4A1 (Done) | Use [Libretro](../crates/kilox-libretro/src/content.rs) as the reference consumer. Adopt shared stepping, input and presentation contracts while retaining host callbacks, pacing, storage paths and serialization framing. | Run the ABI harness for boot, controls, audio, video, saves and unload/reload. Preserve input reset and size handling. Track actual RetroArch GUI smoke under P2.3 separately. |
| SDK4A2 (Done) | Inventory [Desktop controller](../crates/kilox-desktop/src/ui/controller.rs) and [session](../crates/kilox-desktop/src/session.rs) access. Add narrowly scoped telemetry, tracing, console, heap inspection and validated watch edits for F11. | Toggle F11 during play on the same engine. Verify trace draining, frozen values and invalidation or revalidation of stale watches after restore. Keep unrestricted `runtime_mut()` out of the SDK. Documentation hiding alone provides no access control. Check release features and adapter exports. |
| SDK4A3 (Done) | After 4A2, migrate Desktop Player one subsystem per increment. Cover startup and pacing, input, state, mixer, presentation and replay. Require corresponding SDK3 rows before switching consumers. Retain lower-level tooling where justified. | Compare GUI and CLI behavior, virtual time, pixels, PCM, RMS, checkpoint recovery and replay with the pre-migration baseline. Verify GPU presentation and F11 together. Remove duplicate logic only after parity and comparable release measurements. |
| [SDK4B1](KILOX_CABI_RFC.md) (Done) | Obtain architectural approval for `kilox-cabi` and its narrowly scoped unsafe boundary before creating it. Design a manual `kilox.h`, opaque handles, fixed-width statuses, `struct_size`, `kilox_abi_version()` and creation errors via `out_error`. | Document buffer units, string encoding, handle ownership, destruction order, pointer invalidation, thread affinity, callback exclusion and panic behavior. Use explicit ABI values independent of Rust enum layout. Keep unsafe operations confined to reviewed adapter items with safety comments. |
| [SDK4B2](../crates/kilox-cabi/README.md) (Done) | After 4B1, deliver a minimal `staticlib` and `cdylib` with C and C++ consumers. Cover creation, advance, input, frame access, audio, portable saves and teardown. | Compile and link both consumers against packaged headers and libraries. Check layout, ABI mismatch, invalid creation before a handle exists, null and capacity checks, repeated create/destroy, stale frame avoidance and audio shutdown. Use caller-owned buffers or explicit matching deallocators. |
| [SDK4B3](../examples/android-native/README.md) (Done) | After 4B2, build and link an Android ARM64 native consumer. Keep the retired Android Player and JNI host out of this migration. | Exercise a clean-room JAR from a separate frontend. Record toolchain, target, features, actual device or emulator, pixels, controls, audio output, lifecycle, RMS and reload. Distinguish compilation, linking and device evidence. |

**SDK4B2 verification boundary** — The [native harness](../tools/test_native_sdk.py) checks Windows x86-64 MSVC C11 and C++17 clients with static and dynamic linkage, default and minimal features, debug and release. The full gate runs debug. Use `python tools/test_native_sdk.py --release` for optimized builds. The Rust oracle and native processes exchange snapshots and committed RMS data using clean-room JARs. PCM buffer checks do not qualify a physical device. The separate SDK4B3 probe covers Android static linkage. Physical ARM64 devices, other targets and sanitizer coverage remain unverified.

**SDK5B-Fix qualification** — The 1.1 preview keeps the 1.0 declarations and layouts. Windows C11 and C++17 cover the [extension harness](../crates/kilox-cabi/native/consumer.h), static and dynamic linkage and both feature modes. Swift and C# exercise old and new minor requests and exchange RMS. The [Android probe](../examples/android-native/probe.c) checks legacy creation, package digest and the Canvas view before device lifecycle tests on an API 36 translating emulator. Physical devices, iOS runtime and consoles remain unqualified. Compatibility assumes consumers negotiate the minor version. A client requiring an exact version must update its own check.

**SDK Beta candidate** — Require a working external native consumer and cross-consumer evidence for every advertised operation. Track Desktop parity gaps independently. Preview ABI changes remain explicit until the stable contract is approved.

**SDK4A verification boundary** — [Desktop controller tests](../crates/kilox-desktop/src/ui/workbench_tests.rs) exercise F11, checkpoint recovery and resident GPU presentation offscreen. [Libretro release smoke](../crates/kilox-libretro/tests/release_smoke.py) exercises the standalone dynamic library. Recheck `cargo tree -p kilox-libretro -e features` and the release export table separately from workspace builds. Keep the workbench out of foreign APIs. Physical audio devices, interactive RetroArch smoke and mobile releases require separate validation.

### SDK5 — Distribution and target validation

| ID | Work and dependencies | Acceptance evidence |
|---|---|---|
| SDK5A (Done) | After SDK4B, assemble local Android ARM64 and desktop native SDK packages per supported target. Include headers, libraries, minimal consumers, API and ABI documentation, source access and the [release licensing checklist](licensing.md#public-release-checklist). | Build a fresh consumer from the package without workspace paths. Inspect shipped binaries, assets, notices and enabled codecs. Record OS, architecture, compiler, linkage and features for each passing combination. |
| [SDK5B](../examples/native-sdk/README.md) (Windows verified, iOS archive only) | Validate Swift/iOS and additional native consumers on demand after the corresponding C ABI is exercised. Treat consoles as individually qualified targets. | Exercise creation, input, frame and audio delivery, suspend/resume, storage and teardown on each claimed platform. Report unavailable toolchains or devices as unverified. |
| SDK5B-Fix F1 (Done) | Sanitized cause-specific Rust and native errors | Preserve numeric status, termination and untouched mismatch outputs. |
| F2 (Done) | Additive ABI 1.1 package, profiles and SF2 | Keep 1.0 layouts and defaults, validate missing/invalid inputs and icon budgets. |
| F3 (Done) | Native screen, commands, text, events and touch | Reject stale responses and unsupported capabilities. Protect sensitive input. |
| F4 (Done) | Migrate production consumers | Preserve Desktop workbench, replay and Libretro input behavior. |
| F5 (Done) | Simplify Rust entry points and isolate tooling | Preserve compatibility and expose portable audio operations without workbench. |
| F6 (Windows and Android emulator) | Exercise old and new native consumers | C, C++, Swift, C#, Android, full verification and independent audit. Report target gaps. |
| [SDK5C](KILOX_WASM_RFC.md) (Desktop browser preview) | SDK5C1-C6 provide the [Web SDK](../crates/kilox-wasm/README.md), isolated Worker sessions, RGBA Canvas, LCDUI, AudioWorklet, IndexedDB and local minimal/standard ZIPs. | Run `python tools/verify.py --only web` for extracted Chromium and Firefox consumers. Keep mobile, WebKit and deployment-specific checks separate. |
| [SDK5D](sdk-compatibility.md) (Done, Windows x64 preview) | Shared clean-room cases for Rust, C11, C++17, Chromium and Firefox. Version, deprecation and migration rules are in the compatibility guide. | Run `python tools/verify.py --only sdk5d` in both feature modes for package admission, limits, budgeted startup, ordered input, pixels, PCM, restore and repeated shutdown. Other targets require separate qualification. |

**SDK5A local qualification.** Run [package_sdk.py](../tools/package_sdk.py) on a clean committed Windows x64 checkout with the SDK4B toolchains and Python 3.11+. The [consumer guide](native-sdk.md) ships in each ZIP under `target/sdk5a/<short-revision>/`. Run `python tools/test_sdk_integrity.py` and `python tools/test_sdk_package.py --serial SERIAL` on the same revision. Use a dedicated unlocked Android test emulator. Omitting the serial tests Android compilation and linkage only. These tests run separately from the full workspace gate.

| Target | Qualified host and compiler | Linkage exercised from extracted default and minimal ZIPs |
| --- | --- | --- |
| x86_64-pc-windows-msvc | Windows 10.0.26300 x64, MSVC 19.44.35230, /MD | C11 and C++17, static and DLL via import library, execution with pixels and PCM |
| aarch64-linux-android | Windows x64 build, NDK r30 Clang 21.0.0 API 26, C11, target SDK 36 | Static and shared, NativeActivity execution on [Android 16 x86-64 with ARM64 translation](../examples/android-native/README.md), composited pixels, controls, AAudio, lifecycle and RMS reload |

The original SDK5A runs used Rust 1.99.1, dist profile and ABI preview 1.0. See the [compatibility guide](sdk-compatibility.md) for the current ABI and SDK5B-Fix coverage. Default enables AAC and bundled SoundFont. Minimal omits both. Both retain AMR-NB and MPEG audio. Hardware, other targets, registry publication and public distribution clearance remain outside this qualification.


**SDK Stable candidate** — Require tested consumers, documented compatibility commitments, reproducible package checks and explicit release approval. Keep unsupported targets out of the support matrix. Follow [AGENTS.md](../AGENTS.md) for dependency, licensing, branch and publication decisions.

### SDK6 — Prepare kilox-ffi 1.0.0 for review

**Status** — SDK6A implemented with opaque numeric editor handles and a reviewed declaration inventory. SDK6B adds reference readers, Web rejection tests and cross-adapter exchange. See the [compatibility matrix](sdk-compatibility.md) for the tested scope. SDK6C qualifies local source and Windows x64 packages. SDK6D targets only Rust and Windows x64 for owner review. Android device testing (SDK6D2), other platforms and registry publication are outside the selected candidate. See the release report for each revision before recommending it. The SDK1–SDK5 audit at `433e7de8` is the reproduction baseline. Recheck the assigned revision before editing. SDK5D passed its shared cases on Windows x64. Its successful self-restores do not establish cross-version or cross-architecture exchange. Keep the SDK in preview until qualification and a separate release decision.

| Stage | Audit findings | Required output |
|---|---|---|
| SDK6A | F1 session ownership, F2 public contract, F9 overlapping entry points | Tested Rust API baseline and migration map |
| SDK6B | F4 failed Web restore, F5 readiness, F6 data compatibility | Transactional adapter behavior, reference saves and exchange matrix |
| SDK6C | F3 distribution, F7 source provenance, F8 release checks, F10 versions | Rebuildable packages and a local release verification command |
| SDK6D | F11 target and performance evidence, final review of F1–F10 | Candidate qualification report and a recommendation per target |

**Execution protocol**

1. Assign one stage per session unless the owner narrows the range. Follow the [working instructions](#working-with-this-plan). Record the starting commit and preserve unrelated edits. Use the listed test commands as focused checks. Confirm the intended cases executed. Commit coherent tested increments when authorized.
2. Reproduce each defect before fixing it. Keep an observable regression and a positive control. For a design risk, capture the existing consumer contract and show the proposed change with a consumer test. Use original clean-room fixtures and exclude private user data from fixtures, diagnostics and reports.
3. Close each stage with the [verification gate](#verification-gate) and an independent review of the combined diff against every row. Rerun affected checks and the full gate after corrections. For each ID report evidence, commit, commands, outcome and any residual risk. Distinguish passed, failed, blocked and explicitly out-of-scope cases. A skipped target remains unverified.
4. Continue independent work when hardware or a decision is missing. Record the exact blocker and the next runnable check. Do not declare a dependent contract stable without its evidence. Keep the existing safe Rust facade, single-owner VM, virtual clock and adapter boundaries. Follow AGENTS.md for dependencies, unsafe exceptions and architectural changes.

### SDK6A — Session ownership and Rust API freeze (P0)

**Entry** — SDK4A and SDK5D. Review [events](../crates/kilox-ffi/src/engine/events.rs), [engine](../crates/kilox-ffi/src/engine.rs), [public exports](../crates/kilox-ffi/src/lib.rs), [types](../crates/kilox-ffi/src/types.rs), [workbench](../crates/kilox-ffi/src/engine/workbench.rs) and the [Rust consumer](../examples/rust-sdk/README.md). Capture current public signatures before changing them.

| ID | Work | Acceptance and regression evidence |
|---|---|---|
| SDK6A1 | Bind deferred platform tickets to an engine identity, successful-restore epoch and request sequence. Keep host identity outside guest state, snapshots and replay. Preserve concurrent submission, cancellation and after-exit semantics. | Start two engines with `platform-request-48_0.jar` and matching sequences. Reject A's response in B without consuming B's request. Reject replies after replacement, cancellation, successful restore and double submission. A failed restore preserves the original ticket. The correct owner can still complete the request. |
| SDK6A2 | Apply the same ownership rules to text prompts. Prefer an opaque Rust ticket. Review [native UI](../crates/kilox-cabi/src/ui.rs) and Web session prefixes. Keep existing C layouts and numeric ID widths. Prevent ID reuse from routing a delayed reply into a replacement session. | Open the first editor in two `lcdui-widgets-48_0.jar` sessions. A wrong-owner submit or cancel leaves B's text and prompt unchanged. Exercise close, reopen, pause, invalid edits, restore success and failure, UTF-16 limits and sensitive fields. Verify the visible result after a valid retry. |
| SDK6A3 | Route decisions through one validated path. Review raw `acknowledge_platform_request(sequence, ...)` and all consumers. A guest sequence alone cannot distinguish restored requests. Specify migration or restriction of legacy entry points before changing behavior. Preserve C event-batch owner checks. | Save a pending request, restore it with the same guest sequence and deliver the old response through every supported path. It must leave the reissued request intact. Cover acceptance after exit and rejection before exit. Verify that host identity alone causes no snapshot or replay byte differences. |
| SDK6A4 | Inventory public structs, enums, constructors, status values and borrowed views. Make `FrameStep` extensible before freeze. Document the preview impact on literals and exhaustive patterns. Define the primary path through `prepare_runtime`, `advance`, `logical_size`, `cpu_frame`, explicit readback and revision-checked UI. | A standalone consumer compiles with forward-compatible patterns. Exercise class selection, budgeted startup, resident frames, input, threaded and inline audio. Document advanced and legacy alternatives with replacements, lifetime, failure semantics and migration tests. |
| SDK6A5 | Classify every public export as stable embedding, advanced host integration or internal tooling. Audit `diagnostics`, hidden aliases, typed error payloads and the `workbench` feature. Keep stable error decisions on `ErrorKind`. Minimize exposure of VM internals while preserving actionable causes and the single Desktop F11 session. | A normal consumer handles errors without VM imports or parsing messages. Verify feature unification, Desktop inspection, tracing, watch edits and invalidation on restore. Keep unrestricted mutable runtime access out of the public facade. Record retained compatibility obligations, including hidden public items. |
| SDK6A6 | Check in a reviewable public API baseline and repeatable comparison for minimal, default and workbench builds. Include re-exports, trait bounds, feature gates and stable host traits. Document supported Rust versions and the process for reviewing intentional changes. | Prove a removed method or changed signature fails the check using an isolated negative case. Compatible additions pass. Compile external consumers on the workspace minimum and current toolchain. Run SDK5D and the old C ABI consumer before accepting the baseline. |

**Focused checks** — Run `cargo test --locked -p kilox-ffi --test events`, the affected UI and workbench suites, and `cargo test --locked -p kilox-cabi`. Repeat the facade suite with default features, `--no-default-features` and `--all-features`. Exercise `python tools/verify.py --only sdk2`, `--only native` and `--only sdk5d` as appropriate. Preserve the [ABI rules](KILOX_CABI_RFC.md). Review incompatible changes before removing preview APIs or changing an ABI major.

### SDK6B — Transactional restore and save compatibility (P1)

**Entry** — SDK6A identity and invalidation rules. Trace [Player](../crates/kilox-wasm/web/index.js), [Worker](../crates/kilox-wasm/web/worker.js), [audio](../crates/kilox-wasm/web/audio.js), [storage](../crates/kilox-wasm/web/storage.js) and the [TypeScript contract](../crates/kilox-wasm/web/index.d.ts) together. Preserve SDK1 staged validation and the distinction between rejection and a committed restore with an audio warning.

| ID | Work | Acceptance and regression evidence |
|---|---|---|
| SDK6B1 | Freeze scheduling at a defined input boundary. Account for in-flight ticks and pending storage. Preserve held inputs, queued operations, current UI, presentation and audio until the restore outcome is known. Avoid synthetic release and destructive audio reset on rejection. | On rejection resume the prior run or pause state with no duplicated or lost input, changed RMS protection or stale epoch. On commit invalidate old controls, tickets and buffered PCM, refresh presentation and protect the original IndexedDB slot. Surface post-commit warnings without retrying the restore. |
| SDK6B2 | Return boot status from the Worker after commit and reconcile Player readiness with the restored engine. Define `readyToPlay` per completed startup, including a rewind into boot. Specify transitions from ready, running, paused and finished. Keep JS, declarations and the browser guide aligned. | Save before start, run to readiness, restore and complete startup again. Observe one new readiness notification. A rejected restore, ordinary resume or active-to-active load must not duplicate it. Check finished-to-playable resume, stale asynchronous replies and paused canvas refresh. |
| SDK6B3 | Extend [browser tests](../tests/web/run.mjs) and shared cases where applicable. Use `android-embedding.jar` at 240×320, press pointer 0 at (120,160), hold it and reject a three-byte snapshot. Wait for observable ticks with a timeout. | Pixel (130,100) stays `#193049` during the hold, matching a no-restore control. Only a real release turns it `#43C780`. Repeat with a held key, open editor and active audio. Test success, truncation, warning and storage conflict on Chromium and Firefox, minimal and standard. |
| SDK6B4 | Freeze small clean-room reference files for engine snapshots and package-bound RMS. Record fixture source, JAR digest, producer revision, profile, layout, dimensions, features, generation commands and expected observations. Preserve older files independently of the current writer. | Cover constructor, budget-limited activation, active, paused, RMS, playing audio, LCDUI and pending platform requests. Verify guest state and reissued host operations. Include corruption, truncation, wrong package and layout rejection with unchanged live and durable state. |
| SDK6B5 | Exchange actual producer bytes across Rust, Desktop, Libretro payload, C and Web where supported. Exercise both directions, standard/minimal, native x64, WASM32 and Android ARM64 as available. Distinguish the Libretro length prefix and padding from the engine payload and frontend-managed files. | Record producer, consumer and observed pixels, subsequent input, virtual time, RMS and audio behavior. Verify clean rejection for unsupported combinations. Separate self-restore, cross-process, cross-architecture and previous-version evidence. Record missing hardware explicitly. |
| SDK6B6 | Publish the data compatibility matrix in the [compatibility guide](sdk-compatibility.md). Define durable RMS read and migration commitments independently of checkpoint compatibility, Desktop replay and SDK version. Document rollback and pre-boot import into a fresh unattached engine. | Keep `J2MREC` v1 and `KLOXST` schema 4 kind 3 while sufficient. Test the existing restricted legacy kind 2 reader and canonical re-save. Preserve originals on failure. Record supported upgrade directions and the first baseline for future 1.x readers. |

**Focused checks** — Run `cargo test --locked -p kilox --test session_snapshot`, `cargo test --locked -p kilox-ffi --test rms_bytes` and the affected event and audio suites. Run `python tools/verify.py --only sdk1`, `--only web` and `--only sdk5d`. Run the full gate early if shared serialization or execution semantics change.

### SDK6C — Packaging and release verification (F3 P0 for registry, F7–F8 P1, F10 P2)

**Entry** — SDK6A contract baseline and SDK6B data policy. Review [native packaging](../tools/package_sdk.py), [Web packaging](../tools/build_web_sdk.py), [archive contents](../tools/sdk_contents.py), [verification](../tools/verify.py) and [component licensing](licensing.md). Keep development builds usable independently of release checks.

| ID | Work | Acceptance and regression evidence |
|---|---|---|
| SDK6C1 | Record the selected Rust channel and required artifacts. Evaluate pinned source workspace, native and Web ZIPs first. Treat Cargo registry distribution as a separate decision. Reproduce the path-only dependency failure with `cargo package --locked -p kilox-ffi --no-verify`. | A fresh external consumer builds both modes from the selected source without the developer checkout. If registry support is selected, resolve version requirements, publish order, package-local classlib, font and bank assets, notices and feature forwarding. Verify the complete dependency chain with actual package builds. Leave publication disabled pending authorization. |
| SDK6C2 | Give each versioned contract one authoritative value. Compare Rust manifests, native header and runtime ABI query, package metadata, Web build identity, compatibility guide and current examples. Keep historical toolchain evidence labeled. | Reject inconsistent metadata in a negative test. Preserve ABI 1.0 client layouts and negotiation against 1.1, numeric statuses and ownership. A crate version change alone must not bump ABI, snapshot, RMS or replay versions. |
| SDK6C3 | Apply clean revision checks to release Web packaging before and after compilation and archive assembly. Bind binary, JS, glue, declarations, assets, notices and corresponding source to the same inputs. Include relevant build options and tool versions. | Reject dirty sources, changed HEAD, mixed variants, stale output and mismatched source or glue. Test with isolated inputs without touching user edits. Publish no partial local archive on failure. |
| SDK6C4 | Rebuild extracted source in a temporary directory without the original checkout or Git metadata. Include required scripts, pinned test inputs, Web test lockfiles and clean-room fixtures or document an independently verifiable test bundle. Record toolchain prerequisites and revision metadata. | Build both modes and run extracted consumers. Verify feature and asset inventory, checksums, notices and absence of developer paths. Compare two clean builds and document any differences. Claim byte reproducibility only where measured. |
| SDK6C5 | Implement a local `python tools/verify.py --release` mode, separate from ordinary `--full`. Compose existing checks, version and API comparison, revision checks, packaging, integrity tests, extracted consumers, SDK5D and qualification reporting. Document invocation and device selection in AGENTS.md when implemented. | Run the full gate once per unchanged release input. Fail on missing required artifacts, failed consumers, unexpected skips or stale revisions. Report optional unavailable targets separately. Preserve normal fast/full workflows. Never sign, upload or publish from verification. |
| SDK6C6 | Execute C11 and C++17 static and dynamic consumers, Swift, C#, Android and browser tests from the actual candidate archives for applicable targets. Test an older header or prebuilt compatible client independently of current declarations. | Check ABI negotiation, error outputs, startup, input, framebuffer, PCM, RMS, restore and repeated teardown. Run integrity cases with altered checksums, assets, binaries and mismatched revisions. Bind each result to the archive digest, target, variant and toolchain. |

**Focused checks** — Use the SDK5A clean committed build procedure above, [integrity tests](../tools/test_sdk_integrity.py), [package consumers](../tools/test_sdk_package.py), [host consumers](../tools/test_sdk_hosts.py) and [Web tests](../tools/test_web_sdk.py). Run the proposed release mode only after SDK6C5 implements it. Compilation, linkage and execution must be reported separately.

### SDK6D — Candidate qualification and release decision (F11)

**Entry** — SDK6A–SDK6C evidence for the proposed channels. The owner limited this candidate to Rust and Windows x64. Apply platform-specific rows below only when their target enters scope. Agree on the support matrix and measurable performance budgets before qualification. Prioritize Android hardware for the mobile launch. A missing platform blocks its support claim. Keep other independently verified channels eligible for review.

| ID | Work | Acceptance and regression evidence |
|---|---|---|
| SDK6D1 | Prepare a local `1.0.0-rc.1` candidate from one clean committed revision. Record versions, artifact hashes, selected features, compiler, host, device and qualification commands. Keep the tested candidate immutable. | All required artifacts resolve to the same revision. Run the release gate. For changes after qualification, identify the replacement candidate, rebuild affected artifacts and rerun applicable checks before carrying evidence forward. |
| SDK6D2 | Run the [Android probe](../examples/android-native/README.md) and lifecycle cases on physical ARM64 hardware. Cover backgrounding, rotation, Activity replacement, audio focus and route changes, memory pressure, repeated game switching and restore while input is held. | Verify pixels, actual PCM, focus recovery, isolation of delayed replies, persistence after restart and teardown without retained sessions. Report model, Android/API version, ABI, audio rate and feature mode. Keep emulator translation results separate. |
| SDK6D3 | Exercise every proposed supported platform with its actual consumer. Include Windows, Linux, macOS, iOS with Xcode, browser engines including WebKit and mobile browsers as available. Qualify console targets individually only when selected. | Record build, linkage, execution, input, storage, presentation, audio and shutdown independently. Apple archive inspection alone does not qualify iOS runtime. Label experimental, compile-only and untested combinations explicitly. |
| SDK6D4 | Compare release builds on identical hardware, workloads and profiles. Use clean-room cases and locally available authorized JARs identified by digest. Cover Canvas, LCDUI, M3G, Mascot, PCM, MIDI, MP3, AAC where enabled and AMR. Include sustained play and repeated create/destroy cycles. | Record duration, warm-up, sample counts, startup, frame-time percentiles, audio underruns, peak and retained memory, artifact sizes and observed regressions. Compare against agreed budgets. Distinguish boot, rendering, nonzero PCM, audible playback and gameplay. Keep private games out of the repository. |
| SDK6D5 | Verify the quickstarts from extracted packages and finalize the support matrix, migration examples, known limitations and troubleshooting. Include feature differences, thread ownership, buffer lifetime, sensitive prompts, service permissions, save protection and error recovery. | A new frontend can inspect, prepare, advance, present, handle input, consume audio, persist, restore and shut down using documented public APIs. Each supported claim cites the corresponding candidate evidence. |
| SDK6D6 | Independently audit SDK6A1–SDK6D5 and F1–F11 against the final candidate. Review the API diff, data compatibility, source and binary provenance, licensing inventory, release checks and device results. Reproduce critical negative cases. | Deliver a go/no-go recommendation per channel and target, remaining findings by severity, exact tested revision, artifact hashes, rollback procedure and unresolved decisions. Require explicit owner approval before a stable release, tag, merge, push or publication. |

**Decision rule** — Block a stable Rust recommendation on unresolved session ownership or public API commitments. Require a verified Rust distribution channel. Registry packaging blocks registry delivery if unresolved. Require transactional restore for Web and physical Android evidence for official Android support. Resolve P1 findings affecting a proposed channel or exclude that scope explicitly. Record deferred P2 work with its impact and follow-up. A successful candidate review ends at the recommendation.

**Independent backlog** — Schedule RMS file reservation, Desktop checkpoint cloning, strict UTF-8 validation and benchmark text repair separately. Prioritize guest-reachable panic paths and give each confirmed failure a regression. Keep blanket lint cleanup, interpreter merging, extension-trait refactors, 3D extraction and local directory cleanup outside SDK stabilization. Require measurements for hot-path changes. Preserve on-demand profile and Mascot triggers.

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
| D1 | Done | Long titles and progress never push navigation off-screen. Keyboard focus is visible. Status is legible without relying on color. |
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

## SOTA Performance & Maintainability Track (`S1`–`S6e`)

Atomic, single-session increments targeting release throughput, RAM/cache efficiency, GPU/audio real-time stability, and long-term maintainability across Desktop, Android, Libretro, and Web/WASM. Every sub-task preserves `#![forbid(unsafe_code)]` in core crates, zero new external crates, zero `.unwrap()`/`.expect()`/`panic!()` in production paths, deterministic guest state, stable snapshot schema, and [file-size guardrails](../tools/file_size_guard.py).

| ID | Status | Scope & Target Files | Non-Negotiable Invariants & Acceptance Criteria |
| --- | --- | --- | --- |
| `S1` | Done | Add `[profile.release]` (`lto = "thin"`) and `[profile.dist]` (`inherits = "release"`, `lto = "thin"`, `codegen-units = 1`, `strip = "symbols"`) in [Cargo.toml](../Cargo.toml). | **Never set `panic = "abort"`**: `SoundBank::from_seekable_reader` in `crates/kilox-audio/src/lib.rs` depends on `std::panic::catch_unwind` to reject malformed `.sf2` files safely. Verify `python tools/verify.py --full`, `cargo build --locked --profile dist -p kilox-ffi -p kilox-libretro`, `cargo test --locked --release -p kilox-audio`, and capture post-ThinLTO `bench_baseline`. |
| `S2` | Done | Upgrade `Surface` opacity tracking to `#[non_exhaustive] pub enum SurfaceAlpha { Opaque, BinaryAlpha, Translucent }` in [surface.rs](../crates/kilox-host/src/surface.rs), recompute in [snapshot.rs](../crates/kilox-vm/src/snapshot.rs) (`read_surface`), and add `Opaque` (`copy_from_slice`), branchless `BinaryAlpha`, bit-exact nearest-integer SWAR `source_over`, and linear rotation loops in [blit.rs](../crates/kilox-graphics/src/graphics/blit.rs). | Preserve `is_known_opaque()`/`set_known_opaque()` compatibility. **`pixels_mut_preserving_opacity()` MUST degrade `BinaryAlpha -> Translucent`** (while keeping `Opaque -> Opaque`) so Nokia transparent mutable targets stay accurate. SWAR MUST use nearest-integer rounding (`+ 128`, NOT floor `+ 1`) matching `source_over.wgsl` bit-for-bit. Add exhaustive SWAR parity, `BinaryAlpha -> Translucent` degradation, and 8-transform tests; pass `--full` + `bench_baseline`. |
| `S3a` | Done | Split [raster.rs](../crates/kilox-3d/src/raster.rs) (parent `<= 220` lines) into `raster/{triangle,primitives,fragment}.rs`; reuse `ActivePass` `color`/`depth` buffers in [software.rs](../crates/kilox-3d/src/software.rs); hoist `bound_textures` and directional light normalization per batch in [batch.rs](../crates/kilox-3d/src/software/batch.rs)/[lighting.rs](../crates/kilox-3d/src/lighting.rs); add PoT bitmask wrap in [texture.rs](../crates/kilox-3d/src/texture.rs); skip `TextureLod` `log2()` when non-mipmapped; skip `dst` read in `commit_fragment` when unblended with full mask. | Keep `BTreeMap<TextureId, CachedTexture>` (do not index a `Vec` by `TextureId`, which wraps 64-bit heap IDs). Handle negative/non-finite UVs and non-PoT textures safely. Pass `file-sizes`, `--full`, and measure 3D `bench_baseline`. |
| `S3b` | Done | Replace per-pixel `f64` `perspective_weights` with per-triangle incremental `f32` screen-space plane stepping and a hybrid small-bbox scanline-break / 4×4 tile half-space rasterizer (`raster/tile.rs`). Compute mipmap LOD per 4×4 tile when `levels.len() > 1 && q == 1.0`. | Keep top-left fill rule 100% watertight on shared edges; keep per-pixel `w = 1.0 / inv_w` (`f32`) perspective accuracy and exact `TextureLod` fallback for projective `q != 1.0` / tie-sensitive tests. Add watertight alpha-blended quad & clipped-triangle tests; pass `--full` + `bench_baseline`. |
| `S3c` | Done | Add 3 focused fixed-point/integer fast paths (`OpaqueTextured`, `AlphaBlendedTextured`, `UntexturedGouraud`) in `raster/fast.rs` dispatched from `raster/triangle.rs` without combinatorial `const generics` bloat. | Keep rare states (2 tex units, projective Q, `Blend`/`Add`/`Decal`, `Alpha8`, `Exp`/`Exp2` fog, custom blend equations, partial color masks) on the generic reference path. Add differential parity tests asserting `max_abs_channel_diff <= 1` and exact depth parity vs reference; pass `--full` + `bench_baseline`. |
| `S4a` | Done | Add a dynamic-offset uniform ring + growable vertex ring in [draw.rs](../crates/kilox-wgpu/src/render3d/draw.rs) and batch consecutive 3D draws within `begin_target..end_target` into one shared `CommandEncoder` / `RenderPass` in [renderer.rs](../crates/kilox-wgpu/src/render3d/renderer.rs). | **Keep `TransferStats3d::draw_submissions` counting recorded 3D draws** so existing assertions in `render3d/tests.rs` and `mixed_tests.rs` remain intact; add `pub queue_submits: u64` and assert 64 consecutive draws take `<= 2` submits. Flush cleanly before `clear()`, texture updates, `end_target()`, and reads. Pass `--full` + GPU `--ignored` tests. |
| `S4b` | Done | Attach a lazy `Depth32Float` attachment directly to the resident `working` screen in [resident.rs](../crates/kilox-wgpu/src/render3d/resident.rs)/[screen_impl.rs](../crates/kilox-wgpu/src/render3d/resident/screen_impl.rs) so immediate GLES/Mascot `draw_3d` renders directly into `working` without 2× full-HD color copies and 3× submits per draw. | Preserve `depth_owner`, `clear_depth`, `read_depth`, `color_readbacks`, and `depth_uploads` contracts in `resident_tests.rs` and `hd_tests.rs`. Flush 3D batch before 2D/compose/publish/read boundaries. Pass `--full` + GPU `--ignored` tests. |
| `S4c` | Done | Add optional `cache_key: Option<(u64, u64)>` for static immutable images in [draw2d.rs](../crates/kilox-host/src/draw2d.rs) + MIDP callers, bounded GC-pruned GPU sprite cache in `kilox-wgpu`, and instanced quad batching for consecutive `Opaque`/`BinaryAlpha` 2D blits. | Keep `Translucent` straight-ARGB compositing on the bit-exact `source_over.wgsl` snapshot path (no hardware float alpha blending substitution). Bump revision or pass `None` on mutable CPU writes. Pass `--full` + `resident_2d_tests`. |
| `S5a` | Done | Add reproducible polyphonic MIDI pull benchmark to [bench_baseline.rs](../crates/kilox-ffi/examples/bench_baseline.rs); add `#[non_exhaustive] pub struct MidiSynthConfig` (`maximum_polyphony`, `enable_reverb_and_chorus`, plus `low_spec()` preset) wired to `rustysynth::SynthesizerSettings`; replace `Mutex<VecDeque>` in [ready_pcm.rs](../crates/kilox-audio/src/mixer/ready_pcm.rs) with a `#![forbid(unsafe_code)]` wait-free `Box<[AtomicU32]>` SPSC ring; add unity-rate and interior-span fast paths to `ActivePcm::mix_into` in [voices.rs](../crates/kilox-audio/src/mixer/voices.rs). | Preserve `Default` (`64`, `true`), `live_midi_continuity`, `delivered_midi_sequence`, and safe SPSC `clear()` protocol without consumer/producer races. Pass `--full` + record MIDI baseline. |
| `S5b` | Skipped (peak MIDI p95 1.68% << 10% budget in `S5a`) | Execute **only** if `S5a` MIDI benchmark exceeds 10% real-time callback budget; otherwise mark skipped. Pre-render pure-BGM `ActiveMidi` (empty `live_events`) off-callback into a wait-free `ReadyPcm` ring in `AudioMixer::new_buffered()`. | Keep `ActiveLiveMidi` and SMF voices with `live_events` on exact pull-time delivery so `delivered_midi_sequence` (256 msg/pull) tests in `kilox-audio` and `kilox-ffi` stay 100% green. Pass `--full` + `bench_baseline`. |
| `S6a` | Done | Add closed-world CHA devirtualization (`monomorphic_target`) in [program.rs](../crates/kilox-vm/src/execution/vm/load/class_env/program.rs), derived `call_site_ic` MIC, 2-slot register MRU object-ID cache inside `run_hot_burst()`, lazy per-method `HotMethod` compilation (now [lower.rs](../crates/kilox-vm/src/execution/vm/interp/reg_ir/lower.rs)), and reusable bitset `GcScratch` in [mark.rs](../crates/kilox-vm/src/execution/vm/runtime/gc/mark.rs). | Keep `ObjectHeap` dense and monotonic-ID sorted (required by `monitors[]` and `incomplete_scan_from`). Derived caches MUST be excluded from `PartialEq`, `snapshot.rs`, and `layout_digest()`. Keep `hot_loop.rs <= 2288` lines. Pass `interpreter_parity`, `session_snapshot`, `--full`, and `bench_baseline`. |
| `S6b` | Done | Store guest object fields as `ObjectBody::Instance(Box<[u64]>)` in [object.rs](../crates/kilox-vm/src/execution/vm/runtime/state/object.rs) using static `ClassRecord.instance_layout` + precomputed `ref_slots: Box<[u16]>` for `mark.rs`, updating typed helpers across `kilox-vm` and the 12 `kilox-midp` callers. | Static verification (`verify/infer_ops.rs`) guarantees instance fields never store `UninitializedObject`; `0u64` encodes `Null`. Keep snapshot wire format 100% lossless and compatible (`session_snapshot`). Pass `interpreter_parity`, `media_net_rms`, `lcdui`, `--full`, and `bench_baseline`. |
| `S6c` | Done | Replace per-frame `stack`/`locals` `Vec`s with unified SoA `ThreadStack { vals: Vec<u64>, tags: Vec<u8> }` (`9B/slot`, lossless `SlotTag`) in [value.rs](../crates/kilox-vm/src/execution/vm/runtime/state/value.rs), shrinking `IntFrame` to flat metadata with 2-slot wide operand alignment (`Long`/`Double` + `WideTail`) for true zero-copy calls. | Keep `O(1)` lossless accessors for `interpreter.rs`, `kilox-midp`, `gc/budget.rs`, and `snapshot.rs` (zero snapshot wire schema break). Enforce `try_reserve` bounds (no OOM panic) and active-slot `PartialEq`. Pass `interpreter_parity`, `session_snapshot`, `--full`, and `bench_baseline`. |
| `S6d` | Done | Replace 184-variant `HotOp` + `peephole.rs` + `hot_loop.rs` with a lazy single-pass symbolic-stack `RegOp` (~95 orthogonal 8-byte ops for methods `<= 255` slots) operating directly on `ThreadStack` (`vals` + `tags`), ratchet down/remove `hot_loop.rs` ceiling in [file_size_guard.py](../tools/file_size_guard.py). | **Hard parity rules:** never absorb prior ops into `Divide`/`Remainder`/`Switch`/`Call` (`step_weight == 1` so `interpreter_parity` `run_hot_burst(1, ...)` stays green); exit cleanly to `interpreter.rs` at `pc_map[reg_pc]` before any mutation when `remaining < step_weight` or validation fails; preserve Track 3 `LeafPattern` + `S6a` CHA/MIC/MRU; achieve ~0 `unreachable!()`. Pass `interpreter_parity`, `--full`, and parity-or-better `bench_baseline`. |
| `S6e` | Done | Re-run all 3 release benchmarks (`bench_baseline`, `hd_screen_frame_cost`, `compare_direct_and_logical_presentation_cost`) and update [benchmarks.md](benchmarks.md), [architecture.md](architecture.md), and [roadmap.md](roadmap.md). | Keep docs lean, LF-terminated, zero broken links (`python tools/verify.py --full`). |

---

## P4.3 follow-up — M3G 1.1 and Mascot Capsule V3

Take the first ready row per session. Skip blocked rows. Read only its source section, affected methods and closest guest fixture. Reuse a failing guest case as the permanent regression. Keep the baseline, expected result and source locator together in the test. Update the row status after verification.

| ID | Depends on | Scope and acceptance |
| --- | --- | --- |
| A1 | Done | [AnimationTrack](https://nikita36078.github.io/J2ME_Docs/docs/jsr184/javax/microedition/m3g/AnimationTrack.html) constructor and [Object3D](https://nikita36078.github.io/J2ME_Docs/docs/jsr184/javax/microedition/m3g/Object3D.html) attachment. Share property metadata where useful. Reject scalar TRANSLATION, SHININESS on Light, duplicate attachment and mixed sizes for the same property without changing the track list. Accept distinct compatible tracks and both legal SCALE sizes separately. |
| A2 | Done | Object3D.animate and AnimationController. Propagate a conservative minimum through references. Test a parent with only an animated child, linear alpha 0.25 → 0.50 at times 25 → 50, inactive and boundary times, and a shared target. Zero is safe for changing values. Avoid a new persistent traversal cache. |
| B1 | Done | Material, Background, VertexBuffer, Texture2D, Fog and Light color targets. Cover all four material colors, SHININESS, COLOR including texture blend, and ALPHA including Background. Check clamping, independent RGB/alpha updates and one rendered pixel. |
| B2 | Done | Light intensity and spot parameters, Fog density, Fog/Camera near and far, Camera field of view. Exercise simultaneous changes, projection modes and specified limits. Verify intensity 0.25 at time 25 on the A2 ramp. |
| B3 | Done | Background and Sprite3D CROP. Test two- and four-component keys, unchanged dimensions for two, negative sizes, flipping and visible pixels. Recheck existing transform, node and morph targets. |
| C1 | Probed, mapping unresolved | Figure.java and MascotV5Probe. Compare one-slot skin switching with two-slot MBAC v5 before selection, after selectTexture(1), and after reselecting 0. Record getTexture and both pixels. Current red/green becomes green/green. Require version-matched evidence for intended mapping before changing payload or native bridge. |
| C2 | Visibility tested, exception policy unresolved | Figure.setPattern, MascotActionProbe and MascotV5Probe. Trace the base state, explicit mask and setPosture reset into mascot/primitive/model.rs. Test counts 1, 2, 3, 32 and 33 where representable, highest bit and first unused bit. Preserve the two-pattern mask 3 regression. Separate visibility from exception policy. |
| D1 | Done | [KeyframeSequence](https://nikita36078.github.io/J2ME_Docs/docs/jsr184/javax/microedition/m3g/KeyframeSequence.html). D1 implements time-scaled SPLINE with nonuniform times and LOOP seam. |
| D2 | Done | SQUAD with normalized quaternions, sign-equivalent keys, independent interior samples and endpoint controls. |
| E1 | Done | E1 checks section Adler-32 requirements and existing fixture writers before changing M3gFile. Test compressed and plain sections with one corrupted checksum each. |
| E2 | Done | E2 follows [Image2D](https://nikita36078.github.io/J2ME_Docs/docs/jsr184/javax/microedition/m3g/Image2D.html) palette rules. Accept RGB 769 bytes, reject incomplete short entries, avoid assertions on undefined colors. |

### Mascot evidence for C1 and C2

- Local root `D:\Personal\J2ME_Docs\J2ME-Documentation-References\Documentation\MascotCapsule`. Verify the selected file against `SOURCE-MANIFEST.json`. This checks mirror integrity only. Prefer HI CORPORATION's Japanese `Programming-Manual/man_pg_comdot_v3_j_102.pdf` v1.0.2. Check original table headings, units and footnotes. Use `Javadoc/com/mascotcapsule/micro3d/v3/` for exact identifiers and method contracts. Retain published spellings.
- C1 uses §§4.3.1 and 4.4.3 (PDF 14, 17) and Figure.html. Multiple textures can be associated with Figure. These sections alone do not settle slot remapping. C2 uses §4.3.3 (PDF 15). It includes the base in 32 states and refers to Javadoc, which says 33. Keep the conflict explicit. BAC6 and TRA4 cannot by themselves establish MBAC v5 or MTRA v5 behavior.
- §4.4.1 (PDF 16–17) requires one shared color or one per point/line and eight integers per point sprite. The Japanese second corner is 右下 (lower right). Check with asymmetric UVs before changing coordinates. Do not infer flag exceptions from array sizes.
- For conflicting evidence record version, page, short original term and observable result. Keep uncertain behavior unchanged pending a matching vendor source or reproducible device observation. Distinguish inferred compatibility from specification requirements.

### Focused verification and deferred work

Rebuild changed classlib with `python tools/build_classlib.py` and regenerate any edited guest fixture. Run `cargo test --locked -p kilox --test graphics_3d m3g_` or the same target with `mascot_`. Check that the intended test ran. Follow the gate below. Recheck a relevant local MIDlet when available. Report only the changed behavior, test results and remaining blockers.

Defer MorphingMesh scratch reuse and shared traversal optimization until measured. Require a failing asset for BMP/MBAC extensions. For renderer-specific changes compare CPU and WGPU on identical inputs, including explicit GPU tests where available.

## Verification Gate

Use the single source of truth in [AGENTS.md](../AGENTS.md#6-verification-gate-single-source-of-truth) (`python tools/verify.py --fast` during iteration, `python tools/verify.py --full` before completing any task).
