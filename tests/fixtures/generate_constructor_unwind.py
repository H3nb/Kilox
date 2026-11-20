# SPDX-License-Identifier: GPL-3.0-only
"""Package the original constructor exception-unwind proof as a stored JAR."""
from pathlib import Path
from sys import argv
from zipfile import ZIP_STORED, ZipFile, ZipInfo

classes = Path(argv[1])
root = Path(__file__).resolve().parent
entries = (
    "ConstructorUnwindProof.class",
    "DroppedAfterSuperThrow.class",
    "PublishedAfterSuperThrow.class",
    "PublishingConstructorBase.class",
    "NestedMiddle.class",
    "NestedLeaf.class",
    "ArgumentBase.class",
    "ArgumentReceiver.class",
)

with ZipFile(root / "constructor-unwind-45_3.jar", "w", allowZip64=False) as archive:
    for name in entries:
        info = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
        info.create_system = 0
        archive.writestr(info, (classes / name).read_bytes(), compress_type=ZIP_STORED)
