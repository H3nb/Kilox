# Android ARM64 native SDK probe

[NativeActivity](probe.c) is a separate C11 test consumer of the public
[kilox.h](../../crates/kilox-cabi/include/kilox.h) ABI. It runs one pinned
[clean-room MIDlet](../../tests/fixtures/java/AndroidEmbeddingMidlet.java).
The temporary APK has no Java host, custom JNI exports, network permission or
external storage. No Player, distribution package or signing key is shipped.

## Reproduce

Install Rust with the `aarch64-linux-android` target, Python 3, JDK 17 with
`keytool` on PATH, Android platform 36, platform-tools, build-tools 36.0.0
and NDK r30 (30.0.16248370). Set ANDROID_HOME or ANDROID_SDK_ROOT.
The [runner](../../tools/test_android_native.py) accepts an alternate NDK via
`--ndk PATH`. Run from the repository root.

```sh
python tools/test_android_native.py
adb devices -l
python tools/test_android_native.py --serial emulator-5580
```

The first command only builds, links and verifies the signed test archive.
For execution substitute the serial of a dedicated, unlocked test emulator.
It must support arm64-v8a, AAudio output, portrait display and RGBA/RGBX
screen capture. Keep overlays and dialogs closed. The runner installs only
its test app, sends keys and a tap, backgrounds it, reads composited pixels
in memory, restarts its process and uninstalls it in cleanup. It refuses to
replace an existing installation. Run explicitly outside the ordinary
workspace gates so CI cannot inject input into an attached device.

## Evidence and acceptance

| Check | Verified scope |
| --- | --- |
| Compilation | Windows x86-64, Rust 1.99.1, locked release `kilox-cabi`, default AAC and bundled SoundFont features, no bank selected. NDK Clang API 26, target SDK 36. |
| Linkage | Static Rust archive plus the NDK's local native_app_glue compiled into an AArch64 shared object. Check undefined references at link time, NativeActivity entry point and hidden adapter symbols. Check the signed APK contains exactly the tested ARM64 library. |
| Runtime | AVD `codex-installer-api36`, Android 16 Google APIs build BE2A.250530.026.F3/13894323, 4 KiB pages. x86-64 host image executing arm64-v8a via libndk_translation.so. |
| Presentation | 240×320 ARGB guest, RGBA window. Independent 1080×2400 compositor samples check RGB 41baf2, background 193049, key 5 eabe33, center tap 43c780 and resumed c760cb. |
| Audio | AAudio callback pulls stereo signed i16 at 48 kHz. Require a nonzero peak and at least 2048 frames consumed, then renewed consumption after reopening. Observed PCM peak 11399 on the tone fixture. |
| Lifecycle | Home closes the stream, pauses MIDlet and virtual execution and loses the surface. Same-process return must recreate the surface and stream with input marks intact. Back requests MIDlet destruction and waits for the finished flag before dropping the engine. |
| RMS | Atomic app-private write under the package digest. A cold process imports the committed 82-byte image before advancing. Counter pixel changes from 902001 to 902002 while transient input marks disappear. |

These checks measure PCM and stream consumption. They do not measure speaker
audibility, latency, real ARM64 hardware, 16 KiB page devices or a production
Player. The fixture deliberately uses a short synchronous startup and teardown.
A general frontend must handle budgeted transitions over multiple ticks.
