# Licensing, clean-room provenance, and release policy

## Project license

New, original code and authored documentation in this repository are published under **GNU General Public License version 3.0 only** (`GPL-3.0-only`), not `GPL-3.0-or-later`. The authoritative full text is [`LICENSE`](../LICENSE). The Cargo manifest and source SPDX identifiers must agree. The license choice does not alter third-party rights in externally sourced assets or docs.

A future change to **or-later**, dual licensing, contributor requirements, or integration licensing is a separate reviewed decision. Do not silently choose the more permissive version range. Project contributions must carry sufficient rights to be distributed under GPL-3.0-only; preserve contributor copyright and upstream notices.

## Legal distinctions that must not be collapsed

- **Copyright clean-room**: independently authoring our implementation and avoiding protected source helps prevent unauthorized copying; this is not an automatic legal warranty.
- **Specification implementation**: official JSR materials can impose separate conditions for implementing the specification, potentially including namespace and TCK-related conditions. In particular, the [JSR 139 maintenance page](https://www.jcp.org/aboutJava/communityprocess/mrel/jsr139/index.html) distinguishes evaluation access from implementation, and the [JSR 118 final page](https://www.jcp.org/aboutJava/communityprocess/final/jsr118/) refers to a license. **Do not assume a downloadable specification is a permissive open-source license.** Seek qualified legal review of the exact terms before publication/claims.
- **Historical JVMS terms**: the Oracle-hosted [JVMS Second Edition copyright notice](https://docs.oracle.com/javase/specs/jvms/se6/html/Copyright.doc.html), checked 2026-10-29, also contains a conditional implementation grant. Its conditions concern completeness, required Java 2 SE functionality, namespace restrictions, testing and independent authorship. Public access and clean-room authorship alone do not establish that this experimental CLDC subset meets that grant. Record applicable rights or another lawful basis before relying on it for further implementation or distribution; this observation is not a legal conclusion that the project is permitted or prohibited. [implementation-use review](https://github.com/H3nb/Kilox/issues/43) tracks this review; the JSR 139 final-text and terms questions remain separate.
- **Java branding/certification**: no claim of Oracle endorsement, certification, Java trademark license, or successful TCK completion. Describe the project factually as *experimental Java ME bytecode VM research*.
- **External code/assets**: do not bundle the proprietary Java class libraries, JSR reference implementations, TCK suites, sample programs lacking redistribution rights, games, or copyrighted manuals. Link to official docs rather than bundling files.
- **GPL integration**: linking a GPL-3.0-only VM into a redistributed app can trigger distribution obligations for the combined work depending on how integrated. This requires a separate compatibility/legal review with the target JL-Mod Plus distribution; a distinct repository does not by itself remove those obligations.

This is engineering policy, not legal advice or a conclusion that all JSR implementation conditions have been met.

The [specification map's acquisition record](specification-map.md#official-acquisition-and-terms-routes-2026-10-29)
links the actual CLDC 1.1 final and 1.1.1 maintenance terms, distinguishing
evaluation from implementation access. Those terms were read; no gated agreement
was accepted and no specification archive was retrieved. A different project's
license or fair-use position does not itself establish the applicable basis here.

## Clean-room evidence

Each substantive VM behavior should be traceable to an **original** implementation rationale and a version-specific primary normative clause (see [specification-map.md](specification-map.md)). Maintain original fixture provenance: who created it, original source or generator/compiler version, permitted license, and what behavior it exercises. For fixture source, prefer small program text authored for this project. Binary fixtures should be reproducibly generated, or otherwise carry documented permission and hashes.

Do **not** inspect, compare against, translate, adapt, or rename source/code from any third-party VM/emulator (including their decompilations, pull requests, reverse-engineered internals, or copied tests). Do not use such code through an AI retrieval intermediary. The names and signatures explicitly mandated by the Java specification are exempt as **interface constraints**, not as an implementation source.

If a contributor has encountered prohibited material: stop using it, document the exposure privately with maintainers, and route affected work through a newly derived specification-first design by someone not relying on the exposed implementation. Mere rewriting or renaming is insufficient. Do not add the prohibited material to issue trackers, PRs, or commit history.

## Guest test assets and permitted observations

A guest test program written specifically for this project is distinct from a
third-party VM implementation. Authored Java classes can enter the public tests
when their source and any compiler-generated class/JAR bytes have documented
rights and provenance. An official SDK API JAR is ordinarily only a local
compile reference: do not place its classes into published fixtures. The
Private offline SDK/toolkit material is not redistributable by default and its
runtime implementation source must not guide this clean-room VM.

Commercial JARs, vendor sample code, JSR reference implementations and TCKs
belong outside the repository unless explicit rights are independently verified.
Permission to store or run an item in private/hosted CI is not implied by its
availability on Archive.org. For the maintained public/private corpus contract,
see [testing.md](testing.md) and
[ADR-0003](adr/0003-public-fixtures-private-compatibility-corpus.md).

## Rust dependency admission

For every new direct dependency:

1. Show why standard library or existing crates cannot solve the identified problem adequately.
2. Verify current maintenance/security, Rust toolchain requirements, and license expressions for **all transitive dependencies** (including features/build tools where relevant).
3. Prefer proven crates under **MIT, Apache-2.0, or GPL-3.0-compatible** terms with appropriate notices. **GPL-2.0-only is not GPLv3-compatible.** A crate's title or a single SPDX substring is not a sufficient check.
4. Record nontrivial third-party attributions and preserve notices when redistributing. Lock dependencies with `Cargo.lock`, and scan/audit on updates when a tool is available.
5. Do not import other VM/emulator implementation crates as a way around the clean-room restriction, even when technically license-compatible.

The standard library has neither a ZIP reader nor a DEFLATE decoder. The
package-byte reader uses [rawzip 0.5.2](https://docs.rs/rawzip/0.5.2/rawzip/)
for ZIP records and CRC-32 and
[miniz_oxide 0.9.1](https://docs.rs/miniz_oxide/0.9.1/miniz_oxide/) for
bounded raw DEFLATE. Default features are disabled for both. The archive graph
has one transitive dependency, [adler2 2.0.1](https://docs.rs/adler2/2.0.1/adler2/),
and no dependency build scripts or native libraries.

| Locked crate | Published license expression | Notice to preserve on redistribution |
| --- | --- | --- |
| rawzip | MIT | Upstream `LICENSE.txt` |
| miniz_oxide | MIT OR Zlib OR Apache-2.0 | Upstream `LICENSE-MIT.md` when using the MIT grant |
| adler2 | 0BSD OR MIT OR Apache-2.0 | Upstream `LICENSE-MIT` when using the MIT grant |

All three offer GPL-3.0-compatible MIT terms. Package source and feature
manifests were checked on 2026-11-06. The locked graph built with stable
Rust 1.99.1, and the GitHub Advisory Database query returned no Rust matches
for those package names on that date. Review advisories, features and notices
again on upgrades. PKWARE APPNOTE 6.3.10 §1.4 permits use of ordinary ZIP
format information for compatible products. This scope uses classic ZIP
records, stored entries and DEFLATE. The APPNOTE text is not bundled.

The headless session uses [RustCrypto sha2 0.11.1](https://docs.rs/sha2/0.11.1/sha2/)
without default features because the standard library has no SHA-256 digest.
The lockfile adds `cfg-if`, `cpufeatures`, `digest`, `block-buffer`,
`crypto-common`, `hybrid-array`, `typenum`, and target-specific `libc`.
All nine crates offer MIT or Apache-2.0 terms. Preserve each upstream MIT
notice when redistributing under that grant. The highest declared MSRV in
this graph is 1.88. CPU feature detection and hardware acceleration are in
the dependencies. The target-specific `libc` build script detects compiler
and platform capabilities. The GitHub Advisory Database check on 2026-11-06
reported two historical sha2 advisories, both affecting only 0.9.7.

The image backend uses [png 0.18.1](https://docs.rs/png/0.18.1/png/) with
default features disabled and no unstable/zlib-rs features. Existing DEFLATE
support does not provide PNG filtering, packing, palettes/tRNS or Adam7; the
wrapper delegates these to the maintained codec rather than adding another
format decoder. The admitted PNG closure is:

| Package/version | Offered terms | Upstream MIT notice to preserve |
| --- | --- | --- |
| png 0.18.1 | MIT OR Apache-2.0 | `LICENSE-MIT` |
| bitflags 2.13.2 | MIT OR Apache-2.0 | `LICENSE-MIT` |
| crc32fast 1.5.5 | MIT OR Apache-2.0 | `LICENSE-MIT` |
| fdeflate 0.3.7 | MIT OR Apache-2.0 | `LICENSE-MIT` |
| flate2 1.1.11 | MIT OR Apache-2.0 | `LICENSE-MIT` |
| miniz_oxide 0.8.9 and 0.9.1 | MIT OR Zlib OR Apache-2.0 | `LICENSE-MIT.md` |
| simd-adler32 0.3.10 | MIT | `LICENSE.md` |
| cfg-if 1.0.5 | MIT OR Apache-2.0 | `LICENSE-MIT` |
| adler2 2.0.1 | 0BSD OR MIT OR Apache-2.0 | `LICENSE-MIT` |

The published manifests, source-package checksums and actual MIT grants/notices
were inspected on 2026-11-12. Each offers GPL-3.0-compatible MIT terms;
preserve the full notices when redistributing. The png package records upstream
commit `2a3f980245e3ae38b82ade96533e7b450e8477bb`. png, fdeflate and miniz_oxide
forbid unsafe, while crc32fast and simd-adler32 include architecture-specific
unsafe optimization. The dependency graph is not claimed unsafe-free; project
code retains `forbid(unsafe_code)`. The PNG closure's highest declared MSRV is
1.73; several packages declare none. The only build script in this closure,
crc32fast's, probes local rustc and emits configuration, with no download,
native library or build dependency. flate2 selects its Rust/miniz backend and
runtime detection; miniz's SIMD feature is enabled. Exact-version public GitHub
Advisory Database queries for these ten package/version pairs returned no
applicable advisories on 2026-11-12; that is not proof of absence of defects.
Cargo also locks/fetches **zlib-rs 0.6.8** for flate2's weak optional
`runtime_detection` feature reference. It is absent from the selected build's
dependency/feature tree (including `--target all`); `png/zlib-rs` is not enabled.
Its published checksum, actual Zlib `LICENSE` and manifest were separately
reviewed: GPL-3.0-compatible Zlib terms, MSRV 1.75, no build script and no selected
dependencies. Preserve its notice if distributing that source. The release is
not yanked; its exact-version advisory query also returned no applicable
advisories on 2026-11-12. Lockfile presence does not mean this backend executes it.
Recheck the resolved graph, features, notices and advisories on upgrades.
The selected graph compiled and passed focused image tests and strict Clippy
with stable Rust 1.99.1.
PNG 1.0 format information comes from RFC 2083; its text is not bundled.
The codec's MIT terms do not settle the independent MIDP implementation-use gate.

The main manifest reader is a bounded package-data utility. Its inputs
are independently authored package fixtures and the Apache Ant
[Manifest task contract](https://ant.apache.org/manual/Tasks/manifest.html)
and [license notice](https://ant.apache.org/license.html). The fixtures
exercise header and section syntax without shipping Ant code or manual
text. The parser does not select a MIDlet, interpret JAD attributes,
or authorize signed content. The JSR 118 implementation-use question
remains separate.

## Bundled bitmap font data

The host text backend uses pinned **GNU Unifont 17.0.05** data, separately
licensed from our original GPL-3.0-only Rust/Python code. The complete editable
aggregate HEX gzip and corresponding BDF gzip are retained with upstream
README/COPYING/OFL and relevant attribution/source notices. Their actual hashes,
copyright property, source scope and offline reproduction are recorded in the
[asset directory](../assets/fonts/unifont-17.0.05/README.md) and its manifest.
The archive was obtained from the
[official release](https://unifoundry.com/pub/unifont/unifont-17.0.05/).
Its source tarball and unused upstream font utilities are not bundled.

The release README grants GPLv2-or-later for source, and compiled fonts add
the GNU Font Embedding Exception; the actual BDF header additionally offers
OFL 1.1. The chosen integration basis uses the permitted GPLv3 option, preserving
all original notices, exceptions and license options. It does not relabel these
third-party glyphs as originally authored GPL-3.0-only, rely on the embedding
exception for executable licensing, or assume OFL fonts can be relicensed GPL.
Font-source sufficiency remains part of release review. The supplied editable
HEX/BDF and project converter rebuild this packing stage offline; regeneration
of the upstream aggregate from earlier design/component layers is not claimed.
No upstream VM, SDK, proprietary handset font or font conversion code was used.
Glyph repertoire is not proof of shaping, bidi, text API behavior or MIDP rights.

## Release gate

Before first public code release or compatibility marketing, verify the source license and notices; specification/JSR implementation and trademark terms; binary fixture provenance; dependency obligations; packaging of corresponding source; and integration implications. Record open legal issues as blockers rather than declaring them resolved from technical tests.
