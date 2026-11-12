# SPDX-License-Identifier: GPL-3.0-only
"""Package the original switch and suspended-callback fixtures."""
from pathlib import Path
from sys import argv
from zipfile import ZIP_STORED, ZipFile, ZipInfo

proof_classes = Path(argv[1])
callback_classes = Path(argv[2])
standalone_classes = Path(argv[3])
root = Path(__file__).resolve().parent

(root / "compiled" / "SwitchProof.class").write_bytes(
    (standalone_classes / "SwitchProof.class").read_bytes()
)

def write_jar(jar_name, classes, names):
    with ZipFile(root / jar_name, "w", allowZip64=False) as archive:
        for name in names:
            entry = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            entry.create_system = 0
            archive.writestr(
                entry,
                (classes / name).read_bytes(),
                compress_type=ZIP_STORED,
            )


write_jar("switches-45_3.jar", proof_classes, ("SwitchProof.class",))
write_jar(
    "switch-callback-45_3.jar",
    callback_classes,
    (
        "SwitchCallbackProof.class",
        "org/j2mevm/probe/SessionClock.class",
    ),
)
