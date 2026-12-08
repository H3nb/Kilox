# Pinned GNU Unifont 17.0.05 bitmap inputs

These are upstream font data, not original project glyphs. Preserve the original
copyrights, license choices and notices; do not relabel them GPL-3.0-only.
[COPYRIGHT.font](COPYRIGHT.font) reproduces the actual BDF copyright property.
[upstream/README](upstream/README) contains attribution, the license grant,
Wen Quan Yi permissions and the replacement of older Hangul glyphs. The other
retained upstream notices document the source collection and its variants.

The README grants GPL version 2 or later for source, and adds the GNU Font
Embedding Exception for compiled fonts. The BDF header also offers OFL 1.1.
[upstream/COPYING](upstream/COPYING) and
[upstream/OFL-1.1.txt](upstream/OFL-1.1.txt) retain those terms verbatim. The
integration uses the GPLv3 option permitted by the upstream grant, alongside
the independently authored GPL-3.0-only project code. It does not rely on OFL
relicensing or treat font embedding as an exception for the executable's license.
Other original upstream options and permissions remain intact.

## Inputs and regeneration

The exact `unifont-17.0.05.hex.gz` is editable aggregate bitmap source. The
paired `unifont-17.0.05.bdf.gz` supplies the same glyphs and their original
advance, bounding-box, ascent, descent and fallback metrics. Upstream identifies
HEX as glyph source. Both complete inputs are retained so edits to any packed
glyph or metric have a corresponding editable representation. The aggregate
HEX is supplied by upstream; regeneration of that upstream aggregate from its
earlier component/design layers is not performed by this project. See the
upstream notices and archive URL for that provenance. Reassess the source
requirements before modifying those earlier generation layers. The font-source
scope remains subject to the project's release review, not a legal-clearance
claim from successful conversion.

Run from the repository root:

```sh
python tools/convert_unifont.py
python tools/convert_unifont.py --check
```

The independently authored converter uses Python's standard library, no
upstream utility code, font installation, Rust crate, build script or download.
Its input reads/decompression are bounded. It checks the pinned compressed and
decoded hashes, all 57,086 glyphs, bitmap equality between HEX and BDF, and the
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
