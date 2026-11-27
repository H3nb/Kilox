# SPDX-License-Identifier: GPL-3.0-only
"""Package the original single-class MIDP RMS enumeration proof as a stored JAR."""

from pathlib import Path
from sys import argv
from zipfile import ZIP_STORED, ZipFile, ZipInfo


if len(argv) != 2:
    raise SystemExit("usage: generate_midp_rms_enumeration.py CLASS_DIRECTORY")

class_file = Path(argv[1]) / "RmsEnumerationProof.class"
payload = class_file.read_bytes()
if payload[:8] != b"\xca\xfe\xba\xbe\x00\x03\x00\x2d":
    raise ValueError("expected RmsEnumerationProof.class at class-file version 45.3")

archive_path = Path(__file__).resolve().parent / "midp-rms-enumeration-45_3.jar"
with ZipFile(archive_path, "w", allowZip64=False) as archive:
    entry = ZipInfo("RmsEnumerationProof.class", date_time=(1980, 1, 1, 0, 0, 0))
    entry.create_system = 0
    entry.external_attr = 0
    entry.extra = b""
    entry.comment = b""
    archive.writestr(entry, payload, compress_type=ZIP_STORED)

with ZipFile(archive_path) as archive:
    if archive.namelist() != ["RmsEnumerationProof.class"]:
        raise ValueError("JAR does not match the one-class application allowlist")

print(f"{archive_path.name}: {archive_path.stat().st_size} bytes; one original application class")
