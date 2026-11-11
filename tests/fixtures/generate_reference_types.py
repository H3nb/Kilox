# SPDX-License-Identifier: GPL-3.0-only
"""Package the original reference-type guest fixture and project probe."""
from pathlib import Path
from sys import argv
from zipfile import ZIP_STORED, ZipFile, ZipInfo

classes = Path(argv[1])
root = Path(__file__).resolve().parent
names = (
    "ReferenceTypesProof.class",
    "TypeRoot.class",
    "TypeChild.class",
    "TypeBase.class",
    "TypeDerived.class",
    "TypeOther.class",
)
packages = {
    "reference-types-45_3.jar": names,
    "reference-types-session-45_3.jar": names
    + ("org/j2mevm/probe/SessionClock.class",),
}

for jar_name, packaged_names in packages.items():
    with ZipFile(root / jar_name, "w", allowZip64=False) as archive:
        for name in packaged_names:
            entry = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            entry.create_system = 0
            archive.writestr(
                entry,
                (classes / name).read_bytes(),
                compress_type=ZIP_STORED,
            )
