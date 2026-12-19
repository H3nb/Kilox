# Pinned GNU Unifont 17.0.05 bitmap inputs

These are upstream font data, not original project glyphs. Preserve the original
copyrights, license choices and notices; do not relabel them GPL-3.0-only.
[COPYRIGHT.font](COPYRIGHT.font) reproduces the actual BDF copyright property.
[upstream/README](upstream/README) contains attribution, the license grant,
Wen Quan Yi permissions and the replacement of older Hangul glyphs. The other
retained upstream notices document the source collection and its variants.

Kilox uses the [SIL OFL 1.1](upstream/OFL-1.1.txt) option explicitly
offered by the BDF copyright property. The packed bitmap is a format
conversion and remains under OFL-1.1. No Reserved Font Name is specified
in that property. Ship the copyright notice and full OFL text with each
copy. Preserve the upstream notices, including [COPYING](upstream/COPYING).

## Inputs and regeneration

The pinned `unifont-17.0.05.bdf.gz` alone supplies the glyphs and metrics.
The original HEX file is retained only for historical provenance under
its upstream terms and is excluded from the conversion and runtime.

Run from the repository root:

```sh
python tools/convert_unifont.py
python tools/convert_unifont.py --check
```

The independently authored converter uses Python's standard library, no
upstream utility code, font installation, Rust crate, build script or download.
Its input reads/decompression are bounded. It checks the pinned compressed and
decoded hashes, all 57,086 glyphs, the reference bitmap hash, and the
supported 8/16-pixel advances and 16-row boxes before generating `bitmap.bin.zlib`.
The source and metrics, not an operating-system font, determine the output.
Python 3.14.4 was used for validation; conversion does not recompress inputs.

[manifest.json](manifest.json) records the public download URLs, archive and
input hashes, normalized converter hash, generated data hash, metadata and all
notice hashes. The runtime data has a 16-byte `J2MEBF01` header, followed by
65,536 records of one width byte plus sixteen left-aligned big-endian 16-bit
row masks. A zero width marks an absent glyph. No upstream tarball or unused
font utilities are bundled. The scoped Git attributes preserve source/notice
bytes across Windows checkouts. Whitespace lint excludes only the verbatim
upstream notices, whose original trailing spaces/CRLF are intentionally retained.
Authenticity is tied to the recorded HTTPS
origin and content hashes; no GPG signature verification is claimed.

## Scope

The host backend renders literal UTF-16 units with a fixed 16-pixel line and
14-pixel baseline. It is not a guest Font implementation. Source glyph coverage
does not establish shaping, bidi, combining-mark placement, language coverage
or Java ME conformance. Those distinctions and the fallback/control policy are
owned by [the graphics contract](../../../docs/graphics-lcdui-contract.md).
