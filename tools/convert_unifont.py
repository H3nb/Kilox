# SPDX-License-Identifier: GPL-3.0-only
"""Offline conversion of the pinned Unifont bitmap inputs, not a general BDF reader."""
from pathlib import Path
import argparse
import gzip
import hashlib
import io
import json
import struct
import zlib

ROOT = Path(__file__).resolve().parents[1]
FONT = ROOT / 'assets/fonts/unifont-17.0.05'
BDF = 'unifont-17.0.05.bdf.gz'
BDF_HASHES = ('db0111c066edfe7583f0d77adbecbba463f00643a37dc3b9651ae9349543487f', 'b091329695a70ab5f44e940d43bdc0e6204b03671df96b08c53bcf0ac85fde46')


def read_input(name, hashes):
    with (FONT / name).open('rb') as stream:
        compressed = stream.read(3 * 1024 * 1024 + 1)
    if not (len(compressed) <= 3 * 1024 * 1024):
        raise ValueError("Compressed input exceeds size limit")
    if not (hashlib.sha256(compressed).hexdigest() == hashes[0]):
        raise ValueError("Compressed SHA-256 mismatch")
    with gzip.GzipFile(fileobj=io.BytesIO(compressed)) as stream:
        data = stream.read(10 * 1024 * 1024 + 1)
    if not (len(data) <= 10 * 1024 * 1024):
        raise ValueError("BDF exceeds size limit")
    if not (hashlib.sha256(data).hexdigest() == hashes[1]):
        raise ValueError("BDF SHA-256 mismatch")
    return data


