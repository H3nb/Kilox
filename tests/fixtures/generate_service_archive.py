# SPDX-License-Identifier: GPL-3.0-only
"""Package the two independently authored session service classes."""
from pathlib import Path
from sys import argv
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

classes = Path(argv[1])
root = Path(__file__).resolve().parent
with ZipFile(root / "service-archive.jar", "w", allowZip64=False) as archive:
    for name in ("SessionServiceProof.class", "org/j2mevm/probe/SessionServices.class"):
        entry = ZipInfo(name)
        entry.create_system = 0
        archive.writestr(entry, (classes / name).read_bytes(),
                         compress_type=ZIP_DEFLATED, compresslevel=6)
