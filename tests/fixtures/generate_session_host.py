# SPDX-License-Identifier: GPL-3.0-only
"""Package the original session host request fixtures."""
from pathlib import Path
from sys import argv
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

classes = Path(argv[1])
root = Path(__file__).resolve().parent
with ZipFile(root / "session-host.jar", "w", allowZip64=False) as archive:
    for name in ("SessionHostProof.class", "org/j2mevm/probe/SessionHost.class"):
        entry = ZipInfo(name)
        entry.create_system = 0
        archive.writestr(entry, (classes / name).read_bytes(),
                         compress_type=ZIP_DEFLATED, compresslevel=6)
