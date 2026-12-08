# Pinned AOSP SONiVOX EAS 22 kHz General MIDI SoundBank

These are upstream wavetable soundbank data from the Android Open Source Project
(`platform/external/sonivox`), not original Kilox audio recordings. Preserve the
original copyright notices and Apache License 2.0 terms verbatim; do not relabel
them `GPL-3.0-only`.

- **Upstream repository:** `https://android.googlesource.com/platform/external/sonivox`
- **Pinned commit:** `be2ad9d2cd96566ce22bfcd405fe21055b2f083d`
- **Upstream file:** `arm-wt-22k/lib_src/wt_22khz.c`
- **License:** Apache License, Version 2.0 ([LICENSE](LICENSE), [NOTICE](NOTICE))
- **Copyright:** Copyright (c) 2004–2009 Sonic Network Inc.

## Inputs and Regeneration

`wt_22khz.c.gz` preserves the exact pinned upstream wavetable C source table as
editable Corresponding Source. All 212,051 valid 16-bit PCM samples in
`wt_22khz.c` have an exact zero low byte (`sample & 0xFF == 0`), so storing them
as delta-encoded 8-bit PCM compressed with raw DEFLATE in `bank.bin` is 100%
bit-exact lossless.

Pinned SHA-256 digests:

- `wt_22khz.c` (decoded, 2,873,194 bytes): `fe00bca38ec54ffc9f00d97372496d39d2bd63f92903c60dda94bd0302c3f2ee`
- `wt_22khz.c.gz` (610,498 bytes): `b0b77968c71296cb09045e278b84ceadc16172797d2854dcf894cf4ea52dd3ff`
- `bank.bin` (179,824 bytes): `5bf1364edbf0a246174fe8c2ef73aed63afa0c278759b97f824fffd224265b93`

Run from the repository root:

```sh
python tools/build_soundfont.py
python tools/build_soundfont.py --check
```

`tools/build_soundfont.py` uses only the Python standard library, checks the
pinned compressed and decoded hashes, maps all 128 GM melodic presets and the
GM percussion kit (bank 128, preset 0) to SoundFont 2.01 metadata, and writes
the compact raw-DEFLATE `KXSF` v1 container (`bank.bin`). At runtime,
`kilox-audio` expands `bank.bin` in memory (adding the 46-sample SF2 zero pads
and deterministic white-noise SFX waveform) into a standard RIFF `sfbk` buffer
for `rustysynth`.
