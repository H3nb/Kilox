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

## Public Release Checklist

Before merging `dev` into public `main` or publishing releases, verify:
- All new source files carry clean-room provenance and `GPL-3.0-only` headers.
- All third-party crate and asset license notices are intact.
- Any unresolved specification-implementation or trademark considerations are reviewed before public branding or distribution.
