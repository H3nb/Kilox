# SPDX-License-Identifier: GPL-3.0-only
"""Package original LCDUI command-callback guest classes only."""
from pathlib import Path
from sys import argv
from zipfile import ZIP_STORED, ZipFile, ZipInfo

classes = Path(argv[1])
root = Path(__file__).resolve().parent
names = ("CommandCallbackMidlet.class", "CommandCallbackCanvas.class")

with ZipFile(root / "lcdui-command-callback-45_3.jar", "w", allowZip64=False) as archive:
    for name in names:
        data = (classes / name).read_bytes()
        if data[:4] != b"\xca\xfe\xba\xbe" or data[4:8] != b"\x00\x03\x00\x2d":
            raise ValueError(f"{name} is not class-file version 45.3")
        entry = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
        entry.create_system = 0
        archive.writestr(entry, data, compress_type=ZIP_STORED)
