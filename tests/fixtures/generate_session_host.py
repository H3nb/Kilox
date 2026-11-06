# SPDX-License-Identifier: GPL-3.0-only
"""Package the original session host request fixtures."""
from pathlib import Path
from sys import argv
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

classes = Path(argv[1])
root = Path(__file__).resolve().parent
host = "org/j2mevm/probe/SessionHost.class"
packages = (
    ("session-host.jar", ("SessionHostProof.class", host)),
    ("session-host-guards.jar", ("LockedHostProof.class", "ConstructingHostProof.class", host)),
)
for output, entries in packages:
    with ZipFile(root / output, "w", allowZip64=False) as archive:
        for name in entries:
            entry = ZipInfo(name)
            entry.create_system = 0
            archive.writestr(entry, (classes / name).read_bytes(),
                             compress_type=ZIP_DEFLATED, compresslevel=6)
