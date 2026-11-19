# SPDX-License-Identifier: GPL-3.0-only
"""Build the Form command fixture from the original compiled class."""

from pathlib import Path
from sys import argv
from zipfile import ZIP_STORED, ZipFile, ZipInfo

root = Path(__file__).resolve().parent
class_name = "FormCommandProof.class"
guest = (Path(argv[1]) / class_name).read_bytes()
if not guest.startswith(b"\xca\xfe\xba\xbe\x00\x00\x00\x30"):
    raise ValueError("FormCommandProof.class must be class-file version 48.0")

metadata = (root / "resources/lcdui-form-command/MANIFEST.MF").read_bytes()
metadata = metadata.replace(b"\r\n", b"\n").rstrip(b"\n").replace(b"\n", b"\r\n") + b"\r\n\r\n"

with ZipFile(root / "lcdui-form-command-48_0.jar", "w", allowZip64=False) as archive:
    for name, data in (("META-INF/MANIFEST.MF", metadata), (class_name, guest)):
        entry = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
        entry.create_system = 0
        archive.writestr(entry, data, compress_type=ZIP_STORED)
