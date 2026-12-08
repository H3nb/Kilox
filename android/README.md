# Kilox Android host

This app runs local JARs and bundled clean-room MIDlets at a logical resolution of 240×320. It supports touch, keypad input, app-private RMS and stereo PCM. The default build presents to a CPU SurfaceView. The optional `wgpu` feature adds Vulkan presentation with resident mixed 2D/3D at integer scales.

## Play a JAR

Tap **Open JAR** and choose a local JAR in the Android document picker. Kilox uses the picker’s read grant and keeps RMS in app-private storage keyed by the JAR’s SHA-256. Opening the same JAR under another filename preserves its saves. The engine applies its usual archive and heap budgets.

The numeric keypad provides **0–9**, **\*** and **#**. Tap **Use D-pad** for distinct arrow and fire keycodes, or **Use numbers** to return. Both layouts support press-and-hold and the **L** (left) and **R** (right) softkeys. The guest display also accepts pointer input. In landscape, the keypad sits beside the display. Tap the renderer button to choose between **SW (1x)** and **GPU 1x–16x** (scales beyond the active GPU's limit fall back cleanly to software). Changing the renderer restarts the current MIDlet and keeps its RMS. Use **Close** to shut down the MIDlet.

Tap **SoundFont → Choose .sf2** to import your MIDI bank. Kilox validates the bank before replacing its app-private copy. The selection survives app restarts. Banks can be up to 256 MiB. **SoundFont → Use default** removes the imported bank. Either change restarts the current MIDlet and leaves RMS intact.

## Build and run

Use Rust 1.95 or later, JDK 17 or later, Gradle 9.1.0, Android SDK platform 36, and NDK 30.0.16248370. The app currently packages `arm64-v8a` and sets minSdk 24.

On Windows, with `ANDROID_HOME` set to the Android SDK directory and Gradle on `PATH`, run from the repository root.

```powershell
rustup target add aarch64-linux-android
$ndk = Join-Path $env:ANDROID_HOME 'ndk/30.0.16248370'
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = Join-Path $ndk 'toolchains/llvm/prebuilt/windows-x86_64/bin/aarch64-linux-android24-clang.cmd'
cargo build --release --locked --target aarch64-linux-android -p kilox-android --features wgpu
$staging = 'android/app/src/main/jniLibs/arm64-v8a'
New-Item -ItemType Directory -Force $staging | Out-Null
Copy-Item target/aarch64-linux-android/release/libkilox_android.so $staging
gradle -p android :app:assembleDebug
adb -s DEVICE_SERIAL install -r android/app/build/outputs/apk/debug/app-debug.apk
adb -s DEVICE_SERIAL shell am start -n org.kilox.android/.MainActivity
```

On Linux or macOS, set the Cargo linker to the equivalent host-tagged NDK compiler without the `.cmd` suffix. This builds the optimized native library and packages it in a debug-signed APK for local installation and smoke probes. The APK bundles `android-embedding.jar` and `m3g-mixed-screen.jar` from `tests/fixtures/`. Omit `--features wgpu` for a software-only library. `--features wgpu,aac` also enables the FFI AAC decoder without enabling filesystem adapters in the FFI crate. See [release licensing](../docs/licensing.md#public-release-checklist) for distribution requirements.

Select the renderer and fixture when starting a new activity. Scale `0` selects software, `1` selects Vulkan at logical resolution, and larger values request an HD raster. The graphics device and attachment budget determine the maximum scale. The default fixture is the embedding demo.

```text
adb -s DEVICE_SERIAL shell am start -n org.kilox.android/.MainActivity --es kilox_fixture mixed --ei kilox_scale 4
```

The debug-signed APK also accepts `--es kilox_jar NAME.jar` for a file staged under `files/dev-jars/` in app-private storage. Use `run-as org.kilox.android` to stage and remove development inputs. The optional debug probe `--es kilox_probe playtest` logs input, nonzero PCM playback, frame work and posted-frame intervals without driving guest input.

GPU setup failures fall back to software before MIDlet startup and print the reason. Rotation resizes the viewport. Background/foreground can recreate the surface on the same GPU device and preserve the running guest. A lost GPU device or unrecoverable frame failure closes the session and requires reopening the MIDlet.

## Physical device smoke test

Install the debug APK and leave the device unlocked. The test opens the fixture, checks numeric keys, symbols, D-pad and softkey transitions, taps the display, sends the activity to the background and foreground, closes it, and relaunches it. It checks posted guest colors, the app-private RMS file and launch counter, the AudioTrack playback head after a nonzero sample, JNI exceptions, and native handle closure. It preserves the RMS file and increments the fixture's launch counter.

```text
python android/smoke.py --serial DEVICE_SERIAL --screenshot target/android-frame.png
python android/smoke.py --serial DEVICE_SERIAL --gpu --screenshot target/android-gpu-frame.png
```

The GPU test checks composited pixels, surface rotation and recreation, audio and input, software selection, startup fallback, and shutdown after deliberate device loss. Its timing comparison drives 110 repaints of the mixed fixture per mode and reports median and p95 for the last 90 posted frames. Timing includes guest stepping, host presentation and PCM pumping. The reported attachment bytes count the live renderer targets and compositor textures at publication. Swapchain images, driver padding, staging, and other process memory are outside that count.
