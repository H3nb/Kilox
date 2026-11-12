# SPDX-License-Identifier: GPL-3.0-only
"""Package the original char-array and scalar proof classes as stored JARs."""
from pathlib import Path
from sys import argv
from zipfile import ZIP_STORED, ZipFile, ZipInfo

char_classes = Path(argv[1])
scalar_classes = Path(argv[2])
root = Path(__file__).resolve().parent
packages = {
    "cldc-char-array-45_3.jar": (char_classes, ("CharArrayProof.class",)),
    "cldc-scalars-45_3.jar": (
        scalar_classes,
        ("ScalarArrayProof.class", "ScalarArrayCell.class"),
    ),
}

for jar_name, (classes, entries) in packages.items():
    with ZipFile(root / jar_name, "w", allowZip64=False) as archive:
        for name in entries:
            info = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            info.create_system = 0
            archive.writestr(
                info,
                (classes / name).read_bytes(),
                compress_type=ZIP_STORED,
            )
