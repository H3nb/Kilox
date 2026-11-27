# SPDX-License-Identifier: GPL-3.0-only
"""Package the original named-image guest fixture and PNG resources."""
from pathlib import Path
from sys import argv
from zipfile import ZIP_STORED, ZipFile, ZipInfo

root = Path(__file__).resolve().parent
classes = Path(argv[1])
png = (root / "png" / "rgb8-opaque.png").read_bytes()
malformed = bytearray(png)
malformed[-1] ^= 1

files = [
    ("imageprobe/NamedImageProof.class", (classes / "imageprobe" / "NamedImageProof.class").read_bytes()),
    ("imageprobe/pixels.png", png),
    ("imageprobe/malformed.png", bytes(malformed)),
]

with ZipFile(root / "named-image.jar", "w", allowZip64=False) as archive:
    for name, data in files:
        entry = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
        entry.create_system = 0
        archive.writestr(entry, data, compress_type=ZIP_STORED)
