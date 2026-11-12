# SPDX-License-Identifier: GPL-3.0-only
"""Package the original 64-method String checkpoint boundary fixture."""

from pathlib import Path
from sys import argv
from zipfile import ZIP_STORED, ZipFile, ZipInfo

payload = (Path(argv[1]) / "StringMethodLimitProof.class").read_bytes()
if payload[:8] != bytes.fromhex("cafebabe0003002d"):
    raise ValueError("expected an original 45.3 class")

destination = Path(__file__).resolve().parent / "string-method-limit-45_3.jar"
with ZipFile(destination, "w", allowZip64=False) as archive:
    entry = ZipInfo("StringMethodLimitProof.class", (1980, 1, 1, 0, 0, 0))
    entry.create_system = 0
    archive.writestr(entry, payload, compress_type=ZIP_STORED)
