# SPDX-License-Identifier: GPL-3.0-only
"""Package the original Sprite collision guest fixture without API classes."""
from pathlib import Path
from sys import argv
from zipfile import ZIP_STORED, ZipFile, ZipInfo

classes = Path(argv[1])
root = Path(__file__).resolve().parent
with ZipFile(root / "sprite-collision-45_3.jar", "w", allowZip64=False) as archive:
    info = ZipInfo("SpriteCollisionProof.class", date_time=(1980, 1, 1, 0, 0, 0))
    info.create_system = 0
    archive.writestr(
        info,
        (classes / "SpriteCollisionProof.class").read_bytes(),
        compress_type=ZIP_STORED,
    )
