# Kilox for RetroArch

Build from the repository root.

```sh
cargo build --locked --release -p kilox-libretro
```

Copy `target/release/kilox_libretro.dll` on Windows or `target/release/libkilox_libretro.so` on Linux to RetroArch's `cores/` directory. Load the Kilox core and open a MIDlet `.jar` with **Load Content**. For a Windows launch with logging, run this from the repository root. [RetroArch CLI guide](https://docs.libretro.com/guides/cli-intro/)

```powershell
retroarch.exe -v -L target/release/kilox_libretro.dll tests/fixtures/classlib-game-48_0.jar
```

Use the directories configured in RetroArch if they differ from the defaults below.

| File | Location |
| --- | --- |
| Optional custom SoundFont | `system/kilox/soundfont.sf2`, followed by `system/default.sf2` (overrides built-in GM SoundBank) |
| MIDlet RMS saves | `saves/kilox/<sha256>.rms`, keyed by the JAR contents |

Kilox ships with a built-in lossless AOSP SONiVOX GM SoundBank so MIDI plays out of the box; placing a custom `.sf2` file in the directory above overrides it. PCM and tones are available independently. When the frontend supplies no save directory, RMS lasts for the current session.

## Controls

Kilox registers Libretro input descriptors (`RETRO_ENVIRONMENT_SET_INPUT_DESCRIPTORS`) so **Quick Menu → Controls** shows labeled J2ME buttons and analog axes for per-game remapping.

| RetroPad | Normal | Keypad layer (`R2` hold or toggle) |
| --- | --- | --- |
| D-pad up / left / right / down | Navigation (`-1..-4`, or `2/4/6/8` via `kilox_dpad_mode`) | `2` / `4` / `6` / `8` |
| A / B / Y | Fire (`-5`) / right softkey (`-7`) / left softkey (`-6`) | `3` / `7` / `9` |
| L / R | `4` / `6` | `1` / `0` |
| X / Start / Select / L2 | `5` / `0` / `#` / `*` | Same |
| L3 / R3 | `1` / `5` (radial center) or `9` (when right stick off) | Clear/Back (`-8`) / `5` |
| Left Stick | Arrows 4-way (`-1..-4`), or Keypad 8-way (`1-4, 6-9`) / 4-way (`2/4/6/8`) | Same |
| Right Stick | Radial Keypad 3×3 (`1–9` around stick, `R3 = 5`) or Virtual Pointer (`R3 = tap`) | Same |

Y and B activate the first and second MIDP commands when available. Touchscreen multi-touch (up to 4 contacts via `RETRO_DEVICE_ID_POINTER_COUNT`) maps to MIDP `Canvas.pointer*` and Nokia `MultipointTouch` (`NokiaTouch` profile).

### Physical Keyboard & Direct Touch Overlays (`RETRO_DEVICE_KEYBOARD`)

Kilox registers `RETRO_ENVIRONMENT_SET_KEYBOARD_CALLBACK` so physical keyboards and RetroArch custom touch overlays map 1:1 without shift modifiers:

| Key | J2ME action |
| --- | --- |
| `0`–`9` or Numpad `0`–`9` (`keypad0`–`keypad9`) | Numeric keys `0`–`9` |
| `*`, Numpad `*` (`kp_multiply`), or `-` | Star (`*`) |
| `#`, Numpad `+` (`kp_plus`), Numpad `/`, or `=` | Pound (`#`) |
| Arrow keys (`up` / `down` / `left` / `right`) | Navigation (`-1..-4`) |
| `Enter`, Numpad Enter, or `Space` | Fire / OK (`-5`) |
| `F1` or `Q` / `F2` or `E` | Left softkey (`-6`) / Right softkey (`-7`) |
| `Backspace` or `Delete` | Clear / Back (`-8`) |

## Core Options

RetroArch displays these under three Core Options v2 categories (**System & Display**, **Controls & Analog**, and **Performance**):

| Option | Default | Other values | Applies |
| --- | --- | --- | --- |
| `kilox_device_profile` | `SonyEricssonK800i` | `Generic`, `NokiaS40`, `NokiaTouch`, `Siemens` | Reload |
| `kilox_resolution` | `240x320` | `96x65`, `128x128`, `128x160`, `132x176`, `176x208`, `176x220`, `208x208`, `240x400`, `240x432`, `320x240`, `352x416`, `360x640`, `400x240`, `480x640`, `480x800`, `480x854`, `640x360`, `800x480`, `custom` (or any `WxH` in `Kilox.opt`) | Reload |
| `kilox_custom_width` | `240` | `64`–`1024` (used when `kilox_resolution = "custom"`) | Reload |
| `kilox_custom_height` | `320` | `64`–`1024` (used when `kilox_resolution = "custom"`) | Reload |
| `kilox_rotation` | `0` | `90` (CCW), `180`, `270` (90° CW) | Live |
| `kilox_locale` | `en-US` | `en-GB`, `id-ID`, `ja-JP`, `ru-RU`, `zh-CN` | Reload |
| `kilox_dpad_mode` | `arrows` | `keypad`, `both` | Live |
| `kilox_left_analog` | `arrows` | `keypad8`, `keypad4`, `off` | Live |
| `kilox_right_analog` | `radial_keypad` | `pointer`, `off` | Live |
| `kilox_keypad_shift` | `hold` | `toggle` (shows OSD toast) | Live |
| `kilox_key_repeat` | `on` | `off` | Live |
| `kilox_rotate_input` | `on` | `off` (auto-rotates D-Pad & Left Stick with `kilox_rotation`) | Live |
| `kilox_rumble` | `on` | `off` (forwards guest vibration to device/gamepad rumble) | Live |
| `kilox_frame_budget` | `250000` | `100000`, `500000`, `1000000` | Live |

