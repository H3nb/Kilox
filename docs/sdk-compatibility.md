# Kilox SDK compatibility preview

Use a single source revision for the [Rust facade](../examples/rust-sdk/README.md),
[native SDK](native-sdk.md) and [Web SDK](../crates/kilox-wasm/README.md).
Local qualification covers the public consumers below. Stable release and
publication require a separate decision.

## Rust contract under review for 1.x

- **Embedding** covers the documented facade types, configuration, metadata,
  lifecycle, frame and audio access, input, events, saves and error categories.
  Start with the [standalone consumer](../examples/rust-sdk/README.md).
  Use `FrameStep { state, .. }` or field access. The preview now reserves
  future fields, so downstream literals and exhaustive patterns need migration.
- **Advanced integration** includes host traits and their signature types,
  low-level graphics, VFS and network exports, explicit boot/step and class
  selection. Keep borrowed views within the documented lifetime. Treat
  diagnostics, hidden aliases and error payloads as compatibility obligations
  while exposed. Match `FfiError::kind()` with a fallback for application logic.
- **Internal tooling** comprises all workbench-only methods. Build Desktop
  against the same revision. Feature unification may expose these methods to
  other crates. They offer no portable VM layout contract. Keep one owner and
  never cache inspector addresses beyond their engine and watch epoch.
- Capture `pending_platform_ticket()` when presenting a polled request, or use
  the drained ticket. Return that exact ticket to `respond_platform_request`.
  Legacy sequence acknowledgement is restricted to synchronous policy use
  before the first successful restore. Treat editor IDs as opaque handles
  local to the loaded SDK instance. Never derive one from a previous value.
  Discard all handles on replacement or committed restore.

Review [declarations](../crates/kilox-ffi/public-api.txt) with
`python tools/check_sdk_api.py` and the compiled consumers. The source check
covers formatted facade declarations including hidden methods, feature wiring
and host trait signatures. Review transitive type changes, lifetimes and
behavior separately. Run with `--write` only after reviewing compatibility
and migration impact. Inspect the resulting diff before committing.

## Local Rust and Windows x64 candidates

Use a pinned workspace source ZIP or the matching Git revision with its lockfile.
Cargo registry distribution is outside this candidate. Extract the source ZIP
into a new directory and run
`cargo test --locked --manifest-path examples/rust-sdk/Cargo.toml --test embedding`.
Append `--no-default-features` for the minimal ZIP, which omits the bundled bank.
Point application dependencies at the extracted `crates/kilox-ffi` path.
Keep the workspace, classlib and assets together. Use the [native guide](native-sdk.md)
for Windows binary consumers. Keep the previous complete package for rollback.

Run `python tools/verify.py --release` from a clean committed Windows x64
checkout with the full gate prerequisites, MSVC, Swift and C# available.
The command runs the full gate once, builds both Windows packages, tests their
integrity, runs extracted consumers including the frozen 1.0 header and rebuilds
from extracted sources. Check `target/sdk5a/<short-revision>/qualification.json`
against HEAD and the four final SHA-256 digests before use. A failed run grants
no qualification. Binary identity is reported independently of behavioral tests.
Each rebuild runs the Windows consumers again and records separate byte comparisons in the report. The release command creates local files only. Web and Android checks in the full
gate are regression coverage. Neither platform is a candidate target.

## Version and upgrade rules

| Surface | Current contract | Upgrade action |
| --- | --- | --- |
| Rust | `kilox-ffi` 1.0.0-rc.1, Rust 2021, workspace minimum Rust 1.95 | Pin the source revision and lockfile. Recompile and run consumer tests on changes. Do not assume a stable Rust binary layout. Keep a wildcard arm for non-exhaustive values. |
| Native | `kilox-cabi` 0.1.0, C ABI 1.1 preview, `0x00010001` | Keep header and binary together. Require the same ABI major and at least the needed minor. A 1.0 client may retain its original layouts and request `KILOX_ABI_V1_0`. A client importing new 1.1 symbols needs a 1.1 library at load time. |
| Browser | `kilox-wasm` 0.1.0, ES modules and TypeScript definitions | Deploy the whole variant in one immutable directory. Replace it atomically and recreate sessions on upgrade. Private protocol, glue and WASM exports have no independent public version. Reject mixed builds. |
| Snapshot | `KLOXST` schema 4, engine payload (kind 3) | Keep the original JAR, matching runtime layout and profile. Check restore before discarding older data. Strip the Libretro wrapper before exchange. Legacy Desktop kind 2 is readable only for an active MIDlet with no pending operation. Re-save accepted legacy data as kind 3. |
| RMS | Package-bound `J2MREC` v1 | Import into a fresh unattached engine before advancing. Keep the original bytes on failure. Namespace durable records by package digest and user slot. |
| Desktop replay | Schema 2 with a legacy v1 reader | Replay is a Desktop contract. SDK version changes do not imply a replay or save migration. |

No public entry point is newly deprecated or removed by SDK5D. Preserve existing
preview entry points while consumers migrate. Before a deprecation, document the
replacement, affected versions, lifetime and behavior changes, and how to test
the transition. Announce any removal separately. Incompatible native changes
require a new ABI major. Keep existing numeric statuses, layouts and ownership
rules within the current major. Cargo, ABI and data versions advance independently.

## Migrating an embedding