def convert(check=False):
    bdf = read_input(BDF, BDF_HASHES)
    copyright_line = next(line for line in bdf.splitlines() if line.startswith(b'COPYRIGHT ')) + b'\n'
    glyphs = {}
    if b'SIL Open Font License version 1.1' not in copyright_line:
        raise ValueError('Missing OFL grant in the pinned BDF')
    metadata = {}
    bitmap = False
    glyph = {}
    for line in bdf.splitlines():
        parts = line.split()
        if not parts:
            continue
        key = parts[0]
        if key in (b'FONT_ASCENT', b'FONT_DESCENT', b'DEFAULT_CHAR'):
            metadata[key.decode('ascii')] = int(parts[1])
        elif key == b'STARTCHAR':
            glyph = {}
            bitmap = False
        elif key == b'ENCODING':
            glyph['code'] = int(parts[1])
        elif key == b'DWIDTH':
            glyph['advance'] = tuple(map(int, parts[1:]))
        elif key == b'BBX':
            glyph['box'] = tuple(map(int, parts[1:]))
        elif key == b'BITMAP':
            bitmap = True
            glyph['rows'] = []
        elif key == b'ENDCHAR':
            code = glyph['code']
            if not (0 <= code <= 65535 and not 0xd800 <= code <= 0xdfff):
                raise ValueError("Invalid code point")
            if not (code not in glyphs):
                raise ValueError("Duplicate code point")
            width = glyph['advance'][0]
            if not (width in (8, 16)):
                raise ValueError("Invalid width")
            if not (glyph['advance'] == (width, 0)):
                raise ValueError("Invalid advance")
            if not (glyph['box'] == (width, 16, 0, -2)):
                raise ValueError("Invalid bounding box")
            if not (len(glyph['rows']) == 16):
                raise ValueError("Invalid row count")
            if not (all(len(row) == width // 8 for row in glyph['rows'])):
                raise ValueError("Invalid row width")
            glyphs[code] = b''.join(glyph['rows'])
            bitmap = False
        elif bitmap:
            glyph['rows'].append(bytes.fromhex(line.decode('ascii')))
    if not (len(glyphs) == 57086 and len(glyphs[65533]) == 16):
        raise ValueError("Unexpected glyph coverage")
    if not (metadata == {'FONT_ASCENT': 14, 'FONT_DESCENT': 2, 'DEFAULT_CHAR': 65533}):
        raise ValueError("Unexpected font metrics")
    # One width byte and sixteen left-aligned big-endian row masks per code unit.
    output = bytearray(b'J2MEBF01' + struct.pack('>HHHH', 16, 14, 65533, 0))
    output.extend(bytes(65536 * 33))
    for code, bits in glyphs.items():
        offset = 16 + code * 33
        width = len(bits) // 2
        output[offset] = width
        for row in range(16):
            value = bits[row] << 8 if width == 8 else int.from_bytes(bits[row*2:row*2+2], 'big')
            output[offset + 1 + row*2:offset + 3 + row*2] = value.to_bytes(2, 'big')
    raw_output = bytes(output)
    if hashlib.sha256(raw_output).hexdigest() != 'd16807327fd943316c30e46a02c2de222b9b1ea9ab0c66c9e34ea60464bec2fa':
        raise ValueError('Packed glyphs differ from the reference bitmap')
    if check:
        # zlib implementations may encode the same rows differently across hosts.
        with (FONT / 'bitmap.bin.zlib').open('rb') as stream:
            compressed_output = stream.read(728879 + 1)
        if hashlib.sha256(compressed_output).hexdigest() != '0f270e18282b42ac52fe8ca2e29028b02e09a39dfc73ee5bbcfbb4ebcccd4b52':
            raise ValueError('Unexpected compressed Unifont bitmap')
        if zlib.decompress(compressed_output) != raw_output:
            raise ValueError('Unifont bitmap differs from BDF rows')
    else:
        compressed_output = zlib.compress(raw_output, level=9)
    if not (FONT / 'upstream/OFL-1.1.txt').is_file():
        raise ValueError('Missing Unifont license text')
    notices = [{'path': p.relative_to(FONT).as_posix(), 'sha256': hashlib.sha256(p.read_bytes()).hexdigest()}
               for p in sorted((FONT / 'upstream').rglob('*')) if p.is_file()]
    manifest = {
        'version': '17.0.05',
        'source_url': 'https://unifoundry.com/pub/unifont/unifont-17.0.05/font-builds/',
        'source_archive_url': 'https://unifoundry.com/pub/unifont/unifont-17.0.05/unifont-17.0.05.tar.gz',
        'source_archive_bytes': 41506878,
        'source_archive_sha256': 'f287cffb26e22723aa36e6684869b0f3ff3bfb822c4b01008bd847911ec1b631',
        'inputs': [{'path': BDF, 'sha256': BDF_HASHES[0], 'decoded_sha256': BDF_HASHES[1]}],
        'converter': 'tools/convert_unifont.py',
        'converter_sha256_lf': hashlib.sha256(Path(__file__).read_bytes().replace(b'\r\n', b'\n')).hexdigest(),
        'output': 'bitmap.bin.zlib', 'bytes': len(compressed_output), 'sha256': hashlib.sha256(compressed_output).hexdigest(),
        'raw_bytes': len(raw_output), 'raw_sha256': hashlib.sha256(raw_output).hexdigest(),
        'glyph_count': len(glyphs), 'height': 16, 'baseline': 14, 'fallback': 65533,
        'format': 'zlib(J2MEBF01; u16be height,baseline,fallback,reserved; 65536 records of width:u8 + 16 left-aligned u16be rows; width0 means absent)',
        'license': 'OFL-1.1',
        'license_file': 'upstream/OFL-1.1.txt',
        'font_copyright': {'path': 'COPYRIGHT.font', 'sha256': hashlib.sha256(copyright_line).hexdigest()},
        'notices': notices,
    }
    return compressed_output, (json.dumps(manifest, indent=2) + '\n').encode('utf-8'), copyright_line


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true', help='verify committed output and manifest without rewriting')
    args = parser.parse_args()
    data, manifest, copyright_line = convert(args.check)
    for name, content in [('bitmap.bin.zlib', data), ('manifest.json', manifest), ('COPYRIGHT.font', copyright_line)]:
        path = FONT / name
        if args.check:
            if path.read_bytes() != content:
                raise ValueError(f'Unifont file differs from regenerated data: {name}')
        else:
            path.write_bytes(content)
    print('Pinned Unifont conversion verified' if args.check else 'Converted 57086 glyphs and recorded source/notice/output hashes')


if __name__ == '__main__':
    main()