## Save States

Kilox supports Libretro save states (`retro_serialize_size`, `retro_serialize`, and `retro_unserialize`) with variable-size snapshots (`RETRO_SERIALIZATION_QUIRK_CORE_VARIABLE_SIZE`). Loading a state restores the guest VM heap, threads, framebuffer, virtual clock, audio timeline, and RMS records (updating the attached `.rms` save slot atomically). States are bound to the JAR package digest, prepared program layout, screen resolution, and pre-1.0 schema version.

## Android (RetroArch `arm64-v8a`)

Build the Android core from the repository root with Android NDK `30.0.16248370` (or another NDK r28+ toolchain) and the `aarch64-linux-android` Rust target.

```powershell
rustup target add aarch64-linux-android
$ndk = Join-Path $env:ANDROID_HOME 'ndk/30.0.16248370'
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = Join-Path $ndk 'toolchains/llvm/prebuilt/windows-x86_64/bin/aarch64-linux-android24-clang.cmd'
cargo build --release --locked --target aarch64-linux-android -p kilox-libretro
Copy-Item target/aarch64-linux-android/release/libkilox_libretro.so target/aarch64-linux-android/release/kilox_libretro_android.so
```

On Linux or macOS, point `CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER` to the matching host-tagged NDK compiler without the `.cmd` suffix.

Install into RetroArch on Android (use the official sideload/GitHub or F-Droid APK, which allows manual core installation):

1. Copy `target/aarch64-linux-android/release/kilox_libretro_android.so` (and optionally `crates/kilox-libretro/kilox_libretro.info`) to your Android device (for example `/sdcard/Download/`).
2. Optional metadata: copy `kilox_libretro.info` into `/storage/emulated/0/RetroArch/info/` and point **Settings → Directory → Core Info** to that directory (RetroArch Android defaults Core Info to app-private `/data/user/0/com.retroarch/info`).
3. In RetroArch, open **Load Core → Install or Restore a Core**, then pick `kilox_libretro_android.so`.
4. *(Optional)* Kilox bundles a built-in General MIDI SoundBank so MIDI works out of the box. To override it with a custom bank, copy a `.sf2` file (up to 256 MiB) to `<RetroArch system dir>/kilox/soundfont.sf2` or `<RetroArch system dir>/default.sf2` (check **Settings → Directory → System/BIOS**, usually `/storage/emulated/0/RetroArch/system`). SoundFont loading works even without `kilox_libretro.info`.
5. *(Recommended for mobile)* Copy the official J2ME phone touch overlay folder `crates/kilox-libretro/overlays/kilox-j2me/` (reproducible via `python tools/generate_libretro_overlay.py`) into RetroArch's overlays directory (for example `/storage/emulated/0/RetroArch/overlays/kilox-j2me/`), then select `kilox-j2me.cfg` under **Quick Menu → On-Screen Overlay → Overlay Preset**. Tap **PAD** on the overlay to cycle between **Portrait Keypad**, **Landscape Handheld**, and **Touch-Only Minimal** (for touchscreen MIDlets).
6. Open **Load Content** and select a standard Java ME `.jar` MIDlet (clean-room test fixtures such as `tests/fixtures/classlib-game-48_0.jar`, `midi-rms-48_0.jar`, and `m3g-world.jar` can be used for a quick smoke check).

### Testing and performance tips on Android

- Enable **Settings → On-Screen Display → On-Screen Notifications → Display Framerate** (and **Statistics** if desired) to observe live FPS and frame time.
- If a heavy 3D or action MIDlet drops below 60 FPS, open **Quick Menu → Core Options** and adjust `kilox_frame_budget` (`100000` lowers CPU work per frame; `500000`–`1000000` helps games that need more VM cycles per tick).
- Touch-enabled MIDlets work via RetroArch's pointer input; keypad games use the RetroPad overlay (hold **R2** to switch to numeric keypad mode).
- Use original Java ME `.jar` packages (not Android DEX-converted folders). RMS saves are written under `<Savefiles>/kilox/<sha256>.rms` using atomic staging + rename, with automatic fallback when Android shared storage FUSE does not support `flock(2)`.

## Release smoke test

On x86-64 Windows, Python can exercise the core's exported C ABI without a RetroArch installation.

```powershell
python crates/kilox-libretro/tests/release_smoke.py target/release/kilox_libretro.dll
```
