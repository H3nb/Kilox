# SPDX-License-Identifier: GPL-3.0-only
"""Package the original StringBuffer scheduler fixture classes."""
from pathlib import Path
from zipfile import ZIP_STORED, ZipFile, ZipInfo

root = Path(__file__).resolve().parent
classes = root / "compiled/string-buffer"
entries = (
    "StringBufferProof.class",
    "StringBufferContentionHolder.class",
    "StringBufferContentionAppender.class",
)

with ZipFile(root / "string-buffer-48_0.jar", "w", allowZip64=False) as archive:
    for name in entries:
        data = (classes / name).read_bytes()
        if not data.startswith(b"\xca\xfe\xba\xbe\x00\x00\x00\x30"):
            raise ValueError(f"{name} is not class-file version 48.0")
        entry = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
        entry.create_system = 0
        entry.external_attr = 0
        archive.writestr(entry, data, compress_type=ZIP_STORED)
