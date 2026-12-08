# SPDX-License-Identifier: GPL-3.0-only
"""Generate Kilox's 4-bit anti-aliased Fira Sans & Fira Mono strikes from pinned TTFs."""

import argparse
import hashlib
import io
import json
import struct
import zlib
from pathlib import Path

import fontTools
import PIL
from fontTools import subset
from fontTools.ttLib import TTFont
from PIL import ImageFont, features

FONT = Path(__file__).resolve().parents[1] / 'assets/fonts/fira-4.202'
SOURCE = 'https://github.com/mozilla/Fira/archive/refs/tags/4.202.zip'
INPUTS = {
    'FiraSans-Regular.ttf': 'a389cef71891df1232370fcebd7cfde5f74e741967070399adc91fd069b2094b',
    'FiraSans-Bold.ttf': '12b632bf96ea4e760691f345ef7743c549ca387a018681e11094fcf6146244f1',
    'FiraSans-Italic.ttf': '246d934f92e1c3c05284072097978e8a791c3107c0ad830d80cf7e2bc2e52aae',
    'FiraSans-BoldItalic.ttf': '3edde006491de81cfb88b8af4a7a374016782351b7eb0206e989ae7206a2239c',
    'FiraMono-Regular.ttf': '8c86f2963208a353c3435e28ecb38a99ab68f14d7433ba00c1822cef9a9c1b44',
    'FiraMono-Bold.ttf': '2a28efd740e8da1da75d40ac79f0db4f60a0f1aead0b15ca16b4694a11b45fc6',
    'LICENSE': '3d70884eedc6b82c9563e1848bc2a8189aacf1743e39d8fc4afb860c6da031a5',
}
FACES = (
    'FiraSans-Regular.ttf',
    'FiraSans-Bold.ttf',
    'FiraSans-Italic.ttf',
    'FiraSans-BoldItalic.ttf',
    'FiraMono-Regular.ttf',
    'FiraMono-Bold.ttf',
)
VERSIONS = {'Pillow': '12.2.0', 'FreeType': '2.14.3', 'fonttools': '4.62.1'}
# Logical line height, baseline, and FreeType ppem across the 4 resolution tiers:
#   Tiny (<=144): 10/12/16, Compact (<=200): 12/14/18,
#   QVGA (<=300): 12/16/20, Large (>300):    16/20/24.
SIZES = [
    (10, 8, 9),
    (12, 9, 10),
    (14, 11, 12),
    (16, 13, 13),
    (18, 14, 15),
    (20, 16, 17),
    (24, 19, 21),
]
# Suppress faint sub-15% AA fringe that turns muddy inside 1x game-drawn outlines,
# and push stroke cores cleanly to full opacity while keeping curves smooth.
AA_FLOOR = 36
AA_CEIL = 228
GAMMA = 1.25


def digest(data):
    return hashlib.sha256(data).hexdigest()


def quantize_4bit(value):
    if value < AA_FLOOR:
        return 0
    if value >= AA_CEIL:
        return 15
    norm = (value - AA_FLOOR) / (AA_CEIL - AA_FLOOR)
    boosted = (norm ** (1.0 / GAMMA)) * 15.0
    return max(1, min(15, int(boosted + 0.5)))


def rasterize(font, unit, height, baseline):
    char = chr(unit)
    advance = max(0, min(255, int(font.getlength(char, mode='L') + 0.5)))
    mask, (left, y) = font.getmask2(char, mode='L', anchor='ls')
    width, rows = mask.size
    pixels = bytes(mask)
    y += baseline
    row_start = max(0, -y)
    row_end = min(rows, height - y)
    ink = []
    for row in range(row_start, row_end):
        base = row * width
        for col in range(width):
            if quantize_4bit(pixels[base + col]):
                ink.append((col, row))
    if not ink:
        return struct.pack('<BbBBB', advance, 0, 0, 0, 0)
    first = min(col for col, _ in ink)
    last = max(col for col, _ in ink) + 1
    top = min(row for _, row in ink)
    bottom = max(row for _, row in ink) + 1
    bearing = left + first
    if bearing < -128 or bearing > 127:
        raise ValueError(f'Left bearing out of i8 range for U+{unit:04X}: {bearing}')
    ink_width = last - first
    ink_height = bottom - top
    if ink_width > 64 or ink_height > height:
        raise ValueError(f'Bitmap too large for U+{unit:04X}: {ink_width}x{ink_height}')
    packed = bytearray(struct.pack('<BbBBB', advance, bearing, y + top, ink_width, ink_height))
    stride = (ink_width + 1) // 2
    for row in range(top, bottom):
        base = row * width
        row_bytes = bytearray(stride)
        for col in range(first, last):
            q = quantize_4bit(pixels[base + col])
            if q:
                rel = col - first
                if rel & 1:
                    row_bytes[rel >> 1] |= q << 4
                else:
                    row_bytes[rel >> 1] |= q
        packed.extend(row_bytes)
    return bytes(packed)


INCLUDED_RANGES = (
    (0x0020, 0x007E),  # Basic Latin (ASCII)
    (0x00A0, 0x00FF),  # Latin-1 Supplement
    (0x0100, 0x017F),  # Latin Extended-A (Central/Eastern European, Turkish, Baltic)
    (0x0370, 0x03FF),  # Modern Greek
    (0x0400, 0x04FF),  # Cyrillic
    (0x1E00, 0x1EFF),  # Latin Extended Additional (Vietnamese)
    (0x2000, 0x20CF),  # General Punctuation, Superscripts, Currency
    (0x2100, 0x22FF),  # Letterlike, Arrows, Mathematical Operators
    (0x2500, 0x27FF),  # Geometric Shapes & Dingbats
)


