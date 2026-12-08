# Fira Sans & Fira Mono 4.202

The six unmodified TTFs and `LICENSE` come from Mozilla's official [Fira 4.202 release](https://github.com/mozilla/Fira/releases/tag/4.202). The manifest pins every retained input and the generated bitmap by SHA-256. The TTFs and derived glyph alpha masks retain the upstream SIL Open Font License 1.1 terms. Keep the supplied `LICENSE` with their redistribution, including releases that embed the packed bitmap or TTFs.

`bitmap.bin.zlib` contains the zlib-compressed 4-bit grayscale anti-aliased strikes (FreeType hinting with mild gamma darkening) for `Fira Sans` (regular, bold, italic, bold italic) and `Fira Mono` (regular, bold) across seven logical line heights (`10, 12, 14, 16, 18, 20, 24`) serving four resolution-aware MIDP size tiers (`Tiny`, `Compact`, `QVGA`, `Large`). `outlines.bin.zlib` packs the corresponding six subsetted TrueType outlines (`KXFTTF01` + six `u32` lengths + concatenated subset TTFs, zlib-compressed) for HD GPU vector rasterization. Signed left bearings preserve natural italic spacing and overhang without inflating character advances. The VM lays out literal UTF-16 units without kerning or shaping, synthesizing subtle italic shear for monospace italic and falling back to Unifont for glyphs absent from Fira (such as CJK).

Regenerate or verify offline after installing the pinned tooling. The Pillow wheel must report FreeType 2.14.3. Cargo uses the checked-in output directly.

```sh
python -m pip install Pillow==12.2.0 fonttools==4.62.1
python tools/convert_fira.py
python tools/convert_fira.py --check
```

The little-endian `KXFIRA01` file starts with 42 `u32` strike offsets in face-major (`Regular`, `Bold`, `Italic`, `BoldItalic`, `MonoRegular`, `MonoBold`), size-minor (`10, 12, 14, 16, 18, 20, 24`) order. Each strike begins with a `u16` entry count and sorted `(u16 code unit, u32 bitmap offset)` pairs. A bitmap record stores `advance (u8)`, `left (i8)`, `top (u8)`, `ink_width (u8)`, and `ink_height (u8)`, followed by packed 4-bit rows (`ceil(ink_width / 2)` bytes per row, even columns in the low nibble, odd columns in the high nibble, `0..=15` mapped to `0..=255` via `nibble * 17`).
