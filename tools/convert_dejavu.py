# SPDX-License-Identifier: GPL-3.0-only
"""Generate Kilox's logical DejaVu Sans Condensed strikes from pinned TTFs."""

import argparse
import hashlib
import json
import struct
from pathlib import Path

import fontTools
import PIL
from fontTools.ttLib import TTFont
from PIL import ImageFont, features

FONT = Path(__file__).resolve().parents[1] / 'assets/fonts/dejavu-sans-condensed-2.37'
SOURCE = 'https://github.com/dejavu-fonts/dejavu-fonts/releases/download/version_2_37/dejavu-fonts-ttf-2.37.zip'
SOURCE_HASH = '7576310b219e04159d35ff61dd4a4ec4cdba4f35c00e002a136f00e96a908b0a'
INPUTS = {
    'DejaVuSansCondensed.ttf': '8550cd5ca1acb65a8fc7877c46939cd0b4d909f8e7bc1e24716873d918c5e549',
    'DejaVuSansCondensed-Bold.ttf': '38098d0b8edd8430a0f53fb2831b5d36037563a998a620d3c87a4d7591766d20',
    'DejaVuSansCondensed-Oblique.ttf': 'dc3526fa25fae4278c4e34b47d4c049b6923421c70921032a0db11bfe9c1b0cf',
    'DejaVuSansCondensed-BoldOblique.ttf': '43f9fd6b77edf174553cf94857c77c63de7ddb0c6751fd1390e73223518e128f',
    'LICENSE': '7a083b136e64d064794c3419751e5c7dd10d2f64c108fe5ba161eae5e5958a93',
}
VERSIONS = {'Pillow': '12.2.0', 'FreeType': '2.14.3', 'fonttools': '4.62.1'}
# Font height, baseline, and FreeType ppem. The ppem fits the DejaVu line
# metrics into the logical cell. The baseline aligns existing Unifont fallback.
SIZES = [(12, 10, 10), (16, 14, 14), (24, 21, 21)]


def digest(data):
    return hashlib.sha256(data).hexdigest()


def rasterize(font, unit, height, baseline):
    char = chr(unit)
    advance = int(font.getlength(char, mode='1') + 0.5)
    mask, (left, y) = font.getmask2(char, mode='1', anchor='ls')
    width, rows = mask.size
    pixels = bytes(mask)
    y += baseline
    # The logical line is the clip boundary shared with the fallback bitmap.
    ink = [(column, row) for row in range(max(0, -y), min(rows, height - y))
           for column in range(width) if pixels[row * width + column]]
    if not ink:
        return bytes([advance, 0, 0, 0, 0])
    first = min(column for column, _ in ink)
    last = max(column for column, _ in ink) + 1
    top = min(row for _, row in ink)
    bottom = max(row for _, row in ink) + 1
    # MIDP anchors bound all ink. Move left overhang into the advance cell
    # and extend the advance for ink beyond the original right edge.
    bearing = max(0, left + first)
    ink_width = last - first
    advance = max(advance, bearing + ink_width)
    if ink_width > 64:
        raise ValueError(f'Bitmap too wide for U+{unit:04X}: {ink_width=}')
    packed = bytearray(struct.pack('<BBBBB', advance, bearing, y + top, ink_width, bottom - top))
    stride = (ink_width + 7) // 8
    for row in range(top, bottom):
        bits = 0
        for column in range(first, last):
            if pixels[row * width + column]:
                bits |= 1 << (column - first)
        packed.extend(bits.to_bytes(stride, 'little'))
    return packed


def bmp_units(path):
    with TTFont(path) as font:
        return sorted(unit for unit in font.getBestCmap()
                      if 0x20 <= unit <= 0xffff and not 0x7f <= unit <= 0x9f
                      and not 0xd800 <= unit <= 0xdfff)


def convert():
    versions = {'Pillow': PIL.__version__, 'FreeType': features.version_module('freetype2'),
                'fonttools': fontTools.__version__}
    if versions != VERSIONS:
        raise ValueError(f'Expected {VERSIONS}, found {versions}')
    for name, expected in INPUTS.items():
        if digest((FONT / name).read_bytes()) != expected:
            raise ValueError(f'SHA-256 mismatch for {name}')

    coverage = {name: bmp_units(FONT / name) for name in INPUTS if name.endswith('.ttf')}
    strikes = [(name, height, baseline, ppem)
               for name in coverage for height, baseline, ppem in SIZES]
    output = bytearray(b'KXDJVB01' + bytes(4 * len(strikes)))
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
        manifest_strikes.append({'face': name, 'height': height, 'baseline': baseline,
                                 'ppem': ppem, 'glyphs': len(units)})
    manifest = {
        'source_archive': SOURCE,
        'source_archive_sha256': SOURCE_HASH,
        'inputs': INPUTS,
        'generator_versions': VERSIONS,
        'generator_sha256_lf': digest(Path(__file__).read_bytes().replace(b'\r\n', b'\n')),
        'strikes': manifest_strikes,
        'output': {'path': 'bitmap.bin', 'bytes': len(output), 'sha256': digest(output)},
    }
    return bytes(output), (json.dumps(manifest, indent=2) + '\n').encode('utf-8')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true', help='verify output without rewriting')
    check = parser.parse_args().check
    for name, data in zip(('bitmap.bin', 'manifest.json'), convert(), strict=True):
        path = FONT / name
        if check:
            if path.read_bytes() != data:
                raise ValueError(f'Stale generated file: {name}')
        else:
            path.write_bytes(data)
    print('DejaVu bitmap and manifest verified' if check else 'Generated DejaVu bitmap and manifest')


if __name__ == '__main__':
    main()
