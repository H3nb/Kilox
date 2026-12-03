# Kilox Android CPU host

This app runs the bundled clean-room embedding MIDlet. It presents a 240×320 logical frame on a CPU SurfaceView, accepts touch and keypad input, persists RMS under the app's private files directory, and streams stereo PCM through AudioTrack. Android GPU lifecycle is tracked under F.7.

## Build and run

Use Rust 1.95 or later, JDK 17 or later, Gradle 9.1.0, Android SDK platform 36, and NDK 30.0.16248370. The app currently packages `arm64-v8a` and sets minSdk 24.

On Windows, with `ANDROID_HOME` set to the Android SDK directory and Gradle on `PATH`, run from the repository root.

```powershell
rustup target add aarch64-linux-android
$ndk = Join-Path $env:ANDROID_HOME 'ndk/30.0.16248370'
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = Join-Path $ndk 'toolchains/llvm/prebuilt/windows-x86_64/bin/aarch64-linux-android24-clang.cmd'
cargo build --locked --target aarch64-linux-android -p kilox-android
$staging = 'android/app/src/main/jniLibs/arm64-v8a'
New-Item -ItemType Directory -Force $staging | Out-Null
Copy-Item target/aarch64-linux-android/debug/libkilox_android.so $staging
gradle -p android :app:assembleDebug
adb -s DEVICE_SERIAL install -r android/app/build/outputs/apk/debug/app-debug.apk
adb -s DEVICE_SERIAL shell am start -n org.kilox.android/.MainActivity
```

On Linux or macOS, set the Cargo linker to the equivalent host-tagged NDK compiler without the `.cmd` suffix. The APK takes the checked-in fixture from `tests/fixtures/android-embedding.jar`. Regenerate it with `python tests/fixtures/generate_android_embedding.py`.

## Physical device smoke test

Install the debug APK and leave the device unlocked. The test opens the fixture, taps its keypad and surface, sends the activity to the background and foreground, closes it, and relaunches it. It checks posted guest colors, the app-private RMS file and launch counter, the AudioTrack playback head after a nonzero sample, JNI exceptions, and native handle closure. It preserves the RMS file and increments the fixture's launch counter.

```text
python android/smoke.py --serial DEVICE_SERIAL --screenshot target/android-frame.png
```
