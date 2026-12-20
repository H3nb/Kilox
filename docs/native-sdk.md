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

Use the manual kilox.h and the numeric and lifetime tables in
`docs/KILOX_CABI_RFC.md`. The shipped header is authoritative. Check
kilox_abi_version before creation. Require major 1 and at least your header's
minor. Zero-initialize sized structs, set struct_size in bytes and initialize
handle slots to NULL. Use one thread per engine, no reentry. Import RMS before
the first advance. Supply elapsed nanoseconds once per tick and observe
booting and finished flags. Check every status before reading outputs.

Frame pointers expire at the next engine call. Copy packed 0xAARRGGBB pixels
for asynchronous use. Give one audio puller to one consumer. Lengths for PCM
are stereo frames, each containing two initialized writable i16 samples.
Stop and join the callback before destroying its handle. Keep blobs alive
while reading save data. Use only matching destroy functions from the same
library. A native caller must guarantee valid non-overlapping allocations.
After INTERNAL or POISONED release the affected objects.

Default enables AAC and bundles a SoundFont. Select the bank explicitly for
MIDI synthesis. Minimal omits both. Both include AMR-NB. Consult sdk.json
for the exact graph, feature bits, embedded asset hashes and source revision.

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
