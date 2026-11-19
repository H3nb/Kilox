# SPDX-License-Identifier: GPL-3.0-only
"""Rebuild the original guest Thread fixture JAR from its compiled classes."""
from pathlib import Path
from zipfile import ZIP_STORED, ZipFile, ZipInfo

root = Path(__file__).resolve().parent
classes = root / "compiled"
entries = ("ThreadProof.class", "ThreadWorker.class", "ThreadAction.class")

with ZipFile(root / "cldc-thread-45_3.jar", "w", allowZip64=False) as archive:
    for name in entries:
        entry = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
        entry.create_system = 0
        archive.writestr(entry, (classes / name).read_bytes(), compress_type=ZIP_STORED)