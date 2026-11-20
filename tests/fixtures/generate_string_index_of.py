# SPDX-License-Identifier: GPL-3.0-only
"""Package the original String.indexOf guest probe as a deterministic JAR."""
from pathlib import Path
from sys import argv
from zipfile import ZIP_STORED, ZipFile, ZipInfo

classes = Path(argv[1])
root = Path(__file__).resolve().parent
with ZipFile(root / "string-index-of-45_3.jar", "w", allowZip64=False) as archive:
    info = ZipInfo("StringIndexOfProof.class", date_time=(1980, 1, 1, 0, 0, 0))
    info.create_system = 0
    archive.writestr(
        info,
        (classes / "StringIndexOfProof.class").read_bytes(),
        compress_type=ZIP_STORED,
    )
