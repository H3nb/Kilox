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
| Optional SoundFont | `system/kilox/soundfont.sf2`, followed by `system/default.sf2` |
| MIDlet RMS saves | `saves/kilox/<sha256>.rms`, keyed by the JAR contents |

MIDI needs a usable SoundFont. PCM and tones are available independently. When the frontend supplies no save directory, RMS lasts for the current session.

## Controls

| RetroPad | Normal | Hold R2 for keypad mode |
| --- | --- | --- |
| D-pad up / left / right / down | Navigation | `2` / `4` / `6` / `8` |
| A / B / Y | Fire / right softkey / left softkey | `3` / `7` / `9` |
| L / R | `4` / `6` | `1` / `0` |
| X / Start / Select / L2 | `5` / `0` / `#` / `*` | Same |
| L3 / R3 | `1` / `9` | — |

Y and B activate the first and second MIDP commands when available. A touchscreen or mouse configured as the frontend's primary pointer maps to the guest screen.

## Core Options

| Option | Default | Other values |
| --- | --- | --- |
| `kilox_device_profile` | `SonyEricssonK800i` | `Generic`, `NokiaS40`, `NokiaTouch`, `Siemens` |
| `kilox_resolution` | `240x320` | `176x220`, `128x160`, `360x640`, `320x240` |
| `kilox_locale` | `en-US` | `en-GB`, `id-ID`, `ja-JP`, `ru-RU`, `zh-CN` |
| `kilox_frame_budget` | `250000` | `100000`, `500000`, `1000000` |

Reopen the JAR to apply the device profile, resolution or locale. The frame instruction budget changes during play.

## Save States

Kilox supports Libretro save states (`retro_serialize_size`, `retro_serialize`, and `retro_unserialize`) with variable-size snapshots (`RETRO_SERIALIZATION_QUIRK_CORE_VARIABLE_SIZE`). Loading a state restores the guest VM heap, threads, framebuffer, virtual clock, audio timeline, and RMS records (updating the attached `.rms` save slot atomically). States are bound to the JAR package digest, prepared program layout, screen resolution, and pre-1.0 schema version.

## Release smoke test

On x86-64 Windows, Python can exercise the core's exported C ABI without a RetroArch installation.

```powershell
python crates/kilox-libretro/tests/release_smoke.py target/release/kilox_libretro.dll
```
