# Kilox native SDK preview 1.1

Local test package. Select one target, feature set and linkage per application.
Extract the ZIP fully. Run the commands below at its root with Python 3.11+
and your target toolchain. No local Rust workspace or Cargo installation is
needed to consume the libraries.

## Windows x86-64 MSVC

Use an x64 Visual Studio C++ developer prompt. Run
`python examples/native-sdk/windows.py` for C11 or add `--cpp` for C++17.
Add `--static` to either command to link the archive. The example boots a
clean-room MIDlet and checks capabilities, pixels and PCM.

Use `include/kilox.h` with the dynamic CRT (/MD). Link `lib/kilox_cabi.dll.lib`
and put `lib/kilox_cabi.dll` beside the EXE. For static builds define
KILOX_STATIC, link `lib/kilox_cabi.lib` and append the matching static_link
arguments in sdk.json. Never mix the import library with the static archive.

## Android arm64-v8a

Use JDK 17, Android SDK platform 36, build-tools 36.0.0, platform-tools and
NDK 30.0.16248370. Set ANDROID_HOME. The minimum native API level is 26.
Run `python tools/test_android_native.py --packaged static` or replace
`static` with `dynamic`. Both build and sign a temporary NativeActivity test
APK. To also run it, append `--serial SERIAL` for a dedicated unlocked
portrait test emulator with ARM64 support, AAudio and RGBA screen capture.
This injects input, checks on-screen pixels and removes the probe afterward.

Link `lib/libkilox_cabi.a` into your own native module or link against
`lib/libkilox_cabi.so` and package the shared library in the same ABI folder.
The Android example uses the NDK's local native_app_glue. SDK binaries do
not include that glue. The probe APK and signing key are temporary test items.

## API and ABI

The shipped `include/kilox.h` header is authoritative. Check
`kilox_abi_version()` before creation; require major `1` and at least your header's
minor (`0x00010001` for 1.1). Zero-initialize sized structs, set `struct_size` in bytes
and initialize handle slots to `NULL`. Use one thread per engine, no reentry. Import RMS
before the first advance. Supply elapsed nanoseconds once per tick and observe `booting`
and `finished` flags. Check every status before reading outputs.

| Status (`uint32_t`) | Constants (`KILOX_*`) | Caller action |
| --- | --- | --- |
| `0` | `OK` | Outputs valid; inspect step flags or restore warnings. |
| `1`, `2`, `3` | `BAD_ARGUMENT`, `ABI_MISMATCH`, `STRUCT_TOO_SMALL` | Fix call arguments or header/library pairing (`ABI_MISMATCH` leaves outputs untouched). |
| `4`, `5`, `6`, `7` | `BUFFER_TOO_SMALL`, `UNSUPPORTED`, `NO_FRAME`, `AUDIO_IN_USE` | Grow buffer, disable feature, wait for next frame, or release existing puller. |
| `16`–`24` | `INVALID_INPUT`, `INVALID_STATE`, `STARTUP_PENDING`, `GUEST_FAULT`, `HOST`, `LIMIT`, `STORAGE`, `SNAPSHOT`, `AUDIO` | Handle categorized facade error without parsing diagnostic text. |
| `254`, `255` | `POISONED`, `INTERNAL` | Treat affected handle as terminal and destroy it. |

| Resource | Thread & ownership | Lifetime |
| --- | --- | --- |
| Inputs (`Config`, JAR, JAD, locale, saves) | Host read-only during call | Free to reuse after function returns. |
| `KiloxEngine` | Single owner thread (serialized) | Valid until `kilox_engine_destroy(&slot)`. |
| `KiloxFrame` pixels (`0xAARRGGBB`) | Borrowed on engine thread | Expires at the next call on the same engine; copy for async use. |
| `KiloxAudioPuller` | Exclusive single audio consumer | Stop and join device callback before `kilox_audio_destroy(&slot)`. |
| `KiloxBlob`, `KiloxPackage`, `KiloxUi`, `KiloxEvents` | Single owner | Survive engine calls until matching `*_destroy(&slot)` from the same library; views expire on destroy or next drain. |

Lengths for PCM are stereo frames, each containing two writable `i16` samples.
A native caller must guarantee valid, aligned, non-overlapping allocations. Do not unload
the library while any handle lives.

Default enables AAC and bundles a SoundFont. Select the bank explicitly for
MIDI synthesis. Minimal omits both. Both include AMR-NB. Consult `sdk.json`
for the exact graph, feature bits, embedded asset hashes and source revision.

## Preview 1.1

The 1.0 create call and layouts remain valid. New calls require 1.1 symbols.
Check availability before using an optional binding. Static imports of new
symbols require the matching library at link or load time. Match numeric
statuses, never diagnostic text. ABI mismatch leaves every output untouched.

1. Call `kilox_package_inspect` for metadata and a 32-byte digest. Enumerate
   `kilox_package_entry` from 1 through count. Pass a byte budget and the
   original JAR to `kilox_package_icon`. Destroy any returned blob independently.
2. Combine one profile constant with the desired config flags. Generic is zero.
   Nokia Touch accepts multiple IDs including primary ID zero. Before startup
   or during play call `kilox_engine_set_sound_bank` on the owner thread.
   Custom SF2 requires unwinding support. NULL with zero removes the bank.
3. Request `kilox_engine_ui` on demand. Enumerate commands and fields from
   zero. Keep the snapshot for `kilox_engine_activate` or `kilox_engine_open_text`.
   Refresh on stale selection. Drop views before destroying the snapshot.
4. Drain events after every advance including startup. Reuse a batch slot.
   Use the request ID to submit or cancel. Invalid edits may be retried.
   Field limits count UTF-16 units. Never persist private inputs or clipboard data.
5. Enable feedback and clipboard only when supported. HTTPS flags recognize
   the lowercase https scheme with two slashes and a nonempty suffix. Validate
   the complete URL before host authorization. Concurrent requests need no SDK
   response. Keep the original batch and index to answer a deferred request
   with `kilox_engine_respond` after exit. Drain later events into a different
   slot. Cancel pending prompts on cancellation and discard old actions on
   restore. Overflow reports dropped events. Release every batch at shutdown.

## Sources, notices and release checks

SHA256SUMS lists package files except itself. It detects damage but provides
no publisher authentication. Extract sources/kilox.zip for Kilox source,
Cargo.lock, build scripts, fixture source, asset inputs and documentation.
Run `cargo build --locked --profile dist -p kilox-cabi --target TARGET` in
that source directory with the triple from sdk.json and corresponding linker.
Append `--no-default-features` for minimal. Android uses the NDK API 26 Clang
linker. Cargo may need registry access. The exact registry source archives
for this target are in sources/registry as gzip-compressed tar files.

The adapter and header are MPL-2.0. Code in examples is MIT. The fixture,
project tools and documentation retain GPL-3.0-only. Source includes other
workspace members for build context. Desktop Player is not linked. See
notices for component licenses, Rust library credits, font copyright and
OFL, AMR notices and, where applicable, SoundFont and AAC attribution.
Consult the Public Release Checklist in docs/licensing.md before any public
distribution. Codec patent, territory, channel and trademark review remains
open. This local preview grants no release approval.
