# Licensing & Clean-Room Policy

## Project License

Copyright (c) 2026 Hendra Bara'langi'.

Original code and documentation in Kilox are published under **GNU General Public License version 3.0 only (`GPL-3.0-only`)**. See [LICENSE](../LICENSE).

Third-party bundled assets (such as GNU Unifont under `assets/fonts/`) remain under their own upstream licenses and notices.

## Clean-Room Rules (Mandatory)

- **Allowed inputs:** Public JVM, CLDC (JSR 139), and MIDP (JSR 118) specifications/API contracts, original engineering, and original test fixtures authored for Kilox.
- **Prohibited inputs:** Never inspect, copy, translate, or adapt source code, decompilations, patches, or internal designs from other Java/J2ME VMs or emulators (including KEmulator, FreeJ2ME, MicroEmulator, or JL-Mod Plus).
- **No proprietary redistribution:** Do not commit copyrighted games, commercial JARs, vendor SDK/JDK binaries, JSR reference implementations, or TCK suites to the repository.
- **No trademark/certification claims:** Describe Kilox factually as an experimental, independent Java ME VM — never as Java-certified or Oracle-endorsed.

## Rust Dependency Policy

Before adding any new crate to `Cargo.toml`:
1. Confirm the Rust standard library or existing workspace crates are not sufficient.
2. Verify all direct and transitive dependencies use `GPL-3.0-only`-compatible licenses (such as `MIT`, `Apache-2.0`, `Zlib`, `BSD-2-Clause`, `BSD-3-Clause`, `0BSD`, `ISC`, or weak copyleft `MPL-2.0` where explicitly approved). **Do not add `GPL-2.0-only` crates.**
   - Current `MPL-2.0` exception: optional `symphonia` (`isomp4` + `aac` only, gated behind `kilox-audio`'s `aac` feature) for streaming MP4/M4A/3GPP/ADTS AAC decoding; `kilox-vm` remains free of `symphonia`/`MPL-2.0`.
3. Commit `Cargo.lock` so builds stay reproducible.

## Locked release inputs

The A.3 inventory uses `cargo metadata --locked --format-version 1` and `cargo tree --locked -p <package> --target <triple> -e normal,build`, adding `--features wgpu` for the GPU configurations. For each selected registry package, the audit matched the cached `.crate` SHA-256 to `Cargo.lock`, inspected its published manifest and located packaged license and attribution material. Counts are distinct package-version pairs and include build dependencies.

| Cargo configuration | Windows x64 | Linux x64 | macOS arm64 | Android arm64 |
| --- | ---: | ---: | ---: | ---: |
| `kilox-desktop` default | 66 | 78 | 61 | |
| `kilox-desktop --features wgpu` | 125 | 133 | 107 | |
| `kilox-ffi` default | 42 | 42 | 42 | |
| `kilox-android --features wgpu` | | | | 109 |

The union contains 181 registry packages. Declared licenses provide a GPLv3-compatible path across these graphs. This includes the permissive terms, `CC0-1.0`, and the conditional `MPL-2.0` path below. Keep the chosen license text and copyright and attribution notices for each shipped component. For source packages, also retain the notices in vendored build inputs. The `AND` clauses in `encoding_rs 0.8.44` and `unicode-ident 1.0.27` require `LICENSE-WHATWG` (BSD-3-Clause, with `COPYRIGHT`) and `LICENSE-UNICODE` (Unicode-3.0), respectively, in addition to the chosen MIT or Apache terms. Preserve Khronos attribution in the `khronos_api 3.1.0` XML inputs. [FSF license compatibility list](https://www.gnu.org/licenses/license-list.html).

`wgpu` and `naga` 29.0.4 and `minifb 0.29.0` ship MIT and Apache-2.0 texts. `winit 0.30.13` and `cpal 0.18.2` ship Apache-2.0 texts. Thirty archives lack a standalone license or attribution file. Recover required texts and notices from the exact upstream revision in `.cargo_vcs_info.json` where the archive omits them. Examples include the JNI workspace notices for `jni 0.22.4`, the Android `ndk-sys 0.6.0+11769913` workspace notices, and `rustysynth 1.3.8`'s MIT `LICENSE.txt`, which also credits MeltySynth. [JNI license](https://github.com/jni-rs/jni-rs/blob/5ae9458a4ec44c5318f37ddc7569c1d4ae8a69e7/LICENSE-MIT), [NDK license](https://github.com/rust-mobile/ndk/blob/49bbbba16c58ff63cb8a0ad0eca5a9fb7ecaec25/LICENSE-MIT), [RustySynth license](https://github.com/sinshu/rustysynth/blob/8aa60afb3c14be0fd53d3ef40ef44a7ff8b72a45/LICENSE.txt).

### AMR-NB

All four configurations select `amr-nb 0.2.2` under `Apache-2.0`, with `LICENSE` and `NOTICE` in the published archive. Redistribute both files and preserve applicable source headers under Apache-2.0 §4. The `NOTICE` covers the Rust port from `opencore-amr 0.1.6`, identifies PacketVideo (1998–2009), and preserves the permission and 2004 attribution for code derived from 3GPP TS 26.073 to ARIB, ATIS, CCSA, ETSI, TTA and TTC. The original AMR source headers in `opencore-amr 0.1.6` corroborate that permission. The published Rust package incorporates codec code, tables and encoder homing parameter data. The separate C library, test oracles and test vectors are outside the published crate. [Pinned AMR NOTICE](https://github.com/jj2218/amr-rs/blob/91335b17b00dca418d93d40a577244e8d830ff62/crates/amr-nb/NOTICE), [opencore-amr 0.1.6 source release](https://sourceforge.net/projects/opencore-amr/files/opencore-amr/opencore-amr-0.1.6.tar.gz/), [Apache-2.0 §§3–4](https://www.apache.org/licenses/LICENSE-2.0).

### Symphonia

Desktop and default FFI select six `MPL-2.0` packages at `0.5.5`: `symphonia`, `symphonia-codec-aac`, `symphonia-core`, `symphonia-format-isomp4`, `symphonia-metadata` and `symphonia-utils-xiph`. The Android GPU profile omits them because its FFI dependency disables default features. The `.crate` archives carry MPL source headers and omit the standalone license text. All point to the same upstream revision. AAC sources credit Kostya Shishkov and NihAV, and the decoder README documents the author's permission for the port and relicensing. Preserve those attributions. [Pinned MPL text](https://github.com/pdeljanov/Symphonia/blob/6d533f26150953a882a6a111ebd13f0abf7129d5/LICENSE), [AAC provenance](https://github.com/pdeljanov/Symphonia/blob/6d533f26150953a882a6a111ebd13f0abf7129d5/symphonia-codec-aac/README.md).

The reviewed sources carry Exhibit A headers. The audit found no applied Exhibit B notice or evidence of MPL-1.1-only provenance. MPL §§1.5, 1.12 and 3.3 therefore provide the Secondary License path for GPLv3 distribution of the combined work. Include both license texts and keep the MPL headers, copyright and permission notices intact. Give recipients access to the exact MPL-covered source, including any changes, under §§3.1–3.2 and retain the notices under §3.4. The unmodified files can keep their original headers in the combined work. [Mozilla MPL-2.0](https://www.mozilla.org/en-US/MPL/2.0/), [Mozilla guidance for combining MPL and GPL](https://www.mozilla.org/en-US/MPL/2.0/combining-mpl-and-gpl/).

### GPU text dependencies

The optional GPU renderer uses `ab_glyph 0.2.32`, `ab_glyph_rasterizer 0.1.10` and `owned_ttf_parser 0.25.1` under Apache-2.0. `ttf-parser 0.25.1` offers MIT or Apache-2.0. The registry archives match their existing lockfile checksums and contain the corresponding license texts. Preserve the applicable texts when distributing GPU-enabled builds. [Apache-2.0 obligations](https://www.apache.org/licenses/LICENSE-2.0).

### Bundled fonts

GNU Unifont 17.0.05 is integrated under its upstream GPLv2-or-later grant using the GPLv3 option. Keep `COPYRIGHT.font` and the entire pinned `upstream/` notice set, including `COPYING`, the GNU Font Embedding Exception, the BDF's OFL-1.1 option, Wen Quan Yi permissions and the Hangul provenance. Retain the exact HEX and BDF inputs, the manifest and the bitmap converter as the editable inputs and regeneration path for the packed bitmap. [Pinned font source and notices](../assets/fonts/unifont-17.0.05/README.md).

Fira Sans and Fira Mono 4.202 and their derived 4-bit anti-aliased bitmap strikes retain the upstream SIL Open Font License 1.1 terms, including their attribution, reserved font name and standalone-sale conditions. Distribute the upstream `LICENSE` with the bitmap or TTFs and retain the pinned TTFs and generator for regeneration. The Pillow, FreeType and fontTools tooling runs only when regenerating the strikes. [Pinned font source and notices](../assets/fonts/fira-4.202/README.md), [SIL OFL 1.1](https://openfontlicense.org/open-font-license-official-text/).

### Bundled default SoundFont

The optional built-in General MIDI SoundBank (`default-soundfont` feature in `kilox-audio`, enabled by default in `kilox-ffi`, `kilox-desktop`, `kilox-android` and `kilox-libretro`) derives its compact lossless `bank.bin` from the pinned AOSP `platform/external/sonivox` (`arm-wt-22k/lib_src/wt_22khz.c`, commit `be2ad9d2cd96566ce22bfcd405fe21055b2f083d`) under the Apache License, Version 2.0. Preserve the upstream `LICENSE` and `NOTICE` (`Copyright (c) 2004-2009 Sonic Network Inc.`) under Apache-2.0 §4, and retain `wt_22khz.c.gz` and `tools/build_soundfont.py` as the offline Corresponding Source and regeneration path. [Pinned SoundFont source and notices](../assets/soundfonts/aosp-sonivox-eas-22k/README.md).

## Public Release Checklist

Before merging `dev` into public `main` or publishing releases, close the following distribution checks.

- Assemble and inspect the actual release archives and APK. Include the applicable third-party license texts and notices above, the GPLv3 license and the exact Corresponding Source and build scripts or the applicable access mechanism. Check the final APK's managed/runtime and native contents as well as the Rust graph. The A.3 inventory covers Cargo inputs and the pinned font, while final packages and their notice bundles remain unverified. Confirm the font Corresponding Source scope for the final distribution, including any upstream generation layers needed to modify the shipped font. [GNU GPLv3 §§1, 4–6](https://www.gnu.org/licenses/gpl-3.0.en.html).
- Resolve AMR-NB and, for AAC-enabled builds, AAC patent and distribution questions for the intended territories and distribution channel. Apache-2.0 §3 and MPL-2.0 §2.1 grant certain contributor-licensable patent claims. This audit establishes copyright provenance and leaves third-party patent coverage, expiration and any distribution obligations unverified. [ETSI IPR policy and declaration database](https://www.etsi.org/resources/intellectual-property-rights/).
- Review any remaining trademark or specification-implementation claims for the release. Retain provenance and `GPL-3.0-only` headers for Kilox-authored source.
