# Kilox native ABI preview

Build the adapter in isolation from the workspace root. Ship [kilox.h](include/kilox.h)
with the matching target library. Use the same major and at least the requested
minor from `kilox_abi_version()`. The ABI version is independent of Cargo and
the snapshot schema. See the [native SDK contract](../../docs/native-sdk.md#api-and-abi)
for status values, units and safety obligations.

```sh
cargo rustc --locked -p kilox-cabi --release -- --print native-static-libs
python tools/verify.py --only native
python tools/test_native_sdk.py --release
```

The build emits both library kinds under the Cargo release directory. For
minimal builds add `--no-default-features` before the standalone `--`.
This removes AAC and the bundled SoundFont. Select the bundled bank explicitly
at creation for MIDI. An unavailable bank returns KILOX_UNSUPPORTED.

- MSVC x64 uses `kilox_cabi.dll.lib` with `kilox_cabi.dll` beside the executable,
  or `kilox_cabi.lib` with KILOX_STATIC defined. Use the matching MSVC runtime.
- On Unix use the target shared library or `libkilox_cabi.a`. Append the native
  linker arguments printed by Cargo for static linkage.
- The [verification script](../../tools/test_native_sdk.py) copies the header,
  libraries and clean-room input to temporary directories. It builds [C11](native/main.c)
  and [C++17](native/main.cpp) consumers with [shared checks](native/consumer.h).
  The Rust oracle supplies layout assertions and exchange files. Run with a
  native C/C++ toolchain, MSVC x64 on Windows or cc/c++ and nm on Linux.

## Host loop

1. Initialize the sized structs including error and frame outputs. Start handle
   slots at NULL. Prepare from immutable JAR bytes with optional JAD and locale.
   Query the digest and sample rate. Import package-bound RMS before the first tick.
2. Keep the engine on one thread. Submit logical input and advance with elapsed
   nanoseconds. Observe boot and finished flags, even when the MIDlet state
   already changed. Pausing execution and pausing the MIDlet are distinct.
3. Use the frame only until the next engine call. Copy before asynchronous use.
   Invalidate presentation after texture loss. Compare generation for inequality.
4. Give one audio puller to one device consumer. Fill initialized stereo buffers
   in frames. Silence errors. Stop and join before releasing the puller.
5. Keep blobs alive while reading their bytes. Flush queued device audio around
   load and check warnings after success. Use matching destroy functions.
   Graceful shutdown requests MIDlet destruction and advances through cleanup
   before dropping the engine. Do not unload the library while any handle lives.

Caller memory must be valid, aligned, exclusive for writes and non-overlapping.
No callbacks or reentry. Invalid or stale native addresses cannot be made safe
by status checks. Treat INTERNAL or POISONED as terminal and release resources.
Abort builds cannot recover from panics. This preview has no direct GPU, OS
storage callbacks or networking bridge. See the [1.1 integration guide](../../docs/native-sdk.md#preview-11). The [Android probe](../../examples/android-native/README.md)
exercises ARM64 static linkage on a translating emulator.