- Replace eager Rust `create_runtime*` startup with `prepare_runtime` or
  `prepare_runtime_for_class` and one `advance` per tick. Native clients use
  `kilox_engine_create` and `kilox_engine_advance`. Keep the same engine after
  budget exhaustion. Web clients call `prepare`, subscribe, then `start` and
  observe `readyToPlay`. Do not double-charge elapsed time.
- Use Rust `ErrorKind`, numeric C statuses or Web `code` and `kind`. The
  low-level Rust `diagnostics` module follows internal types. Never parse
  human-readable messages. A failed restore preserves the previous state.
  Surface a committed restore with an audio warning separately and invalidate
  old UI selections. Web IndexedDB writes remain protected after rewind.
- Use `logical_size` and `cpu_frame` in place of inferring guest dimensions from
  `framebuffer_dimensions` or an empty `framebuffer_argb`. Request explicit
  readback only when needed. C frame pointers expire at the next engine call.
  Web hosts pass a canvas and use logical pointer coordinates.
- Prefer `ui_snapshot` and revision-checked `activate_command` over storing
  bare visible slots. Keep the native UI handle or latest Web revision until
  the action. Cancel outstanding prompts on restore. Use one audio consumer
  and stop it before releasing host resources.
- The native and Rust default builds correspond to Web `standard` for AAC
  and bundled bank availability. Select the bank explicitly in Rust or C.
  Standard Web selects it automatically. Minimal omits both features. Web
  rejects custom SF2 and uses a smaller archive byte limit. Consult each
  adapter guide for host-specific capabilities and limits.

## Conformance gate

Run `python tools/verify.py --only sdk5d` at the repository root after setting
up the native and browser toolchains and JDK 17. For a focused run use
`python tools/test_sdk_conformance.py --only rust`, `--only native` or
`--only web`. The [runner](../tools/test_sdk_conformance.py) compiles one
[original MIDlet](../tests/fixtures/java/SdkConformance.java) into a temporary
JAR. Each consumer must match the same ordered observations and original
JAR digest in each feature mode. Missing, reordered or extra observations fail.

| Case | Required result |
| --- | --- |
| Inspect and reject | Suite name, one-based class entry and digest match. A three-byte prefix fails as invalid input. A valid archive with 4,096 entries is accepted and one extra entry yields a limit error. |
| Startup and audio | The constructor consumes multiple ticks without waiting on a clock. Rust and C observe budget exhaustion. Web observes readiness after multiple ticks. Verify nonzero stereo PCM via pull or AudioWorklet. |
| Input and pixels | Compare every pixel of a 16 by 24 opaque surface. Press and release keys 49 and 50, then press and release at two pointer coordinates. Each event contributes a distinct nibble to the color. Reverse the key order after restore. |
| Restore and shutdown | Reject a one-byte truncation and verify the current frame. Restore the original frame without warnings. Destroy, recreate and destroy again. C and Web also repeat release on the same slot or session. |

The suite compares visible behavior, error categories and the presence of PCM.
It does not require equal wall time, sample-by-sample browser output or identical
snapshots across architectures. The combined run also exchanges actual engine
payloads. The individual adapter filters exercise self-restore only.

| Producer → reader | Evidence and limits |
|---|---|
| Rust → native C11/C++17 | Both Windows linkage modes load the ordered key frame. |
| Rust and native → Web | Chromium and Firefox each read both producers and compare the complete canvas. |
| Web → Rust | Both browser writers feed a native reader that checks the frame and next key. Firefox standard → Rust minimal and Chromium minimal → Rust standard cover this guest only. |
| Desktop ↔ Rust ↔ Libretro | SDK1 separately exercises same-host exchange, including adapter framing. RetroArch-managed files and physical ARM64 exchange remain unqualified. |

The [reader baseline](../crates/kilox-ffi/tests/golden/README.md) pins preview
files for both feature modes. Keep valid package-bound RMS v1 readable throughout
1.x within configured limits. Test migration on a copy, compare exported records
and keep the original until the host has durably committed the replacement.
A checkpoint needs compatible guest code, layout, profile and dimensions.
Preserve the source build and original bytes for rollback. If a newer reader
rejects a checkpoint, resume in its source build and transfer in-game RMS.
Retest before promising a new version pair, feature combination or architecture.

## Tested scope

The shared run used Windows 11 x64 build 26300, Rust 1.99.1, JDK 17.0.20
and Node 24.14.0. The SDK6D standalone Rust consumer also passed on Rust 1.95.0 with both feature modes.

| Consumer | Executed configurations |
| --- | --- |
| Rust | Standalone Cargo consumer, default and no default features |
| Native | Windows x64 MSVC toolset 14.44.35207, C11 and C++17, static and DLL, both feature modes, debug libraries |
| Web | Extracted dist ZIPs, Chromium 161.0.8219.4 and Firefox 162.0.1 headless, minimal and standard |

The audio check measures nonzero samples, including samples consumed by the
browser Worklet. It does not qualify physical speakers, latency or MIDI bank
equivalence. The shared cases use generic profile, software frames and one
guest. GPU paths, hardware-specific profiles and commercial games require
their own validation. Linux CI is configured to run this gate. No Linux,
macOS, WebKit, Android, iOS or console execution is claimed by this run.
See [target qualification](KILOX_AI_EXECUTION_PLAN.md) for earlier native
checks and their distinct limits.
