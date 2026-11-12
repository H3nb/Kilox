# SPDX-License-Identifier: GPL-3.0-only
"""Package original constructor argument and chaining fixtures."""
from pathlib import Path
from sys import argv
from zipfile import ZIP_STORED, ZipFile, ZipInfo

static_classes = Path(argv[1])
callback_classes = Path(argv[2])
root = Path(__file__).resolve().parent

bundles = (
    (
        "constructor-arguments-45_3.jar",
        static_classes,
        (
            "ConstructorBase.class",
            "ConstructorDerived.class",
            "ConstructorFailure.class",
            "ConstructorProof.class",
        ),
    ),
    (
        "constructor-callback-45_3.jar",
        callback_classes,
        (
            "ConstructorBase.class",
            "ConstructorDerived.class",
            "ConstructorCallbackProof.class",
            "org/j2mevm/probe/SessionClock.class",
        ),
    ),
)

for jar_name, classes, class_names in bundles:
    with ZipFile(root / jar_name, "w", allowZip64=False) as archive:
        for name in class_names:
            entry = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            entry.create_system = 0
            archive.writestr(
                entry,
                (classes / name).read_bytes(),
                compress_type=ZIP_STORED,
            )
