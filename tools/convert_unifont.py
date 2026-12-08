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
INPUTS = {
    'unifont-17.0.05.bdf.gz': ('db0111c066edfe7583f0d77adbecbba463f00643a37dc3b9651ae9349543487f', 'b091329695a70ab5f44e940d43bdc0e6204b03671df96b08c53bcf0ac85fde46'),
    'unifont-17.0.05.hex.gz': ('2ae5311c8e123e9e85f5331cd012aa99757071df23243f1487fdbf8f3acd86be', 'fd79af3613ec1b984a98d33428fdd43fcf06018d18059960d78edeb63d958622'),
}


def read_input(name, hashes):
    with (FONT / name).open('rb') as stream:
        compressed = stream.read(3 * 1024 * 1024 + 1)
    assert len(compressed) <= 3 * 1024 * 1024
    assert hashlib.sha256(compressed).hexdigest() == hashes[0], name
    with gzip.GzipFile(fileobj=io.BytesIO(compressed)) as stream:
        data = stream.read(10 * 1024 * 1024 + 1)
    assert len(data) <= 10 * 1024 * 1024
    assert hashlib.sha256(data).hexdigest() == hashes[1], name
    return data


def convert():
    bdf, hexadecimal = [read_input(name, hashes) for name, hashes in INPUTS.items()]
    copyright_line = next(line for line in bdf.splitlines() if line.startswith(b'COPYRIGHT ')) + b'\n'
    glyphs = {}
    for line in hexadecimal.splitlines():
        code, bits = line.split(b':')
        code = int(code, 16)
        assert 0 <= code <= 65535 and not 0xd800 <= code <= 0xdfff
        assert code not in glyphs and len(bits) in (32, 64)
        glyphs[code] = bytes.fromhex(bits.decode('ascii'))
    assert len(glyphs) == 57086 and len(glyphs[65533]) == 16
    metadata = {}
    bdf_codes = set()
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
            assert code not in bdf_codes
            bdf_codes.add(code)
            width = len(glyphs[code]) // 2
            assert glyph['advance'] == (width, 0)
            assert glyph['box'] == (width, 16, 0, -2)
            assert len(glyph['rows']) == 16
            assert b''.join(glyph['rows']) == glyphs[code]
            bitmap = False
        elif bitmap:
            glyph['rows'].append(bytes.fromhex(line.decode('ascii')))
    assert bdf_codes == set(glyphs)
    assert metadata == {'FONT_ASCENT': 14, 'FONT_DESCENT': 2, 'DEFAULT_CHAR': 65533}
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
    compressed_output = zlib.compress(raw_output, level=9)
    notices = [{'path': p.relative_to(FONT).as_posix(), 'sha256': hashlib.sha256(p.read_bytes()).hexdigest()}
               for p in sorted((FONT / 'upstream').rglob('*')) if p.is_file()]
    manifest = {
        'version': '17.0.05',
        'source_url': 'https://unifoundry.com/pub/unifont/unifont-17.0.05/font-builds/',
        'source_archive_url': 'https://unifoundry.com/pub/unifont/unifont-17.0.05/unifont-17.0.05.tar.gz',
        'source_archive_bytes': 41506878,
        'source_archive_sha256': 'f287cffb26e22723aa36e6684869b0f3ff3bfb822c4b01008bd847911ec1b631',
        'inputs': [{'path': n, 'sha256': h[0], 'decoded_sha256': h[1]} for n, h in INPUTS.items()],
        'converter': 'tools/convert_unifont.py',
        'converter_sha256_lf': hashlib.sha256(Path(__file__).read_bytes().replace(b'\r\n', b'\n')).hexdigest(),
        'output': 'bitmap.bin.zlib', 'bytes': len(compressed_output), 'sha256': hashlib.sha256(compressed_output).hexdigest(),
        'raw_bytes': len(raw_output), 'raw_sha256': hashlib.sha256(raw_output).hexdigest(),
        'glyph_count': len(glyphs), 'height': 16, 'baseline': 14, 'fallback': 65533,
        'format': 'zlib(J2MEBF01; u16be height,baseline,fallback,reserved; 65536 records of width:u8 + 16 left-aligned u16be rows; width0 means absent)',
        'license': 'Upstream font: GPL-2.0-or-later with GNU Font Embedding Exception; compiled font also offers OFL-1.1; original notices and options retained. Project converter is GPL-3.0-only.',
        'font_copyright': {'path': 'COPYRIGHT.font', 'sha256': hashlib.sha256(copyright_line).hexdigest()},
        'notices': notices,
    }
    return compressed_output, (json.dumps(manifest, indent=2) + '\n').encode('utf-8'), copyright_line


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true', help='verify committed output and manifest without rewriting')
    args = parser.parse_args()
    data, manifest, copyright_line = convert()
    for name, content in [('bitmap.bin.zlib', data), ('manifest.json', manifest), ('COPYRIGHT.font', copyright_line)]:
        path = FONT / name
        if args.check:
            assert path.read_bytes() == content, name
        else:
            path.write_bytes(content)
    print('Pinned Unifont conversion verified' if args.check else 'Converted 57086 glyphs and recorded source/notice/output hashes')


if __name__ == '__main__':
    main()
