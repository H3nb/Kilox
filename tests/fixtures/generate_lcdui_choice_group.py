# SPDX-License-Identifier: GPL-3.0-only
"""Package the original ChoiceGroup listener MIDlet and its MIDP manifest."""
from pathlib import Path
from sys import argv
from zipfile import ZIP_STORED, ZipFile, ZipInfo

classes = Path(argv[1])
root = Path(__file__).resolve().parent
entries = {
    "META-INF/MANIFEST.MF": (root / "resources/lcdui-choice-group/MANIFEST.MF").read_bytes()
    .replace(b"\r\n", b"\n")
    .replace(b"\r", b"\n")
    .replace(b"\n", b"\r\n")
    + b"\r\n",
    "ChoiceGroupStateMidlet.class": (classes / "ChoiceGroupStateMidlet.class").read_bytes(),
}
if not entries["ChoiceGroupStateMidlet.class"].startswith(b"\xca\xfe\xba\xbe\x00\x00\x00\x30"):
    raise ValueError("ChoiceGroupStateMidlet.class is not class-file version 48.0")

with ZipFile(root / "lcdui-choice-group-48_0.jar", "w", allowZip64=False) as archive:
    for name, data in entries.items():
        entry = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
        entry.create_system = 0
        archive.writestr(entry, data, compress_type=ZIP_STORED)