def in_included_ranges(unit):
    return any(lo <= unit <= hi for lo, hi in INCLUDED_RANGES)


def bmp_units(path):
    with TTFont(path) as font:
        return sorted(unit for unit in font.getBestCmap() if in_included_ranges(unit))


# OpenType tables never read by ab_glyph's outline rasterizer.
STRIPPED_TABLES = [
    'GSUB',
    'GPOS',
    'GDEF',
    'DSIG',
    'gasp',
    'hdmx',
    'VDMX',
    'LTSH',
    'PCLT',
    'vhea',
    'vmtx',
    'VORG',
    'kern',
]


def subset_ttf(path, units):
    options = subset.Options(
        layout_features=[],
        hinting=False,
        drop_tables=STRIPPED_TABLES,
        notdef_glyph=True,
        notdef_outline=True,
        recalc_timestamp=False,
    )
    font = subset.load_font(str(path), options)
    try:
        subsetter = subset.Subsetter(options=options)
        subsetter.populate(unicodes=units)
        subsetter.subset(font)
        buf = io.BytesIO()
        font.save(buf)
        return buf.getvalue()
    finally:
        font.close()


def pack_outlines(coverage):
    blobs = [subset_ttf(FONT / name, coverage[name]) for name in FACES]
    archive = bytearray(b'KXFTTF01')
    for blob in blobs:
        archive.extend(struct.pack('<I', len(blob)))
    for blob in blobs:
        archive.extend(blob)
    return bytes(archive), blobs


def convert():
    versions = {
        'Pillow': PIL.__version__,
        'FreeType': features.version_module('freetype2'),
        'fonttools': fontTools.__version__,
    }
    if versions != VERSIONS:
        raise ValueError(f'Expected {VERSIONS}, found {versions}')
    for name, expected in INPUTS.items():
        if digest((FONT / name).read_bytes()) != expected:
            raise ValueError(f'SHA-256 mismatch for {name}')

    coverage = {name: bmp_units(FONT / name) for name in FACES}
    strikes = [
        (name, height, baseline, ppem)
        for name in FACES
        for height, baseline, ppem in SIZES
    ]
    output = bytearray(b'KXFIRA01' + bytes(4 * len(strikes)))
    manifest_strikes = []
    for index, (name, height, baseline, ppem) in enumerate(strikes):
        font = ImageFont.truetype(str(FONT / name), ppem, layout_engine=ImageFont.Layout.BASIC)
        units = coverage[name]
        struct.pack_into('<I', output, 8 + 4 * index, len(output))
        output.extend(struct.pack('<H', len(units)))
        start = len(output)
        output.extend(bytes(6 * len(units)))
        for slot, unit in enumerate(units):
            struct.pack_into('<HI', output, start + 6 * slot, unit, len(output))
            output.extend(rasterize(font, unit, height, baseline))
        manifest_strikes.append({
            'face': name,
            'height': height,
            'baseline': baseline,
            'ppem': ppem,
            'glyphs': len(units),
        })
    raw_bitmap = bytes(output)
    bitmap_zlib = zlib.compress(raw_bitmap, level=9)
    raw_outlines, outline_blobs = pack_outlines(coverage)
    outlines_zlib = zlib.compress(raw_outlines, level=9)
    manifest = {
        'source_archive': SOURCE,
        'inputs': INPUTS,
        'generator_versions': VERSIONS,
        'generator_sha256_lf': digest(Path(__file__).read_bytes().replace(b'\r\n', b'\n')),
        'gamma': GAMMA,
        'strikes': manifest_strikes,
        'output': {
            'path': 'bitmap.bin.zlib',
            'bytes': len(bitmap_zlib),
            'sha256': digest(bitmap_zlib),
            'raw_bytes': len(raw_bitmap),
            'raw_sha256': digest(raw_bitmap),
        },
        'outlines': {
            'path': 'outlines.bin.zlib',
            'bytes': len(outlines_zlib),
            'sha256': digest(outlines_zlib),
            'raw_bytes': len(raw_outlines),
            'raw_sha256': digest(raw_outlines),
            'faces': [
                {'face': name, 'bytes': len(blob), 'sha256': digest(blob)}
                for name, blob in zip(FACES, outline_blobs, strict=True)
            ],
        },
    }
    return bitmap_zlib, outlines_zlib, (json.dumps(manifest, indent=2) + '\n').encode('utf-8')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true', help='verify output without rewriting')
    check = parser.parse_args().check
    outputs = ('bitmap.bin.zlib', 'outlines.bin.zlib', 'manifest.json')
    for name, data in zip(outputs, convert(), strict=True):
        path = FONT / name
        if check:
            if path.read_bytes() != data:
                raise ValueError(f'Stale generated file: {name}')
        else:
            path.write_bytes(data)
    print(
        'Fira compressed bitmap, outlines, and manifest verified'
        if check
        else 'Generated Fira compressed bitmap, outlines, and manifest'
    )


if __name__ == '__main__':
    main()
