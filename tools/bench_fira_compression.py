# SPDX-License-Identifier: GPL-3.0-only
"""Compare lossless encodings of the committed Fira 4-bit bitmap."""

import bz2
import hashlib
import json
import lzma
import platform
import statistics
import struct
import timeit
import zlib
from functools import partial
from pathlib import Path


FONT = Path(__file__).resolve().parents[1] / 'assets/fonts/fira-4.202'
MAGIC = b'KXFIRA01'
STRIKES = 42
COUNT = struct.Struct('<H')
OFFSET = struct.Struct('<I')
ENTRY = struct.Struct('<HI')
HEADER_SIZE = len(MAGIC) + STRIKES * OFFSET.size
METRICS_SIZE = 5


def pixel_bytes(metrics):
    width, height = metrics[3:5]
    return ((width + 1) // 2) * height


def read_strikes(raw):
    if not raw.startswith(MAGIC):
        raise ValueError('Expected a KXFIRA01 bitmap')
    return [
        read_strike(raw, offset)
        for (offset,) in OFFSET.iter_unpack(raw[len(MAGIC):HEADER_SIZE])
    ]


def read_strike(raw, offset):
    (count,) = COUNT.unpack_from(raw, offset)
    start = offset + COUNT.size
    return [
        (unit, raw[glyph:glyph + METRICS_SIZE], read_pixels(raw, glyph))
        for unit, glyph in ENTRY.iter_unpack(raw[start:start + count * ENTRY.size])
    ]


def read_pixels(raw, glyph):
    start = glyph + METRICS_SIZE
    return raw[start:start + pixel_bytes(raw[glyph:start])]


def positions(units, group_by_codepoint):
    order = [(strike, slot) for strike, codes in enumerate(units) for slot in range(len(codes))]
    if group_by_codepoint:
        # Stable sort keeps the original face and size order within each codepoint.
        order.sort(key=lambda position: units[position[0]][position[1]])
    return order


def compact(strikes, group_by_codepoint):
    units = [[unit for unit, _, _ in glyphs] for glyphs in strikes]
    header = bytearray()
    metrics = bytearray()
    pixels = bytearray()
    for codes in units:
        header.extend(COUNT.pack(len(codes)))
        header.extend(struct.pack(f'<{len(codes)}H', *codes))
    for strike, slot in positions(units, group_by_codepoint):
        _, glyph_metrics, glyph_pixels = strikes[strike][slot]
        metrics.extend(glyph_metrics)
        pixels.extend(glyph_pixels)
    return bytes(header + metrics + pixels)


def restore_compact(compact_bytes, group_by_codepoint):
    units = []
    cursor = 0
    for _ in range(STRIKES):
        (count,) = COUNT.unpack_from(compact_bytes, cursor)
        cursor += COUNT.size
        units.append(struct.unpack_from(f'<{count}H', compact_bytes, cursor))
        cursor += count * COUNT.size
    order = positions(units, group_by_codepoint)
    pixel_offset = cursor + len(order) * METRICS_SIZE
    strikes = [[None] * len(codes) for codes in units]
    for strike, slot in order:
        metrics = compact_bytes[cursor:cursor + METRICS_SIZE]
        cursor += METRICS_SIZE
        size = pixel_bytes(metrics)
        pixels = compact_bytes[pixel_offset:pixel_offset + size]
        pixel_offset += size
        strikes[strike][slot] = (units[strike][slot], metrics, pixels)
    if pixel_offset != len(compact_bytes):
        raise ValueError('Invalid compact bitmap length')
    return write_strikes(strikes)


def write_strikes(strikes):
    raw = bytearray(MAGIC + bytes(STRIKES * OFFSET.size))
    for strike, glyphs in enumerate(strikes):
        OFFSET.pack_into(raw, len(MAGIC) + strike * OFFSET.size, len(raw))
        raw.extend(COUNT.pack(len(glyphs)))
        start = len(raw)
        raw.extend(bytes(len(glyphs) * ENTRY.size))
        for slot, (unit, metrics, pixels) in enumerate(glyphs):
            ENTRY.pack_into(raw, start + slot * ENTRY.size, unit, len(raw))
            raw.extend(metrics)
            raw.extend(pixels)
    return bytes(raw)


def measure(name, packed, decode, raw, baseline_size):
    restore = partial(decode, packed)
    if restore() != raw:
        raise ValueError(f'{name} failed the byte-for-byte round trip')
    timings = timeit.repeat(restore, repeat=7, number=3)
    saves = 100 * (1 - len(packed) / baseline_size)
    print(f'{name:30s} {len(packed):10,d} {saves:8.2f}% {statistics.median(timings) * 1000 / 3:9.2f}')


def main():
    manifest = json.loads((FONT / 'manifest.json').read_text(encoding='utf-8'))['output']
    committed = (FONT / manifest['path']).read_bytes()
    raw = zlib.decompress(committed)
    for data, digest in ((committed, 'sha256'), (raw, 'raw_sha256')):
        if hashlib.sha256(data).hexdigest() != manifest[digest]:
            raise ValueError(f'Fira bitmap differs from manifest {digest}')
    print(f'Python {platform.python_version()}, zlib {zlib.ZLIB_RUNTIME_VERSION}, {platform.platform()}')
    print(f'Raw bitmap {len(raw):,d} bytes, SHA-256 {manifest["raw_sha256"]}')
    print(f'{"Encoding":30s} {"Bytes":>10s} {"Saved":>9s} {"Decode ms":>9s}')
    measure('Committed zlib', committed, zlib.decompress, raw, len(committed))
    codecs = (
        ('zlib 9', partial(zlib.compress, level=9), zlib.decompress),
        ('bzip2 9', partial(bz2.compress, compresslevel=9), bz2.decompress),
        ('XZ 6', partial(lzma.compress, preset=6), lzma.decompress),
    )
    strikes = read_strikes(raw)
    for layout, payload, restore in (
        ('original', raw, bytes),
        ('compact strike', compact(strikes, False), partial(restore_compact, group_by_codepoint=False)),
        ('compact codepoint', compact(strikes, True), partial(restore_compact, group_by_codepoint=True)),
    ):
        for name, compress, decompress in codecs:
            def decode(blob):
                return restore(decompress(blob))

            measure(f'{name} / {layout}', compress(payload), decode, raw, len(committed))


if __name__ == '__main__':
    main()
