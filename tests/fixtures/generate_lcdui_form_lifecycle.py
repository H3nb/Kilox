# SPDX-License-Identifier: GPL-3.0-only
"""Package the original Form lifecycle guest classes only."""
from pathlib import Path
from sys import argv
from zipfile import ZIP_STORED, ZipFile, ZipInfo

classes = Path(argv[1])
root = Path(__file__).resolve().parent
names = ("FormLifecycleMidlet.class", "FormProbeScreen.class")

with ZipFile(root / "lcdui-form-48_0.jar", "w", allowZip64=False) as archive:
    for name in names:
        data = (classes / name).read_bytes()
        if data[:8] != b"\xca\xfe\xba\xbe\x00\x00\x00\x30":
            raise ValueError(f"{name} is not class-file version 48.0")
        entry = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
        entry.create_system = 0
        archive.writestr(entry, data, compress_type=ZIP_STORED)
