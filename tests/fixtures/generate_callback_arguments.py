# SPDX-License-Identifier: GPL-3.0-only
"""Package callback applications and the original project clock declaration."""
from pathlib import Path
from sys import argv
from zipfile import ZIP_STORED, ZipFile, ZipInfo

classes = Path(argv[1])
root = Path(__file__).resolve().parent
packages = {
    "lcdui-callback-arguments-45_3.jar": (
        "DrawingCallbackBase.class",
        "DrawingCallbackProof.class",
        "org/j2mevm/probe/SessionClock.class",
    ),
    "pair-callback-45_3.jar": (
        "PairCallbackProof.class",
        "org/j2mevm/probe/SessionClock.class",
    ),
}

for jar_name, names in packages.items():
    with ZipFile(root / jar_name, "w", allowZip64=False) as archive:
        for name in names:
            entry = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            entry.create_system = 0
            archive.writestr(
                entry,
                (classes / name).read_bytes(),
                compress_type=ZIP_STORED,
            )
