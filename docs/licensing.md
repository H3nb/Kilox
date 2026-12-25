# Licensing & Clean-Room Policy

## Project License

Copyright (c) 2026 Hendra Bara'langi'.

| Kilox-authored material | License |
| --- | --- |
| Root facade, workspace crates except Desktop, classlib sources, stubs and resulting JARs and Libretro core | [MPL-2.0](../LICENSES/MPL-2.0.txt) |
| Desktop Player, other project code and documentation outside the migration (including tools, fixtures and the FFI benchmark) | [GPL-3.0-only](../LICENSE) |
| Standalone SDK consumers in the root `examples/` directory | [MIT](../LICENSES/MIT.txt) |

The MPL grant covers original Kilox files. The project applies no Exhibit B notice. When distributing binaries, provide access to the corresponding MPL source and preserve notices. The license of the shipped combination also depends on its assets and dependencies. [Mozilla MPL sections 3.1–3.4](https://www.mozilla.org/en-US/MPL/2.0/).

The repository copyright declaration and clean-room policy identify the project's original work. Imported assets, dependency code and their generated representations retain upstream terms. Review separately attributed contributions before any future license change.

Third-party bundled assets (such as GNU Unifont under `assets/fonts/`) remain under their own upstream licenses and notices.

## Clean-Room Rules (Mandatory)

- **Allowed inputs:** Public JVM, CLDC (JSR 139), and MIDP (JSR 118) specifications/API contracts, original engineering, and original test fixtures authored for Kilox.
- **Prohibited inputs:** Never inspect, copy, translate, or adapt source code, decompilations, patches, or internal designs from other Java/J2ME VMs or emulators (including KEmulator, FreeJ2ME, MicroEmulator, or JL-Mod Plus).
- **No proprietary redistribution:** Do not commit copyrighted games, commercial JARs, vendor SDK/JDK binaries, JSR reference implementations, or TCK suites to the repository.
- **No trademark/certification claims:** Describe Kilox factually as an experimental, independent Java ME VM — never as Java-certified or Oracle-endorsed.

## Rust Dependency Policy

Before adding any new crate to `Cargo.toml`:
1. Confirm the Rust standard library or existing workspace crates are not sufficient.
2. Verify all direct and transitive dependencies pass `python tools/verify.py --only licenses` (`GPL-3.0-only`-compatible: `MIT`, `Apache-2.0`, `Zlib`, `BSD-2-Clause`, `BSD-3-Clause`, `BSL-1.0`, `0BSD`, `ISC`, `CC0-1.0`, `Unlicense`, or explicitly approved weak copyleft `MPL-2.0`). **Do not add `GPL-2.0-only` crates or incompatible third-party font crates (such as `epaint_default_fonts` / `Ubuntu-font-1.0`).**
   - Current `MPL-2.0` exception: optional `symphonia` (`isomp4` + `aac` only, gated behind `kilox-audio`'s `aac` feature) for streaming MP4/M4A/3GPP/ADTS AAC decoding; `kilox-vm` remains free of external MPL-only dependencies.
3. Commit `Cargo.lock` so builds stay reproducible.

## Locked release inputs

Every external registry crate in `Cargo.lock` is automatically verified for `GPL-3.0-only` compatibility by `python tools/verify.py --only licenses` (run in CI and locally). Inspect each current release graph with `cargo tree --locked -p <package> --target <triple> -e normal,build` and the features used by that build. Declared SPDX expressions provide a GPLv3-compatible path across every graph (`MIT`, `Apache-2.0`, `Zlib`, `BSD-2-Clause`, `BSD-3-Clause`, `BSL-1.0`, `ISC`, `0BSD`, `CC0-1.0`, `Unlicense`, `Unicode-3.0`, and the audited `MPL-2.0` path below). Keep the chosen license text and copyright/attribution notices for each shipped component. The `AND` clauses in `encoding_rs 0.8.44` and `unicode-ident 1.0.27` require `LICENSE-WHATWG` (BSD-3-Clause, with `COPYRIGHT`) and `LICENSE-UNICODE` (Unicode-3.0), respectively, in addition to the chosen MIT or Apache terms. Preserve Khronos attribution in the `khronos_api 3.1.0` XML inputs. [FSF license compatibility list](https://www.gnu.org/licenses/license-list.html).

`kilox-desktop` enables `egui 0.35.0` with `default-features = false` (omitting `epaint_default_fonts` and its `Ubuntu-font-1.0` / third-party font bundle) and reuses Kilox's own audited SIL OFL 1.1 Fira Sans/Mono outlines via `kilox-wgpu`. `kilox-desktop`'s optional `tls` feature (opt-in via `--features tls`; disabled by default and omitted from `kilox-vm`, `kilox-midp`, `kilox-ffi`, and `kilox-libretro`) adds `native-tls 0.2.18` (`MIT OR Apache-2.0`) over platform TLS backends (`schannel`, `security-framework`, and `openssl`, all `MIT` and/or `Apache-2.0`). `wgpu` and `naga` 29.0.4 ship MIT and Apache-2.0 texts; `winit 0.30.13`, `cpal 0.18.2`, `egui 0.35.0`, `rfd 0.17.2`, and `serde 1.0.229` offer MIT and/or Apache-2.0 paths. Where an upstream `.crate` archive omits standalone license files, recover required texts and notices from the exact upstream revision in `.cargo_vcs_info.json` (e.g., `jni 0.22.4`, `ndk-sys 0.6.0+11769913`, and `rustysynth 1.3.8`, which credits MeltySynth). [JNI license](https://github.com/jni-rs/jni-rs/blob/5ae9458a4ec44c5318f37ddc7569c1d4ae8a69e7/LICENSE-MIT), [NDK license](https://github.com/rust-mobile/ndk/blob/49bbbba16c58ff63cb8a0ad0eca5a9fb7ecaec25/LICENSE-MIT), [RustySynth license](https://github.com/sinshu/rustysynth/blob/8aa60afb3c14be0fd53d3ef40ef44a7ff8b72a45/LICENSE.txt).

### AMR-NB

The desktop and FFI configurations select `amr-nb 0.2.2` under `Apache-2.0`, with `LICENSE` and `NOTICE` in the published archive. Redistribute both files and preserve applicable source headers under Apache-2.0 §4. The `NOTICE` covers the Rust port from `opencore-amr 0.1.6`, identifies PacketVideo (1998–2009), and preserves the permission and 2004 attribution for code derived from 3GPP TS 26.073 to ARIB, ATIS, CCSA, ETSI, TTA and TTC. The original AMR source headers in `opencore-amr 0.1.6` corroborate that permission. The published Rust package incorporates codec code, tables and encoder homing parameter data. The separate C library, test oracles and test vectors are outside the published crate. [Pinned AMR NOTICE](https://github.com/jj2218/amr-rs/blob/91335b17b00dca418d93d40a577244e8d830ff62/crates/amr-nb/NOTICE), [opencore-amr 0.1.6 source release](https://sourceforge.net/projects/opencore-amr/files/opencore-amr/opencore-amr-0.1.6.tar.gz/), [Apache-2.0 §§3–4](https://www.apache.org/licenses/LICENSE-2.0).

### Symphonia

Desktop and default FFI select six `MPL-2.0` packages at `0.5.5`: `symphonia`, `symphonia-codec-aac`, `symphonia-core`, `symphonia-format-isomp4`, `symphonia-metadata` and `symphonia-utils-xiph`. The `.crate` archives carry MPL source headers and omit the standalone license text. All point to the same upstream revision. AAC sources credit Kostya Shishkov and NihAV, and the decoder README documents the author's permission for the port and relicensing. Preserve those attributions. [Pinned MPL text](https://github.com/pdeljanov/Symphonia/blob/6d533f26150953a882a6a111ebd13f0abf7129d5/LICENSE), [AAC provenance](https://github.com/pdeljanov/Symphonia/blob/6d533f26150953a882a6a111ebd13f0abf7129d5/symphonia-codec-aac/README.md).

The reviewed sources carry Exhibit A headers. The audit found no applied Exhibit B notice or evidence of MPL-1.1-only provenance. MPL §§1.5, 1.12 and 3.3 therefore provide the Secondary License path for GPLv3 distribution of the combined work. Include both license texts and keep the MPL headers, copyright and permission notices intact. Give recipients access to the exact MPL-covered source, including any changes, under §§3.1–3.2 and retain the notices under §3.4. The unmodified files can keep their original headers in the combined work. [Mozilla MPL-2.0](https://www.mozilla.org/en-US/MPL/2.0/), [Mozilla guidance for combining MPL and GPL](https://www.mozilla.org/en-US/MPL/2.0/combining-mpl-and-gpl/).

### GPU text dependencies

The optional GPU renderer uses `ab_glyph 0.2.32`, `ab_glyph_rasterizer 0.1.10` and `owned_ttf_parser 0.25.1` under Apache-2.0. `ttf-parser 0.25.1` offers MIT or Apache-2.0. The registry archives match their existing lockfile checksums and contain the corresponding license texts. Preserve the applicable texts when distributing GPU-enabled builds. [Apache-2.0 obligations](https://www.apache.org/licenses/LICENSE-2.0).

### Bundled fonts

Kilox selects the SIL Open Font License 1.1 offered in the GNU Unifont 17.0.05 BDF copyright statement. The graphics crate embeds a bitmap converted solely from that BDF. Distribute the converted font under OFL-1.1 with [COPYRIGHT.font](../assets/fonts/unifont-17.0.05/COPYRIGHT.font) and the [full OFL text](../assets/fonts/unifont-17.0.05/upstream/OFL-1.1.txt). The font may be bundled with software and may not be sold on its own. Preserve all upstream notices. [Source and regeneration](../assets/fonts/unifont-17.0.05/README.md).

Fira Sans and Fira Mono 4.202 and their derived 4-bit anti-aliased bitmap strikes retain the upstream SIL Open Font License 1.1 terms, including their attribution, reserved font name and standalone-sale conditions. Distribute the upstream `LICENSE` with the bitmap or TTFs and retain the pinned TTFs and generator for regeneration. The Pillow, FreeType and fontTools tooling runs only when regenerating the strikes. [Pinned font source and notices](../assets/fonts/fira-4.202/README.md), [SIL OFL 1.1](https://openfontlicense.org/open-font-license-official-text/).

### Bundled default SoundFont

The local SDK package includes the [RustySynth and MeltySynth license](../LICENSES/RustySynth-1.3.8.txt) from [the pinned RustySynth revision](https://github.com/sinshu/rustysynth/blob/8aa60afb3c14be0fd53d3ef40ef44a7ff8b72a45/LICENSE.txt).

The `kilox-cabi` native adapter, manual header and native conformance consumers use MPL-2.0. The adapter forwards the SDK codec and bank features without adding external dependencies.

The optional built-in General MIDI SoundBank (`default-soundfont` feature in `kilox-audio`, enabled by default in `kilox-ffi`, `kilox-desktop`, `kilox-libretro`) derives its compact lossless `bank.bin` from the pinned AOSP `platform/external/sonivox` (`arm-wt-22k/lib_src/wt_22khz.c`, commit `be2ad9d2cd96566ce22bfcd405fe21055b2f083d`) under the Apache License, Version 2.0. Preserve the upstream `LICENSE` and `NOTICE` (`Copyright (c) 2004-2009 Sonic Network Inc.`) under Apache-2.0 §4, and retain `wt_22khz.c.gz` and `tools/build_soundfont.py` as the offline Corresponding Source and regeneration path. [Pinned SoundFont source and notices](../assets/soundfonts/aosp-sonivox-eas-22k/README.md).

## Public Release Checklist

Before merging `dev` into public `main` or publishing releases, close the following distribution checks.

- Assemble and inspect the actual release archives. Include the applicable third-party license texts and notices above, the GPLv3 license and the exact Corresponding Source and build scripts or the applicable access mechanism. Check the packaged binaries as well as the Rust graph. The A.3 inventory covers Cargo inputs and the pinned font, and SDK5A checks local native ZIPs and their notice bundles. Recheck the actual public deliverables before distribution. Verify that recipients can access both fonts’ copyright notices and OFL texts. [GNU GPLv3 §§1, 4–6](https://www.gnu.org/licenses/gpl-3.0.en.html).
- Resolve AMR-NB and, for AAC-enabled builds, AAC patent and distribution questions for the intended territories and distribution channel. Apache-2.0 §3 and MPL-2.0 §2.1 grant certain contributor-licensable patent claims. This audit establishes copyright provenance and leaves third-party patent coverage, expiration and any distribution obligations unverified. [ETSI IPR policy and declaration database](https://www.etsi.org/resources/intellectual-property-rights/).
- Review any remaining trademark or specification-implementation claims for the release. Retain provenance and component-specific SPDX headers for Kilox-authored source.

## Web SDK

`kilox-wasm` and its browser modules and declarations use MPL-2.0. The wasm32-only binding and generated glue use wasm-bindgen 0.2.130 (MIT OR Apache-2.0). The matching CLI is build-only. Playwright and TypeScript (Apache-2.0) and their downloaded browsers are test tools only. Keep the test scripts GPL-3.0-only and standalone example MIT. Neither browsers nor npm tools ship with the SDK.
