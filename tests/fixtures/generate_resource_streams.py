# SPDX-License-Identifier: GPL-3.0-only
"""Package the original guest resource-stream fixtures."""
from pathlib import Path
from sys import argv
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

classes = Path(argv[1])
root = Path(__file__).resolve().parent
with ZipFile(root / "resource-streams.jar", "w", allowZip64=False) as archive:
    for name in ("ResourceStreamProof.class", "org/j2mevm/probe/PackageStreams.class"):
        entry = ZipInfo(name)
        entry.create_system = 0
        archive.writestr(entry, (classes / name).read_bytes(),
                         compress_type=ZIP_DEFLATED, compresslevel=6)
    entry = ZipInfo("data/sample.bin")
    entry.create_system = 0
    archive.writestr(entry, b"\xff\x11", compress_type=ZIP_DEFLATED, compresslevel=6)
