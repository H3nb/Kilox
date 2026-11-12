# SPDX-License-Identifier: GPL-3.0-only
"""Original PNG 1.0 fixtures from format equations; no external images."""
from pathlib import Path
import hashlib
import json
import struct
import sys
import zlib

ROOT = Path(__file__).resolve().parent / "png"
SIGNATURE = b"\x89PNG\r\n\x1a\n"
PASSES = ((0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8),
          (2, 0, 4, 4), (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2))
CASES = []


def chunk(kind, data, bad_crc=False):
    crc = zlib.crc32(kind + data) ^ int(bad_crc)
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", crc)


def paeth(left, above, diagonal):
    estimate = left + above - diagonal
    distances = (abs(estimate-left), abs(estimate-above), abs(estimate-diagonal))
    return (left, above, diagonal)[distances.index(min(distances))]


def filtered(row, previous, bpp, method):
    out = bytearray([method])
    for i, value in enumerate(row):
        left = row[i-bpp] if i >= bpp else 0
        above = previous[i] if previous else 0
        diagonal = previous[i-bpp] if previous and i >= bpp else 0
        predictor = (0, left, above, (left+above)//2, paeth(left, above, diagonal))[method]
        out.append((value-predictor) & 255)
    return bytes(out)


def pack(samples, depth):
    if depth == 16:
        return b"".join(struct.pack(">H", v) for v in samples)
    if depth == 8:
        return bytes(samples)
    out = bytearray((len(samples)*depth+7)//8)
    for i, value in enumerate(samples):
        out[i*depth//8] |= value << (8-depth-(i*depth % 8))
    return bytes(out)


def argb(pixel, depth, color, palette, transparency):
    maximum = (1 << depth)-1
    scale = lambda v: (v*255+maximum//2)//maximum
    if color == 3:
        red, green, blue = palette[pixel[0]]
        alpha = transparency[pixel[0]] if transparency is not None and pixel[0] < len(transparency) else 255
    else:
        if color in (0, 4):
            red = green = blue = scale(pixel[0])
        else:
            red, green, blue = map(scale, pixel[:3])
        if color in (4, 6):
            alpha = scale(pixel[-1])
            if 0 < pixel[-1] < maximum:
                alpha = max(1, min(254, alpha))
        else:
            alpha = 0 if transparency is not None and tuple(pixel) == tuple(transparency) else 255
    return alpha << 24 | red << 16 | green << 8 | blue


def encode(width, height, depth, color, pixels, palette=None, transparency=None,
           interlace=0, filters=False, strategy=zlib.Z_DEFAULT_STRATEGY, level=6,
           split=False, ancillary=()):
    channels = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}[color]
    bpp = max(1, (channels*depth+7)//8)
    raw = bytearray()
    for x0, y0, dx, dy in PASSES if interlace else ((0, 0, 1, 1),):
        previous = None
        if x0 >= width or y0 >= height:
            continue
        for row_number, y in enumerate(range(y0, height, dy)):
            samples = [v for x in range(x0, width, dx) for v in pixels[y*width+x]]
            row = pack(samples, depth)
            raw.extend(filtered(row, previous, bpp, row_number % 5 if filters else 0))
            previous = row
    compressor = zlib.compressobj(level, zlib.DEFLATED, 15, strategy=strategy)
    compressed = compressor.compress(raw) + compressor.flush()
    parts = [SIGNATURE, chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, depth, color, 0, 0, interlace))]
    if palette is not None:
        parts.append(chunk(b"PLTE", bytes(v for rgb in palette for v in rgb)))
    if transparency is not None:
        data = bytes(transparency) if color == 3 else b"".join(struct.pack(">H", v) for v in transparency)
        parts.append(chunk(b"tRNS", data))
    parts.extend(ancillary)
    if split:
        at = max(1, len(compressed)//2)
        parts.extend((chunk(b"IDAT", compressed[:at]), chunk(b"IDAT", compressed[at:])))
    else:
        parts.append(chunk(b"IDAT", compressed))
    parts.append(chunk(b"IEND", b""))
    return b"".join(parts), (compressed[2] >> 1) & 3


def save(name, width, height, depth, color, pixels, *, repeat=None, **options):
    data, block = encode(width, height, depth, color, pixels, **options)
    path = ROOT / (name + ".png")
    path.write_bytes(data)
    expected = [argb(p, depth, color, options.get("palette"), options.get("transparency")) for p in pixels] if repeat is None else None
    entry = {"path": path.name, "bytes": len(data), "sha256": hashlib.sha256(data).hexdigest(),
             "width": width, "height": height, "depth": depth, "color": color,
             "interlace": options.get("interlace", 0), "filters": [0, 1, 2, 3, 4] if options.get("filters") else [0],
             "first_deflate_block": block, "expected_argb": expected, "repeat_argb": repeat}
    CASES.append(entry)
    return block


ROOT.mkdir(exist_ok=True)
for color, depths in ((0, (1, 2, 4, 8, 16)), (2, (8, 16)), (3, (1, 2, 4, 8)), (4, (8, 16)), (6, (8, 16))):
    for depth in depths:
        maximum = (1 << depth)-1
        pixels = []
        for i in range(45):
            values = (0, 1, maximum//2, maximum-1, maximum)
            if color in (0, 3):
                pixels.append((i % (maximum+1),))
            elif color == 2:
                pixels.append(tuple(values[(i+j) % 5] for j in range(3)))
            elif color == 4:
                pixels.append((values[i % 5], values[(i+1) % 5]))
            else:
                pixels.append(tuple(values[(i+j) % 5] for j in range(4)))
        palette = [(i*73 % 256, i*37 % 256, i*19 % 256) for i in range(maximum+1)] if color == 3 else None
        transparency = ([0, 255] if depth == 1 else [0, 1, 128, 255]) if color == 3 else ((1,) if color == 0 else (0, 1, maximum//2) if color == 2 else None)
        save(f"color{color}-depth{depth}", 9, 5, depth, color, pixels, palette=palette, transparency=transparency)

for depth, color in ((8, 6), (16, 6), (2, 3)):
    maximum = (1 << depth)-1
    pixels = [(i % 4,) if color == 3 else (i*37 % (maximum+1), i*113 % (maximum+1), i*19 % (maximum+1), (0, 1, maximum-1, maximum)[i % 4]) for i in range(81)]
    options = {"palette": [(0, 0, 0), (255, 0, 0), (0, 255, 0), (0, 0, 255)], "transparency": [0, 1, 128, 255]} if color == 3 else {}
    save(f"adam7-color{color}-depth{depth}", 9, 9, depth, color, pixels, interlace=1, filters=True, **options)

save("rgba8-filters-split", 5, 5, 8, 6, [(i*17 % 256, i*29 % 256, i*43 % 256, 255) for i in range(25)], filters=True, split=True)
save("gray8-opaque", 3, 1, 8, 0, [(0,), (128,), (255,)])
save("rgb8-opaque", 3, 1, 8, 2, [(0, 0, 0), (18, 52, 86), (255, 255, 255)])
save("gray16-trns-collision", 3, 1, 16, 0, [(0x1234,), (0x1235,), (0xffff,)], transparency=(0x1234,))
save("rgb16-trns-collision", 3, 1, 16, 2, [(0x1234, 0x5678, 0x9abc), (0x1234, 0x5678, 0x9abd), (0, 0, 0)], transparency=(0x1234, 0x5678, 0x9abc))
save("rgba16-alpha-categories", 5, 1, 16, 6, [(65535, 0, 0, a) for a in (0, 1, 32768, 65534, 65535)])
assert save("deflate-stored", 3, 2, 8, 6, [(18, 52, 86, 255)]*6, level=0, repeat=0xff123456) == 0
assert save("deflate-fixed", 3, 2, 8, 6, [(18, 52, 86, 255)]*6, strategy=zlib.Z_FIXED, repeat=0xff123456) == 1
assert save("deflate-dynamic", 64, 64, 8, 6, [(0, 0, 0, 255)]*4096, repeat=0xff000000) == 2
save("ignored-ancillary", 1, 1, 8, 6, [(18, 52, 86, 255)], ancillary=(
    chunk(b"zTXt", b"ignored\0\0"+zlib.compress(b"a"*(1024*1024)), bad_crc=True),
    chunk(b"iCCP", b"invalid ignored ICC", bad_crc=True),
    chunk(b"acTL", b"ignored animation control"), chunk(b"fcTL", b"ignored frame control"),
    chunk(b"fdAT", b"ignored frame data"), chunk(b"gAMA", b"invalid ignored gamma"),
))

# A maximum-pixel, very wide RGBA16 row exercises decoder row workspace without
# retaining a million Python tuples or a million expected words in source.
width = 1024*1024
raw = b"\0" + b"\0\0\0\0\0\0\0\1"*width
data = SIGNATURE + chunk(b"IHDR", struct.pack(">IIBBBBB", width, 1, 16, 6, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")
path = ROOT / "wide-rgba16.png"
path.write_bytes(data)
CASES.append({"path": path.name, "bytes": len(data), "sha256": hashlib.sha256(data).hexdigest(), "width": width, "height": 1, "depth": 16, "color": 6, "interlace": 0, "filters": [0], "expected_argb": None, "repeat_argb": 0x01000000})

source = ["// SPDX-License-Identifier: GPL-3.0-only", "// Generated by ../generate_png.py from original pixels and PNG 1.0 equations.",
          "pub enum Expected { Pixels(&'static [u32]), Repeat(u32) }",
          "pub struct Case { pub name: &'static str, pub bytes: &'static [u8], pub dimensions: (u32,u32), pub expected: Expected }",
          "pub const CASES: &[Case] = &["]
for case in CASES:
    expected = "Expected::Repeat(0x%08x)" % case["repeat_argb"] if case["repeat_argb"] is not None else "Expected::Pixels(&[" + ",".join("0x%08x" % p for p in case["expected_argb"]) + "])"
    source.append('Case { name: "%s", bytes: include_bytes!("%s"), dimensions: (%d,%d), expected: %s },' % (case["path"], case["path"], case["width"], case["height"], expected))
source.append("];")
(ROOT / "cases.rs").write_text("\n".join(source)+"\n", encoding="utf-8", newline="\n")
manifest = {"schema": 1, "license": "GPL-3.0-only", "authoring": "Original project pixels, row packing/filtering and PNG chunk generation; no third-party image inputs", "generator": "../generate_png.py", "generator_sha256": hashlib.sha256(Path(__file__).read_bytes().replace(b"\r\n", b"\n")).hexdigest(), "recipe": ["python tests/fixtures/generate_png.py", "rustfmt --edition 2021 tests/fixtures/png/cases.rs"], "python": sys.version.split()[0], "zlib": zlib.ZLIB_RUNTIME_VERSION, "specification": "MIDP 2.0 Image PNG requirements and PNG 1.0 / RFC 2083 chunk/sample/filter/Adam7 layouts; nearest channel resampling with endpoint-preserving alpha categories is project policy", "cases": CASES}
(ROOT / "manifest.json").write_text(json.dumps(manifest, indent=2)+"\n", encoding="utf-8", newline="\n")
print(f"Wrote {len(CASES)} original PNG fixtures and their Rust index/manifest")
