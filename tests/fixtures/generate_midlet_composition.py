# SPDX-License-Identifier: GPL-3.0-only
"""Package the original two-class MIDlet composition fixture."""
from pathlib import Path
from sys import argv
from zipfile import ZIP_STORED, ZipFile, ZipInfo

classes = Path(argv[1])
output = Path(__file__).resolve().parent / "midlet-composition-45_3.jar"
with ZipFile(output, "w", allowZip64=False) as archive:
    for name in ("CompositionMidlet.class", "CompositionCanvas.class"):
        data = (classes / name).read_bytes()
        assert data[:8] == b"\xca\xfe\xba\xbe\x00\x03\x00\x2d", name
        entry = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
        entry.create_system = 0
        entry.external_attr = 0
        archive.writestr(entry, data, compress_type=ZIP_STORED)
print(f"{output.name}: {output.stat().st_size} bytes; two original application classes")
