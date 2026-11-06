# SPDX-License-Identifier: GPL-3.0-only
"""Package the original W21 classes and a four-byte test color."""
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZIP_STORED, ZipFile, ZipInfo

root = Path(__file__).resolve().parent
classes = (
    "BundleAction", "BundleBackground", "BundleBase", "BundleFault",
    "BundleLeft", "BundleMiddle", "BundleRight", "BundleRoot",
)
with ZipFile(root / "session-archive.jar", "w", allowZip64=False) as archive:
    for name in classes:
        name += ".class"
        entry = ZipInfo(name)
        entry.create_system = 0
        archive.writestr(entry, (root / "compiled" / name).read_bytes(),
                         compress_type=ZIP_DEFLATED, compresslevel=6)
    entry = ZipInfo("color.bin")
    entry.create_system = 0
    archive.writestr(entry, bytes.fromhex("80442211"), compress_type=ZIP_STORED)
