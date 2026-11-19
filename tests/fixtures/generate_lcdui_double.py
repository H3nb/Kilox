# SPDX-License-Identifier: GPL-3.0-only
"""Package the original double lifecycle MIDlet and its MIDP manifest."""
from pathlib import Path
from sys import argv
from zipfile import ZIP_STORED, ZipFile, ZipInfo

classes = Path(argv[1])
root = Path(__file__).resolve().parent
manifest = (root / "resources/lcdui-double/MANIFEST.MF").read_bytes()
manifest = manifest.replace(b"\r\n", b"\n").replace(b"\r", b"\n")
manifest = manifest.replace(b"\n", b"\r\n") + b"\r\n"
guest_class = (classes / "DoubleExecutionProof.class").read_bytes()
if not guest_class.startswith(b"\xca\xfe\xba\xbe\x00\x00\x00\x30"):
    raise ValueError("DoubleExecutionProof.class is not class-file version 48.0")

entries = (
    ("META-INF/MANIFEST.MF", manifest),
    ("DoubleExecutionProof.class", guest_class),
)
with ZipFile(root / "lcdui-double-48_0.jar", "w", allowZip64=False) as archive:
    for name, data in entries:
        entry = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
        entry.create_system = 0
        archive.writestr(entry, data, compress_type=ZIP_STORED)
