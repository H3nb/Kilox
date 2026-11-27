# SPDX-License-Identifier: GPL-3.0-only
"""Package the original platformRequest MIDlet without compile-only APIs."""

from pathlib import Path
from sys import argv
from zipfile import ZIP_STORED, ZipFile, ZipInfo

classes = Path(argv[1])
class_file = classes / "PlatformRequestMidlet.class"
data = class_file.read_bytes()
if data[:8] != bytes.fromhex("cafebabe00000030"):
    raise ValueError("PlatformRequestMidlet.class is not a version 48.0 class file")
output = Path(__file__).with_name("platform-request-48_0.jar")
with ZipFile(output, "w", allowZip64=False) as archive:
    entry = ZipInfo("PlatformRequestMidlet.class", date_time=(1980, 1, 1, 0, 0, 0))
    entry.create_system = 0
    entry.external_attr = 0
    archive.writestr(entry, data, compress_type=ZIP_STORED)
print(f"{output.name}: {output.stat().st_size} bytes; one original application class")
