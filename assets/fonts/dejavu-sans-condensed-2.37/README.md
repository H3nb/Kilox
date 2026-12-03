# DejaVu Sans Condensed 2.37

The four unmodified TTFs and `LICENSE` come from the upstream [2.37 TTF release](https://github.com/dejavu-fonts/dejavu-fonts/releases/tag/version_2_37). The manifest pins the archive, every retained input and the generated bitmap by SHA-256. The TTFs and derived glyph masks retain the upstream Bitstream Vera and Arev terms. Keep the supplied `LICENSE` with their redistribution, including releases that embed the packed bitmap.

`bitmap.bin` contains one-bit strikes for regular, bold, oblique and bold oblique at logical line heights 12, 16 and 24. Their baselines (10, 14 and 21) align with the existing Unifont fallback. The generator moves negative bearings inside each cell and expands advances to contain right overhang so the ink fits the MIDP text bounds. The VM lays out literal UTF-16 units without kerning or shaping. It uses Unifont for glyphs absent from DejaVu and for the monospace face.

Regenerate or verify offline after installing the pinned tooling. The Pillow wheel must report FreeType 2.14.3. Cargo uses the checked-in output directly.

```sh
python -m pip install Pillow==12.2.0 fonttools==4.62.1
python tools/convert_dejavu.py
python tools/convert_dejavu.py --check
```

The little-endian `KXDJVB01` file starts with twelve `u32` strike offsets in face-major, size-minor order. Each strike begins with a `u16` entry count and sorted `(u16 code unit, u32 bitmap offset)` pairs. A bitmap record stores its advance, left bearing, top, ink width and ink height as `u8` values. Packed rows follow with the leftmost pixel in the low bit and padding to a whole byte.
