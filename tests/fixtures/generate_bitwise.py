# SPDX-License-Identifier: GPL-3.0-only
"""Package the original bitwise guest class as a deterministic JAR."""
from pathlib import Path
from sys import argv
from zipfile import ZIP_STORED, ZipFile, ZipInfo

classes = Path(argv[1])
root = Path(__file__).resolve().parent
with ZipFile(root / "bitwise-45_3.jar", "w", allowZip64=False) as archive:
    entry = ZipInfo("BitwiseProof.class", date_time=(1980, 1, 1, 0, 0, 0))
    entry.create_system = 0
    archive.writestr(
        entry,
        (classes / "BitwiseProof.class").read_bytes(),
        compress_type=ZIP_STORED,
    )
