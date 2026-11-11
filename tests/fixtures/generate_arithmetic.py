# SPDX-License-Identifier: GPL-3.0-only
"""Package original arithmetic guest classes as deterministic stored JARs."""
from pathlib import Path
from sys import argv
from zipfile import ZIP_STORED, ZipFile, ZipInfo

classes = Path(argv[1])
root = Path(__file__).resolve().parent
packages = {
    "arithmetic-45_3.jar": ("ArithmeticProof.class",),
    "arithmetic-callback-45_3.jar": ("ArithmeticCallbackProof.class",),
    "arithmetic-midlet-45_3.jar": ("ArithmeticMidletProof.class",),
}

selected = argv[2:] or ("arithmetic-45_3.jar", "arithmetic-callback-45_3.jar")
for jar_name in selected:
    names = packages[jar_name]
    with ZipFile(root / jar_name, "w", allowZip64=False) as archive:
        for name in names:
            entry = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            entry.create_system = 0
            archive.writestr(
                entry,
                (classes / name).read_bytes(),
                compress_type=ZIP_STORED,
            )
