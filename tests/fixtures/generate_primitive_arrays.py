# SPDX-License-Identifier: GPL-3.0-only
"""Package the original primitive-array guest fixtures as a stored JAR."""
from pathlib import Path
from sys import argv
from zipfile import ZIP_STORED, ZipFile, ZipInfo

classes = Path(argv[1])
root = Path(__file__).resolve().parent
packages = {
    "primitive-arrays-45_3.jar": ("PrimitiveArrayProof.class",),
    "array-midlet-45_3.jar": ("ArrayMidletProof.class",),
    "array-callback-45_3.jar": (
        "ArrayCallbackProof.class",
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
